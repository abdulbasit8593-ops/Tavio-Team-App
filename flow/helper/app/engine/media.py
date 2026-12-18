"""The prompt box's media: attach an existing media item as a start/end frame or
an ingredient through Flow's picker (select_media_by_name), upload a file
(upload_media), list and remove the attached references.
"""
from __future__ import annotations

import asyncio
import re
from pathlib import Path

from app.engine.pagectx import current_page
from app.engine.js_assets import js
from app.engine.human import random_delay, capture_failure, human_move_and_click
from app.engine.browser import refresh_active_page

# Flow's asset picker (the "+" menu, a frame slot's picker and the "@" menu are
# the same popover). It counts as open as soon as the popover is there - an
# empty project's picker has no entries, only "Upload media".
PICKER_OPEN_JS = "() => !!document.querySelector('.cdk-overlay-pane flow-add-menu-popover-content')"


async def _picker_open(page) -> bool:
    try:
        return bool(await page.evaluate(PICKER_OPEN_JS))
    except Exception:
        return False


async def _open_picker(page, target_mode: str, log) -> dict:
    """Open the media picker for a slot with a REAL mouse click.

    Angular Material overlays only open on genuine pointer events, so the
    trigger is located in-page and then clicked through Playwright. Returns
    {ok, via} or {ok:False, error}.
    """
    if await _picker_open(page):
        return {"ok": True, "via": "already open"}

    handle = await page.evaluate_handle(js("find_media_trigger"), target_mode or "add")
    el = handle.as_element()
    if not el:
        labels = await page.evaluate(
            '() => [...document.querySelectorAll("flow-prompt-box button")]'
            '.map(b => (b.getAttribute("aria-label") || b.innerText || "").trim()).filter(Boolean)'
        )
        # Frames mode with the slot already filled: Flow shows the image chip
        # instead of the Start/End button.
        if target_mode in ("start", "end") and any(re.search(r"swap first and last|image ingredient", l, re.I) for l in labels):
            return {"ok": False, "slotFilled": True,
                    "error": f"The {target_mode} frame is already set on Flow. Remove it (or Clear prompt) before picking another image for that slot."}
        return {"ok": False, "error": f"No media trigger for '{target_mode}'. Prompt-box buttons: {' | '.join(labels)}"}

    await human_move_and_click(page, el, log)
    for _ in range(20):
        await random_delay(200, 300)
        if await _picker_open(page):
            return {"ok": True, "via": f"slot:{target_mode}"}
    return {"ok": False, "error": f"Clicked the '{target_mode}' trigger but Flow's media picker did not open."}


def picker_identities(name: str | None, src: str | None) -> list[str]:
    """Every identity Flow's picker may show for the media: its id and the thumbnail tokens signed for it. Looked up
    by the media id (`src`); `name` is often only its title. 2026-10-22: they were looked up by the title, so a
    generated image was never identified exactly and the picker fell back to its title, which several share."""
    from app.services.flow_rpc import STORE as RPC
    cands: list[str] = []
    for key in (src, name):
        for c in RPC.locators_for(key) if key and re.fullmatch(r"[0-9a-fA-F-]{36}", str(key)) else []:
            if c not in cands:
                cands.append(c)
    if not cands and name:
        cands = RPC.locators_for(name)
    return cands


# Select Media By Name
async def select_media_by_name(name: str, target_mode: str, src, log, title: str | None = None,
                               project_name: str | None = None) -> dict:
    """Attach an existing media item to the prompt box as a reference.

    Flow's picker ("Select a frame image" / add ingredient) has a PROJECT
    selector that defaults to the most recent project - not necessarily the one
    open in the tab - plus a search box over a virtualised list. So the picker
    script is given everything it needs to find the item: the media's thumbnail
    token from Flow's data feed (exact identity), its title, and the name of the
    project it belongs to (from the registry) so the selector can be switched.
    `target_mode` (start / end / add) picks the frame slot or the add menu.
    """
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    from app.engine.location import classify_location
    from app.services.flow_rpc import STORE as RPC
    from app.services.registry import registry

    # The feed's thumbnail token is the exact identity in the picker (several
    # images of one generation share a title); a uuid passed as src is useless
    # there, so the token always wins when we have it.
    # Every identity Flow's picker may show for this media: the id (signed image
    # URLs carry it) and every thumbnail token signed for it.
    if name and (not src or re.fullmatch(r"[0-9a-fA-F-]{36}", str(src))):
        src = picker_identities(name, src) or src
    if project_name is None:
        pid = classify_location(page.url).get("projectId")
        rec = registry.project_record(pid) if pid else None
        project_name = (rec or {}).get("name")

    log("info", f'Selecting media asset "{name}" (target: {target_mode}, title: {title or "-"}, project: {project_name or "-"})')
    try:
        opened = await _open_picker(page, target_mode or "add", log)
        if not opened.get("ok"):
            raise Exception(opened.get("error", "could not open the media picker"))
        log("info", f"Media picker opened ({opened.get('via')}).")
        await random_delay(500, 900)

        result = await page.evaluate(js("select_in_picker"), {"targetName": name, "targetSrc": src, "targetTitle": title, "projectName": project_name})
        if result.get("steps"):
            log("info", "Picker steps: " + ", ".join(result["steps"]))
        if not result.get("ok"):
            avail = result.get("available") or []
            await page.evaluate(js("close_popovers"))
            raise Exception(
                (result.get("error") or "selection failed")
                + (f" Picker shows: {', '.join(avail[:6])}" if avail else "")
            )

        await random_delay(700, 1200)
        try:
            await page.evaluate(js("close_popovers"))
        except Exception:
            pass
        log("success", f"Attached '{result.get('name') or name}' to the prompt box.")
        return {"ok": True, "name": result.get("name"), "mediaName": result.get("token")}
    except Exception as err:
        log("error", f"Failed in selectMediaByName: {err}")
        await capture_failure(page, f"select_media_{name}", log)
        return {"ok": False, "error": str(err)}


# ---------------------------------------------------------------- references
# Reference / ingredient images attached to the prompt box. They PERSIST after
# a generation, so anything that wants a clean slate must clear them first —
# otherwise the next generation silently inherits the previous references.

# Flow accepts more than it uses: with Veo, ingredients past the 3rd are shown
# disabled (and with a duration other than 8 s all of them are); prompt_state.js
# reports Flow's own `disabled` flag for each.


async def get_references(log) -> dict:
    """Reference images currently attached to the prompt box."""
    if not current_page():
        return {"ok": False, "error": "Browser not active."}
    try:
        result = await current_page().evaluate(js("scan_references"))
        # scan_references.js returns {ok, data}; older builds used "references".
        return {"ok": True, "data": result.get("data", result.get("references", []))}
    except Exception as err:
        log("error", f"Failed in getReferences: {err}")
        return {"ok": False, "error": str(err)}


async def remove_reference(log, index: int = 0, media_name: str | None = None) -> dict:
    """Detach one reference chip from the prompt box.

    The chip's remove control is a hover overlay ("cancel"), which Angular only
    honours for a genuine pointer event — so it is located in-page and then
    hovered + clicked through Playwright.
    """
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        if media_name:
            current = await get_references(log)
            data = current.get("data", []) if current.get("ok") else []
            match = next((i for i, r in enumerate(data) if r.get("mediaName") == media_name), None)
            if match is None:
                return {"ok": False, "error": f"No attached reference matches '{media_name}'."}
            index = match

        handle = await page.evaluate_handle(js("find_reference_cancel"), index)
        el = handle.as_element()
        if not el:
            return {"ok": False, "error": f"No reference chip at index {index}."}
        try:
            await el.hover()
        except Exception:
            pass
        await random_delay(150, 300)
        await human_move_and_click(page, el, log)
        await random_delay(400, 700)
        return {"ok": True}
    except Exception as err:
        log("error", f"Failed in removeReference: {err}")
        return {"ok": False, "error": str(err)}


async def clear_references(log) -> dict:
    """Detach every reference image from the prompt box."""
    if not current_page():
        return {"ok": False, "error": "Browser not active."}
    try:
        removed = 0
        for _ in range(12):  # generous bound; Flow caps attachments well below this
            current = await get_references(log)
            if not current.get("ok"):
                return current
            n = len(current["data"])
            if not n:
                break
            for attempt in (1, 2):           # a click Flow did not take is tried once more
                res = await remove_reference(log, index=0)
                if not res.get("ok"):
                    return res
                after = await get_references(log)
                if len(after.get("data") or []) < n:
                    break
            else:
                return {"ok": False, "error": "Flow did not take a reference off its prompt box.", "removed": removed}
            removed += 1
        if removed:
            log("success", f"Cleared {removed} reference image(s) from the prompt box.")
        return {"ok": True, "removed": removed}
    except Exception as err:
        log("error", f"Failed in clearReferences: {err}")
        return {"ok": False, "error": str(err)}


# ------------------------------------------------- references: wanted state
_FRAME_CHIP_JS = """(slot) => {
  const t = document.querySelectorAll('flow-prompt-box flow-ingredient-bar .frame-trigger')[slot];
  return t ? t.querySelector('flow-image-ingredient-chip button') : null;
}"""


def _same_media(have: str | None, want: str | None) -> bool:
    if not have or not want:
        return not have and not want
    from app.services.flow_rpc import STORE as RPC
    return have.lower() == want.lower() or have in RPC.locators_for(want)


async def _remove_frame(page, slot: int, log) -> bool:
    """Empty the Start (0) / End (1) slot: clicking a filled slot's chip is
    Flow's own "remove" (its hover overlay shows a cancel icon)."""
    from app.engine.mentions import prompt_state
    el = (await page.evaluate_handle(_FRAME_CHIP_JS, slot)).as_element()
    if not el:
        return True
    try:
        await el.hover()
    except Exception:
        pass
    await asyncio.sleep(0.2)
    await human_move_and_click(page, el, log)
    role = "start" if slot == 0 else "end"
    for _ in range(15):
        await asyncio.sleep(0.2)
        st = await prompt_state(page)
        if not ((st.get("frames") or {}).get(role)):
            return True
    return False


_UUID = re.compile(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}")


def _wrong_media(got: str | None, want: str | None) -> bool:
    """The prompt box DEFINITELY shows another picture than `want` (it reports a media id that is not it). A
    thumbnail token that is not known yet proves nothing either way."""
    return bool(got and want and _UUID.fullmatch(got) and not _same_media(got, want))


async def _attach(page, media_id: str, role: str, log) -> dict:
    from app.services.flow_rpc import STORE as RPC
    title = RPC.title_for(media_id) or (RPC.record(None, media_id) or {}).get("title")
    return await select_media_by_name(title or media_id, role, media_id, log, title=title)


async def apply_references(wanted: dict, log) -> dict:
    """Make the references attached to Flow's prompt box match `wanted`, using
    Flow's own pickers. Only the roles present are touched:
        {"start": id | None, "end": id | None}    video frames mode
        {"ingredients": [id, ...]}                 image / video ingredients mode
    Returns {ok, changed, state} or {ok: False, error}."""
    from app.engine.health import ensure_editor
    from app.engine.mentions import settled_state
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    ready = await ensure_editor(page, log)
    if not ready.get("ok"):
        return ready
    st = await settled_state(page)
    if not st.get("ok"):
        return st
    changed: list[str] = []
    frames = st.get("frames")
    wants_frames = "start" in wanted or "end" in wanted
    if wants_frames and frames is None:
        return {"ok": False, "error": "Start / end frames need video frames mode - Flow's prompt box shows ingredients."}
    if wanted.get("ingredients") and frames is not None:
        return {"ok": False, "error": "Ingredients need image mode or video ingredients mode - Flow's prompt box shows frames."}

    if wants_frames:
        for slot, role in ((0, "start"), (1, "end")):
            if role not in wanted:
                continue
            want = wanted.get(role)
            have = (frames or {}).get(role)
            if _same_media(have, want):
                continue
            if have and not await _remove_frame(page, slot, log):
                return {"ok": False, "error": f"Could not take the current {role} frame off Flow's prompt box."}
            if want:
                r = await _attach(page, want, role, log)
                if not r.get("ok"):
                    return {"ok": False, "error": f"Could not set the {role} frame: {r.get('error')}"}
            changed.append(role)
            frames = (await settled_state(page)).get("frames") or {}
            if want and _wrong_media(frames.get(role), want):
                # 2026-10-22: B088's video started from B085's frame - the picker took another picture
                await _remove_frame(page, slot, log)
                return {"ok": False, "error": f"Flow's picker attached another picture ({frames.get(role)[:8]}) as the "
                                              f"{role} frame instead of {want[:8]}; it was taken off and nothing was submitted."}

    if "ingredients" in wanted:
        want_list = [w for w in (wanted.get("ingredients") or []) if w]
        have = [c.get("mediaId") for c in (st.get("ingredients") or [])]
        # take off what is not wanted (from the end, so indexes stay valid)
        for i in range(len(have) - 1, -1, -1):
            if not any(_same_media(have[i], w) for w in want_list):
                r = await remove_reference(log, index=i)
                if not r.get("ok"):
                    return {"ok": False, "error": f"Could not take an ingredient off Flow's prompt box: {r.get('error')}"}
                changed.append(f"-{have[i]}")
                del have[i]
        for w in want_list:
            if any(_same_media(h, w) for h in have):
                continue
            r = await _attach(page, w, "add", log)
            if not r.get("ok"):
                return {"ok": False, "error": f"Could not add ingredient {w}: {r.get('error')}"}
            now = [c.get("mediaId") for c in ((await settled_state(page)).get("ingredients") or [])]
            if len(now) > len(have) and _wrong_media(now[-1], w):
                await remove_reference(log, index=len(now) - 1)
                return {"ok": False, "error": f"Flow's picker added another picture ({now[-1][:8]}) instead of ingredient "
                                              f"{w[:8]}; it was taken off and nothing was submitted."}
            changed.append(f"+{w}")
            have.append(w)

    return {"ok": True, "changed": changed, "state": await settled_state(page)}


# ------------------------------------------------------------------ upload
async def _open_upload_picker(page, log) -> dict:
    """Open a Flow picker that offers "Upload media", in ANY mode, without
    touching the settings or the attached references:
      image / ingredients modes       the "+" add menu
      frames mode, a slot is empty    that Start / End slot's picker (nothing is
                                      picked: the picker is closed after the upload)
      frames mode, both slots filled  the prompt's "@" menu (closing it deletes
                                      the "@"; a space typed before it is taken back)
    Returns {ok, via, textBefore} - textBefore: the prompt text to restore (@ menu only)."""
    if await _picker_open(page):
        return {"ok": True, "via": "already open"}
    el = (await page.evaluate_handle(js("find_upload_trigger"))).as_element()
    if el:
        label = ((await el.inner_text()) or "").strip().lower()
        via = "start slot" if label == "start" else "end slot" if label == "end" else "add menu"
        await human_move_and_click(page, el, log)
        for _ in range(25):
            await asyncio.sleep(0.2)
            if await _picker_open(page):
                return {"ok": True, "via": via}
        return {"ok": False, "error": f"Clicked Flow's {via} but its media picker did not open."}

    from app.engine.mentions import EDITOR, _EDITOR_TEXT
    editor = page.locator(EDITOR).first
    if not await editor.count():
        return {"ok": False, "error": "Flow's prompt box is not on the page - open a project first."}
    await editor.click()
    await page.keyboard.press("Control+End")
    text = await page.evaluate(_EDITOR_TEXT) or ""
    await page.keyboard.type("@" if (not text or text[-1].isspace()) else " @", delay=60)
    for _ in range(20):
        await asyncio.sleep(0.15)
        if await _picker_open(page):
            return {"ok": True, "via": "@ menu", "textBefore": text}
    return {"ok": False, "error": "Typing \"@\" in the prompt did not open Flow's media picker.", "textBefore": text}


async def _close_upload_picker(page, opened: dict) -> None:
    """Close the picker without picking anything; with the "@" route, bring the
    prompt text back to what it was."""
    for _ in range(3):
        if not await _picker_open(page):
            break
        await page.keyboard.press("Escape")
        await asyncio.sleep(0.35)
    if await _picker_open(page):
        try:
            await page.evaluate(js("close_popovers"))
        except Exception:
            pass
    before = opened.get("textBefore")
    if before is None:
        return
    from app.engine.mentions import EDITOR, _EDITOR_TEXT
    try:
        if not await page.evaluate("() => !!(document.activeElement && document.activeElement.closest('.ProseMirror'))"):
            await page.locator(EDITOR).first.click()
        await page.keyboard.press("Control+End")
        for _ in range(3):
            now = await page.evaluate(_EDITOR_TEXT) or ""
            if now == before or not now.startswith(before) or len(now) <= len(before):
                break
            await page.keyboard.press("Backspace")
    except Exception:
        pass


async def _upload_started(page, filename: str, rseq0: int, seq0: int, timeout_s: float = 10.0) -> str | None:
    """How we know Flow took the file: its UploadImage request (maseQ) left the
    page or was answered, or the picker lists "Uploading <file>"."""
    from app.services.flow_rpc import NET
    row = """(name) => [...document.querySelectorAll('.cdk-overlay-pane flow-add-menu-asset-item')]
        .some((i) => (i.innerText || '').includes(name))"""
    deadline = asyncio.get_running_loop().time() + timeout_s
    while asyncio.get_running_loop().time() < deadline:
        if any(r.get("rpc") == "maseQ" for r in NET.requests_since(rseq0)):
            return "request"
        if NET.since(seq0, "maseQ"):
            return "answer"
        try:
            if await page.evaluate(row, filename):
                return "picker"
        except Exception:
            pass
        await asyncio.sleep(0.25)
    return None


async def upload_media_many(file_paths: list[str], log) -> dict:
    """Several local images in ONE pick of Flow's file chooser (the user, 2026-10-24: "you can upload 10 images at a
    time"). Returns {ok, files: [names handed over]}; when the chooser takes one file only, it hands over the first and
    returns multi=False so the caller hands over the rest one by one (without waiting for Flow to finish each)."""
    from app.services.flow_rpc import NET

    page = await refresh_active_page(log)
    if not page:
        return {"ok": False, "error": "Browser not active."}
    if "/project/" not in (page.url or ""):
        return {"ok": False, "error": "Open a Flow project first - uploads go into the open project."}
    names = [Path(p).name for p in file_paths]
    log("info", f"Uploading {len(names)} files in one pick: {', '.join(names)[:200]}")
    opened: dict = {}
    from app.engine.health import ensure_editor
    ready = await ensure_editor(page, log)
    if not ready.get("ok"):
        shot = await capture_failure(page, "upload_media", log)
        return {"ok": False, "error": ready["error"], "screenshot": shot}
    try:
        try:
            await page.evaluate(js("close_popovers"))
            await asyncio.sleep(0.3)
        except Exception:
            pass
        opened = await _open_upload_picker(page, log)
        if not opened.get("ok"):
            raise Exception(opened.get("error") or "could not open Flow's media picker")
        upload_btn = page.locator('.cdk-overlay-pane button:has-text("Upload media")').first
        try:
            await upload_btn.wait_for(state="visible", timeout=5000)
        except Exception:
            raise Exception("Flow's media picker shows no Upload media button.")
        rseq0, seq0 = NET.req_seq, NET.seq
        async with page.expect_file_chooser(timeout=15000) as fc:
            await upload_btn.click()
        chooser = await fc.value
        multi = chooser.is_multiple()
        handed = [str(p) for p in file_paths] if multi else [str(file_paths[0])]
        await chooser.set_files(handed)
        started = await _upload_started(page, names[0], rseq0, seq0)
        log("success" if started else "warn", f"Handed {len(handed)} file(s) to Flow in one pick ({started or 'no sign yet'}).")
        await _close_upload_picker(page, opened)
        return {"ok": True, "files": [Path(p).name for p in handed], "multi": multi, "via": opened["via"], "started": started}
    except Exception as err:
        log("error", f"Upload of {len(names)} files failed: {err}")
        shot = await capture_failure(page, "upload_media", log)
        await _close_upload_picker(page, opened)
        return {"ok": False, "error": str(err), "screenshot": shot}


async def upload_media(file_path: str, log) -> dict:
    """Upload a local image into the open project, in any mode.

    Flow has no permanent <input type=file>: a picker's "Upload media" button
    opens the OS file chooser, which Playwright answers with the file. The
    upload is then followed by Google Flow's own answer (upload_tracker)."""
    from app.services.flow_rpc import NET

    page = await refresh_active_page(log)
    if not page:
        return {"ok": False, "error": "Browser not active."}
    if "/project/" not in (page.url or ""):
        return {"ok": False, "error": "Open a Flow project first - uploads go into the open project."}

    filename = Path(file_path).name
    log("info", f"Uploading {filename} into the open project...")
    opened: dict = {}
    from app.engine.health import ensure_editor
    ready = await ensure_editor(page, log)
    if not ready.get("ok"):
        shot = await capture_failure(page, "upload_media", log)
        return {"ok": False, "error": ready["error"], "screenshot": shot}
    try:
        try:
            await page.evaluate(js("close_popovers"))
            await asyncio.sleep(0.3)
        except Exception:
            pass
        opened = await _open_upload_picker(page, log)
        if not opened.get("ok"):
            raise Exception(opened.get("error") or "could not open Flow's media picker")
        log("info", f"Flow's media picker is open ({opened['via']}).")

        upload_btn = page.locator('.cdk-overlay-pane button:has-text("Upload media")').first
        try:
            await upload_btn.wait_for(state="visible", timeout=5000)
        except Exception:
            raise Exception('Flow\'s media picker shows no "Upload media" button.')

        rseq0, seq0 = NET.req_seq, NET.seq
        async with page.expect_file_chooser(timeout=15000) as fc:
            await upload_btn.click()
        chooser = await fc.value
        await chooser.set_files(str(file_path))
        started = await _upload_started(page, filename, rseq0, seq0)
        if started:
            log("success", f"Google Flow took {filename} ({started}).")
        else:
            log("warn", f"Handed {filename} to Flow's file chooser, but Flow showed no sign of the upload within 10 s.")
        await _close_upload_picker(page, opened)
        return {"ok": True, "filename": filename, "via": opened["via"], "started": started}
    except Exception as err:
        log("error", f"Upload of {filename} failed: {err}")
        shot = await capture_failure(page, "upload_media", log)      # before closing: shows the failure
        await _close_upload_picker(page, opened)
        return {"ok": False, "error": str(err), "screenshot": shot}
