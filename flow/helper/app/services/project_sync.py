"""The signed-in account's project list, read from Flow itself.

Flow's home asks FlowService.GetProjects ("UpteDb") for the project list,
most recently modified first, in pages. The API asks the same endpoint
directly from a Flow tab (app/services/flow_rpc.call_rpc) - no scrolling, no
DOM - so a full list of hundreds of projects takes a few seconds, and every
row carries Flow's own last-modified time and cover image.

    incremental  read pages until the first project that has not changed since
                 the previous sync (the list is sorted by last-modified, so
                 everything after it is unchanged too)
    full         read every page; the account's projects missing from the
                 complete list are marked deleted (never another account's)

The first sync of an account is always full. When the endpoint cannot be
used, the old home-page sweep is the fallback.
"""
from __future__ import annotations

import asyncio
import time

from app.config import CFG
from app.logger import LOG, SILENT, iso_now_z
from app.services.accounts import accounts
from app.services.flow_rpc import call_rpc, parse_project_page
from app.services.registry import registry

PAGE_SIZE = 50
MAX_PAGES = 200
FULL_RESYNC_AFTER_S = 24 * 3600   # an incremental sync becomes full once a day (deletions)

_lock = asyncio.Lock()


async def fetch_project_pages(stop_at_sec: int | None = None, log=SILENT) -> dict:
    """Read the project list page by page. Returns {ok, projects, complete, pages, error}.
    `complete` is True when the last page was reached."""
    projects: list[dict] = []
    token = ""
    pages = 0
    complete = False
    while pages < MAX_PAGES:
        r = await call_rpc("UpteDb", ["projects/*", PAGE_SIZE, token, None, None, None, [1]])
        if not r.get("ok"):
            return {"ok": False, "projects": projects, "complete": False, "pages": pages,
                    "error": r.get("error") or "Flow did not answer the project list request."}
        payload = r.get("payload")
        page = parse_project_page(payload)
        if page is None:
            # An account without projects answers [] / [[]]; anything else is a shape we do not know.
            if payload in ([], [[]], None) or (isinstance(payload, list) and payload and payload[0] in ([], None)):
                complete = True
                break
            return {"ok": False, "projects": projects, "complete": False, "pages": pages,
                    "error": "Flow's project list answer had an unexpected shape."}
        pages += 1
        projects.extend(page["projects"])
        token = page.get("nextToken") or ""
        if not token:
            complete = True
            break
        if stop_at_sec is not None and page["projects"] and (page["projects"][-1].get("updatedSec") or 0) <= stop_at_sec:
            break
    log("info", f"Flow project list: {len(projects)} project(s) in {pages} page(s)"
                + (" (complete)" if complete else " (stopped at the first unchanged project)"))
    return {"ok": True, "projects": projects, "complete": complete, "pages": pages, "error": None}


async def _dom_fallback(log) -> dict:
    """The old home-page sweep (scan tab), used only when the endpoint fails."""
    from app.engine.projects import list_projects
    from app.services.scanner import scan_scope
    async with scan_scope(log):
        listed = await list_projects(log)
    if not listed.get("ok"):
        return {"ok": False, "error": listed.get("error") or "project list failed"}
    rows = [{"projectId": p.get("projectId"), "name": p.get("name"), "updatedSec": None, "updatedAt": None,
             "coverUrl": p.get("thumbnailSrc"), "coverMediaId": None} for p in listed["projects"] if p.get("projectId")]
    return {"ok": True, "projects": rows, "complete": True, "pages": 0, "error": None, "fallback": "home-page sweep"}


async def sync_projects(mode: str = "incremental", log=LOG, download_thumbnails: bool = True) -> dict:
    """Bring the registry in step with the signed-in account's Flow project list.
    Returns {ok, mode, account, added, changed, deleted, restored, stale, listed, complete, ...}."""
    async with _lock:
        acc = accounts.current()
        if not acc or not accounts.confirmed:
            return {"ok": False, "error": "The signed-in Google account is not known yet - is Flow open and signed in?"}
        gid = acc["gaiaId"]
        mode = (mode or "incremental").lower()
        full_due = not acc.get("projectsFullSyncAt") or (
            time.time() - (acc.get("projectsFullSyncSec") or 0) > FULL_RESYNC_AFTER_S)
        full = mode == "full" or full_due
        stop = None if full else acc.get("projectWatermark")
        started = time.monotonic()
        r = await fetch_project_pages(stop_at_sec=stop, log=log)
        source = "flow-endpoint"
        if not r.get("ok"):
            log("warn", f"Reading the project list from Flow's endpoint failed ({r.get('error')}); "
                        "falling back to the home-page sweep.")
            r = await _dom_fallback(log)
            source = "home-page sweep"
            if not r.get("ok"):
                return {"ok": False, "error": r.get("error")}
        listed = r["projects"]
        res = registry.apply_project_list(gid, listed, complete=bool(r.get("complete")))
        fields = {"projectsSyncedAt": iso_now_z()}
        secs = [p.get("updatedSec") for p in listed if p.get("updatedSec")]
        if secs:
            fields["projectWatermark"] = max(max(secs), acc.get("projectWatermark") or 0)
        if r.get("complete"):
            fields["projectsFullSyncAt"] = iso_now_z()
            fields["projectsFullSyncSec"] = int(time.time())
            fields["projectCount"] = len(listed)
        accounts.update(gid, **fields)

        thumbs = None                      # Tavio helper: project covers are not downloaded
        out = {
            "ok": True, "mode": "full" if full else "incremental", "source": source,
            "account": {"gaiaId": gid, "email": acc.get("email")},
            "listed": len(listed), "complete": bool(r.get("complete")), "pages": r.get("pages"),
            "added": res["added"], "changed": res["changed"], "deleted": res["deleted"],
            "restored": res["restored"], "stale": res["stale"], "unchanged": res["unchanged"],
            "thumbnails": thumbs, "durationMs": int((time.monotonic() - started) * 1000),
        }
        log("success", f"Project list synced for {acc.get('email')}: {len(listed)} listed, "
                       f"{len(res['added'])} new, {len(res['changed'])} changed, {len(res['deleted'])} deleted"
                       + (f", {len(res['stale'])} archived project(s) changed on Flow" if res['stale'] else "")
                       + f" ({out['mode']}, {source}).")
        return out


async def first_page(log=SILENT) -> dict:
    """Only the most recently modified projects (one page): enough to tell
    whether one project changed since our last read of it."""
    r = await call_rpc("UpteDb", ["projects/*", 21, "", None, None, None, [1]])
    if not r.get("ok"):
        return {"ok": False, "error": r.get("error")}
    page = parse_project_page(r.get("payload")) or {"projects": [], "nextToken": None}
    acc = accounts.current()
    if acc and accounts.confirmed and page["projects"]:
        registry.apply_project_list(acc["gaiaId"], page["projects"], complete=not page.get("nextToken"))
    return {"ok": True, "projects": page["projects"]}


# ---------- one project's content, straight from Flow ----------

async def project_contents(project_id: str) -> dict:
    """Every media record of a project (FlowService.GetProjectContents - the
    call Flow's page makes when it opens a project). Returns {ok, media, error};
    the records also reach the data feed (identities, signed URLs)."""
    from app.services.flow_rpc import _walk_records, _walk_workflows, parse_record
    r = await call_rpc("Zzl0ze", [f"projects/{project_id}", None, None, None, [1]], timeout_s=60.0)
    if not r.get("ok"):
        return {"ok": False, "media": [], "error": r.get("error") or "Flow did not return the project's contents."}
    recs: list = []
    _walk_records(r.get("payload"), recs)
    # Workflow entries carry each media's title (an upload's file name, a
    # generation's short caption): [workflowId, null, null, [title, ts, null, null, mediaId], projectId].
    wfs: list = []
    _walk_workflows(r.get("payload"), wfs)
    titles = {w[3][4].lower(): w[3][0] for w in wfs if isinstance(w[3][0], str)}
    media, seen = [], set()
    for raw in recs:
        p = parse_record(raw)
        if not p or p["mediaId"] in seen or p.get("projectId") != project_id.lower():
            continue
        seen.add(p["mediaId"])
        p["title"] = titles.get(p["mediaId"])
        media.append(p)
    return {"ok": True, "media": media, "error": None}


async def check_project(project_id: str) -> dict:
    """Does Flow have media in this project that we have not read yet?
    Compares the creation time of every media item on Flow with our last read
    of the project. Returns {ok, newOnFlow, flowMediaCount, newest, stale}."""
    rec = registry.project_record(project_id) or {}
    c = await project_contents(project_id)
    if not c["ok"]:
        return {"ok": False, "error": c["error"], "projectId": project_id}
    media = [m for m in c["media"] if m.get("state") in (None, "complete")]
    newest = max((m.get("createdSec") or 0 for m in media), default=0) or None
    synced = rec.get("syncedSec")
    new = [m for m in media if synced and (m.get("createdSec") or 0) > synced + 2]
    fields = {"flowMediaCount": len(media), "flowNewestSec": newest, "checkedAt": iso_now_z(),
              "newOnFlow": len(new)}
    if rec:
        registry.set_project_fields(project_id, **fields)
    return {"ok": True, "projectId": project_id, "flowMediaCount": len(media), "newOnFlow": len(new),
            "newest": next((m.get("createdAt") for m in media if m.get("createdSec") == newest), None),
            "syncedAt": rec.get("syncedAt"), "stale": bool(new), "everRead": bool(synced),
            "archived": CFG.project_manifest_path(project_id).exists()}


async def check_projects(project_ids: list[str], concurrency: int = 3, on_done=None) -> list[dict]:
    sem = asyncio.Semaphore(concurrency)

    async def one(pid: str) -> dict:
        async with sem:
            try:
                r = await check_project(pid)
            except Exception as err:
                r = {"ok": False, "projectId": pid, "error": str(err)}
        if on_done:
            on_done(r)
        return r

    return list(await asyncio.gather(*(one(p) for p in project_ids)))
