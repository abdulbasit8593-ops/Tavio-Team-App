"""One request of the app = one take.

    POST /api/takes  ->  a take record on disk (<data>/takes/takes.json), answered at once
    feed loop        ->  when Chrome is connected and signed in: the Flow project of the take's project name (made when
                         missing), then one attempt in FlowPilot's ledger + its queue (app/mcp/dispatcher.py): pacing,
                         Flow's warnings 49 / 50, model quota, Nano Banana Pro -> 2.1, retries, the credits guard
    follow loop      ->  the attempt's state in plain words; when Flow finished: the files (saved by
                         app/services/auto_download.py the moment they are made), then Flow's 2K / 4K download of a
                         picture when asked for

Never twice: a client_id is one take for ever (a repeat returns the first take); the take's id is its tag in the ledger,
so a helper that stopped between two steps finds its attempt again instead of making a second one; an attempt that was
in flight when the helper stopped is reconciled with Flow's own records by the dispatcher.
"""
from __future__ import annotations

import asyncio
import json
import os
import re
import secrets
import time
from pathlib import Path

from app.config import CFG
from app.logger import LOG, iso_now_z
from tavio import texts as T
from tavio.models import SIZES, VEO, VEO_INGREDIENTS_MAX, find_model, is_veo

ACTIVE = ("queued", "waiting", "preparing", "generating", "downloading")
FINAL = ("done", "failed", "canceled")
KEEP_FINAL_S = 7 * 24 * 3600          # a finished take's record is kept this long (its files are never deleted)
DOWNLOAD_GIVE_UP_S = 15 * 60          # a finished output Flow never hands over fails the take after this long
PROJECT_TRIES = 3
VIDEO_EXTS = (".mp4", ".webm", ".mov")
IMAGE_FILE_EXTS = (".png", ".jpg", ".jpeg", ".webp", ".gif")
CLIENT_ID_RE = re.compile(r"^[\x21-\x7e]{1,200}$")


def _write(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=0), encoding="utf-8")
    for i in range(20):
        try:
            os.replace(tmp, path)
            return
        except PermissionError:
            if i == 19:
                raise
            time.sleep(0.05)


def _read(path: Path, default):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return default


class BadRequest(ValueError):
    def __init__(self, code: str, text: str, field: str | None = None, next_action: str = "fix_input") -> None:
        super().__init__(text)
        self.error = T.make_error(code, text, next_action=next_action, field=field)


# ------------------------------------------------------------------------------------------------ the request
def parse_request(body: dict) -> dict:
    """The app's JSON -> the fields a take keeps. Raises BadRequest with one plain sentence."""
    from app.engine import settings as S

    if not isinstance(body, dict):
        raise BadRequest("BAD_REQUEST", "The request must be a JSON object.")
    client_id = str(body.get("client_id") or "").strip()
    if not CLIENT_ID_RE.match(client_id):
        raise BadRequest("CLIENT_ID", "client_id is required: the app's own id of this take (1-200 characters, no spaces).", "client_id")
    project = re.sub(r"\s+", " ", str(body.get("project") or "")).strip()
    if not 1 <= len(project) <= 80:
        raise BadRequest("PROJECT", "project is required: the name of the project (1-80 characters).", "project")
    kind = str(body.get("kind") or "").lower()
    if kind not in ("image", "video"):
        raise BadRequest("KIND", "kind must be image or video.", "kind")
    model = find_model(body.get("model"), kind)
    if not model:
        raise BadRequest("MODEL", f"Google Flow has no {kind} model called '{body.get('model')}'. GET /api/models lists them.", "model")
    way = str(body.get("way") or "text").lower()
    if way not in ("text", "frames", "ingredients") or (kind == "image" and way == "frames"):
        raise BadRequest("WAY", "way must be text, frames (videos only) or ingredients.", "way")
    prompt = re.sub(r"\s*\n\s*", " ", str(body.get("prompt") or "")).strip()
    if not prompt:
        raise BadRequest("PROMPT", "A prompt is required.", "prompt")
    if len(prompt) > 4000:
        raise BadRequest("PROMPT_TOO_LONG", f"The prompt has {len(prompt)} characters; Google Flow takes at most 4000.", "prompt")

    settings: dict = {"mode": kind, "modelName": model, "aspectRatio": str(body.get("aspect_ratio") or "16:9")}
    try:
        count = int(body.get("count") or 1)
    except (TypeError, ValueError):
        count = 0
    if count not in (1, 2, 3, 4):
        raise BadRequest("COUNT", "count must be 1, 2, 3 or 4.", "count")
    settings["quantity"] = f"x{count}"
    size = str(body.get("size") or "1k").lower()
    if kind == "image":
        if size not in SIZES:
            raise BadRequest("SIZE", "size must be 1k, 2k or 4k.", "size")
    else:
        size = None
        sub = "ingredients" if way == "ingredients" else "frames"
        settings["subMode"] = sub
        allowed = S.allowed_durations(model, sub)
        secs = S.normalize_seconds(body.get("seconds") or 8)
        if secs not in allowed:
            raise BadRequest("SECONDS", f"{model} makes {', '.join(a[:-1] for a in allowed)} seconds this way, not {body.get('seconds')}.", "seconds")
        settings["seconds"] = secs
        if body.get("resolution"):
            settings["resolution"] = str(body["resolution"])

    refs: dict = {}
    raw = body.get("references") or []
    if not isinstance(raw, list):
        raise BadRequest("REFERENCES", "references must be a list of {role, path}.", "references")
    for r in raw:
        role = str((r or {}).get("role") or "").lower() if isinstance(r, dict) else ""
        path = str((r or {}).get("path") or "") if isinstance(r, dict) else ""
        if role not in ("start", "end", "ingredient"):
            raise BadRequest("REFERENCES", "Each reference needs a role: start, end or ingredient.", "references")
        p = Path(path)
        if not path or not p.is_absolute() or not p.is_file():
            raise BadRequest("FILE_NOT_FOUND", f"The reference file was not found on this computer: {path or '(no path)'}", "references")
        if p.suffix.lower() not in IMAGE_FILE_EXTS:
            raise BadRequest("REFERENCES", f"A reference must be a picture (png, jpg, webp or gif): {p.name}", "references")
        if role == "ingredient":
            refs.setdefault("ingredients", []).append(str(p))
        elif role in refs:
            raise BadRequest("REFERENCES", f"Only one {role} picture can be given.", "references")
        else:
            refs[role] = str(p)
    if way == "text" and refs:
        raise BadRequest("REFERENCES", "way 'text' takes no references. Use way 'frames' or 'ingredients'.", "references")
    if way == "frames":
        if refs.get("ingredients"):
            raise BadRequest("REFERENCES", "way 'frames' takes a start picture (and an end picture), not ingredients.", "references")
        if not refs.get("start"):
            raise BadRequest("REFERENCES", "way 'frames' needs a start picture.", "references")
    if way == "ingredients":
        if refs.get("start") or refs.get("end"):
            raise BadRequest("REFERENCES", "way 'ingredients' takes ingredient pictures, not a start or end picture.", "references")
        n = len(refs.get("ingredients") or [])
        if n < 1:
            raise BadRequest("REFERENCES", "way 'ingredients' needs at least one ingredient picture.", "references")
        if kind == "video" and not S._is_omni(model) and n > VEO_INGREDIENTS_MAX:
            raise BadRequest("REFERENCES", f"{model} takes at most {VEO_INGREDIENTS_MAX} ingredient pictures.", "references")

    v = S.validate_settings(settings)
    if not v["valid"]:
        field, msg = next(iter(v["errors"].items()))
        raise BadRequest("SETTINGS", msg, {"aspectRatio": "aspect_ratio", "modelName": "model", "quantity": "count"}.get(field, field))
    settings = v["normalized"] | {k: settings[k] for k in settings if k not in v["normalized"]}

    allow = bool(body.get("allow_credits"))
    if not S.is_routine(model) and not allow:
        raise BadRequest("CREDITS_NOT_ALLOWED", f"{model} costs Google Flow credits. Allow Flow credits for this take to make it.",
                         "allow_credits", next_action="set_allow_paid")
    return {"client_id": client_id, "project": project, "kind": kind, "model": model, "way": way, "prompt": prompt,
            "settings": settings, "refs": refs or None, "size": size, "allow_credits": allow,
            "count": count}


# ------------------------------------------------------------------------------------------------ the store
class Takes:
    def __init__(self) -> None:
        self.dir = Path(CFG.dataDir) / "takes"
        self.path = self.dir / "takes.json"
        self.projects_path = self.dir / "projects.json"
        self.takes: dict[str, dict] = {}
        self.by_client: dict[str, str] = {}
        self.projects: dict[str, dict] = {}       # "<gaia id>|<name lower>" -> {id, name, account, at}
        self.flow: dict = {"ready": False, "code": "STARTING", "text": T.WAIT["STARTING"]}
        self._up: dict[str, str] = {}             # take id -> the 2K / 4K download batch running for it
        self._missing_since: dict[str, float] = {}
        self._dirty = False
        self._project_lock = asyncio.Lock()
        self._loaded = False

    # ---------- disk
    def load(self) -> None:
        if self._loaded:
            return
        self._loaded = True
        d = _read(self.path, {})
        self.takes = {t["id"]: t for t in d.get("takes") or [] if t.get("id")}
        self.by_client = {t["client_id"]: t["id"] for t in self.takes.values()}
        self.projects = _read(self.projects_path, {})
        cutoff = time.time() - KEEP_FINAL_S
        for tid in [tid for tid, t in self.takes.items() if t["state"] in FINAL and (t.get("finished_ts") or 0) < cutoff]:
            self.by_client.pop(self.takes.pop(tid)["client_id"], None)
        from tavio.bigger import Bigger
        Bigger.on_load(self.takes)                     # a 2K / 4K fetch that was running when the helper stopped
        back = [t for t in self.takes.values() if t["state"] in ACTIVE]
        if back:
            LOG.info(f"{len(back)} take(s) were in hand when the helper stopped: picked up again.")

    def save(self) -> None:
        _write(self.path, {"schema": 1, "takes": list(self.takes.values())})
        self._dirty = False

    def _touch(self, t: dict, **fields) -> None:
        changed = False
        for k, v in fields.items():
            if t.get(k) != v:
                t[k] = v
                changed = True
        if changed:
            t["updated_at"] = iso_now_z()
            self._dirty = True

    # ---------- API
    def create(self, body: dict) -> tuple[dict, bool]:
        """-> (take, repeat). A client_id seen before returns its take: nothing is made twice."""
        self.load()
        cid = str((body or {}).get("client_id") or "").strip() if isinstance(body, dict) else ""
        if cid and cid in self.by_client:
            return self.takes[self.by_client[cid]], True
        f = parse_request(body)
        tid = "t" + secrets.token_hex(8)
        now = iso_now_z()
        t = {"id": tid, "tag": tid, **f, "state": "queued", "wait": None, "error": None, "outputs": [],
             "flow_project": None, "created_at": now, "updated_at": now, "created_ts": time.time()}
        if is_veo(f["model"]):
            t["model_used"] = VEO                       # said from the start: a Veo take is always this tier
        self.takes[tid] = t
        self.by_client[f["client_id"]] = tid
        self.save()
        LOG.info(f"Take {tid}: {f['kind']} with {f['model']} for project '{f['project']}' ({f['way']}, x{f['count']}).")
        return t, False

    def get(self, tid: str) -> dict | None:
        self.load()
        return self.takes.get(tid)

    def listing(self, which: str = "active", since_s: float = 24 * 3600) -> list[dict]:
        self.load()
        cutoff = time.time() - since_s
        rows = [t for t in self.takes.values()
                if t["state"] in ACTIVE or which == "all" or (which == "recent" and (t.get("finished_ts") or 0) >= cutoff)]
        return sorted(rows, key=lambda t: t.get("created_ts") or 0)

    def view(self, t: dict) -> dict:
        out = {"id": t["id"], "client_id": t["client_id"], "state": t["state"], "project": t["project"], "kind": t["kind"],
               "model": t["model"], "model_used": t.get("model_used"), "way": t["way"], "count": t["count"],
               "created_at": t["created_at"], "updated_at": t["updated_at"], "finished_at": t.get("finished_at"),
               "flow_project": t.get("flow_project"),
               "flow_project_url": f"https://flow.google.com/project/{t['flow_project']}" if t.get("flow_project") else None}
        if t["state"] == "waiting" and t.get("wait"):
            out["waiting"] = t["wait"]
        if t["state"] in ("preparing", "generating", "downloading", "queued"):
            out["step"] = t.get("step")
            out["progress"] = t.get("progress")
            out["position"] = t.get("position")
        if t["state"] == "done":
            out["outputs"] = t.get("outputs") or []
            out["missing"] = t.get("missing") or None
            if t.get("bigger"):
                from tavio.bigger import public
                out["bigger"] = {size: public(job) for size, job in t["bigger"].items()}
        if t["state"] == "failed":
            out["error"] = t.get("error") or T.make_error("FAILED", "Google Flow could not make this take.", "flow_failed", "retry_once")
        out["note"] = t.get("note")
        out["credits"] = t.get("credits")
        return {k: v for k, v in out.items() if v is not None}

    def restore(self, tid: str, body: dict) -> dict | None:
        """A finished take this helper no longer knows (it forgets finished takes after 7 days), or one another laptop
        made with the same Google account: known again from Flow's own ids, so it can be fetched in a bigger size.
        None when the request does not carry them."""
        from app.services.flow_rpc import is_uuid
        self.load()
        body = body if isinstance(body, dict) else {}
        pid = str(body.get("flow_project") or "").strip().lower()
        mid = str(body.get("media_id") or "").strip().lower()
        kind = str(body.get("kind") or "").lower()
        if not (re.match(r"^t[0-9a-f]{6,40}$", tid) and is_uuid(pid) and is_uuid(mid) and kind in ("image", "video")):
            return None
        now = iso_now_z()
        t = {"id": tid, "tag": tid, "client_id": f"restored-{tid}", "project": "", "kind": kind, "model": "", "way": "text",
             "prompt": "", "settings": {}, "refs": None, "size": None, "allow_credits": False, "count": 1, "state": "done",
             "wait": None, "error": None, "outputs": [{"media_id": mid, "kind": kind}], "flow_project": pid, "fed": True,
             "restored": True, "created_at": now, "updated_at": now, "created_ts": time.time(), "finished_at": now,
             "finished_ts": time.time()}
        self.takes[tid] = t
        self.by_client[t["client_id"]] = tid
        self.save()
        LOG.info(f"Take {tid}: known again from Google Flow's ids (project {pid[:8]}, media {mid[:8]}).")
        return t

    def cancel(self, t: dict) -> dict:
        from app.mcp.dispatcher import dispatcher
        from app.mcp.ledger import ledger
        if t["state"] in FINAL:
            return {"ok": False, "state": t["state"], "error": T.make_error(
                "ALREADY_FINISHED", f"This take is already {t['state']}.", "input", "give_up")}
        note = None
        pid = t.get("flow_project")
        a = ledger.find_attempt(pid, t["tag"]) if pid else None
        if a is not None and a.get("status") in ("preparing", "submitting"):
            # the queue is typing this take into Flow right now: FlowPilot cannot take it back at this moment, and
            # saying "canceled" while Generate is pressed would be untrue
            return {"ok": False, "state": t["state"], "error": T.make_error(
                "BEING_SENT", "This take is being sent to Google Flow right now. Try to cancel again in a few seconds.",
                "busy", "wait_retry")}
        if a is not None:
            r = dispatcher.cancel(pid, tags=[t["tag"]])
            if not r.get("canceled_queued"):
                n = dispatcher.forget_running(pid, tags=[t["tag"]])
                a = ledger.find_attempt(pid, t["tag"]) or a
                if a.get("status") not in ("canceled", "complete", "partial", "failed"):
                    a["status"] = "canceled"
                    a["completedAt"] = iso_now_z()
                    a.setdefault("server_did", []).append("canceled by the app")
                    ledger.save_project(pid)
                if n or a.get("generationId"):
                    note = T.CANCEL_RUNNING_NOTE
        self._finish(t, "canceled", note=note)
        self.save()
        return {"ok": True, "state": "canceled", "note": note}

    def _finish(self, t: dict, state: str, **fields) -> None:
        self._touch(t, state=state, wait=None, step=None, progress=None, position=None, finished_at=iso_now_z(),
                    finished_ts=time.time(), **{k: v for k, v in fields.items() if v is not None})
        self._up.pop(t["id"], None)
        LOG.info(f"Take {t['id']} is {state}" + (f": {(t.get('error') or {}).get('code')}" if state == "failed" else "") + ".")

    # ---------- the loops
    async def run(self) -> None:
        self.load()
        feed = asyncio.create_task(self._loop(self._feed_all, 1.0))
        try:
            await self._loop(self._follow_all, 1.0)
        finally:
            feed.cancel()

    async def _loop(self, step, every_s: float) -> None:
        while True:
            try:
                await step()
                if self._dirty:
                    self.save()
            except asyncio.CancelledError:
                raise
            except Exception as err:  # noqa: BLE001 - the loops never stop
                LOG.error(f"Takes: {step.__name__} failed: {type(err).__name__}: {err}")
                await asyncio.sleep(2.0)
            await asyncio.sleep(every_s)

    async def _feed_all(self) -> None:
        from tavio.status import flow_view
        self.flow = await flow_view()
        for t in [t for t in self.takes.values() if t["state"] in ACTIVE and not t.get("fed")]:
            await self._feed(t)

    async def _feed(self, t: dict) -> None:
        """A take that is not in FlowPilot's queue yet: wait for Chrome + sign-in, find or make its Flow project, queue it."""
        from app.mcp.dispatcher import dispatcher
        from app.mcp.ledger import ledger
        from app.mcp.safety import flow_limit

        pid = t.get("flow_project")
        if pid and ledger.shot(pid, t["tag"]):
            self._touch(t, fed=True)                  # the helper stopped right after queueing it: it is in the ledger
            return
        if not self.flow.get("ready"):
            self._touch(t, state="waiting", wait={"code": self.flow.get("code") or "STARTING", "text": self.flow.get("text")})
            return
        if (t.get("not_before") or 0) > time.time():
            return
        if not pid:
            self._touch(t, state="preparing", wait=None, step="Finding the project in Google Flow")
            r = await self._ensure_project(t["project"])
            if not r.get("ok"):
                tries = int(t.get("project_tries") or 0) + 1
                err = r.get("error") or {}
                if tries < PROJECT_TRIES and err.get("kind") in ("page", "browser", "busy", "flow_down", "server", "project", None):
                    self._touch(t, project_tries=tries, state="waiting",
                                wait={"code": "RETRY", "text": "Google Flow did not open the project. The helper tries again shortly."},
                                not_before=time.time() + 20 * tries)
                    return
                self._finish(t, "failed", error=T.public_error(err) or T.make_error(
                    "PROJECT", "The project could not be opened in Google Flow.", "project", "retry_once"))
                return
            pid = r["projectId"]
            self._touch(t, flow_project=pid)
            self.save()                               # the project is known before the attempt exists
        from app.engine.settings import is_free
        s = t["settings"]
        if is_veo(s.get("modelName")) and s.get("modelName") != VEO:
            # never another Veo tier, whatever a take on disk says (one written by an older helper)
            LOG.warn(f"Take {t['id']}: asked for {s.get('modelName')}; it is made with {VEO}.")
            s["modelName"] = VEO
            self._touch(t, model=VEO, model_used=VEO)
        bid = ledger.next_batch_id()
        a = ledger.add_attempt(pid, t["tag"], {
            "ref": t["tag"], "batch": bid, "prompt": t["prompt"], "settings": dict(s), "refs": t.get("refs") or None,
            "allow_paid": t["allow_credits"] or None, "mode": s["mode"], "auto_retry": True, "priority": "normal",
            "cost": "free" if is_free(s["modelName"]) else "credits"})
        ledger.state["batches"][bid] = {"project": pid, "created": iso_now_z(), "items": [t["tag"]],
                                        "params": {"max_parallel": flow_limit(), "on_policy": "skip", "auto_retry": True,
                                                   "allow_paid": t["allow_credits"], "priority": "normal"}}
        for old in list(ledger.state["batches"])[:-500]:      # one batch per take: keep the newest 500
            ledger.state["batches"].pop(old, None)
        ledger.set_current_project(pid)
        acc = self.flow.get("account") or {}
        lp = ledger.project(pid)
        if acc.get("email") and not lp.get("account_email"):
            lp["account_email"] = acc["email"]
            ledger.save_project(pid)
        dispatcher.enqueue(pid, t["tag"], "normal", n=a["n"])
        self._touch(t, fed=True, state="queued", wait=None, step=None)
        self.save()

    async def _ensure_project(self, name: str) -> dict:
        """The Flow project of a project name, for the Google account signed in now: remembered, else one with that
        name in the account's project list, else a new one (made and named like FlowPilot's flow_project does)."""
        from app.mcp import backend, errors as E
        from app.services.accounts import accounts
        from app.services.registry import registry
        async with self._project_lock:
            acc = accounts.current() or {}
            gid = acc.get("gaiaId") or ""
            key = f"{gid}|{name.lower()}"
            hit = self.projects.get(key)
            if hit:
                rec = registry.project_record(hit["id"]) or {}
                if not rec.get("deleted"):
                    return {"ok": True, "projectId": hit["id"]}
                self.projects.pop(key, None)
            same = [p for p in registry.project_list(owner=gid)
                    if (p.get("name") or "").strip().lower() == name.lower() and not p.get("deleted") and p.get("exists", True)]
            if same:
                same.sort(key=lambda p: p.get("updatedAt") or p.get("lastSeenAt") or "", reverse=True)
                pid = same[0]["projectId"]
                LOG.info(f"Project '{name}': using the Flow project {pid[:8]} that already has this name.")
            else:
                try:
                    r = await backend.create_project()
                except backend.BusyError as err:
                    return {"ok": False, "error": E.from_text(str(err))}
                except Exception as err:  # noqa: BLE001
                    return {"ok": False, "error": E.from_text(f"{type(err).__name__}: {str(err)[:200]}", context="project")}
                if not r.get("ok"):
                    return {"ok": False, "error": E.from_text(r.get("error"), context="project")}
                pid = r["projectId"]
                renamed = False
                try:
                    rr = await backend.rename_project(pid, name)
                    renamed = bool(rr.get("ok") and rr.get("verified", True))
                except Exception as err:  # noqa: BLE001 - an unnamed project still works
                    LOG.warn(f"Project '{name}': made as {pid[:8]} but not renamed: {err}")
                try:
                    await backend.open_project(pid)
                except Exception:  # noqa: BLE001 - the queue opens it again
                    pass
                LOG.success(f"Project '{name}': made the Flow project {pid[:8]}" + ("" if renamed else " (the name was not set)") + ".")
            self.projects[key] = {"id": pid, "name": name, "account": acc.get("email"), "at": iso_now_z()}
            _write(self.projects_path, self.projects)
            return {"ok": True, "projectId": pid}

    async def _follow_all(self) -> None:
        for t in [t for t in self.takes.values() if t["state"] in ACTIVE and t.get("fed")]:
            await self._follow(t)

    async def _follow(self, t: dict) -> None:
        from app.mcp.dispatcher import QUOTA_PHASE, dispatcher
        from app.mcp.ledger import ledger
        from tavio.status import queue_view

        pid = t["flow_project"]
        a = ledger.find_attempt(pid, t["tag"])
        if a is None:
            self._finish(t, "failed", error=T.make_error("LOST", "The helper lost track of this take. Make it again.", "lost", "retry_once"))
            return
        st = a.get("status")
        if a.get("model_used") or a.get("model_switch"):
            used = a.get("model_used") or (a.get("settings") or {}).get("modelName")
            note = ("Nano Banana Pro reached its limit for today, so this take was made with Nano Banana 2.1."
                    if a.get("model_switch") and used != t["model"] else None)
            self._touch(t, model_used=used, **({"note": note} if note else {}))
        if a.get("cost"):
            # `panel`: what Flow's panel showed before the click; `before` / `after`: the account's credits around it
            self._touch(t, credits={k: v for k, v in {
                "cost": a.get("cost"), "per_take": a.get("cost_credits"), "panel": a.get("panel_cost"),
                "before": a.get("credits_before"), "after": a.get("credits_after"), "drop": a.get("balance_drop")}.items()
                if v is not None})
        if st in ("queued", "retried", "blocked"):
            key = (pid, t["tag"], a.get("n"))
            pos = dispatcher.queue.index(key) + 1 if key in dispatcher.queue else None
            phase = str(a.get("phase") or "")
            q = queue_view()
            if phase.startswith(QUOTA_PHASE):
                wait = {"code": "MODEL_QUOTA", "text": T.WAIT["MODEL_QUOTA"]}
            elif q.get("paused"):
                wait = {"code": q.get("code"), "text": q.get("text"), "until": q.get("until")}
            elif not self.flow.get("ready"):
                wait = {"code": self.flow.get("code") or "STARTING", "text": self.flow.get("text")}
            elif phase.startswith("retry in") or phase.startswith("waiting"):
                wait = {"code": "RETRY", "text": T.WAIT["RETRY"]}
            else:
                wait = None
            if wait:
                self._touch(t, state="waiting", wait={k: v for k, v in wait.items() if v}, position=pos, step=None)
            else:
                self._touch(t, state="queued", wait=None, position=pos, step=None)
        elif st in ("preparing", "submitting"):
            self._touch(t, state="preparing", wait=None, position=None, step=_step_text(a.get("phase")))
        elif st == "reconciling" and not self.flow.get("ready"):
            self._touch(t, state="waiting", position=None, step=None,
                        wait={"code": self.flow.get("code") or "STARTING", "text": self.flow.get("text")})
        elif st in ("submitted", "generating", "reconciling"):
            self._touch(t, state="generating", wait=None, position=None, progress=a.get("progress"),
                        step="Google Flow is making it" if st != "reconciling" else "Checking Google Flow for the result")
        elif st in ("complete", "partial"):
            await self._collect(t, a)
        elif st in ("canceled", "cancelled"):
            self._finish(t, "canceled")
        else:                                              # failed, lost
            self._finish(t, "failed", error=T.public_error(a.get("error")) or T.make_error(
                "FAILED", "Google Flow could not make this take. Try again once.", "flow_failed", "retry_once"))

    async def _collect(self, t: dict, a: dict) -> None:
        """Flow finished: the files on this computer, then the 2K / 4K download of a picture when asked for."""
        from app.mcp import backend
        from app.services import auto_download
        pid = t["flow_project"]
        mids = [o["mediaId"] for o in a.get("outputs") or [] if o.get("state") == "complete" and o.get("mediaId")] \
            or ([m for m in a.get("mediaIds") or []] if a.get("status") == "complete" else [])
        mids = list(dict.fromkeys(m.lower() for m in mids))
        if not mids:
            self._finish(t, "failed", error=T.public_error(a.get("error")) or T.make_error(
                "NO_OUTPUT", "Google Flow finished without a result. Try again once.", "flow_failed", "retry_once"))
            return
        files: dict[str, Path] = {}
        waiting: list[str] = []
        for mid in mids:
            p = backend.local_media(pid, mid)
            if p:
                files[mid] = p
                self._missing_since.pop(mid, None)
                continue
            waiting.append(mid)
            first = self._missing_since.setdefault(mid, time.time())
            st = auto_download.status_of(mid) or {}
            if st.get("state") not in ("waiting", "downloading"):
                auto_download.kick(pid, mid, t["kind"] == "video")        # at most one fetch at a time, spaced by itself
            if time.time() - first > DOWNLOAD_GIVE_UP_S and st.get("state") == "failed":
                self._finish(t, "failed", error=T.make_error(
                    "DOWNLOAD_FAILED", "Google Flow made the take but did not hand over the file. It is in the Flow "
                                       "project; download it there, or make it again.", "download", "check_outputs_then_retry",
                    detail=str(st.get("error") or "")[:300] or None, flow_project=pid, media_ids=mids))
                return
        if waiting:
            self._touch(t, state="downloading", wait=None, step=f"Saving {len(mids) - len(waiting)} of {len(mids)} file(s)")
            return
        outputs = [{"media_id": m, "path": str(p), "kind": "video" if p.suffix.lower() in VIDEO_EXTS else "image",
                    **({"size": "1k"} if t["kind"] == "image" else {})} for m, p in files.items()]
        note = t.get("note")
        if t["kind"] == "image" and t.get("size") in ("2k", "4k"):
            up = await self._upscale(t, mids)
            if up is None:
                return                                     # still working
            bad = []
            for o in outputs:
                u = up.get(o["media_id"]) or {}
                if u.get("path"):
                    o["path_1k"] = o["path"]
                    o["path"] = u["path"]
                    o["size"] = t["size"]
                else:
                    bad.append(u.get("error") or "no reason given")
            if bad:
                note = ((note + " ") if note else "") + (f"{len(bad)} picture(s) could not be made in {t['size'].upper()} "
                                                           f"({str(bad[0])[:160]}); the normal size is given instead.")
        missing = max(0, int(a.get("missing") or 0)) if a.get("status") == "partial" else 0
        if missing:
            note = ((note + " ") if note else "") + f"Google Flow made {len(outputs)} of {len(outputs) + missing}; the rest failed."
        self._finish(t, "done", outputs=outputs, missing=missing or None, note=note)

    async def _upscale(self, t: dict, mids: list[str]) -> dict | None:
        """Flow's own 2K / 4K download of each picture (the tile menu: app/engine/batch_download.py). None while it
        runs; then {media id: {path} | {error}}. What is done is kept on the take, so a restart asks only for the rest."""
        from app.mcp import backend
        up: dict = t.setdefault("upscale", {})
        todo = [m for m in mids if not (up.get(m) or {}).get("path") and not (up.get(m) or {}).get("error")]
        if not todo:
            return up
        bid = self._up.get(t["id"])
        batch = backend.download_batch(bid) if bid else None
        if batch is None:
            b = backend.start_download_jobs(t["flow_project"], todo, t["size"], 2, bool(t["allow_credits"]))
            self._up[t["id"]] = b.batchId
            self._touch(t, state="downloading", step=f"Google Flow is making the {t['size'].upper()} version")
            return None
        for it in batch["items"]:
            m = it["mediaId"].lower()
            if it["status"] == "done" and it.get("path"):
                up[m] = {"path": it["path"]}
                self._dirty = True
            elif it["status"] == "failed":
                up[m] = {"error": it.get("error") or "Flow did not make it"}
                self._dirty = True
        if batch["status"] != "done":
            self._touch(t, state="downloading", step=f"Google Flow is making the {t['size'].upper()} version")
            return None
        self._up.pop(t["id"], None)
        return up


def _step_text(phase: str | None) -> str:
    p = (phase or "").lower()
    for word, text in (("browser", "Checking Chrome"), ("reference", "Uploading the reference pictures"),
                       ("slot", "Waiting for a free place on Google Flow"), ("project", "Opening the project"),
                       ("setting", "Choosing the model and settings"), ("clear", "Clearing the prompt box"),
                       ("typing", "Typing the prompt"), ("attach", "Adding the reference pictures"),
                       ("submit", "Pressing Generate")):
        if word in p:
            return text
    return "Getting ready"


takes = Takes()
