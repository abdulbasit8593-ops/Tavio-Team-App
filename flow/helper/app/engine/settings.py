"""Flow's prompt-box settings and the grid view.

set_settings        change mode / sub-mode / model / ratio / duration / quantity
                    and verify every field against what Flow shows afterwards
validate_settings   the rule table, without the browser
ensure_batch_view   the scanners read Flow's batch view
apply_view_settings switch batch / grid view
"""
import asyncio
import json
import re

from app.engine.state import STATE
from app.engine.pagectx import current_page
from app.engine.js_assets import js
from app.engine.human import random_delay, human_move_and_click, capture_failure
from app.engine.browser import refresh_active_page
from app.engine.flow_state import get_flow_state


def _json(obj: dict) -> str:
    """Compact JSON (no spaces after separators) for log lines."""
    return json.dumps(obj, separators=(",", ":"))


# Google Flow's video duration rules depend on BOTH the model and the sub-mode:
#   frames      + Veo 3.1 ......... 4s, 6s, 8s
#   frames      + Omni Flash ...... 4s, 6s, 8s, 10s
#   ingredients + Veo 3.1 ......... 8s only
#   ingredients + Omni Flash ...... 4s, 6s, 8s, 10s
# Flow renamed the Omni family in the 2026-09 rewrite ("Omni Flash" ->
# "Omni 1.1 Flash"), so match the family rather than an exact string.
OMNI_FLASH = "Omni 1.1 Flash"


def _is_omni(model_name: str | None) -> bool:
    return "omni" in (model_name or "").lower()


def allowed_durations(model_name: str | None, sub_mode: str | None) -> list[str]:
    is_omni = _is_omni(model_name)
    is_ingredients = (sub_mode or "").lower() == "ingredients"
    if is_omni:
        return ["4s", "6s", "8s", "10s"]
    if is_ingredients:
        return ["8s"]
    return ["4s", "6s", "8s"]


# ---- Known valid values (used by the pure settings validator) ----
VIDEO_MODELS = [
    "Veo 3.1 - Lite [Lower Priority]",
    "Veo 3.1 - Lite",
    "Veo 3.1 - Fast",
    "Veo 3.1 - Quality",
    "Omni 1.1 Flash",
    "Omni Flash",          # pre-2026-09 name, still accepted
]
# Flow's image models as of 2026-10-09 ("Nano Banana 2" and "Imagen 4" were replaced
# by "Nano Banana 2.1" / "Nano Banana 2 Lite"; the old names are accepted as aliases).
IMAGE_MODELS = ["Nano Banana Pro", "Nano Banana 2.1", "Nano Banana 2 Lite"]
MODEL_ALIASES = {"Nano Banana 2": "Nano Banana 2.1", "Imagen 4": "Nano Banana 2.1", "Omni Flash": "Omni 1.1 Flash",
                 # the skill and the user say "Gemini Omni 1.1 Flash"; Flow's panel says "Omni 1.1 Flash"
                 "Gemini Omni 1.1 Flash": "Omni 1.1 Flash", "Gemini Omni Flash": "Omni 1.1 Flash"}
# Models that cost nothing on the user's plan (creditCost 0 read from Flow's panel
# on 2026-10-09; config.json `freeModels` overrides). Everything else - and 4K
# video downloads - costs credits.
FREE_MODELS = ["Nano Banana Pro", "Nano Banana 2.1", "Nano Banana 2 Lite"]
# Paid models the user approved for routine use (config.json `routineModels` overrides): they run without allow_paid and
# get the automatic resubmits of a free model, but they are counted as credits. Veo Lite [Lower Priority] was in
# FREE_MODELS until 2026-10-29: Flow's panel says 0, yet the balance fell about 10 per clip on 10-22 and about 5 per x2
# on 10-24.
ROUTINE_MODELS = ["Veo 3.1 - Lite [Lower Priority]"]
IMAGE_RATIOS = ["16:9", "4:3", "1:1", "3:4", "9:16"]
VIDEO_RATIOS = ["16:9", "9:16"]
# Flow now labels these x1..x4 (it used to be 1x); both are accepted and
# matched on the digit when clicking.
QUANTITIES = ["x1", "x2", "x3", "x4"]
VIDEO_RESOLUTIONS = ["360p", "720p"]
SUB_MODES = ["frames", "ingredients"]


def free_models() -> list[str]:
    try:
        from app.config import CFG
        return list(CFG.freeModels or FREE_MODELS)
    except Exception:
        return list(FREE_MODELS)


def is_free(model_name: str | None) -> bool:
    """Does this model cost nothing on the plan? Unknown names count as paid."""
    key = _model_key(canonical_model(model_name))
    return any(_model_key(m) == key for m in free_models())


def routine_models() -> list[str]:
    try:
        from app.config import CFG
        return list(CFG.routineModels if CFG.routineModels is not None else ROUTINE_MODELS)
    except Exception:
        return list(ROUTINE_MODELS)


def is_routine(model_name: str | None) -> bool:
    """May this model run without allow_paid - free, or paid but approved by the user for routine use?"""
    if is_free(model_name):
        return True
    key = _model_key(canonical_model(model_name))
    return any(_model_key(m) == key for m in routine_models())


def _words(name: str | None) -> set[str]:
    return set(re.findall(r"[a-z0-9.]+", (name or "").lower()))


def canonical_model(name: str | None) -> str | None:
    """Flow's current name for a model: the known name with the same letters and
    digits, else the shortest one holding every word asked for ("Omni Flash" ->
    "Omni 1.1 Flash"). Unknown names are returned as given."""
    if not name:
        return name
    for old, new in MODEL_ALIASES.items():
        if _model_key(old) == _model_key(name):
            return new
    known = [m for m in VIDEO_MODELS + IMAGE_MODELS if m != "Omni Flash"]
    key = _model_key(name)
    for m in known:
        if _model_key(m) == key:
            return m
    hits = [m for m in known if _words(name) <= _words(m)]
    return min(hits, key=len) if hits else name


def normalize_seconds(v) -> str | None:
    """8 / "8" / "8s" / "8 s" -> "8s" (Flow's own labels)."""
    if v is None or v == "":
        return None
    digits = "".join(c for c in str(v) if c.isdigit())
    return f"{digits}s" if digits else str(v).strip().lower()


def normalize_quantity(q: str | None) -> str | None:
    """'1x'/'x1'/1/'2'/'x2' -> canonical 'x1'|'x2'|'x3'|'x4' (Flow's own labels
    since the 2026-09 rewrite)."""
    if q is None:
        return None
    s = str(q).lower().strip()
    digit = "".join(c for c in s if c.isdigit())
    if not digit or digit not in "1234":
        return None
    return f"x{digit}"


def validate_settings(settings: dict) -> dict:
    """Pure pre-flight validation of a generation settings request. No browser.
    Returns {valid: bool, errors: {field: message}, normalized: {...}}.

    `errors` names the exact offending field so an integrating app can tell the
    user precisely what to fix.
    """
    errors: dict[str, str] = {}
    s = settings or {}
    mode = (s.get("mode") or "").lower()
    if mode not in ("image", "video"):
        errors["mode"] = f"mode must be 'image' or 'video' (got {s.get('mode')!r})."
        # can't validate the rest without a mode
        return {"valid": False, "errors": errors, "normalized": {}}

    model = s.get("modelName") or s.get("model")
    ratio = s.get("aspectRatio")
    qty = s.get("quantity")
    norm_qty = normalize_quantity(qty)
    norm = {"mode": mode}

    if qty is not None:
        if norm_qty not in QUANTITIES:
            errors["quantity"] = f"quantity must be one of {QUANTITIES} (got {qty!r})."
        else:
            norm["quantity"] = norm_qty

    if mode == "image":
        if model is not None and canonical_model(model) not in IMAGE_MODELS:
            errors["modelName"] = f"modelName for image mode must be one of {IMAGE_MODELS} (got {model!r})."
        elif model:
            norm["modelName"] = canonical_model(model)
        if ratio is not None:
            if ratio not in IMAGE_RATIOS:
                errors["aspectRatio"] = f"aspectRatio for image mode must be one of {IMAGE_RATIOS} (got {ratio!r})."
            else:
                norm["aspectRatio"] = ratio
        if s.get("seconds"):
            errors["seconds"] = "seconds (duration) is not valid in image mode."
    else:  # video
        sub = (s.get("subMode") or "frames").lower()
        if s.get("subMode") is not None and sub not in SUB_MODES:
            errors["subMode"] = f"subMode must be one of {SUB_MODES} (got {s.get('subMode')!r})."
        else:
            norm["subMode"] = sub
        if model is not None and canonical_model(model) not in VIDEO_MODELS:
            errors["modelName"] = f"modelName for video mode must be one of {VIDEO_MODELS} (got {model!r})."
        elif model:
            norm["modelName"] = canonical_model(model)
        if ratio is not None:
            if ratio not in VIDEO_RATIOS:
                errors["aspectRatio"] = f"aspectRatio for video mode must be one of {VIDEO_RATIOS} (got {ratio!r})."
            else:
                norm["aspectRatio"] = ratio
        res = s.get("resolution")
        if res is not None:
            if str(res) not in VIDEO_RESOLUTIONS:
                errors["resolution"] = f"resolution must be one of {VIDEO_RESOLUTIONS} (got {res!r})."
            else:
                norm["resolution"] = str(res)

        secs = s.get("seconds")
        if secs is not None:
            allowed = allowed_durations(model, sub)
            secs_norm = normalize_seconds(secs)
            if secs_norm not in allowed:
                errors["seconds"] = (
                    f"seconds '{secs}' is invalid for {model or 'the selected model'} in "
                    f"{sub} mode. Allowed: {', '.join(allowed)}."
                )
            else:
                norm["seconds"] = secs_norm

    return {"valid": not errors, "errors": errors, "normalized": norm}


PANEL_OPEN_JS = '() => !!document.querySelector(".cdk-overlay-pane flow-toggles")'
# The model list is a menu of its own on top of the panel; while it is open its
# backdrop takes every click (the panel's trigger cannot be reached).
MENU_OPEN_JS = """() => [...document.querySelectorAll(".cdk-overlay-pane")].some((p) =>
  !p.querySelector("flow-toggles") && p.querySelector('button[role="menuitem"], .mat-mdc-menu-item'))"""


async def _panel_is_open(page) -> bool:
    try:
        return bool(await page.evaluate(PANEL_OPEN_JS))
    except Exception:
        return False


async def _close_model_menu(page) -> None:
    """Escape closes the model menu (and leaves the panel open)."""
    for _ in range(2):
        try:
            if not await page.evaluate(MENU_OPEN_JS):
                return
        except Exception:
            return
        await page.keyboard.press("Escape")
        await asyncio.sleep(0.25)


async def open_settings_panel(page, log) -> bool:
    """Open Flow's prompt-box settings panel and CONFIRM it is open. The
    trigger toggles the panel (Escape does not close it), so it is only
    clicked when the panel is closed."""
    if await _panel_is_open(page):
        return True
    for _ in (1, 2):
        btn = (await page.evaluate_handle(js("find_settings_btn"))).as_element()
        if not btn:
            return False
        await human_move_and_click(page, btn, log)
        for _ in range(20):
            await asyncio.sleep(0.1)
            if await _panel_is_open(page):
                await asyncio.sleep(0.15)
                return True
    return False


async def close_settings_panel(page, log) -> bool:
    """Close the settings panel (a second click on its trigger) and confirm.
    A real click at the trigger's place: whatever is on top takes it, so an
    open model menu is closed first instead of waiting on it."""
    for _ in range(3):
        if not await _panel_is_open(page):
            return True
        await _close_model_menu(page)
        btn = (await page.evaluate_handle(js("find_settings_btn"))).as_element()
        if not btn:
            break
        await human_move_and_click(page, btn, log)
        for _ in range(15):
            await asyncio.sleep(0.1)
            if not await _panel_is_open(page):
                return True
    return not await _panel_is_open(page)


def _model_key(name: str | None) -> str:
    """Model names compared on letters and digits only (Flow decorates them
    with a family emoji and may vary spacing)."""
    return re.sub(r"[^a-z0-9]+", "", (name or "").lower())


def _settings_diff(target: dict, state: dict) -> list[str]:
    """Which requested settings Flow does NOT show right now."""
    out = []
    mode = (target.get("mode") or "").lower() or None
    cur_mode = (state.get("mode") or "").lower() or None
    if mode and mode != cur_mode:
        out.append(f"mode: wanted {mode}, Flow shows {cur_mode or '?'}")
    eff_mode = mode or cur_mode
    if eff_mode == "video" and target.get("subMode"):
        if target["subMode"].lower() != (state.get("subMode") or "").lower():
            out.append(f"subMode: wanted {target['subMode']}, Flow shows {state.get('subMode') or '?'}")
    if target.get("aspectRatio") and target["aspectRatio"] != state.get("aspectRatio"):
        out.append(f"aspectRatio: wanted {target['aspectRatio']}, Flow shows {state.get('aspectRatio') or '?'}")
    if eff_mode == "video" and target.get("seconds"):
        if target["seconds"].lower() != (state.get("seconds") or "").lower():
            out.append(f"seconds: wanted {target['seconds']}, Flow shows {state.get('seconds') or '?'}")
    if target.get("quantity"):
        want_q = "".join(c for c in str(target["quantity"]) if c.isdigit())
        have_q = "".join(c for c in str(state.get("quantity") or "") if c.isdigit())
        if want_q != have_q:
            out.append(f"quantity: wanted x{want_q}, Flow shows {state.get('quantity') or '?'}")
    if target.get("modelName"):
        if _model_key(target["modelName"]) != _model_key(state.get("activeModel")):
            out.append(f"model: wanted {target['modelName']}, Flow shows {state.get('activeModel') or '?'}")
    return out


async def set_settings(target_settings: dict, log) -> dict:
    """Make Flow's prompt-box settings match `target_settings` and VERIFY it.

    Reads the panel, changes only what differs, reads the panel again and
    compares field by field. One retry; if Flow still shows something else,
    the call fails and names every field that did not take (never a silent
    'ok' with the old settings still active)."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}

    try:
        target = dict(target_settings or {})
        if target.get("model") and not target.get("modelName"):
            target["modelName"] = target.pop("model")
        if target.get("modelName"):
            target["modelName"] = canonical_model(target["modelName"])
        if target.get("seconds") is not None:
            target["seconds"] = normalize_seconds(target["seconds"])
        if target.get("quantity") is not None:
            target["quantity"] = normalize_quantity(target["quantity"]) or target["quantity"]
        from app.engine.health import ensure_editor
        ready = await ensure_editor(page, log)
        if not ready.get("ok"):
            return ready
        current_state = await get_flow_state(log, True)
        if not current_state.get("ok"):
            return current_state
        current = current_state["state"]
        if not current.get("settingsBtnFound"):
            return {"ok": False, "error": "Flow's settings button is not on the page - open a project first."}

        # A duration the new model / sub-mode does not allow (Veo ingredients
        # need 8s) would leave every ingredient disabled on Flow ("You cannot use
        # image ingredients with the currently selected duration"): pick the
        # allowed one when the caller did not ask for a duration.
        eff_mode = (target.get("mode") or current.get("mode") or "").lower()
        if eff_mode == "video" and not target.get("seconds"):
            model = target.get("modelName") or current.get("activeModel") or ""
            sub = (target.get("subMode") or current.get("subMode") or "frames").lower()
            allowed_now = allowed_durations(model, sub)
            have = normalize_seconds(current.get("seconds"))
            if have and have not in allowed_now:
                target["seconds"] = allowed_now[-1] if "8s" not in allowed_now else "8s"
                log.info(f"{model or 'This model'} in {sub} mode does not allow {have} - using {target['seconds']}.")

        resolved_mode = (target.get("mode") or current.get("mode") or "video").lower()
        if resolved_mode == "image" and target.get("seconds"):
            return {"ok": False, "error": "Duration (seconds) is not available in image mode."}
        if target.get("aspectRatio"):
            allowed = IMAGE_RATIOS if resolved_mode == "image" else VIDEO_RATIOS
            if target["aspectRatio"] not in allowed:
                return {"ok": False, "error": f"Aspect ratio '{target['aspectRatio']}' is not available in "
                                              f"{resolved_mode} mode (allowed: {', '.join(allowed)})."}
        if resolved_mode == "video" and target.get("seconds"):
            model = target.get("modelName") or current.get("activeModel") or ""
            sub = (target.get("subMode") or current.get("subMode") or "frames").lower()
            allowed_secs = allowed_durations(model, sub)
            if target["seconds"].lower() not in allowed_secs:
                return {"ok": False, "error": f"Duration '{target['seconds']}' is not available for {model or 'this model'} "
                                              f"in {sub} mode (allowed: {', '.join(allowed_secs)})."}

        diffs = _settings_diff(target, current)
        if not diffs:
            log.success("Flow already has these settings - nothing to change.")
            return {"ok": True, "message": "Settings already configured", "state": current, "changed": False}
        log.info(f"Changing Flow settings: {'; '.join(diffs)}")

        notes: list = []
        for attempt in (1, 2):
            if not await open_settings_panel(page, log):
                raise Exception("Flow's settings panel did not open.")
            res = await page.evaluate(js("apply_settings"), target)
            notes = res.get("notes") or []
            await _close_model_menu(page)    # left open when the model was not offered
            await close_settings_panel(page, log)
            await random_delay(250, 400)
            final = await get_flow_state(log, True)
            if not final.get("ok"):
                raise Exception(final.get("error") or "could not read Flow's settings back")
            st = final["state"]
            diffs = _settings_diff(target, st)
            if not diffs:
                log.success("Flow settings now: mode={}, sub-mode={}, model={}, ratio={}, duration={}, quantity={}".format(
                    st.get("mode"), st.get("subMode"), st.get("activeModel"),
                    st.get("aspectRatio"), st.get("seconds"), st.get("quantity")))
                return {"ok": True, "state": st, "changed": True, "notes": notes}
            if attempt == 1:
                log.warn(f"Flow did not take every setting ({'; '.join(diffs)}) - trying once more.")
        msg = "Google Flow did not take these settings: " + "; ".join(diffs)
        if notes:
            msg += " (" + "; ".join(notes) + ")"
        await capture_failure(page, "set_settings", log)
        return {"ok": False, "error": msg, "state": st, "notes": notes}

    except Exception as err:
        first = (str(err).strip().splitlines() or ["unknown error"])[0]
        log.error(f"Failed in setSettings: {first}")
        await capture_failure(page, "set_settings", log)
        try:
            await close_settings_panel(page, log)
        except Exception:
            pass
        return {"ok": False, "error": f"Could not change Flow's settings: {first}"}


async def apply_view_settings(settings: dict, log) -> dict:
    """Switch the project grid's view ("batch" | "grid") through Flow's
    'Tile grid settings' menu. Angular Material overlays need REAL pointer
    gestures, so every click here is a human_move_and_click on an element
    handle. Only viewMode is supported on the Angular UI."""
    page = current_page() or await refresh_active_page(log)
    if not page:
        return {"ok": False, "error": "Browser not active."}
    want = str(settings.get("viewMode") or "").strip().lower()
    unsupported = [k for k in settings if k != "viewMode"]
    if unsupported:
        log.warn(f"View settings {unsupported} are not supported on the Angular UI and were ignored.")
    if want not in ("batch", "grid"):
        return {"ok": False, "error": "viewMode must be 'batch' or 'grid'."}
    try:
        before = await page.evaluate(js("detect_view_mode"))
        if isinstance(before, dict) and before.get("mode") == want:
            return {"ok": True, "mode": want, "switched": False}
        trigger = (await page.evaluate_handle(js("view_settings_find_btn"))).as_element()
        if not trigger:
            raise Exception("The 'Tile grid settings' button was not found - is a project grid on screen?")
        await human_move_and_click(page, trigger, log)
        await random_delay(500, 800)
        option = (await page.evaluate_handle(js("find_menu_item"), {"label": want})).as_element()
        if not option:
            offered = await page.evaluate(js("list_overlay_items"))
            await page.keyboard.press("Escape")
            raise Exception(f"The menu has no '{want}' option; it offered: {offered}")
        await human_move_and_click(page, option, log)
        await random_delay(400, 700)
        await page.keyboard.press("Escape")
        mode = None
        for _ in range(12):
            det = await page.evaluate(js("detect_view_mode"))
            mode = det.get("mode") if isinstance(det, dict) else None
            if mode == want:
                break
            await asyncio.sleep(0.25)
        if mode != want:
            raise Exception(f"Clicked '{want}' but the grid still reports '{mode}'.")
        log.success(f"Flow view switched to {want}.")
        return {"ok": True, "mode": want, "switched": True}
    except Exception as err:
        log.error(f"Failed to apply view settings: {err}")
        await capture_failure(page, "apply_view_settings", log)
        return {"ok": False, "error": str(err)}


async def ensure_batch_view(log) -> dict:
    """Every scan needs batch view (rows carry the prompt/toolbar; the flat
    grid does not). Switches when needed; a failure is a hard error - callers
    must refuse to scan rather than return partial rows."""
    if not current_page():
        return {"ok": False, "error": "Browser not active."}
    try:
        det = await current_page().evaluate(js("detect_view_mode"))
        mode = det.get("mode") if isinstance(det, dict) else None
        if mode == "batch":
            return {"ok": True, "switched": False, "mode": mode}
        if mode == "no-list":
            return {"ok": True, "switched": False, "mode": mode}  # empty project / not a grid: nothing to switch
        log("info", f"Project view is '{mode}' - switching to batch (the scanner requires batch view).")
        res = await apply_view_settings({"viewMode": "batch"}, log)
        if not res.get("ok"):
            return {"ok": False, "switched": False, "mode": mode,
                    "error": f"Could not switch Flow to batch view: {res.get('error')}"}
        return {"ok": True, "switched": True, "mode": "batch"}
    except Exception as err:
        return {"ok": False, "error": f"Could not switch Flow to batch view: {err}"}
