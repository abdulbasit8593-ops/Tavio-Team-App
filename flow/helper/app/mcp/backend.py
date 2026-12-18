"""What the MCP server asks the engine/services to do.

Every browser-bound call takes the same lock the HTTP route would take, at
this boundary (app/services/locks.py: engine functions never lock). Locks are
acquired with a timeout so a wedged Playwright call turns into a BUSY error
instead of a hang; `busy_report()` names what holds them.
"""
from __future__ import annotations

import asyncio
import contextlib
import time
from pathlib import Path

from app.config import CFG
from app.engine.location import classify_location
from app.logger import LOG, SILENT
from app.services.locks import engine_lock, scan_lock, submit_lock

LOCK_TIMEOUT_S = 20.0
_held: dict[str, tuple[str, float]] = {}      # lock name -> (what, since monotonic)


class BusyError(RuntimeError):
    pass


@contextlib.asynccontextmanager
async def locked(lock: asyncio.Lock, name: str, what: str, timeout_s: float = LOCK_TIMEOUT_S):
    try:
        await asyncio.wait_for(lock.acquire(), timeout=timeout_s)
    except asyncio.TimeoutError:
        holder = _held.get(name)
        since = f" for {int(time.monotonic() - holder[1])} s by {holder[0]}" if holder else ""
        raise BusyError(f"Lock {name} is busy{since} - another browser operation is running.")
    _held[name] = (what, time.monotonic())
    try:
        yield
    finally:
        _held.pop(name, None)
        lock.release()


def busy_report() -> dict:
    out = {}
    for name, lock in (("engine", engine_lock), ("scan", scan_lock), ("submit", submit_lock)):
        if lock.locked():
            h = _held.get(name)
            out[name] = {"held_s": int(time.monotonic() - h[1]), "by": h[0]} if h else {"held": True, "by": "the API (dashboard or a route)"}
    return out


# ---------------------------------------------------------------- status reads (no locks)
def browser_running() -> bool:
    from app.engine.state import STATE
    return bool(STATE.context and STATE.active_page)


def gen_tab_location() -> dict:
    from app.engine.state import STATE
    page = STATE.active_page
    try:
        return classify_location(page.url if page else None)
    except Exception:
        return classify_location(None)


async def gen_tab_health() -> dict:
    from app.engine.health import page_health
    from app.engine.state import STATE
    if not STATE.active_page:
        return {"state": "closed", "detail": "no page"}
    return await page_health(STATE.active_page)


def account() -> dict:
    from app.engine.account import public
    return public()


def warmup_public() -> dict:
    from app.services.warmup import warmup
    return warmup.public()


def warmup_step(key: str) -> str | None:
    w = warmup_public()
    for st in w.get("steps") or []:
        if st.get("key") == key:
            return st.get("status")
    return None


def slots() -> dict:
    from app.services.generation_tracker import MAX_CONCURRENT_GENERATIONS, generation_tracker
    active = generation_tracker.active_sessions()
    return {"in_flight": len(active), "free": max(0, MAX_CONCURRENT_GENERATIONS - len(active)),
            "max": MAX_CONCURRENT_GENERATIONS, "external": sum(1 for s in active if s.external)}


def processes_counts() -> dict:
    """What a relaunch would interrupt (Tavio helper: no dashboard requests, archives or tracked uploads)."""
    from app.services.download_jobs import download_jobs
    from app.mcp.refs import uploads_in_flight
    return {"requests": 0,
            "uploads": uploads_in_flight(),
            "downloads": sum(1 for b in download_jobs.batches.values() if b.status != "done"),
            "archives": 0}


def recent_flow_errors(limit: int = 5) -> list[dict]:
    from app.services.flow_rpc import NET
    return NET.recent_errors(limit)


def upscales_in_flight() -> int:
    from app.services.flow_rpc import UPSCALES
    try:
        return UPSCALES.in_flight()
    except Exception:
        return 0


# ---------------------------------------------------------------- browser actions
async def launch() -> dict:
    from app.engine.browser import launch_browser
    async with locked(engine_lock, "engine", "mcp launch", 60):
        return await launch_browser(CFG, LOG)


async def close(force: bool = False) -> dict:
    from app.engine.browser import close_browser
    if force:
        return await close_browser(LOG)          # emergency: no lock (a wedged evaluate holds it)
    async with locked(engine_lock, "engine", "mcp close", 30):
        return await close_browser(LOG)


def warmup_run(reason: str = "mcp recover") -> None:
    from app.services.warmup import warmup
    warmup.trigger(reason)


async def open_project(project_id: str) -> dict:
    """Generation tab into the project (API's reload/via-home recovery) + batch view."""
    from app.engine.browser import refresh_active_page
    from app.engine.navigate import open_project_page
    from app.engine.settings import ensure_batch_view
    async with locked(engine_lock, "engine", f"mcp open project {project_id[:8]}", 120):
        page = await refresh_active_page(LOG)
        if not page:
            return {"ok": False, "error": "Browser not active - launch it first (POST /api/launch)."}
        if classify_location(page.url).get("projectId") == project_id:
            from app.engine.health import wait_page_healthy
            health = await wait_page_healthy(LOG, timeout_s=25, page=page)
            if health.get("state") == "ok":
                bv = await ensure_batch_view(LOG)
                return {"ok": True, "method": "already", "health": health, "batchView": bv}
        nav = await open_project_page(project_id, LOG, page=page)
        if not nav.get("ok"):
            return nav
        bv = await ensure_batch_view(LOG)
        return {**nav, "batchView": bv}


async def hard_reload(project_id: str | None, wait_s: float = 15.0, times: int = 2) -> dict:
    """Hard refresh every Flow tab (cache bypassed) `times` times, `wait_s` apart, then each tab back into its project.
    flow_recover(level='hard_refresh') does it twice (the user's fix of 2026-10-24); after a code 49 the dispatcher
    does it ONCE and then waits out a pause (2026-10-29: two reloads and an immediate resume looped for hours).
    Every project tab is refreshed (the code is about the account, not one tab)."""
    from app.engine.browser import refresh_active_page
    from app.engine.health import wait_page_healthy
    from app.engine.navigate import open_project_page
    from app.engine.pagectx import use_page
    from app.engine.state import STATE
    did: list[str] = []
    main = await refresh_active_page(LOG)
    if not main:
        return {"ok": False, "did": ["no browser page"]}
    tabs = [(main, project_id)] + [(pg, pid) for pid, pg in STATE.project_pages.items() if pg is not main]
    tabs = [(pg, pid) for pg, pid in tabs if pg is not None and not pg.is_closed()]

    async def hard(page) -> str:
        try:
            cdp = await page.context.new_cdp_session(page)
            await cdp.send("Page.reload", {"ignoreCache": True})
            with contextlib.suppress(Exception):
                await cdp.detach()
            with contextlib.suppress(Exception):
                await page.wait_for_load_state("domcontentloaded", timeout=30000)
            return "hard refresh"
        except Exception as err:
            await page.reload(wait_until="domcontentloaded")
            return f"refresh (no hard refresh: {str(err)[:40]})"

    ok = True
    times = max(1, int(times))
    for i in range(times):
        for page, _pid in tabs:
            with use_page(page):
                async with locked(engine_lock, "engine", "mcp hard reload", 150):
                    did.append(await hard(page))
        if i < times - 1 and wait_s:
            await asyncio.sleep(wait_s)
            did.append(f"waited {int(wait_s)} s")
    for page, pid in tabs:
        with use_page(page):
            health = await wait_page_healthy(LOG, timeout_s=40, page=page)
            did.append(f"page {health.get('state')}")
            want = pid or (project_id if page is main else None)
            if want and classify_location(page.url).get("projectId") != want:
                r = await open_project_page(want, LOG, page=page)
                did.append("back in the project" if r.get("ok") else f"re-open failed: {str(r.get('error'))[:60]}")
                ok = ok and bool(r.get("ok"))
            ok = ok and health.get("state") == "ok"
    return {"ok": ok, "did": did, "tabs": len(tabs)}


async def arrange_windows() -> dict:
    """Give every project window (the generation window and each lane) its own column of the screen, side by side,
    so none is covered: Chrome slows a covered window down, and a lane opened behind the main window never rendered
    its project (2026-10-24 rebuild). Tabs that share a window stay as they are."""
    from app.engine.state import STATE
    pages = []
    for pg in [STATE.active_page] + list(STATE.project_pages.values()):
        if pg is not None and pg not in pages:
            try:
                if not pg.is_closed():
                    pages.append(pg)
            except Exception:
                pass
    if len(pages) < 2:
        return {"ok": True, "windows": len(pages)}
    try:
        scr = await pages[0].evaluate("() => ({w: screen.availWidth, h: screen.availHeight, x: screen.availLeft || 0, y: screen.availTop || 0})")
    except Exception:
        scr = {"w": 1920, "h": 1040, "x": 0, "y": 0}
    wins = []
    for pg in pages:
        try:
            cdp = await pg.context.new_cdp_session(pg)
            w = await cdp.send("Browser.getWindowForTarget")
            if w.get("windowId") not in [x[1] for x in wins]:
                wins.append((cdp, w["windowId"]))
            else:
                with contextlib.suppress(Exception):
                    await cdp.detach()
        except Exception as err:
            LOG.warn(f"Could not read a Flow window: {err}")
    n = len(wins)
    col = int(scr["w"] / max(1, n))
    for i, (cdp, wid) in enumerate(wins):
        try:
            await cdp.send("Browser.setWindowBounds", {"windowId": wid, "bounds": {"windowState": "normal"}})
            await cdp.send("Browser.setWindowBounds", {"windowId": wid, "bounds": {
                "left": int(scr["x"]) + i * col, "top": int(scr["y"]), "width": col, "height": int(scr["h"])}})
        except Exception as err:
            LOG.warn(f"Could not place a Flow window: {err}")
        with contextlib.suppress(Exception):
            await cdp.detach()
    LOG.info(f"Placed {n} Flow window(s) side by side.")
    return {"ok": True, "windows": n}


async def lane_page(project_id: str):
    """The Flow tab that works on `project_id` (2026-10-24 rebuild). The generation tab serves the project it already
    shows (or the first project asked for); every other project gets a tab of its own, opened once and kept. Returns
    the page, or None without a browser."""
    from app.engine.navigate import open_project_page
    from app.engine.pagectx import use_page
    from app.engine.settings import ensure_batch_view
    from app.engine.state import STATE
    if not STATE.context:
        return None
    pid = project_id.lower()
    page = STATE.project_pages.get(pid)
    try:
        if page is not None and not page.is_closed():
            return page
    except Exception:
        pass
    main = STATE.active_page
    taken = {id(p) for p in STATE.project_pages.values()}
    if main is not None and id(main) not in taken:
        here = classify_location(main.url).get("projectId") if main else None
        if here == pid or (here is None and not STATE.project_pages):   # another project keeps its tab
            STATE.project_pages[pid] = main
            if here != pid:
                with use_page(main):
                    nav = await open_project_page(pid, LOG, page=main)
                    if not nav.get("ok"):
                        LOG.warn(f"The generation tab could not open project {pid[:8]}: {nav.get('error')}")
            return main
    page = await STATE.context.new_page()
    STATE.project_pages[pid] = page
    await arrange_windows()
    with use_page(page):
        nav = await open_project_page(pid, LOG, page=page)
        if not nav.get("ok"):
            LOG.warn(f"Lane tab for project {pid[:8]} could not open the project: {nav.get('error')}")
        try:
            await ensure_batch_view(LOG)
        except Exception:
            pass
    LOG.info(f"Opened a Flow tab of its own for project {pid[:8]} ({len(STATE.project_pages)} project tab(s)).")
    return page


async def create_project() -> dict:
    from app.engine.projects import create_project as _create
    from app.services.accounts import accounts
    from app.services.registry import registry
    async with locked(engine_lock, "engine", "mcp create project", 120):
        r = await _create(LOG)
    if r.get("ok") and r.get("projectId"):
        registry.touch_project(r["projectId"], None, accounts.current_id() if accounts.confirmed else None)
    return r


async def rename_project(project_id: str, name: str) -> dict:
    from app.engine.projects import rename_project as _rename
    from app.services.registry import registry
    r = await _rename(project_id, name, LOG)        # takes scan_scope itself
    if r.get("ok"):
        registry.touch_project(project_id, name)
    return r


async def clear_prompt() -> dict:
    from app.engine.browser import refresh_active_page
    from app.engine.mentions import clear_prompt_box
    async with locked(engine_lock, "engine", "mcp clear prompt"):
        page = await refresh_active_page(LOG)
        if not page:
            return {"ok": False, "error": "Browser not active."}
        return await clear_prompt_box(page, LOG)


async def dismiss_overlays() -> dict:
    """Esc on the lane's Flow tab: closes a media picker that did not open right or lists a stale set of pictures, so
    the retry opens it afresh (2026-10-29: picker flakes failed at once as fix_input)."""
    from app.engine.browser import refresh_active_page
    from app.engine.js_assets import js
    async with locked(engine_lock, "engine", "mcp close the picker"):
        page = await refresh_active_page(LOG)
        if not page:
            return {"ok": False, "error": "Browser not active."}
        for _ in range(2):
            with contextlib.suppress(Exception):
                await page.keyboard.press("Escape")
            await asyncio.sleep(0.2)
        with contextlib.suppress(Exception):
            await page.evaluate(js("close_popovers"))
        return {"ok": True}


async def scan_settings() -> dict:
    from app.engine.browser import refresh_active_page
    from app.engine.flow_state import get_flow_state
    async with locked(engine_lock, "engine", "mcp read settings"):
        await refresh_active_page(SILENT)
        return await get_flow_state(LOG, True)


async def prompt_state() -> dict:
    from app.engine.browser import refresh_active_page
    from app.engine.mentions import prompt_state as _ps
    async with locked(engine_lock, "engine", "mcp prompt state"):
        page = await refresh_active_page(SILENT)
        if not page:
            return {"ok": False, "error": "Browser not active."}
        return await _ps(page)


async def screenshot_png() -> bytes | None:
    from app.engine.browser import refresh_active_page
    async with locked(engine_lock, "engine", "mcp screenshot", 15):
        page = await refresh_active_page(SILENT)
        if not page:
            return None
        return await page.screenshot(full_page=False, timeout=8000)


async def selftest() -> dict:
    """Are Flow's key controls where the automation expects them?"""
    from app.engine.state import STATE
    page = STATE.active_page
    if not page:
        return {"ok": False, "health": {"state": "closed"}, "missing": []}
    health = await gen_tab_health()
    loc = gen_tab_location()
    if loc.get("area") != "project":
        return {"ok": health.get("state") in ("ok",), "health": health, "location": loc, "missing": []}
    try:
        res = await page.evaluate("""() => ({
            promptBox: !!document.querySelector('flow-prompt-box'),
            editor: !!document.querySelector('div.ProseMirror[contenteditable="true"]'),
            generate: !!document.querySelector('button[aria-label="Start generation"]'),
            settings: !!document.querySelector('button[aria-label="Settings trigger"]'),
            clear: !!document.querySelector('flow-prompt-box button[aria-label="Clear prompt"]'),
        })""")
    except Exception as err:
        return {"ok": False, "health": health, "location": loc, "error": str(err)[:160], "missing": []}
    missing = [k for k, v in res.items() if not v and k != "clear"]
    return {"ok": health.get("state") == "ok" and not missing, "health": health, "location": loc,
            "controls": res, "missing": missing}


# ---------------------------------------------------------------- Flow data
async def project_contents(project_id: str) -> dict:
    from app.services.project_sync import project_contents as _pc
    return await _pc(project_id)


def media_rows(c: dict) -> list[dict]:
    """The media-gallery route's rows from a project_contents answer."""
    from app.services.flow_errors import describe
    from app.services.flow_rpc import STORE
    rows = []
    for m in sorted(c.get("media") or [], key=lambda m: m.get("createdSec") or 0, reverse=True):
        kind = "video" if m.get("isVideo") else "image"
        err = describe(m["errorName"], kind) if m.get("errorName") else None
        rows.append({"mediaId": m["mediaId"], "title": m.get("title"), "type": kind,
                     "source": "upload" if m.get("isUpload") else "upscale" if m.get("upscaleOf") else "generated",
                     "upscaleOf": m.get("upscaleOf"), "state": m.get("state") or "complete", "prompt": m.get("prompt"),
                     "modelKey": m.get("modelKey"), "createdAt": m.get("createdAt"), "createdSec": m.get("createdSec"),
                     "referenceMediaIds": m.get("referenceMediaIds") or [],
                     "error": err and {**err, "reasons": m.get("errorReasons") or []},
                     "hasUrl": bool(STORE.signed_url(m["mediaId"], kind="video" if m.get("isVideo") else None))})
    return rows


def local_media(project_id: str, media_id: str) -> Path | None:
    from app.engine.media_tracker import local_media_file
    return local_media_file(project_id, media_id)


def local_thumb(project_id: str, media_id: str) -> Path | None:
    from app.engine.media_tracker import local_thumb_file
    return local_thumb_file(project_id, media_id)


async def ensure_local_media(project_id: str, media_id: str, allow_browser: bool = False) -> dict:
    """The archive file for a media, fetching it from Flow when absent."""
    p = local_media(project_id, media_id)
    if p:
        return {"ok": True, "path": str(p), "source": "disk"}
    from app.services import auto_download
    if await auto_download.wait_running(media_id, 60.0):      # saved the moment it was made: that fetch is on its way
        p = local_media(project_id, media_id)
        if p:
            return {"ok": True, "path": str(p), "source": "disk"}
    from app.engine.media_tracker import download_clip
    r = await download_clip(media_id, SILENT, project_id, hover_fallback=allow_browser)
    return r


async def thumb_bytes(project_id: str, media_id: str, size: str = "s256") -> bytes | None:
    p = local_thumb(project_id, media_id)
    if p and size in (None, "", "local"):
        return p.read_bytes()
    from app.engine.media_source import fetch_media
    r = await fetch_media(project_id, media_id, SILENT, thumbnail=True, allow_browser=False, thumb_size=size)
    if r.get("ok"):
        return r["data"]
    return p.read_bytes() if p else None


def registry_media_titles(project_id: str) -> dict[str, str]:
    """mediaId -> title from the registry/manifest rows (no browser)."""
    from app.services.registry import registry
    out: dict[str, str] = {}
    for g in registry.project_generations(project_id, ordered=True):
        for t in g.get("tiles") or []:
            mid = (t.get("mediaName") or "").lower()
            if mid:
                out[mid] = t.get("title") or (g.get("prompt") or "")[:40]
    return out


# ---------------------------------------------------------------- uploads
_upload_locks: dict[str, asyncio.Lock] = {}


def upload_lock(project_id: str) -> asyncio.Lock:
    return _upload_locks.setdefault(project_id, asyncio.Lock())


async def upload_files(project_id: str, paths: list[Path]) -> dict:
    """Several files into the project at once: one pick of Flow's file chooser (or, if it takes one file only, one pick
    each without waiting for Flow to finish the previous one). Hands the files over and returns; the caller finds the
    new media BY NAME in Flow's own project data (refs.upload_named_many) - no tile scan, no tracker session
    (2026-10-24 rebuild). Returns {ok, uploads: [{filename}|{filename, error}], netSeq, error}."""
    import shutil
    from app.engine.browser import refresh_active_page
    from app.engine.media import upload_media, upload_media_many
    from app.engine.navigate import open_project_page
    from app.services.flow_rpc import NET

    CFG.uploads_dir.mkdir(parents=True, exist_ok=True)
    dests = []
    for path in paths:
        dest = CFG.uploads_dir / path.name
        if path.resolve() != dest.resolve():
            shutil.copyfile(path, dest)
        dests.append(dest)
    out: list[dict] = []
    seq0 = NET.seq
    # through the target project's own tab (2026-10-24): its media picker then lists the new files at once - an
    # upload made from another tab left the project's tab with a stale picker ("No picker entry matched")
    from contextlib import nullcontext
    from app.engine.pagectx import use_page
    lane = await lane_page(project_id)
    with use_page(lane) if lane is not None else nullcontext():
        async with locked(engine_lock, "engine", f"mcp upload {len(dests)} files", 240):
            page = await refresh_active_page(LOG)
            if not page:
                return {"ok": False, "error": "Browser not active - launch it first (POST /api/launch).", "uploads": out}
            if classify_location(page.url).get("projectId") != project_id:
                nav = await open_project_page(project_id, LOG, page=page)
                if not nav.get("ok"):
                    return {"ok": False, "error": nav.get("error") or f"Could not open project {project_id}.", "uploads": out}
            r = await upload_media_many([str(d) for d in dests], LOG)
            if not r.get("ok"):
                return {"ok": False, "error": r.get("error"), "screenshot": r.get("screenshot"), "uploads": out}
            handed = set(r.get("files") or [])
            out = [{"filename": d.name} for d in dests if d.name in handed]
            for d in dests:
                if d.name in handed:
                    continue
                r1 = await upload_media(str(d), LOG)
                out.append({"filename": d.name} if r1.get("ok") else {"filename": d.name, "error": r1.get("error")})
    return {"ok": True, "uploads": out, "multi": r.get("multi"), "netSeq": seq0}


# ---------------------------------------------------------------- downloads
def start_download_jobs(project_id: str, media_ids: list[str], quality: str, concurrency: int, allow_paid: bool):
    from app.services.download_jobs import download_jobs
    return download_jobs.create(project_id, media_ids, quality, concurrency, allow_paid=allow_paid)


def download_batch(batch_id: str) -> dict | None:
    from app.services.download_jobs import download_jobs
    b = download_jobs.get(batch_id)
    return b.public() if b else None


def find_download_item(project_id: str, media_id: str, quality: str) -> tuple[str, dict] | None:
    """The newest download-jobs item of this media at this quality in the project that is running or done
    (a failed one is not reused) -> (batchId, item) or None. Lets a `tag@4k` reference wait for a 4K job that
    flow_download already started instead of asking Flow for a second upscale."""
    from app.services.download_jobs import download_jobs
    mid, q = media_id.lower(), (quality or "4k").lower()
    best: tuple[str, str, dict] | None = None
    for b in download_jobs.batches.values():
        if b.projectId != project_id or b.quality != q:
            continue
        for it in b.items:
            if it.mediaId.lower() == mid and it.status != "failed" and (best is None or b.createdAt > best[0]):
                best = (b.createdAt, b.batchId, it.model_dump())
    return (best[1], best[2]) if best else None


async def download_quality(project_id: str, media_id: str, quality: str, allow_paid: bool, filename: str | None = None) -> dict:
    from app.engine.batch_download import download_with_quality
    return await download_with_quality(project_id, media_id, quality, allow_paid=allow_paid, log=LOG, filename=filename)


# ---------------------------------------------------------------- tracker
def tracker():
    from app.services.generation_tracker import generation_tracker
    return generation_tracker


def session_public(generation_id: str) -> dict | None:
    t = tracker()
    s = t.get(generation_id)
    return t.public(s) if s else None


def all_sessions_public() -> list[dict]:
    return tracker().all_public()
