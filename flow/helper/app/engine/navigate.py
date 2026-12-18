"""Getting INTO a Flow project reliably.

Google Flow's project editor does not always survive a cold deep-link load:
the page can hang on a black "Loading…" splash or crash to "Something went
wrong." Navigating from the projects HOME by clicking the project's card keeps
the single-page app alive and renders far more reliably.

`open_project_page()` therefore tries, in order:
  1. direct navigation to the project URL, waiting for a healthy page
     (with reloads on crash / stuck loading);
  2. fallback: go to the home, scroll the card into view, click it, wait again.

Every caller that must "be inside a project" uses this, so the recovery is the
same everywhere and the failure message is always specific.
"""
from __future__ import annotations

from app.engine.health import wait_page_healthy
from app.engine.human import random_delay
from app.engine.js_assets import js
from app.engine.location import classify_location
from app.engine.pagectx import current_page

FLOW_HOME = "https://flow.google.com"


def project_url(project_id: str) -> str:
    return f"{FLOW_HOME}/project/{project_id}"


async def open_project_page(project_id: str, log, page=None) -> dict:
    """Ensure `page` is showing a RENDERED editor for `project_id`.
    Returns {ok, health, method, projectId} — `method` is 'already' | 'direct'
    | 'via-home' so logs/tests can see which path worked."""
    page = page or current_page()
    if not page:
        return {"ok": False, "error": "Browser not active — launch it first."}

    url = project_url(project_id)
    loc = classify_location(page.url)

    # Already there and healthy? Nothing to do.
    if loc.get("projectId") == project_id:
        health = await wait_page_healthy(log, url=url, page=page, timeout_s=25)
        if health.get("state") == "ok":
            return {"ok": True, "health": health, "method": "already", "projectId": project_id}
    else:
        log("info", f"Navigating into project {project_id[:8]}…")
        try:
            from app.services.flow_rpc import wait_upscales_done
            await wait_upscales_done(page, log)
            await page.goto(url, wait_until="domcontentloaded")
        except Exception as err:
            log("warn", f"Direct navigation failed: {err}")
        health = await wait_page_healthy(log, url=url, page=page, timeout_s=35)
        if health.get("state") == "ok":
            return {"ok": True, "health": health, "method": "direct", "projectId": project_id}

    # Fallback: let the SPA do the navigation itself, from the home page.
    log("warn", "Direct project load did not render — retrying from the projects home (SPA navigation)…")
    try:
        await page.goto(FLOW_HOME, wait_until="domcontentloaded")
        home_health = await wait_page_healthy(log, url=FLOW_HOME, page=page, timeout_s=30)
        if home_health.get("state") != "ok":
            return {"ok": False, "health": home_health, "method": "via-home",
                    "error": f"The Flow home did not render either ({home_health.get('detail')}). "
                             "Google Flow may be down, or the session needs a manual re-login."}

        # Bring the card into view (the home list virtualizes), then click it.
        clicked = await page.evaluate(js("click_project_card"), {"projectId": project_id})
        if not clicked.get("ok"):
            from app.engine.projects import _scroll_to_project
            await _scroll_to_project(page, project_id, log)
            clicked = await page.evaluate(js("click_project_card"), {"projectId": project_id})
        if not clicked.get("ok"):
            return {"ok": False, "method": "via-home",
                    "error": f"Could not find project {project_id[:8]} on the Flow home "
                             "(it may have been deleted, or belongs to another account)."}

        await random_delay(1200, 1800)
        health = await wait_page_healthy(log, url=url, page=page, timeout_s=35)
        if health.get("state") == "ok":
            log("success", f"Project {project_id[:8]} opened via the home page.")
            return {"ok": True, "health": health, "method": "via-home", "projectId": project_id}
        return {"ok": False, "health": health, "method": "via-home",
                "error": f"Google Flow did not render project {project_id[:8]} "
                         f"({health.get('state')}: {health.get('detail')}) even after opening it "
                         "from the home page. Flow itself is having trouble — try again shortly, "
                         "or open the project by hand in the Chrome window."}
    except Exception as err:
        return {"ok": False, "method": "via-home", "error": str(err)}
