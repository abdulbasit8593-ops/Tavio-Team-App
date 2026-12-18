"""Downloads through Flow's OWN buttons, on the scan tab.

Two things the per-tile media ladder (app/engine/media_source.py) cannot do:

  download_batch         one click on a row's "Download batch" button gives
                         every clip of that generation at once (a zip for
                         several clips, a single file for one) - far faster
                         than hovering each video one by one.
  download_with_quality  the tile's "More options -> Download" submenu, with
                         the QUALITY chosen by the caller (original, 1080p,
                         4K, ...). Entries that cost credits are refused unless
                         allow_paid is set - spending credits is the user's
                         deliberate choice, never a side effect.
  list_download_options  the same submenu, read and closed again: what Flow
                         offers for this clip right now (and what it costs).
  request_upscale /      an IMAGE at 2K / 4K: the menu click makes Flow call
  wait_upscale           UpsampleImage, whose answer carries the upscaled
                         picture itself; it is taken from that answer
                         (flow_rpc.UPSCALES), matched by the image's id. The
                         scan tab is held only for the clicks, so several
                         upscales run on Flow at the same time.

Everything here runs inside scan_scope (the caller must NOT already hold the
scan lock), captures the browser download with Playwright and returns bytes /
files; nothing is left in Chrome's own download folder.
"""
from __future__ import annotations

import asyncio
import io
import re
import zipfile
from pathlib import Path

from app.config import CFG
from app.engine.human import human_move_and_click, random_delay
from app.engine.js_assets import js
from app.engine.media_tracker import _media_ext, local_media_file, store_media_file
from app.engine.pagectx import current_page
from app.engine.projects import ensure_in_project
from app.engine.state import STATE
from app.logger import LOG, SILENT
from app.services.flow_rpc import STORE as RPC, ensure_records, is_uuid
from app.services.scanner import scan_scope

PAID = re.compile(r"cr[eé]dits?|cr[eé]ditos?|kredit|coins?|\bpts\b|points?|[$€£¥]", re.I)
QUALITY_WORDS = {
    "original": re.compile(r"original", re.I),
    "720p": re.compile(r"\b720p\b", re.I),
    "1080p": re.compile(r"\b1080p\b", re.I),
    "4k": re.compile(r"\b4k\b|\b2160p\b", re.I),
    "8k": re.compile(r"\b8k\b", re.I),
    "gif": re.compile(r"gif", re.I),
}


def _locator(mid: str) -> list[str]:
    """Everything the page can show for this media: its id (images, signed
    image URLs) and every thumbnail token Flow signed for it (videos)."""
    if not is_uuid(mid):
        return [mid]
    return RPC.locators_for(mid) or [mid]


async def _click_menu_entry(page, handle, log) -> None:
    """Click an entry of an OPEN Material menu without sweeping the pointer
    across its siblings (which would close a submenu)."""
    try:
        box = await handle.bounding_box()
        if box:
            x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
            await page.mouse.move(x, y)
            await asyncio.sleep(0.15)
            await page.mouse.down()
            await asyncio.sleep(0.07)
            await page.mouse.up()
            return
    except Exception as err:
        log("warn", f"menu entry click fell back to element.click(): {err}")
    await handle.click()


# Flow's names for the picture its page downloads after an upscale: "<Title>_4K_<yyyymmddhhmmss>.jpg" (until 2026-10) and
# "<Title>_<media8>_4K.jpg" (2026-10-28: never matched, so when the browser called the upscale's answer canceled its file
# was dropped and the upscale asked again). Pictures only: a 4K video download is not one of these.
UPSCALE_FILE = re.compile(r"_(2K|4K)_\d{8,}|_(?P<m8>[0-9a-f]{8})_(?P<q>2K|4K)(?: ?\(\d+\))?\.(?:jpe?g|png|webp)$", re.I)


def upscale_name(name: str | None) -> tuple[str, str | None, str] | None:
    """(quality, media8 or None, title part) of an upscale download's file name; None for any other file."""
    m = UPSCALE_FILE.search(name or "")
    if not m:
        return None
    return (m.group(1) or m.group("q")).lower(), (m.group("m8") or "").lower() or None, (name or "")[:m.start()]


def _not_upscale_file(download) -> bool:
    """Flow also saves every upscaled image as a browser download
    ("<title>_4K_<timestamp>.jpg"); those are taken from Flow's answer instead
    (request_upscale), so a capture waiting for ANOTHER download skips them."""
    try:
        return not UPSCALE_FILE.search(download.suggested_filename or "")
    except Exception:
        return True


def _priced(text: str) -> bool:
    if PAID.search(text):
        return True
    segs = re.split(r"\s*[·•|]\s*|\s[-–—]\s", text)
    return any(re.search(r"\d", s) and not re.search(r"\b\d{3,4}p\b|\b[48]k\b", s, re.I) for s in segs[1:])


GRID_HINT_MIN = 30          # records a project needs before a jump to a media's place beats a sweep from the top


def grid_hint(project_id: str | None, mid: str) -> float | None:
    """Where a media sits in Flow's grid, 0 (top, the newest) .. 1 (bottom, the oldest), from the project's records:
    Flow lists the newest first. None when the records do not know it or the project is small."""
    if not project_id or not is_uuid(mid):
        return None
    recs = [r for r in RPC.project_records(project_id)
            if r.get("createdSec") and not r.get("upscaleOf") and r.get("state") not in ("failed", "canceled")]
    if len(recs) < GRID_HINT_MIN:
        return None
    recs.sort(key=lambda r: r["createdSec"], reverse=True)
    idx = next((i for i, r in enumerate(recs) if (r.get("mediaId") or "").lower() == mid.lower()), None)
    return None if idx is None else round(idx / (len(recs) - 1), 4)


async def _made_after_load(page, rec: dict | None) -> bool:
    """Was this media made after the tab loaded? The scan tab does not live-update, so its tile is not in that grid."""
    created = (rec or {}).get("createdSec")
    if not created:
        return False
    try:
        origin = await page.evaluate("() => performance.timeOrigin")
    except Exception:
        return False
    return isinstance(origin, (int, float)) and created * 1000 > origin + 2000


async def _reload_scan_tab(page, project_id: str, log) -> dict:
    try:
        from app.services.flow_rpc import wait_upscales_done
        await wait_upscales_done(page, log)
        await page.reload(wait_until="domcontentloaded")
    except Exception as err:
        return {"ok": False, "error": f"reload failed: {err}"}
    nav = await ensure_in_project(project_id, log)
    if not nav.get("ok"):
        return {"ok": False, "error": nav.get("error")}
    await ensure_records(page, project_id, log)
    return {"ok": True}


def _say_scroll(mid: str, reached: dict) -> None:
    """Every scroll of the grid is logged, also for callers that log nothing: it is the last resort (the user,
    2026-10-29)."""
    steps = reached.get("scrolled") or 0
    if reached.get("near"):
        LOG.info(f"Scrolled the scan tab's grid straight to media {mid[:8]} (its place in the project; "
                 f"{steps} step(s) around it).")
    elif steps:
        LOG.warn(f"Scrolled the scan tab's grid from the top to media {mid[:8]} "
                 f"({'down to the bottom' if steps < 0 else f'{steps} step(s)'}): its place in the project was not known.")


async def reach_tile(page, project_id: str, mid: str, log) -> dict:
    """Bring one media item's tile into view on the scan tab: Flow's tile menu needs it on screen, and that menu is the
    only safe way to ask for an upscale (2026-10-29). As direct as the grid allows, every scroll logged:
      * drawn already: nothing is scrolled;
      * made after the tab loaded (the scan tab does not live-update): the tab is reloaded first, the tile then sits
        near the top;
      * else the grid jumps to where the media's place among the project's records puts it and looks around there;
      * a sweep from the top, a reload and a second sweep are the last resort."""
    mid = (mid or "").lower() if is_uuid(mid) else mid          # a thumbnail token is case-sensitive
    if is_uuid(mid) and await _made_after_load(page, RPC.record(project_id, mid)):
        log("info", f"Media {mid[:8]} was made after the scan tab loaded - reloading the tab first.")
        r = await _reload_scan_tab(page, project_id, log)
        if not r.get("ok"):
            return r
    reached = await page.evaluate(js("scroll_to_media"), {"mediaName": _locator(mid), "hint": grid_hint(project_id, mid)})
    if reached.get("ok"):
        _say_scroll(mid, reached)
        return reached
    log("info", f"Media {mid[:8]} is not on the scan tab's grid yet - reloading the tab once.")
    r = await _reload_scan_tab(page, project_id, log)
    if not r.get("ok"):
        return {"ok": False, "error": f"{reached.get('error')} ({r.get('error')})"}
    reached = await page.evaluate(js("scroll_to_media"), {"mediaName": _locator(mid), "hint": grid_hint(project_id, mid)})
    if reached.get("ok"):
        _say_scroll(mid, reached)
    return reached


async def _open_download_submenu(page, media_name, log) -> dict:
    """Tile menu -> Download. Returns {ok, entries:[{text, priced, el}], item?}.
    A tile scrolled into view a moment ago may still be a grey placeholder
    whose menu has no Download entry yet: wait for its picture, retry once."""
    for attempt in (1, 2):
        try:
            await page.evaluate(js("close_popovers"))
        except Exception:
            pass
        reached = await page.evaluate(js("scroll_to_media"), {"mediaName": media_name})
        if not reached.get("ok"):
            return {"ok": False, "error": reached.get("error") or "Clip not found in the grid."}
        for _ in range(16):              # up to ~4 s for the tile's picture
            if await page.evaluate(js("tile_ready"), media_name):
                break
            await asyncio.sleep(0.25)
        btn = (await page.evaluate_handle(js("find_tile_menu_btn"), {"mediaName": media_name})).as_element()
        if not btn:
            if attempt == 1:
                await asyncio.sleep(1.0)
                continue
            return {"ok": False, "error": "Could not find the tile's options button."}
        await human_move_and_click(page, btn, log)
        await random_delay(600, 900)
        item = (await page.evaluate_handle(js("find_menu_item"), {"label": "download"})).as_element()
        if not item:
            if attempt == 1:
                log("info", "The tile's menu has no Download entry yet - trying again in a moment.")
                await page.evaluate(js("close_popovers"))
                await asyncio.sleep(1.5)
                continue
            await page.evaluate(js("close_popovers"))
            return {"ok": False, "error": "Google Flow's tile menu has no Download entry."}
        break
    has_popup = ((await item.get_attribute("aria-haspopup")) or "").lower()
    if has_popup not in ("menu", "true", "listbox"):
        return {"ok": True, "entries": [], "direct": item}
    await human_move_and_click(page, item, log)
    await asyncio.sleep(1.2)
    handles = await page.query_selector_all('.cdk-overlay-pane [role="menuitem"], .cdk-overlay-pane button')
    entries = []
    for h in handles:
        try:
            text = re.sub(r"\s+", " ", (await h.inner_text()) or "").strip()
        except Exception:
            continue
        if not text or text.lower() == "download":
            continue
        if not (re.search(r"\b\d{3,4}p\b|\b[48]k\b|\b[124]k\b|original|upscal|gif", text, re.I)):
            continue
        entries.append({"text": text, "priced": _priced(text), "el": h})
    return {"ok": True, "entries": entries}


def _pick(entries: list[dict], quality: str, allow_paid: bool) -> tuple[dict | None, str | None]:
    want = (quality or "original").lower()
    rx = QUALITY_WORDS.get(want) or re.compile(re.escape(want), re.I)
    cands = [e for e in entries if rx.search(e["text"]) and not re.search(r"gif", e["text"], re.I)]
    if not cands and want == "original":
        cands = [e for e in entries if not e["priced"] and not re.search(r"upscal|gif", e["text"], re.I)]
    if not cands:
        return None, f"Google Flow offers no '{quality}' download for this clip. Offered: " + \
            (", ".join(e["text"] for e in entries) or "nothing")
    free = [e for e in cands if not e["priced"]]
    if free:
        return free[0], None
    if allow_paid:
        return cands[0], None
    return None, (f"'{cands[0]['text']}' costs credits on Google Flow. Pass allowPaid:true to spend them "
                  f"(offered: {', '.join(e['text'] for e in entries)}).")


async def list_download_options(project_id: str, media_name: str, log=SILENT) -> dict:
    mid = RPC.resolve_media_name(media_name) or media_name
    try:
        async with scan_scope(log) as page:
            nav = await ensure_in_project(project_id, log)
            if not nav.get("ok"):
                return {"ok": False, "error": nav.get("error")}
            await ensure_records(page, project_id, log)
            reached = await reach_tile(page, project_id, mid, log)
            if not reached.get("ok"):
                return {"ok": False, "error": reached.get("error") or "Clip not found in the grid."}
            sub = await _open_download_submenu(page, _locator(mid), log)
            try:
                await page.evaluate(js("close_popovers"))
            except Exception:
                pass
            if not sub.get("ok"):
                return sub
            if sub.get("direct") is not None:
                return {"ok": True, "options": [{"text": "Download (single option, no quality menu)", "priced": False}]}
            return {"ok": True, "options": [{"text": e["text"], "priced": e["priced"]} for e in sub["entries"]]}
    except Exception as err:
        return {"ok": False, "error": str(err)}


async def download_with_quality(project_id: str, media_name: str, quality: str = "original", *,
                                allow_paid: bool = False, log=SILENT, filename: str | None = None) -> dict:
    """Save one clip at the requested quality into dataDir/downloads (or, for
    'original', ALSO into the project archive so the tile becomes LOCAL)."""
    mid = RPC.resolve_media_name(media_name) or media_name
    if (quality or "").lower() in UPSCALE_QUALITIES and is_image(project_id, mid):
        return await upscale_image(project_id, mid, quality.lower(), log, filename)
    try:
        async with scan_scope(log) as page:
            nav = await ensure_in_project(project_id, log)
            if not nav.get("ok"):
                return {"ok": False, "error": nav.get("error")}
            await ensure_records(page, project_id, log)
            reached = await reach_tile(page, project_id, mid, log)
            if not reached.get("ok"):
                return {"ok": False, "error": reached.get("error") or "Clip not found in the grid."}
            sub = await _open_download_submenu(page, _locator(mid), log)
            if not sub.get("ok"):
                return sub
            if sub.get("direct") is not None:
                target, chosen = sub["direct"], "download"
            else:
                pick, err = _pick(sub["entries"], quality, allow_paid)
                if not pick:
                    await page.evaluate(js("close_popovers"))
                    return {"ok": False, "error": err, "options": [e["text"] for e in sub["entries"]]}
                target, chosen = pick["el"], pick["text"]
            # An upscaled quality is rendered server-side first: Flow shows
            # "Upscaling your image, download will start automatically" and the
            # download begins seconds to minutes later. A missing click on the
            # flaky menu shows NO such notice - then the menu is opened again.
            STATE.capturing_downloads += 1
            download = None
            try:
                for attempt in (1, 2):
                    try:
                        async with page.expect_download(timeout=90_000, predicate=_not_upscale_file) as dl_info:
                            # A straight click: the "human" sweep from a random
                            # corner crosses other menu items on its way, which
                            # hovers them and closes the Download submenu, so the
                            # click then lands on nothing (3 of 4 4K attempts).
                            await _click_menu_entry(page, target, log)
                        download = await dl_info.value
                        break
                    except Exception:
                        upscaling = await page.evaluate(
                            '() => /upscaling|download will start/i.test(document.body.innerText || "")')
                        if upscaling:
                            log("info", f"Flow is still upscaling ({chosen}) - waiting up to 8 more minutes for the download.")
                            async with page.expect_download(timeout=480_000, predicate=_not_upscale_file) as dl_info2:
                                pass
                            download = await dl_info2.value
                            break
                        if attempt == 1:
                            log("warn", f"The '{chosen}' click started nothing - opening the menu again.")
                            sub = await _open_download_submenu(page, _locator(mid), log)
                            if not sub.get("ok"):
                                return sub
                            if sub.get("direct") is not None:
                                target = sub["direct"]
                            else:
                                pick, err = _pick(sub["entries"], quality, allow_paid)
                                if not pick:
                                    return {"ok": False, "error": err}
                                target = pick["el"]
                            continue
                        raise
                tmp = await download.path()
                suggested = download.suggested_filename or ""
            except Exception as err:
                try:
                    from app.engine.human import capture_failure
                    await capture_failure(page, f"download_{quality}_{mid[:8]}", log)
                except Exception:
                    pass
                return {"ok": False, "error": f"Google Flow did not start (or did not finish) the download: {str(err)[:160]}", "chosen": chosen}
            finally:
                STATE.capturing_downloads = max(0, STATE.capturing_downloads - 1)
                try:
                    await page.evaluate(js("close_popovers"))
                except Exception:
                    pass
            data = Path(tmp).read_bytes()
    except Exception as err:
        return {"ok": False, "error": str(err)}

    ext = Path(suggested).suffix or _media_ext(data)
    q = re.sub(r"[^a-z0-9]+", "", (quality or "original").lower()) or "original"
    CFG.downloads_dir.mkdir(parents=True, exist_ok=True)
    base = re.sub(r"[^\w\-. ]+", "_", filename or Path(suggested).stem or mid)[:80] or mid
    out = CFG.downloads_dir / f"{base}_{q}{ext}"
    n = 1
    while out.exists():
        n += 1
        out = CFG.downloads_dir / f"{base}_{q}_{n}{ext}"
    out.write_bytes(data)
    archived = None
    if q in ("original", "720p") and not local_media_file(project_id, mid):
        saved = store_media_file(project_id, mid, data)     # never a picture for a video
        if saved["ok"]:
            archived = str(saved["path"])
            try:
                from app.services.registry import registry
                registry.mark_clip_downloaded(project_id, mid, archived)
            except Exception:
                pass
    return {"ok": True, "path": str(out), "filename": out.name, "bytes": len(data), "chosen": chosen,
            "quality": quality, "mediaName": mid, "archived": archived, "suggested": suggested}


UPSCALE_QUALITIES = {"2k", "4k"}


def is_image(project_id: str | None, mid: str) -> bool:
    rec = RPC.record(project_id, mid)
    return bool(rec) and not rec.get("isVideo")


async def request_upscale(project_id: str, media_name: str, quality: str = "4k", log=SILENT, allow_paid: bool = False) -> dict:
    """Click Download -> <2K | 4K> Upscaled on an image's tile (scan tab) and
    confirm Flow sent its UpsampleImage request. Holds the scan tab only for
    these clicks. Returns {ok, mediaId, chosen, since} or {ok: False, error,
    screenshot}. An entry that shows a credits price is clicked only with
    allow_paid (CHANGED for Tavio, 2026-11-25: FlowPilot never clicked one)."""
    import time as _time
    from app.engine.human import capture_failure
    from app.services.flow_rpc import NET, UPSCALES
    mid = (RPC.resolve_media_name(media_name) or media_name).lower()
    try:
        async with scan_scope(log) as page:
            nav = await ensure_in_project(project_id, log)
            if not nav.get("ok"):
                return {"ok": False, "error": nav.get("error") or "Could not open the project on the scan tab."}
            await ensure_records(page, project_id, log)
            reached = await reach_tile(page, project_id, mid, log)
            if not reached.get("ok"):
                shot = await capture_failure(page, f"upscale_{mid[:8]}", log)
                return {"ok": False, "error": reached.get("error") or "The image is not in the project's grid.",
                        "screenshot": shot}
            since = _time.time()
            rseq0 = NET.req_seq
            chosen = None
            for attempt in (1, 2):
                sub = await _open_download_submenu(page, _locator(mid), log)
                if not sub.get("ok"):
                    shot = await capture_failure(page, f"upscale_{mid[:8]}", log)
                    return {**sub, "screenshot": shot}
                if sub.get("direct") is not None:
                    await page.evaluate(js("close_popovers"))
                    return {"ok": False, "error": "Google Flow offers no quality choice (no upscale) for this item."}
                pick, err = _pick(sub["entries"], quality, allow_paid)
                if not pick:
                    await page.evaluate(js("close_popovers"))
                    return {"ok": False, "error": err, "options": [e["text"] for e in sub["entries"]]}
                chosen = pick["text"]
                hold_upscale_download(mid, quality)     # extension mode: Flow's own download of it comes to FlowPilot
                await _click_menu_entry(page, pick["el"], log)
                for _ in range(40):      # ~10 s for the request to leave the page
                    await asyncio.sleep(0.25)
                    sent = [r for r in NET.requests_since(rseq0) if r.get("rpc") == "SPrCad" and mid in (r.get("post") or "").lower()]
                    if sent:
                        save_upscale_template(quality, sent[0].get("post") or "", mid, project_id)
                    if sent or UPSCALES.answer(mid, since):
                        try:
                            await page.evaluate(js("close_popovers"))
                        except Exception:
                            pass
                        log("info", f"Google Flow is upscaling {mid[:8]} ({chosen}).")
                        return {"ok": True, "mediaId": mid, "chosen": chosen, "since": since}
                log("warn", f"The '{chosen}' click on {mid[:8]} sent nothing to Flow"
                            + (" - opening the menu again." if attempt == 1 else "."))
            release_upscale_download(mid)
            shot = await capture_failure(page, f"upscale_{mid[:8]}", log)
            try:
                await page.evaluate(js("close_popovers"))
            except Exception:
                pass
            return {"ok": False, "error": f"Clicking '{chosen}' did not make Google Flow start the upscale.",
                    "chosen": chosen, "screenshot": shot}
    except Exception as err:
        release_upscale_download(mid)
        return {"ok": False, "error": str(err)}


def _template_file() -> Path:
    from app.config import CFG
    return Path(CFG.dataDir) / "mcp" / "upscale_templates.json"


def extension_mode() -> bool:
    return getattr(CFG, "engine", "") == "extension"


def save_upscale_template(quality: str, post: str, media_id: str, project_id: str) -> None:
    """Keep the request Flow's own tile menu sent for an upscale (once per quality): request_upscale_rpc replays it
    for any other image - no menu, no grid (2026-10-24 rebuild). Never in extension mode: the request carries a
    one-time reCAPTCHA token, and every replay was refused with FLOW_49 "unusual activity" (2026-10-29)."""
    import json as _json
    from urllib.parse import parse_qs
    if extension_mode():
        return
    try:
        freq = parse_qs(post).get("f.req", [""])[0]
        inner = _json.loads(_json.loads(freq)[0][0][1])
    except Exception:
        return
    f = _template_file()
    try:
        d = _json.loads(f.read_text(encoding="utf-8")) if f.exists() else {}
    except Exception:
        d = {}
    d[(quality or "4k").lower()] = {"inner": inner, "media": media_id.lower(), "project": project_id.lower()}
    f.parent.mkdir(parents=True, exist_ok=True)
    f.write_text(_json.dumps(d, indent=1), encoding="utf-8")


def _swap(x, old: str, new: str):
    if isinstance(x, str):
        if x.lower() == old:
            return new
        return x.replace(old, new) if old in x else x
    if isinstance(x, list):
        return [_swap(v, old, new) for v in x]
    if isinstance(x, dict):
        return {k: _swap(v, old, new) for k, v in x.items()}
    return x


async def request_upscale_rpc(project_id: str, media_name: str, quality: str = "4k", log=SILENT) -> dict:
    """The upscale of one image as ONE direct call (Flow's UpsampleImage, rpc SPrCad), built from the template the
    tile menu's own request left: same arguments, this image's media id (and project). Same answer shape as
    request_upscale: {ok, mediaId, chosen, since}; {ok: False, no_template: True} until a menu upscale was seen.
    Extension mode: never (menuOnly) - a replayed request carries a spent reCAPTCHA token, Flow answers FLOW_49 and
    flags the user's account for unusual activity; the tile menu lets Flow's page make its own request."""
    import json as _json
    import time as _time
    from app.services.flow_rpc import UPSCALES, call_rpc_action
    if extension_mode():
        return {"ok": False, "no_template": True, "menuOnly": True, "error": "upscales go through Flow's own menu"}
    f = _template_file()
    try:
        tpl = (_json.loads(f.read_text(encoding="utf-8")) if f.exists() else {}).get((quality or "4k").lower())
    except Exception:
        tpl = None
    if not tpl:
        return {"ok": False, "no_template": True, "error": f"no {quality} upscale template yet"}
    mid = (RPC.resolve_media_name(media_name) or media_name).lower()
    args = _swap(tpl["inner"], tpl["media"], mid)
    if tpl.get("project") and tpl["project"] != project_id.lower():
        args = _swap(args, tpl["project"], project_id.lower())
    since = _time.time()
    r = await call_rpc_action("SPrCad", args)
    if not r.get("ok") and not r.get("errors"):
        return {"ok": False, "error": r.get("error") or "the direct upscale call did not reach Flow"}
    if r.get("errors"):
        e = r["errors"][0]
        return {"ok": False, "error": e.get("message") or "Flow refused the upscale", "flowError": e}
    log("info", f"Google Flow is upscaling {mid[:8]} ({quality.upper()}, direct call).")
    return {"ok": True, "mediaId": mid, "chosen": f"{quality.upper()} Upscaled (direct)", "since": since}


# The browser can call an upscale's request canceled after Flow's page had its answer: the page still downloads the
# picture, and the relay still reads the answer (2026-10-28: 2 of 6 upscales were asked twice). Wait this long for
# either before asking Flow again.
CANCEL_GRACE_S = 25.0


async def wait_upscale(media_id: str, since: float, timeout_s: float = 600.0) -> dict:
    """Flow's answer for one requested upscale: {ok, data, upscaledId, bytes}
    or {ok: False, error, flowError}."""
    import time as _time
    from app.services.flow_rpc import UPSCALES
    deadline = _time.monotonic() + timeout_s
    grace_until = None
    while _time.monotonic() < deadline:
        a = UPSCALES.answer(media_id, since)
        if a:
            release_upscale_download(media_id, grace_s=90)     # Flow's page downloads it right after its answer
            return {"ok": True, **a}
        f = UPSCALES.failure(media_id, since)
        if f and f.get("retryable") and extension_mode():
            if grace_until is None:
                grace_until = _time.monotonic() + CANCEL_GRACE_S
            if _time.monotonic() < grace_until:
                await asyncio.sleep(0.5)
                continue
        if f:
            release_upscale_download(media_id)
            if f.get("retryable"):
                return {"ok": False, "retryable": True, "error": f"The upscale did not finish: {f['error']}."}
            return {"ok": False, "error": f"Google Flow refused the upscale: {f['error']}", "flowError": f.get("flowError")}
        await asyncio.sleep(0.5)
    release_upscale_download(media_id)
    return {"ok": False, "error": f"Google Flow did not deliver the upscaled image within {int(timeout_s)} s."}


# ---------------------------------------------------------------- extension mode: Flow's own download of an upscale
# Flow's page downloads every picture it upscaled ("<Title>_<media8>_4K.jpg", see UPSCALE_FILE). In the user's own
# Chrome the relay hands a download to FlowPilot only while STATE.capturing_downloads > 0, so each requested upscale
# holds that open until its file came in (FlowPilot takes it out of the user's Downloads folder) or its wait ended. The
# file is also the answer when Flow's own answer never reached the data feed (2026-10-29).
_HOLDS: dict[str, dict] = {}          # source media id -> {until, quality, title, at}
_holding = False


def _norm(s: str | None) -> str:
    return re.sub(r"[^a-z0-9]+", "", (s or "").lower())


def hold_upscale_download(mid: str, quality: str, seconds: float = 660.0) -> None:
    import time as _time
    if not extension_mode():
        return
    _HOLDS[mid.lower()] = {"until": _time.monotonic() + seconds, "quality": (quality or "4k").lower(),
                           "title": _norm(RPC.title_for(mid)), "at": _time.time()}
    _sync_holds()


def release_upscale_download(mid: str, grace_s: float = 0.0) -> None:
    import time as _time
    h = _HOLDS.get(mid.lower())
    if h is None:
        return
    if grace_s > 0:
        h["until"] = min(h["until"], _time.monotonic() + grace_s)
    else:
        _HOLDS.pop(mid.lower(), None)
    _sync_holds()


def _sync_holds() -> None:
    import time as _time
    global _holding
    now = _time.monotonic()
    for k in [k for k, h in _HOLDS.items() if h["until"] <= now]:
        _HOLDS.pop(k, None)
    if _HOLDS and not _holding:
        STATE.capturing_downloads += 1
        _holding = True
        try:
            asyncio.get_running_loop().create_task(_expire_holds())
        except RuntimeError:
            pass
    elif not _HOLDS and _holding:
        STATE.capturing_downloads = max(0, STATE.capturing_downloads - 1)
        _holding = False


async def _expire_holds() -> None:
    while _holding:
        await asyncio.sleep(2.0)
        _sync_holds()


async def take_upscale_download(download) -> bool:
    """Flow's own download of an upscaled picture: read it and drop the temporary file (the picture is saved from
    Flow's answer). In extension mode it ends the hold of its image and, when Flow's answer never reached the feed,
    becomes that answer: matched by the media id in its name, else by its title, or when only one upscale of that
    quality is waiting. True for an upscale file."""
    from app.services.flow_rpc import UPSCALES
    name = download.suggested_filename or ""
    parsed = upscale_name(name)
    if not parsed:
        return False
    data = b""
    try:
        tmp = await download.path()
        data = Path(tmp).read_bytes() if tmp else b""
    except Exception:
        pass
    try:
        await download.delete()
    except Exception:
        pass
    q, m8, title = parsed
    stem = _norm(title)
    cands = [(k, h) for k, h in _HOLDS.items() if h["quality"] == q]
    by_id = [k for k, _h in cands if m8 and k.startswith(m8)]
    named = [k for k, h in cands if stem and h["title"] and (h["title"][:24] == stem[:24])]
    mid = by_id[0] if len(by_id) == 1 else named[0] if len(named) == 1 else (cands[0][0] if len(cands) == 1 else None)
    if mid:
        if data:
            UPSCALES.from_download(mid, data, _HOLDS[mid]["at"])
        release_upscale_download(mid)
    return True


def save_upscale(project_id: str, media_id: str, data: bytes, quality: str, title: str | None = None) -> Path:
    """dataDir/downloads/<Title>_<4K>_<yyyymmddhhmmss>.<ext>, the way Flow names
    its own downloads (never overwrites)."""
    import time as _time
    q = (re.sub(r"[^a-z0-9]+", "", (quality or "4k").lower()) or "4k").upper()
    ext = _media_ext(data) or ".jpg"
    base = re.sub(r"[^\w\-]+", "_", title or RPC.title_for(media_id) or media_id).strip("_")[:60] or media_id
    stamp = _time.strftime("%Y%m%d%H%M%S")
    CFG.downloads_dir.mkdir(parents=True, exist_ok=True)
    out = CFG.downloads_dir / f"{base}_{q}_{stamp}{ext}"
    n = 1
    while out.exists():
        n += 1
        out = CFG.downloads_dir / f"{base}_{q}_{stamp}_{n}{ext}"
    out.write_bytes(data)
    return out


async def upscale_image(project_id: str, media_name: str, quality: str = "4k", log=SILENT,
                        filename: str | None = None) -> dict:
    """One image at 2K / 4K: request it, wait for Flow's answer, save it. A
    request the browser dropped (its tab reloaded) is asked again, twice at most."""
    for attempt in range(3):
        # Flow's own tile menu, always: the direct call replayed a spent reCAPTCHA token and got FLOW_49 (2026-10-29).
        # In extension mode the picture Flow's page then downloads is taken out of the user's Downloads folder.
        r = await request_upscale(project_id, media_name, quality, log)
        if not r.get("ok"):
            return r
        a = await wait_upscale(r["mediaId"], r["since"])
        if a.get("ok") or not a.get("retryable") or attempt == 2:
            break
        log("warn", f"{a.get('error')} Asking Flow again ({attempt + 2}/3).")
    if not a.get("ok"):
        return {**a, "chosen": r.get("chosen")}
    out = save_upscale(project_id, r["mediaId"], a["data"], quality, filename)
    log("success", f"Saved the {quality.upper()} image of {r['mediaId'][:8]}: {out.name} ({a['bytes']:,} bytes).")
    return {"ok": True, "path": str(out), "filename": out.name, "bytes": a["bytes"], "chosen": r.get("chosen"),
            "quality": quality, "mediaName": r["mediaId"], "upscaledMediaId": a.get("upscaledId"),
            "archived": None, "suggested": None}


async def download_batch(project_id: str, media_names: list[str], log=SILENT) -> dict:
    """Click the row's "Download batch" button for the generation holding
    `media_names` (any one of them locates the row). A zip is unpacked; files
    are matched to clips by media id in the name, else by order. Files land in
    the project archive as <mediaName>.<ext> when matched (the tile turns
    LOCAL), otherwise in dataDir/downloads under Flow's own file name."""
    ids = [RPC.resolve_media_name(m) or m for m in media_names if m]
    if not ids:
        return {"ok": False, "error": "no media names"}
    try:
        async with scan_scope(log) as page:
            nav = await ensure_in_project(project_id, log)
            if not nav.get("ok"):
                return {"ok": False, "error": nav.get("error")}
            await ensure_records(page, project_id, log)
            try:
                await page.evaluate(js("close_popovers"))
            except Exception:
                pass
            reached = None
            locators = [_locator(m) for m in ids]
            for loc in locators:
                reached = await page.evaluate(js("scroll_to_media"), {"mediaName": loc})
                if reached.get("ok"):
                    break
            if not reached or not reached.get("ok"):
                return {"ok": False, "error": "None of the row's clips is in the grid: " + str((reached or {}).get("error"))}
            _say_scroll(str(ids[0]), reached)
            btn = (await page.evaluate_handle(js("find_batch_download_btn"),
                                              {"mediaNames": list({c for loc in locators for c in loc} | set(ids))})).as_element()
            if not btn:
                return {"ok": False, "error": "The row has no 'Download batch' button (Flow's batch view toolbar not found)."}
            STATE.capturing_downloads += 1
            try:
                async with page.expect_download(timeout=240_000, predicate=_not_upscale_file) as dl_info:
                    await human_move_and_click(page, btn, log)
                    # Some rows open a quality menu first; take the free/original entry.
                    await asyncio.sleep(1.0)
                    pick = (await page.evaluate_handle(js("find_download_quality"), {"resolution": "original"})).as_element()
                    if pick:
                        await _click_menu_entry(page, pick, log)
                download = await dl_info.value
                tmp = await download.path()
                suggested = download.suggested_filename or ""
            except Exception as err:
                return {"ok": False, "error": f"Google Flow did not start (or did not finish) the batch download: {str(err)[:160]}"}
            finally:
                STATE.capturing_downloads = max(0, STATE.capturing_downloads - 1)
                try:
                    await page.evaluate(js("close_popovers"))
                except Exception:
                    pass
            data = Path(tmp).read_bytes()
    except Exception as err:
        return {"ok": False, "error": str(err)}

    files: list[tuple[str, bytes]] = []
    if suggested.lower().endswith(".zip") or data[:4] == b"PK\x03\x04":
        try:
            with zipfile.ZipFile(io.BytesIO(data)) as z:
                for info in z.infolist():
                    if info.is_dir():
                        continue
                    files.append((Path(info.filename).name, z.read(info)))
        except zipfile.BadZipFile as err:
            return {"ok": False, "error": f"Flow's batch download was not a readable zip: {err}"}
    else:
        files.append((suggested or f"{ids[0]}{_media_ext(data)}", data))

    from app.services.registry import registry
    media_dir = CFG.project_media_dir(project_id)
    media_dir.mkdir(parents=True, exist_ok=True)
    CFG.downloads_dir.mkdir(parents=True, exist_ok=True)
    saved, unmatched = [], []
    remaining = [m for m in ids if not local_media_file(project_id, m)]
    for name, blob in files:
        low = name.lower()
        mid = next((m for m in ids if m.lower() in low or m.lower()[:8] in low), None)
        if mid is None and len(files) == len(ids):
            # Flow names batch files in row order; fall back to position.
            idx = files.index((name, blob))
            mid = ids[idx] if idx < len(ids) else None
        stored = store_media_file(project_id, mid, blob) if mid and not local_media_file(project_id, mid) else None
        if stored and stored["ok"]:
            p = stored["path"]
            registry.mark_clip_downloaded(project_id, mid, str(p))
            saved.append({"mediaName": mid, "path": str(p), "bytes": len(blob), "from": name})
            if mid in remaining:
                remaining.remove(mid)
        else:
            p = CFG.downloads_dir / name
            p.write_bytes(blob)
            unmatched.append({"path": str(p), "bytes": len(blob), "from": name, "mediaName": mid})
    return {"ok": True, "zip": suggested.lower().endswith(".zip"), "files": len(files), "saved": saved,
            "unmatched": unmatched, "stillMissing": remaining, "suggested": suggested}
