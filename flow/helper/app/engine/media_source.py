"""Where media BYTES come from since Google's change of 2026-09-06.

`labs.google/fx/api/trpc/media.getMediaUrlRedirect` answers HTTP 401 for every
media item and thumbnail, so nothing can be built from a media id alone. What
still works, in the order this module tries it:

  signed-url   Flow's own data feed (batchexecute, app/services/flow_rpc.py)
               carries signed URLs https://flow-content.google/<kind>/<uuid>?Expires=…
               &KeyName=…&Signature=… for media it has described. A plain GET
               fetches them - no cookies, no page, no lock. When none is known
               (or it expired), Flow's GetMedia endpoint is asked for a fresh one
               first - one read request from a Flow tab, nothing clicked. A
               video takes its /video/ URL only: Flow also signs an /image/ URL
               for it (the poster frame), which is never the clip.
  hover        No fresh signed URL known: open the project on the SCAN tab,
               scroll the tile into view and hover it with a real pointer. Flow
               then fetches the media record (the feed learns the signed URL -
               retried as "signed-url after hover") and, for videos, starts the
               preview: that media response is captured and used directly
               (re-fetched in full when it was a partial/206 stream).
  menu         Flow's "More options -> Download" menu on the tile (Playwright
               captures the browser download; never a paid option). Proven in
               sub-project 1.

Thumbnails come from Flow's own thumbnail URL https://flow.google.com/asb/<token>
through the logged-in browser context (the token is the record's thumbToken).

Every success says which rung produced the bytes (`source`); every failure
carries the exact reason of every rung tried, so the API tells the developer
what Google Flow did instead of "download failed". A rung never raises out of
fetch_media - the whole browser branch is caught, so ScanTabUnavailable or
anything ensure_in_project/ensure_records/the hover/the menu raise still
produces an {ok:False, source:None, error} dict, never an exception the caller
has to guard against.

Retries: the browser pass (hover -> signed-url-after-hover -> menu) runs at
most twice. The second pass fires ONLY when the first pass's menu error looks
transient ("did not start (or did not finish) a download" - Flow's own UI
flakiness, see _download_via_tile_menu); a tile that genuinely is not in the
grid, or a project that will not open, is not retried. A successful result
carries `attempt` (1 or 2) so a caller can see whether it needed the retry.

Lock discipline: rungs 2-3 take the scan tab (scan_scope). scan_lock is not
re-entrant, so never call fetch_media(allow_browser=True) from inside a
scan_scope block.

Concurrency: a signed-URL fetch takes no lock and runs however wide the
caller lets it (ARCHIVE_CONCURRENCY-wide during an archive job/restore, see
app/services/project_archive.py); anything that needs the scan tab (hover,
Flow's Download menu) is serialized by scan_lock, so those clips are fetched
one clip at a time regardless of how many callers ask at once - a batch with
many such clips is slow rather than parallel, not broken.
"""
from __future__ import annotations

import asyncio
import time
from pathlib import Path

from app.engine.js_assets import js
from app.engine.state import STATE
from app.logger import LOG, SILENT
from app.services.flow_rpc import STORE as RPC, ensure_records, is_uuid

SIGNED = "signed-url"
_ASK_SEM: asyncio.Semaphore | None = None


async def ask_flow_for_media(mid: str) -> bool:
    """Ask Flow's GetMedia endpoint about one media item: its answer carries
    fresh signed URLs (the data feed indexes them). True when it answered."""
    global _ASK_SEM
    if not is_uuid(mid):
        return False
    if _ASK_SEM is None:
        _ASK_SEM = asyncio.Semaphore(4)
    from app.services.flow_rpc import call_rpc
    async with _ASK_SEM:
        r = await call_rpc("as29s", [mid], timeout_s=20.0)
    return bool(r.get("ok"))
_REFRESHED: dict[str, float] = {}


async def refresh_project_urls(project_id: str, min_gap_s: float = 60.0) -> bool:
    """Read the whole project's records once (Flow's GetProjectContents, the call its own page makes on open): the
    data feed then holds a fresh signed URL for every media in it - no grid, no scrolling (2026-10-24 rebuild).
    At most once a minute per project. True when it answered."""
    import time as _t
    now = _t.monotonic()
    if now - _REFRESHED.get(project_id, -1e9) < min_gap_s:
        return False
    _REFRESHED[project_id] = now
    from app.services.project_sync import project_contents
    try:
        return bool((await project_contents(project_id)).get("ok"))
    except Exception:
        return False


SIGNED_AFTER_HOVER = "signed-url after hover"
HOVER = "hover"
MENU = "menu"
THUMB = "flow-thumbnail"
SOURCES = (SIGNED, SIGNED_AFTER_HOVER, HOVER, MENU, THUMB)

HOVER_WAIT_S = 6.0


async def _get(url: str) -> dict:
    from app.engine.media_tracker import fetch_url_via_context
    return await fetch_url_via_context(url)


def _locator(media_name: str, mid: str) -> list[str]:
    """Everything the page can show for this media: its id (images, signed
    image URLs) and every thumbnail token Flow signed for it (videos). A raw
    token handed in is matched as-is too."""
    out = RPC.locators_for(mid) if is_uuid(mid) else []
    if media_name and media_name not in out:
        out.append(media_name)
    return out


def _not_the_video(data: bytes | None) -> str:
    from app.engine.media_tracker import _media_ext
    data = data or b""
    return (f"Flow handed over a picture ({_media_ext(data)[1:]}, {len(data) // 1024} KB - "
            "the poster frame), not the video")


async def fetch_media(project_id: str | None, media_name: str, log=SILENT, *,
                      thumbnail: bool = False, allow_browser: bool = True,
                      resolution: str = "720p", thumb_size: str | None = None,
                      is_video: bool | None = None) -> dict:
    """Bytes for one media item.

    Returns {ok:True, data, source, url?, quality?} or {ok:False, source:None,
    error}. allow_browser=False restricts the ladder to what needs no page
    (signed URL / thumbnail URL) - for request-time thumbnails.

    A VIDEO (Flow's record, else `is_video`) is only ever answered with video
    bytes: Flow signs a picture URL for a video too (its poster frame), and a
    rung that hands over a picture is treated as a failed rung."""
    if not STATE.context:
        return {"ok": False, "source": None, "error": "Browser not active."}
    mid = RPC.resolve_media_name(media_name) or media_name
    if thumbnail:
        return await _fetch_thumbnail(project_id, media_name, mid, log, allow_browser, thumb_size)

    from app.engine.media_tracker import looks_like_video, media_is_video
    video = bool(media_is_video(project_id, mid, is_video))
    kind = "video" if video else None

    def wrong(data: bytes | None) -> bool:
        return video and not looks_like_video(data)

    errors: list[str] = []
    rec = RPC.signed_url(mid, kind=kind) if is_uuid(mid) else None
    if not rec and is_uuid(mid) and await ask_flow_for_media(mid):
        rec = RPC.signed_url(mid, kind=kind)
    if not rec and is_uuid(mid) and project_id and await refresh_project_urls(project_id):
        rec = RPC.signed_url(mid, kind=kind)      # one project-wide read gives every media's fresh signed URL
    if rec:
        got = await _get(rec["url"])
        if got.get("ok") and wrong(got["data"]):
            errors.append(f"signed URL: {_not_the_video(got['data'])}")
        elif got.get("ok"):
            return {"ok": True, "data": got["data"], "source": SIGNED, "url": rec["url"]}
        else:
            errors.append(f"signed URL: {got.get('error')}")
    else:
        errors.append("no fresh signed " + ("video " if video else "") + "URL known from Flow's data feed")
    if not allow_browser or not project_id:
        return {"ok": False, "source": None,
                "error": f"Media {mid[:8]} is not fetchable without the browser: " + " | ".join(errors)}

    from app.engine.projects import ensure_in_project
    from app.services.scanner import scan_scope
    # the last resort, always said: the scan tab's grid is scrolled to the tile (the user watches that window)
    LOG.warn(f"Media {mid[:8]}: no signed URL worked ({' | '.join(errors)[:160]}) - last resort: scrolling the scan "
             f"tab's grid to its tile (hover, then Flow's Download menu).")
    try:
        async with scan_scope(log) as page:
            nav = await ensure_in_project(project_id, log)
            if not nav.get("ok"):
                return {"ok": False, "source": None, "error": nav.get("error", "could not open the project")}
            await ensure_records(page, project_id, log)

            from app.engine.batch_download import reach_tile
            if is_uuid(mid):
                reached = await reach_tile(page, project_id, mid, log)   # reloads a stale scan tab once
                if not reached.get("ok"):
                    errors.append(f"grid: {reached.get('error')}")
            locator = _locator(media_name, mid)
            for attempt in (1, 2):
                sniffed = await _hover_and_sniff(page, locator, mid, log, want_video=video)
                if sniffed.get("ok"):
                    return {"ok": True, "data": sniffed["data"], "source": HOVER,
                            "url": sniffed.get("url"), "attempt": attempt}
                errors.append(f"hover: {sniffed.get('error')}")

                rec = RPC.signed_url(mid, kind=kind) if is_uuid(mid) else None
                if rec:
                    got = await _get(rec["url"])
                    if got.get("ok") and wrong(got["data"]):
                        errors.append(f"signed URL after hover: {_not_the_video(got['data'])}")
                    elif got.get("ok"):
                        return {"ok": True, "data": got["data"], "source": SIGNED_AFTER_HOVER,
                                "url": rec["url"], "attempt": attempt}
                    else:
                        errors.append(f"signed URL after hover: {got.get('error')}")

                # Tavio helper: FlowPilot's tile-menu download (engine/downloads.py) is not carried over
                errors.append("menu: not available in the Tavio helper")
                break
    except Exception as err:
        errors.append(f"browser: {err}")
    return {"ok": False, "source": None,
            "error": f"Google Flow did not hand over media {mid[:8]}: " + " | ".join(errors)}


async def _hover_and_sniff(page, locator, mid: str, log, wait_s: float = HOVER_WAIT_S,
                           want_video: bool = False) -> dict:
    """Scroll the tile into view, hover it with a real pointer and capture the
    media response Flow loads meanwhile. {ok, data, url} or {ok:False, error}.
    `want_video`: the tile is a video, so its poster picture (whose URL carries
    the media id too) is never taken for the clip.

    The response listener has two match arms. The exact arm (`mid in url`)
    fires unconditionally - flow-content signed URLs and thumbnails carry the
    media id. The loose arm (a video/* response from a Google host) is needed
    because a video's own preview URL (googlevideo.com) carries no id at all;
    to keep it as tile-specific as the DOM allows it only starts counting
    responses AFTER this hover (`hover_done`, so an earlier tile's still-
    loading preview cannot win) and requires >=50KB of data. Residual risk: a
    NEIGHBOURING tile's preview that is still streaming after the settle delay
    below could in principle still be mistaken for this clip - a media id
    cannot rule that out, only make it unlikely."""
    try:
        reached = await page.evaluate(js("scroll_to_media"), {"mediaName": locator})
    except Exception as err:
        return {"ok": False, "error": f"could not scroll to the tile: {err}"}
    if not reached.get("ok"):
        return {"ok": False, "error": reached.get("error") or "tile not found in the grid"}
    loop = asyncio.get_running_loop()
    hit: asyncio.Future = loop.create_future()
    hover_state = {"done_at": None}

    def on_response(resp):
        try:
            url = resp.url
            ctype = (resp.headers or {}).get("content-type", "")
        except Exception:
            return
        if hit.done():
            return
        if want_video and (ctype.startswith("image/") or "flow-content.google/image/" in url):
            return
        if mid in url:
            hit.set_result(resp)
            return
        done_at = hover_state["done_at"]
        if (done_at is not None and time.monotonic() >= done_at
                and ctype.startswith("video/") and ("google" in url or "flow-content" in url)):
            hit.set_result(resp)

    page.on("response", on_response)
    try:
        handle = await page.evaluate_handle(js("find_tile"), {"mediaName": locator})
        el = handle.as_element()
        if not el:
            return {"ok": False, "error": "tile not rendered after scrolling"}
        await el.scroll_into_view_if_needed(timeout=3000)
        # Park the pointer and let anything an EARLIER hover started stop
        # streaming before hovering THIS tile, so the loose video-content-type
        # arm above is not fed a neighbour's still-loading response.
        try:
            await page.mouse.move(5, 5)
        except Exception:
            pass
        await asyncio.sleep(1.5)
        await el.hover(timeout=3000)
        hover_state["done_at"] = time.monotonic()
        try:
            resp = await asyncio.wait_for(hit, timeout=wait_s)
        except asyncio.TimeoutError:
            return {"ok": False, "error": f"no media response within {wait_s:.0f}s of hovering the tile"}
        url = resp.url
        matched_by_id = mid in url
        partial = resp.status == 206 or bool((resp.headers or {}).get("content-range"))
        data = b""
        if not partial:
            try:
                data = await resp.body()
            except Exception:
                partial = True
        if partial:
            got = await _get(url)   # the whole file, through the same logged-in context
            if not got.get("ok"):
                return {"ok": False, "error": f"re-fetch of the streamed media failed: {got.get('error')}"}
            data = got["data"]
        # The exact (mid-in-url) arm just needs a non-empty file; the loose
        # video-content-type arm has no id check, so it must clear a much
        # higher bar before we trust it is really this clip's preview.
        min_bytes = 1024 if matched_by_id else 50 * 1024
        if len(data) < min_bytes:
            label = "media" if matched_by_id else "video"
            return {"ok": False, "error": f"{label} response was only {len(data)} bytes"}
        if want_video:
            from app.engine.media_tracker import looks_like_video
            if not looks_like_video(data):
                return {"ok": False, "error": _not_the_video(data)}
        return {"ok": True, "data": data, "url": url}
    except Exception as err:
        return {"ok": False, "error": str(err)}
    finally:
        try:
            page.remove_listener("response", on_response)
        except Exception:
            pass
        try:
            await page.mouse.move(5, 5)   # leave the tile so the preview stops
        except Exception:
            pass


async def _fetch_thumbnail(project_id, media_name, mid, log, allow_browser, size: str | None = None) -> dict:
    """`size` is Google's image-serving suffix (s512 = 512px on the long side,
    s0 = the stored original) appended to Flow's thumbnail URL."""
    errors: list[str] = []
    url = RPC.thumb_url(mid, size)
    if url:
        got = await _get(url)
        if got.get("ok"):
            return {"ok": True, "data": got["data"], "source": THUMB, "url": url}
        errors.append(f"thumbnail URL: {got.get('error')}")
    else:
        errors.append("no thumbnail token known for this media yet")
    # The picture Flow signs for this media (an image, or a video's poster
    # frame) - asked from Flow's GetMedia endpoint when not known yet.
    if is_uuid(mid):
        pic = RPC.signed_url(mid, kind="image")
        if not pic and await ask_flow_for_media(mid):
            pic = RPC.signed_url(mid, kind="image")
        if pic:
            got = await _get(pic["url"])
            if got.get("ok"):
                return {"ok": True, "data": got["data"], "source": SIGNED, "url": pic["url"]}
            errors.append(f"signed picture URL: {got.get('error')}")
        else:
            errors.append("Flow's GetMedia gave no picture URL")
    if allow_browser and project_id and is_uuid(mid):
        from app.engine.projects import ensure_in_project
        from app.services.scanner import scan_scope
        LOG.warn(f"Thumbnail of {mid[:8]}: no thumbnail URL worked - last resort: scrolling the scan tab's grid to its tile.")
        try:
            async with scan_scope(log) as page:
                nav = await ensure_in_project(project_id, log)
                if nav.get("ok"):
                    await ensure_records(page, project_id, log)
                    try:
                        await page.evaluate(js("scroll_to_media"), {"mediaName": _locator(media_name, mid)})
                    except Exception:
                        pass
        except Exception as err:
            errors.append(f"browser: {err}")
        url = RPC.thumb_url(mid, size)
        if url:
            got = await _get(url)
            if got.get("ok"):
                return {"ok": True, "data": got["data"], "source": THUMB, "url": url}
            errors.append(f"thumbnail URL after refresh: {got.get('error')}")
    return {"ok": False, "source": None,
            "error": f"Google Flow gave no thumbnail for {mid[:8]}: " + " | ".join(errors)}
