"""Flow's current page state: prompt box, Generate button, settings (mode,
sub-mode, model, ratio, duration, quantity), attached frames/ingredients.
A passive read of the collapsed settings summary, or a full read with the
settings panel open (`get_flow_state(log, True)`).
"""
from app.engine.browser import refresh_active_page
from app.engine.js_assets import js
from app.engine.state import STATE
from app.engine.pagectx import current_page


async def get_flow_state(log, force_open_dropdown: bool = False) -> dict:
    await refresh_active_page(log)
    if not current_page():
        return {"ok": False, "error": "Browser not active. Launch it first."}

    try:
        info = await current_page().evaluate(
            js("flow_state_scan"),
            {
                "shouldOpenDropdown": force_open_dropdown,
                "cachedSettings": STATE.last_scanned_state,
                "activeManifestClips": STATE.active_manifest_clips,
            },
        )

        if info and force_open_dropdown:
            # Synchronize in-memory cache
            STATE.last_scanned_state = {
                "mode": info["mode"],
                "subMode": info["subMode"],
                "activeModel": info["activeModel"],
                "aspectRatio": info["aspectRatio"],
                "quantity": info["quantity"],
                "seconds": info["seconds"],
            }

        return {"ok": True, "state": info}
    except Exception as err:
        log("error", f"Failed to get flow state: {err}")
        return {"ok": False, "error": str(err)}
