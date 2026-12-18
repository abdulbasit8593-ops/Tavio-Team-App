"""Every finished output is saved the moment Flow reports it done (the user, 2026-10-29: "we could have downloaded all
the images or the videos just when they get generated ... since that was going to happen anyways").

Before, nothing saved a take when it finished: the refresh after a generation waited until nothing at all was being
made in the project (up to 45 min during a kit batch), then scrolled the scan tab's grid to read the new rows and fetched
them. The kit page meanwhile showed "not on disk yet" for every finished take.

Now the generation tracker reports every change of a session to `on_session`; an output whose state turns `complete`
is fetched at once by its signed URL (Flow's data feed, or a fresh one from GetMedia: no page, no grid, no clicks) and
written to projects/<pid>/media/<mediaId>.<ext>, the file flow_view, flow_download, the take checks and the kit page
read. A fetch that fails is tried again after RETRY_DELAYS_S. After the last try the take keeps its reason
(`status_of`, kept in mcp/auto_downloads.json across restarts): the kit page shows it instead of "not on disk yet",
asking for the take (`kick`) tries again at most every KICK_EVERY_S, and the failure is written to
mcp/download_errors.jsonl with its date. Nothing here scrolls the grid or opens a menu.
"""
from __future__ import annotations

import asyncio
import hashlib
import json
import os
import time
from pathlib import Path

from app.config import CFG
from app.logger import LOG, SILENT, iso_now_z

RETRY_DELAYS_S = (0, 4, 15, 45, 120)    # the first try at once; Flow can sign a video's URL a moment after "done"
ASKED_DELAYS_S = (0, 10)                # a take the page asked for (it may be long gone from Flow)
KICK_EVERY_S = 300                      # a page asking for a take that failed tries again at most this often
CONCURRENCY = 4
KEEP_FAILED = 500                       # failures kept in auto_downloads.json
MAX_KEPT = 5000                         # statuses kept in memory
VIDEO_EXTS = (".mp4", ".webm", ".mov")

_state: dict[str, dict] = {}            # media id -> {project, state, tries, of, error, at, ts, path, bytes, source, video}
_tasks: dict[str, asyncio.Task] = {}
_sem: asyncio.Semaphore | None = None
_loaded = False


def enabled() -> bool:
    return bool(getattr(CFG, "autoDownloadFinished", True))


def wire() -> None:
    """Follow the generation tracker (called once at startup)."""
    from app.services.generation_tracker import generation_tracker
    generation_tracker.subscribe(on_session)


def on_session(pub: dict) -> None:
    """A tracker broadcast: every output that is complete now is saved, once. Never raises (the tracker calls it)."""
    try:
        if not enabled() or not pub.get("projectId"):
            return
        for t in pub.get("tiles") or []:
            if t.get("state") == "complete" and t.get("mediaId"):
                schedule(pub["projectId"], t["mediaId"], is_video=t.get("isVideo"))
    except Exception as err:  # noqa: BLE001 - a listener never breaks the tracker
        LOG.warn(f"Saving finished outputs: {err}")


def schedule(project_id: str, media_id: str, *, is_video: bool | None = None, asked: bool = False) -> bool:
    """Save one output in the background unless it is on disk or on its way already. A take that failed is tried again
    only when it is asked for (`kick`). True when a fetch was started."""
    _load()
    mid = (media_id or "").lower()
    if not mid or not project_id:
        return False
    cur = _state.get(mid)
    if cur and (cur["state"] in ("waiting", "downloading") or (cur["state"] in ("done", "failed") and not asked)):
        return False
    if _local(project_id, mid):
        if not cur or cur["state"] == "failed":           # the tracker broadcasts often: look at the disk once
            _state[mid] = {"project": project_id, "state": "done", "source": "disk", "at": iso_now_z(), "ts": time.time()}
            _forget_failure(mid)
        return False
    if len(_state) > MAX_KEPT:                            # a long run: forget the oldest saved ones
        for m in sorted((m for m, s in _state.items() if s["state"] == "done"), key=lambda m: _state[m].get("ts") or 0)[:1000]:
            _state.pop(m, None)
    try:
        loop = asyncio.get_running_loop()
    except RuntimeError:
        return False
    delays = ASKED_DELAYS_S if asked else RETRY_DELAYS_S
    _state[mid] = {"project": project_id, "state": "waiting", "tries": 0, "of": len(delays), "video": is_video,
                   "error": (cur or {}).get("error"), "at": iso_now_z(), "ts": time.time()}
    task = loop.create_task(_run(project_id, mid, is_video, delays))
    _tasks[mid] = task
    task.add_done_callback(lambda _t, m=mid: _tasks.pop(m, None))
    return True


def kick(project_id: str, media_id: str, is_video: bool | None = None) -> dict | None:
    """Someone asked for a take that is not on disk: fetch it unless a fetch runs, or the last one failed less than
    KICK_EVERY_S ago. Returns the take's status."""
    _load()
    mid = (media_id or "").lower()
    cur = _state.get(mid)
    if not (cur and cur["state"] == "failed" and time.time() - (cur.get("ts") or 0) < KICK_EVERY_S):
        schedule(project_id, mid, is_video=is_video, asked=True)
    return status_of(mid)


def _busy(st: dict | None) -> bool:
    """Being fetched, or queued for its first try (not: waiting for a later try after a failure)."""
    return bool(st) and (st.get("state") == "downloading" or (st.get("state") == "waiting" and not st.get("tries")))


async def wait_running(media_id: str, timeout_s: float) -> bool:
    """Wait while this media is being fetched. True when it was (look at the disk again then)."""
    st = _state.get((media_id or "").lower())
    if not _busy(st):
        return False
    deadline = time.monotonic() + timeout_s
    while _busy(st) and time.monotonic() < deadline:
        await asyncio.sleep(0.25)
    return True


async def wait_for(project_ids: list[str], media_id: str, wait_s: float = 6.0) -> dict:
    """The kit page asks for a take that is not on disk: start (or join) its fetch and wait a moment for it."""
    from app.services.flow_rpc import STORE, is_uuid
    mid = (media_id or "").lower()
    if not is_uuid(mid) or not project_ids:
        return {}
    cur = _state.get(mid) or {}
    rec = STORE.record(None, mid) or {}
    pid = cur.get("project") or (rec.get("projectId") if rec.get("projectId") in project_ids else None) or project_ids[0]
    kick(pid, mid, rec.get("isVideo") if rec.get("modelKey") else None)
    await wait_running(mid, wait_s)
    return status_of(mid) or {}


def status_of(media_id: str | None) -> dict | None:
    _load()
    st = _state.get((media_id or "").lower())
    if not st:
        return None
    return {k: st.get(k) for k in ("state", "tries", "of", "error", "at", "project", "path", "source") if st.get(k) is not None}


def describe(st: dict | None) -> str:
    """The take's download status in a few words, for the kit page."""
    state = (st or {}).get("state")
    if state in ("waiting", "downloading"):
        n, of = st.get("tries") or 0, st.get("of") or 0
        return "downloading from Flow" + (f" (try {n} of {of})" if n > 1 else "") + "..."
    if state == "failed":
        when = (st.get("at") or "")[11:16]
        return (f"Flow did not hand this take over ({st.get('tries')} tries, last at {when} UTC): "
                f"{str(st.get('error') or 'no reason given')[:200]}")
    if state == "done":
        return "downloaded; its thumbnail is being made"
    return "this take is not on disk yet"


def public() -> dict:
    """Everything in flight or failed (for a status call)."""
    _load()
    return {mid: status_of(mid) for mid, st in _state.items() if st["state"] != "done"}


# ---------------------------------------------------------------- the fetch
def _local(project_id: str, mid: str) -> Path | None:
    from app.engine.media_tracker import local_media_file
    try:
        return local_media_file(project_id, mid)
    except Exception:  # noqa: BLE001
        return None


async def fetch_original(project_id: str, mid: str, is_video: bool | None = None) -> dict:
    """The full-quality file of one output by its signed URL (never the browser), saved in the project archive where
    every reader looks for it. {ok, path, bytes, source} or {ok: False, error}."""
    from app.engine.media_source import fetch_media
    from app.engine.media_tracker import archive_thumb, media_is_video, store_media_file
    video = media_is_video(project_id, mid, is_video)
    got = await fetch_media(project_id, mid, SILENT, allow_browser=False, is_video=video)
    if not got.get("ok"):
        return {"ok": False, "error": got.get("error") or "Flow handed nothing over."}
    data = got["data"]
    saved = store_media_file(project_id, mid, data, video)
    if not saved["ok"]:
        return {"ok": False, "error": saved["error"]}
    path = Path(saved["path"])
    try:
        from app.services.registry import registry
        registry.mark_clip_downloaded(project_id, mid, str(path))
        if path.suffix.lower() not in VIDEO_EXTS:
            registry.mark_image_hash(project_id, mid, hashlib.sha256(data).hexdigest())
    except Exception:  # noqa: BLE001 - the file is what counts
        pass
    try:
        await archive_thumb(project_id, mid, allow_browser=False)      # the dashboard's preview; never the grid
    except Exception:  # noqa: BLE001
        pass
    return {"ok": True, "path": str(path), "bytes": len(data), "source": got.get("source")}


async def _run(project_id: str, mid: str, is_video: bool | None, delays: tuple) -> None:
    global _sem
    if _sem is None:
        _sem = asyncio.Semaphore(CONCURRENCY)
    st = _state[mid]
    error = None
    for n, delay in enumerate(delays, 1):
        if delay:
            st["state"] = "waiting"
            await asyncio.sleep(delay)
        if _local(project_id, mid):                       # saved meanwhile (flow_view, a refresh)
            st.update(state="done", source="disk", error=None, at=iso_now_z(), ts=time.time())
            _forget_failure(mid)
            return
        async with _sem:
            st.update(state="downloading", tries=n)
            try:
                r = await fetch_original(project_id, mid, is_video)
            except Exception as err:  # noqa: BLE001
                r = {"ok": False, "error": f"{type(err).__name__}: {err}"}
        if r.get("ok"):
            st.update(state="done", path=r["path"], bytes=r["bytes"], source=r.get("source"), error=None,
                      at=iso_now_z(), ts=time.time())
            kind = "video" if Path(r["path"]).suffix.lower() in VIDEO_EXTS else "picture"
            LOG.info(f"Saved {mid[:8]} as soon as it was made ({kind}, {r['bytes'] / 1048576:.1f} MB, "
                     f"{r.get('source')}{f', try {n}' if n > 1 else ''}).")
            _forget_failure(mid)
            return
        error = str(r.get("error") or "no reason given")
        st.update(error=error, at=iso_now_z(), ts=time.time())
    st.update(state="failed", at=iso_now_z(), ts=time.time())
    LOG.warn(f"Could not save {mid[:8]} by its signed URL ({len(delays)} tries): {error[:200]}. The kit page shows why; "
             f"flow_download(browser_fallback=True) can still fetch it through the scan tab.")
    _save_failed()
    log_failure("take", project_id, mid, error, tries=len(delays))


# ---------------------------------------------------------------- what failed, kept on disk
def _failed_file() -> Path:
    return Path(CFG.mcp_dir) / "auto_downloads.json"


_on_disk: set[str] = set()              # media ids auto_downloads.json holds


def _load() -> None:
    global _loaded
    if _loaded:
        return
    _loaded = True
    try:
        d = json.loads(_failed_file().read_text(encoding="utf-8"))
    except Exception:  # noqa: BLE001 - nothing failed yet
        return
    for mid, rec in (d if isinstance(d, dict) else {}).items():
        if isinstance(rec, dict):
            _on_disk.add(mid)
            _state.setdefault(mid, {**rec, "state": "failed"})


def _save_failed() -> None:
    failed = sorted(((m, s) for m, s in _state.items() if s.get("state") == "failed"), key=lambda x: x[1].get("ts") or 0)
    d = {m: {k: s.get(k) for k in ("project", "tries", "of", "error", "at", "ts", "video")} for m, s in failed[-KEEP_FAILED:]}
    f = _failed_file()
    try:
        f.parent.mkdir(parents=True, exist_ok=True)
        tmp = f.with_suffix(f".{os.getpid()}.tmp")
        tmp.write_text(json.dumps(d, ensure_ascii=False, indent=1), encoding="utf-8")
        tmp.replace(f)
    except OSError as err:
        LOG.warn(f"Could not keep the failed downloads in {f.name}: {err}")
        return
    _on_disk.clear()
    _on_disk.update(d)


def _forget_failure(mid: str) -> None:
    if mid in _on_disk:
        _save_failed()


def log_failure(kind: str, project_id: str | None, media_id: str | None, error, **extra) -> None:
    """One line per download or upscale that failed, with its date, in mcp/download_errors.jsonl (2026-10-29: kit page
    4K failures lived only in memory, so after a restart nobody could count them)."""
    line = {"at": iso_now_z(), "kind": kind, "project": project_id, "media": media_id,
            "error": str(error or "")[:400], **{k: v for k, v in extra.items() if v is not None}}
    try:
        f = Path(CFG.mcp_dir) / "download_errors.jsonl"
        f.parent.mkdir(parents=True, exist_ok=True)
        with open(f, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(line, ensure_ascii=False, default=str) + "\n")
    except OSError:
        pass
