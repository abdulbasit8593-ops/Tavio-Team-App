"""Project grid reading and media files.

- scan_media_tiles: every visible tile of the project grid with its state
  (uploading NN% / complete / failed + Flow's error text), media id, title and
  the row metadata (prompt, model, ratio, duration, uploaded vs generated).
- scan_top_region / sweep_media_tiles: the top of the grid / the whole grid.
- fetch_media_bytes, archive_media, archive_thumb, download_clip,
  download_image: media bytes through the media-source ladder in
  app/engine/media_source.py (signed URL -> Flow's GetMedia -> hover ->
  Flow's Download menu).
"""
from __future__ import annotations

import asyncio
import time
from pathlib import Path

from app.config import CFG
from app.engine.human import capture_failure
from app.engine.js_assets import js
from app.engine.state import STATE
from app.engine.pagectx import current_page
from app.logger import SILENT


async def scan_media_tiles(log) -> dict:
    """Read the current state of every visible tile in the project grid.
    Cheap read used by the upload-tracker poll loop — no failure screenshots."""
    if not current_page():
        return {"ok": False, "error": "Browser not active."}
    try:
        result = await current_page().evaluate(js("scan_media_tiles"))
        if not isinstance(result, dict):
            result = {"ok": True, "items": result or []}
        if result.get("ok"):
            # Token -> UUID identity + editId/createdAt/model from Flow's records.
            from app.engine.location import classify_location
            from app.services.flow_rpc import STORE as _rpc
            pid = classify_location(current_page().url).get("projectId")
            _rpc.resolve_tiles(pid, result.get("items") or [])
        return result
    except Exception as err:
        log("error", f"Failed in scanMediaTiles: {err}")
        return {"ok": False, "error": str(err)}


# Which observation of the same tile wins when merging sweep steps.
_STATE_RANK = {"complete": 3, "failed": 2, "uploading": 1, "unknown": 0}


async def scan_top_tiles(log) -> dict:
    """Scroll the grid to the top (where new uploads and generations appear)
    and read the visible tiles there. Cheap; caller holds the engine lock."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        st = await page.evaluate(js("grid_scroll_state"))
        if st.get("found") and (st.get("scrollTop") or 0) > 0:
            await page.evaluate(js("grid_scroll_to"), 0)
            await asyncio.sleep(0.35)
    except Exception:
        pass
    return await scan_media_tiles(log)


async def scan_top_region(log, screens: int = 2, settle_s: float = 0.35) -> dict:
    """Read the TOP of the grid only: scroll to the top, read the viewport, scroll
    one viewport down, read again, and scroll back. New generations and uploads
    land at the top, so this bounded read (about a second) sees every row that
    can still be in flight - the whole-grid sweep that used to run here walked
    hundreds of rows for minutes and made the page look like it was rescanning.

    Rows from the second screen get row indices that continue after the first
    screen's, and tiles already seen are not repeated, so callers can keep
    treating `rowIndex` as "distance from the top". Caller holds the engine lock."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        st = await page.evaluate(js("grid_scroll_state"))
        if not st.get("found"):
            return {"ok": False, "gridMissing": True, "error": "Project grid not visible."}
        original_top = st.get("scrollTop") or 0
        client_h = st.get("clientHeight") or 800
        if original_top > 0:
            await page.evaluate(js("grid_scroll_to"), 0)
            await asyncio.sleep(settle_s)
        merged: list[dict] = []
        seen: set[str] = set()
        row_offset = 0
        for k in range(max(1, screens)):
            if k:
                await page.evaluate(js("grid_scroll_to"), int(client_h * 0.9 * k))
                await asyncio.sleep(settle_s)
            scan = await scan_media_tiles(log)
            if not scan.get("ok"):
                break
            items = [i for i in scan.get("items", []) if isinstance(i, dict) and i.get("tileId")]
            # rows in this screen, in order; skip rows already captured
            rows: dict = {}
            for i in items:
                rows.setdefault(i.get("rowIndex"), []).append(i)
            new_rows = 0
            for ridx in sorted(r for r in rows if r is not None):
                tiles = rows[ridx]
                if any(t["tileId"] in seen for t in tiles):
                    continue
                for t in tiles:
                    t = dict(t)
                    t["rowIndex"] = row_offset + new_rows
                    merged.append(t)
                    seen.add(t["tileId"])
                new_rows += 1
            row_offset += new_rows
            pos = await page.evaluate(js("grid_scroll_state"))
            if (pos.get("scrollTop") or 0) + client_h >= (pos.get("scrollHeight") or 0) - 4:
                break
        if original_top > 0 or screens > 1:
            try:
                await page.evaluate(js("grid_scroll_to"), original_top)
            except Exception:
                pass
        return {"ok": True, "items": merged, "screens": screens}
    except Exception as err:
        log("error", f"Failed in scanTopRegion: {err}")
        return {"ok": False, "error": str(err)}


async def snapshot_top_tiles(log) -> list[str]:
    """Tile ids currently rendered at the TOP of the grid — the region where a
    new generation's row will appear. Scrolls to the top first so the
    'preexisting' set truly covers the insertion zone (a grid left scrolled
    down would otherwise miss the very rows a new row is compared against)."""
    page = current_page()
    if not page:
        return []
    try:
        st = await page.evaluate(js("grid_scroll_state"))
        if st.get("found") and (st.get("scrollTop") or 0) > 0:
            await page.evaluate(js("grid_scroll_to"), 0)
            await asyncio.sleep(0.35)
    except Exception:
        pass
    scan = await scan_media_tiles(log)
    if not scan.get("ok"):
        return []
    return [i["tileId"] for i in scan.get("items", []) if i.get("tileId")]


def _merge_tile(merged: dict, item: dict, at_top: bool = True) -> None:
    tile_id = item.get("tileId")
    if not tile_id:
        return
    # Positional ids ("pos:<promptHash>:<ordinal>:<tile>") are stable across
    # scroll steps since they no longer embed the rendered row index, so they
    # merge like any other id. `at_top` is kept for callers' compatibility.
    prev = merged.get(tile_id)
    if prev is None:
        merged[tile_id] = item
        return
    new_rank = _STATE_RANK.get(item.get("state"), 0)
    old_rank = _STATE_RANK.get(prev.get("state"), 0)
    if new_rank > old_rank:
        merged[tile_id] = item
    elif new_rank == old_rank and item.get("state") == "uploading":
        # keep the furthest-along progress reading
        if (item.get("progress") or 0) > (prev.get("progress") or 0):
            merged[tile_id] = item


async def sweep_media_tiles(
    log, max_steps: int = 150, settle_s: float = 0.4, deadline_s: float = 45.0
) -> dict:
    """Scroll the project grid top-to-bottom, scanning at each step, and return
    the union of every tile seen.

    The grid (a CDK virtual scroll viewport) only keeps *visible* rows in the DOM, so a plain viewport scan
    goes blind to uploads that scroll out of view. This walks the whole grid so
    tiles are tracked regardless of where they sit, then restores the original
    scroll position. Caller must hold the engine lock.

    Returns `swept: True` only when the walk actually ran, and `complete: True`
    only when it reached the bottom — a truncated sweep must not be mistaken
    for proof that a tile is gone.
    """
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}

    original_top = 0
    started = False
    try:
        start = await page.evaluate(js("grid_scroll_state"))
        if not start.get("found"):
            return {"ok": False, "gridMissing": True, "error": "Project grid not visible."}

        original_top = start.get("scrollTop") or 0
        merged: dict[str, dict] = {}
        deadline = time.monotonic() + deadline_s

        started = True
        await page.evaluate(js("grid_scroll_to"), 0)
        await asyncio.sleep(settle_s)

        steps = 0
        scans_ok = 0
        reached_bottom = False

        for _ in range(max_steps):
            steps += 1
            scan = await scan_media_tiles(log)
            if scan.get("ok"):
                scans_ok += 1
                for item in scan.get("items", []):
                    if isinstance(item, dict):
                        _merge_tile(merged, item, at_top=(steps == 1))

            pos = await page.evaluate(js("grid_scroll_state"))
            if not pos.get("found"):
                break  # the grid vanished mid-sweep: NOT the bottom, so complete stays False
            top = pos.get("scrollTop") or 0
            client_h = pos.get("clientHeight") or 0
            scroll_h = pos.get("scrollHeight") or 0
            if client_h <= 0 or top + client_h >= scroll_h - 4:
                # Flow lazy-loads further pages when the bottom is reached: give
                # it a moment and only call it the end if nothing more arrived.
                await asyncio.sleep(1.2)
                again = await page.evaluate(js("grid_scroll_state"))
                if (again.get("scrollHeight") or 0) > scroll_h + 50 and time.monotonic() < deadline:
                    continue
                reached_bottom = True
                break
            if time.monotonic() > deadline:
                break  # never hold the engine lock hostage

            # 40% overlap between steps so a slow-rendering row is not skipped
            step_px = max(240, int(client_h * 0.6))
            await page.evaluate(js("grid_scroll_to"), top + step_px)
            await asyncio.sleep(settle_s)

            after = await page.evaluate(js("grid_scroll_state"))
            if (after.get("scrollTop") or 0) <= top:
                reached_bottom = True
                break  # did not move — treat as bottom

        if scans_ok == 0:
            return {"ok": False, "error": "Grid sweep could not read any tiles."}

        return {
            "ok": True,
            "items": list(merged.values()),
            "swept": True,
            "complete": reached_bottom,
            "steps": steps,
        }
    except Exception as err:
        log("warn", f"Media grid sweep failed: {err}")
        return {"ok": False, "error": str(err)}
    finally:
        if started:
            try:
                await page.evaluate(js("grid_scroll_to"), original_top)
            except Exception:
                pass  # page went away mid-sweep; nothing to restore


# The single browser context can't service dozens of parallel media fetches —
# firing 30+ at once made ~15% fail with 502 (black thumbnails / unplayable
# clips). Cap concurrency and retry transient failures.
_FETCH_CONCURRENCY = 5
_fetch_sem: asyncio.Semaphore | None = None


def _get_fetch_sem() -> asyncio.Semaphore:
    global _fetch_sem
    if _fetch_sem is None:
        _fetch_sem = asyncio.Semaphore(_FETCH_CONCURRENCY)
    return _fetch_sem


async def fetch_url_via_context(url: str, retries: int = 2) -> dict:
    """GET any URL through the browser context's HTTP client (logged-in
    cookies, no page, no engine lock, concurrency-limited)."""
    if not STATE.context:
        return {"ok": False, "error": "Browser not active."}
    last_err = "unknown"
    for attempt in range(retries + 1):
        try:
            async with _get_fetch_sem():
                resp = await STATE.context.request.get(url, timeout=60000)
                if resp.ok:
                    return {"ok": True, "data": await resp.body()}
                last_err = f"HTTP {resp.status} fetching {url[:80]}"
        except Exception as err:
            last_err = str(err)
        if attempt < retries:
            await asyncio.sleep(0.4 * (attempt + 1))
    return {"ok": False, "error": last_err}


async def fetch_media_bytes(media_name: str, log, thumbnail: bool = False, project_id: str | None = None) -> dict:
    """A media item's raw bytes through the media-source ladder. Without a
    project id the ladder cannot use the browser (no project to open), so it
    only tries the URLs already known from Flow's data feed."""
    from app.engine.media_source import fetch_media
    if project_id is None:
        from app.engine.location import classify_location
        page = current_page()
        project_id = classify_location(page.url if page else None).get("projectId")
    return await fetch_media(project_id, media_name, log, thumbnail=thumbnail, allow_browser=bool(project_id))


def sniff_image_ext(data: bytes) -> str:
    if data[:3] == b"\xff\xd8\xff":
        return ".jpg"
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return ".png"
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return ".webp"
    if data[:6] in (b"GIF87a", b"GIF89a"):
        return ".gif"
    return ".png"


def sniff_image_mime(data: bytes) -> str:
    return {
        ".jpg": "image/jpeg",
        ".png": "image/png",
        ".webp": "image/webp",
        ".gif": "image/gif",
    }[sniff_image_ext(data)]


VIDEO_EXTS = (".mp4", ".webm")
IMAGE_EXTS = (".jpg", ".jpeg", ".png", ".webp", ".gif")
BAD_DOWNLOADS = "_bad_downloads"


def looks_like_video(data: bytes | None) -> bool:
    """mp4/mov (an 'ftyp' box) or webm (EBML) by the header."""
    data = data or b""
    return data[4:8] == b"ftyp" or data[:12].find(b"ftyp") != -1 or data[:4] == b"\x1aE\xdf\xa3"


def _media_ext(data: bytes) -> str:
    """Video (mp4) vs image extension by sniffing the header."""
    if data[4:8] == b"ftyp" or data[:12].find(b"ftyp") != -1:
        return ".mp4"
    if data[:4] == b"\x1aE\xdf\xa3":
        return ".webm"
    return sniff_image_ext(data)


def media_is_video(project_id: str | None, media_name: str | None, hint: bool | None = None) -> bool | None:
    """Is this media a video? Flow's own record decides when it names the
    model (or the upload's file type); otherwise `hint` (the caller's scan or
    registry reading), then the registry's stored tile. None = not known."""
    if not media_name:
        return hint
    from app.services.flow_rpc import STORE as RPC
    mid = RPC.resolve_media_name(media_name) or media_name
    rec = RPC.record(project_id, mid)
    if rec and (rec.get("modelKey") or rec.get("mimeType")):
        return bool(rec.get("isVideo"))
    if hint is not None:
        return bool(hint)
    if project_id:
        try:
            from app.services.registry import registry
            v = registry.clip_is_video(project_id, mid)
            if v is None and mid != media_name:
                v = registry.clip_is_video(project_id, media_name)
            if v is not None:
                return v
        except Exception:
            pass
    return True if rec and rec.get("isVideo") else None


def _usable_files(d: Path, media_name: str) -> list[Path]:
    """Every non-empty file named <media_name>.<ext> in `d`. A zero-byte
    file is a failed download, so every caller (the archive job, the refresh
    downloader, rebuild_manifest, the media routes) must treat it as absent —
    otherwise it is skipped as "already on disk" forever."""
    if not d.is_dir():
        return []
    out = []
    for p in d.glob(f"{media_name}.*"):
        try:
            if p.is_file() and p.stat().st_size > 0:
                out.append(p)
        except OSError:
            continue
    return out


def _first_usable(d: Path, media_name: str) -> Path | None:
    """The first non-empty file named <media_name>.<ext> in `d` (see _usable_files)."""
    files = _usable_files(d, media_name)
    return files[0] if files else None


def local_media_file(project_id: str, media_name: str) -> Path | None:
    """The archived full-media file for a clip, if a non-empty one is on disk.
    A picture saved for a VIDEO (its poster frame, Flow's image URL taken for
    the clip) is not the clip: it does not count, so the video is fetched again."""
    files = _usable_files(CFG.project_media_dir(project_id), media_name)
    if not files:
        return None
    if all(p.suffix.lower() not in IMAGE_EXTS for p in files) or not media_is_video(project_id, media_name):
        return files[0]
    return next((p for p in files if p.suffix.lower() not in IMAGE_EXTS), None)


def store_media_file(project_id: str, media_name: str, data: bytes, is_video: bool | None = None) -> dict:
    """Write a clip's full media into the project archive as <media_name>.<ext>.
    A video is never saved as a picture: bytes that are not a video (Flow's
    poster frame) are refused. Writing the real video moves a picture saved
    earlier under the same name into media/_bad_downloads/. Returns {ok, path}
    or {ok: False, error}."""
    video = media_is_video(project_id, media_name, is_video)
    ext = _media_ext(data)
    if video and ext not in VIDEO_EXTS:
        return {"ok": False, "error": f"Flow handed over a picture ({ext[1:]}, {len(data) // 1024} KB - the poster frame), "
                                      f"not the video, for {media_name[:8]}; not archived"}
    d = CFG.project_media_dir(project_id)
    d.mkdir(parents=True, exist_ok=True)
    path = d / f"{media_name}{ext}"
    path.write_bytes(data)
    if ext in VIDEO_EXTS:
        for old in _usable_files(d, media_name):
            if old.suffix.lower() in IMAGE_EXTS:
                bad = d / BAD_DOWNLOADS
                target = bad / old.name
                if target.exists():
                    target = bad / f"{old.stem}.{int(time.time())}{old.suffix}"
                try:
                    bad.mkdir(exist_ok=True)
                    old.replace(target)
                except OSError:
                    pass
    return {"ok": True, "path": path}


def local_thumb_file(project_id: str, media_name: str) -> Path | None:
    """The archived thumbnail for a clip, if a non-empty one is on disk."""
    return _first_usable(CFG.project_thumbs_dir(project_id), media_name)


async def archive_thumb(project_id: str, media_name: str, log=SILENT, *, allow_browser: bool = True) -> dict:
    """Save a clip's thumbnail into the project archive (skips if present).
    `allow_browser=False` restricts the ladder to URLs already known (used by
    callers running a circuit breaker over many clips)."""
    from app.engine.media_source import fetch_media
    existing = local_thumb_file(project_id, media_name)
    if existing:
        return {"ok": True, "path": str(existing), "skipped": True}
    fetched = await fetch_media(project_id, media_name, log, thumbnail=True, allow_browser=allow_browser)
    if not fetched.get("ok"):
        return {"ok": False, "error": fetched.get("error")}
    data = fetched["data"]
    d = CFG.project_thumbs_dir(project_id)
    d.mkdir(parents=True, exist_ok=True)
    path = d / f"{media_name}{sniff_image_ext(data)}"
    path.write_bytes(data)
    return {"ok": True, "path": str(path), "bytes": len(data), "source": fetched.get("source")}


async def archive_media(project_id: str, media_name: str, log=SILENT, *, allow_browser: bool = True,
                        is_video: bool | None = None) -> dict:
    """Save a clip's FULL media (video or image) into the project archive
    (skips if present) and mark it downloaded in the registry.
    `allow_browser=False` restricts the ladder to URLs already known (used by
    callers running a circuit breaker over many clips).

    IMAGES take a fast path first: Flow's own thumbnail URL with Google's
    image-serving suffix `=s0` returns the stored image at its full pixel size
    (verified 768x1376 for a 1K generation), with no browser work at all. So
    every image is on disk right after a scan; only videos need the ladder."""
    from app.engine.media_source import fetch_media
    from app.services.registry import registry

    existing = local_media_file(project_id, media_name)
    if existing:
        return {"ok": True, "path": str(existing), "skipped": True}
    # Flow's own record wins over the caller's reading: a registry tile read
    # while the clip was still generating can say "not a video".
    is_video = media_is_video(project_id, media_name, is_video)
    fetched = None
    if is_video is False:
        full = await fetch_media(project_id, media_name, log, thumbnail=True, thumb_size="s0", allow_browser=False)
        if full.get("ok") and len(full.get("data") or b"") > 8_000 and sniff_image_ext(full["data"]) != ".png" or \
           (full.get("ok") and full["data"][:8] == b"\x89PNG\r\n\x1a\n" and len(full["data"]) > 8_000):
            fetched = dict(full, source="flow-image-server (full size)")
    if fetched is None:
        fetched = await fetch_media(project_id, media_name, log, allow_browser=allow_browser, is_video=is_video)
    if not fetched.get("ok"):
        return {"ok": False, "error": fetched.get("error")}
    data = fetched["data"]
    saved = store_media_file(project_id, media_name, data, is_video)
    if not saved["ok"]:
        return {"ok": False, "error": saved["error"]}
    path = saved["path"]
    ext = path.suffix
    registry.mark_clip_downloaded(project_id, media_name, str(path))
    if ext not in (".mp4", ".webm"):
        import hashlib
        registry.mark_image_hash(project_id, media_name, hashlib.sha256(data).hexdigest())
    return {"ok": True, "path": str(path), "bytes": len(data), "source": fetched.get("source")}


async def download_clip(media_name: str, log, project_id: str, hover_fallback: bool = True) -> dict:
    """Copy a generation's video (or image) to the PC and mark it downloaded.
    `hover_fallback=False` limits the ladder to URLs already known (no scan-tab
    work); True lets it hover the tile and drive Flow's Download menu."""
    from app.engine.media_source import fetch_media
    from app.services.registry import registry

    if not STATE.context:
        return {"ok": False, "error": "Browser not active."}
    is_video = media_is_video(project_id, media_name)
    fetched = await fetch_media(project_id, media_name, log, allow_browser=hover_fallback, is_video=is_video)
    if not fetched.get("ok"):
        return {"ok": False, "error": fetched.get("error", "could not fetch clip")}
    data = fetched["data"]
    try:
        saved = store_media_file(project_id, media_name, data, is_video)
    except Exception as err:
        return {"ok": False, "error": f"could not write clip: {err}"}
    if not saved["ok"]:
        return {"ok": False, "error": saved["error"]}
    path = saved["path"]
    try:
        # the thumbnail never takes the scan tab when the clip itself was not allowed to (2026-10-29: it scrolled the
        # grid after every flow_view / kit page fetch whose thumbnail URL did not answer)
        await archive_thumb(project_id, media_name, allow_browser=hover_fallback)
    except Exception:
        pass
    rec = registry.mark_clip_downloaded(project_id, media_name, str(path))
    log.success(f"Clip {media_name} copied to PC ({len(data) // 1024} KB via {fetched.get('source')}) and marked downloaded.")
    return {"ok": True, "path": str(path), "mediaName": media_name, "bytes": len(data),
            "record": rec, "source": fetched.get("source"), "attempt": fetched.get("attempt")}


async def download_image(
    media_name: str | None = None,
    tile_id: str | None = None,
    log=SILENT,
    download_dir: str | None = None,
    custom_filename: str | None = None,
) -> dict:
    """Save an uploaded/generated image to disk. Accepts either the stable
    mediaName (preferred) or a tileId to resolve from the visible grid.

    Only the tileId->mediaName grid read below needs engine_lock (a read of
    the generation tab's rendered tiles); the bytes themselves come from the
    media-source ladder, which does its own locking on the scan tab and must
    never run while engine_lock is held (see app/engine/media_source.py)."""
    if not current_page():
        return {"ok": False, "error": "Browser not active."}

    label = None
    try:
        if not media_name:
            from app.services.locks import engine_lock
            async with engine_lock:
                scan = await scan_media_tiles(log)
                if not scan.get("ok"):
                    return scan
                tile = next((i for i in scan.get("items", []) if i.get("tileId") == tile_id), None)
                if tile is None:
                    return {"ok": False, "error": f"Tile '{tile_id}' not found in the currently visible grid."}
                if not tile.get("mediaName"):
                    return {"ok": False, "error": f"Tile '{tile_id}' has no media yet (state: {tile.get('state')})."}
                media_name = tile["mediaName"]
                label = tile.get("label")

        fetched = await fetch_media_bytes(media_name, log)
        if not fetched.get("ok"):
            await capture_failure(current_page(), f"download_image_{str(media_name)[:12]}", log)
            return fetched

        data = fetched["data"]
        target_dir = Path(download_dir) if download_dir else CFG.downloads_dir
        target_dir.mkdir(parents=True, exist_ok=True)

        if custom_filename:
            filename = custom_filename
        elif label and "." in label:
            filename = f"{Path(label).stem}_{media_name[:8]}{sniff_image_ext(data)}"
        else:
            filename = f"flowpilot_image_{media_name[:12]}_{int(time.time() * 1000)}{sniff_image_ext(data)}"

        path = target_dir / filename
        path.write_bytes(data)
        log.success(f"Image saved to: {path}")
        return {"ok": True, "path": str(path), "filename": filename, "mediaName": media_name}
    except Exception as err:
        log("error", f"Failed in downloadImage: {err}")
        await capture_failure(current_page(), "download_image", log)
        return {"ok": False, "error": str(err)}
