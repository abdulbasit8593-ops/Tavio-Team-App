"""Google Flow project management: list / create / rename / delete.

These operate on the Flow home (…/fx/tools/flow), where projects are listed as
cards (3 per row, virtualized). Each op navigates home first, so calling one
while a generation is being tracked will pull the view off the project grid —
run project ops when you are not mid-generation.
"""
from __future__ import annotations

import asyncio
import re

from app.config import CFG
from app.engine.human import capture_failure, human_move_and_click, random_delay
from app.engine.js_assets import js
from app.engine.location import classify_location
from app.engine.state import STATE
from app.engine.pagectx import current_page

FLOW_HOME = "https://flow.google.com"
_DATE_LABEL = re.compile(
    r"^([A-Z][a-z]{2}\s+\d{1,2},|"          # "Aug 03,"
    r"\d{1,2}\s+de\s+[a-z]{3}\.,|"          # "30 de jul.,"
    r"\d{1,2}/\d{1,2}/\d{2,4})",            # "8/3/26"
)


def _is_default_name(label: str | None) -> bool:
    return bool(label) and bool(_DATE_LABEL.match(label.strip()))


async def _go_home(log) -> bool:
    """Go to the projects home — and make sure the list is FRESH. The scan tab
    stays parked on the home between operations, and Flow's home does not
    refresh itself: a project created seconds ago would be missing (so a delete
    or an incremental sync would not see it). Already home → reload."""
    page = current_page()
    if not page:
        return False
    from app.services.flow_rpc import wait_upscales_done
    await wait_upscales_done(page, log)
    if "/project/" in (page.url or "") or page.url.rstrip("/") != FLOW_HOME:
        log("info", "Navigating to the Google Flow projects home...")
        await page.goto(FLOW_HOME, wait_until="domcontentloaded")
    else:
        await page.reload(wait_until="domcontentloaded")
    from app.engine.health import wait_page_healthy
    await wait_page_healthy(log, url=FLOW_HOME, timeout_s=20, page=page)
    await random_delay(400, 800)
    return True


async def ensure_home(log) -> dict:
    """Guarantee the active tab is on the projects home (…/fx/tools/flow) before
    a project-list operation. Caller holds the engine lock."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active — launch it first."}
    await _go_home(log)
    return {"ok": True}


async def ensure_in_project(project_id: str | None, log) -> dict:
    """Guarantee the current tab is INSIDE a rendered Flow project before an
    in-project operation (project scan / gallery scan / gallery-sync).

    Navigation and recovery live in app/engine/navigate.py: a cold deep-link
    that hangs on "Loading…" or crashes to "Something went wrong." is retried,
    then re-tried by clicking the project's card on the home page. Batch view is
    forced once inside (the scanner only reads batch view).

    Returns {ok, projectId} or {ok:False, error}.
    """
    from app.engine.navigate import open_project_page

    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active — launch it first."}

    target = (project_id or "").strip() or None
    if not target:
        target = classify_location(page.url).get("projectId")
    if not target:
        return {"ok": False, "error": (
            "Not inside a project. Pass a projectId, or open a project first "
            "(POST /api/open-project)."
        )}

    res = await open_project_page(target, log, page=page)
    if not res.get("ok"):
        return {"ok": False, "error": res.get("error", "could not open the project")}

    from app.engine.settings import ensure_batch_view
    bv = await ensure_batch_view(log)
    if not bv.get("ok"):
        log("warn", f"Inside project {res['projectId'][:8]} but could not switch it to batch view: {bv.get('error')}")
    return {"ok": True, "projectId": res["projectId"], "method": res.get("method"), "batchView": bv}


async def list_projects(log) -> dict:
    """Every project in the account (scroll-swept, since the list virtualizes)."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        await _go_home(log)

        merged: dict[str, dict] = {}
        order: list[str] = []

        start = await page.evaluate(js("grid_scroll_state"))
        if not start.get("found"):
            # Home rendered but no list — genuinely no projects yet.
            scan = await page.evaluate(js("scan_projects"))
            return {"ok": True, "projects": scan.get("projects", [])}

        original_top = start.get("scrollTop") or 0
        await page.evaluate(js("grid_scroll_to"), 0)
        await random_delay(300, 500)

        # The projects list LAZY-LOADS as you scroll: reaching the apparent
        # bottom does not mean the list is complete — more cards (and taller
        # scrollHeight) arrive a moment later. So don't stop at the first
        # bottom; stop only after several passes bring no new project AND the
        # scroll height stops growing.
        # The count of KNOWN projects is the most reliable progress signal for an
        # infinite-scroll list. Stop only after several patient passes at the
        # bottom bring no new project AND no taller scrollHeight — nudging the
        # scroll each time to give the lazy loader a chance to fetch more.
        stable = 0
        last_height = 0
        for _ in range(400):
            scan = await page.evaluate(js("scan_projects"))
            added = 0
            for p in scan.get("projects", []):
                pid = p.get("projectId")
                if pid and pid not in merged:
                    merged[pid] = p
                    order.append(pid)
                    added += 1

            pos = await page.evaluate(js("grid_scroll_state"))
            top = pos.get("scrollTop") or 0
            ch = pos.get("clientHeight") or 0
            sh = pos.get("scrollHeight") or 0

            at_bottom = ch > 0 and top + ch >= sh - 4
            grew = sh > last_height + 4
            last_height = max(last_height, sh)

            if added == 0 and at_bottom and not grew:
                stable += 1
                if stable >= 4:
                    break
                # Jiggle to trigger the lazy loader: bounce up, then slam back
                # to the bottom, and wait long enough for a fetch to land.
                await page.evaluate(js("grid_scroll_to"), max(0, top - 400))
                await random_delay(300, 500)
                await page.evaluate(js("grid_scroll_to"), sh)
                await random_delay(900, 1300)
                continue
            stable = 0

            await page.evaluate(js("grid_scroll_to"), top + max(240, int(ch * 0.7)))
            await random_delay(350, 550)

        await page.evaluate(js("grid_scroll_to"), original_top)

        projects = [merged[pid] for pid in order]
        for p in projects:
            p["isNamed"] = not _is_default_name(p.get("name"))
            # A same-origin proxy URL the dashboard can drop straight into <img>.
            if p.get("thumbnail"):
                p["thumbnailUrl"] = f"/api/media-image?name={p['thumbnail']}&thumbnail=true"
        log("success", f"Found {len(projects)} project(s) in this account.")
        return {"ok": True, "projects": projects}
    except Exception as err:
        log("error", f"Failed in listProjects: {err}")
        await capture_failure(page, "list_projects", log)
        return {"ok": False, "error": str(err)}


async def list_new_projects(log, known_ids: set[str], barren_stop: int = 3) -> dict:
    """Incremental project scan — read only what's NEW.

    The Flow home lists projects newest-first, so new projects cluster at the
    top. This scans from the top downward and STOPS once several consecutive
    scroll steps turn up no unknown project (we've scrolled past the new ones
    into all-known territory), instead of sweeping the entire (possibly huge)
    list every time. On a first-ever sync (empty `known_ids`) nothing is known,
    so it naturally scans everything.

    Returns {ok, new:[…], seen:[…]} — `new` = projects not in `known_ids`,
    `seen` = every project this partial scan actually looked at (for a
    delete-safe reconcile). Does NOT decide deletions (it never sees the tail).
    """
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        await _go_home(log)

        seen: dict[str, dict] = {}
        order: list[str] = []
        new_ids: list[str] = []

        # The home list can still be rendering right after a launch/navigation —
        # wait for the project list before deciding there's nothing to scan.
        start = await page.evaluate(js("grid_scroll_state"))
        for _ in range(6):
            if start.get("found"):
                break
            await random_delay(500, 800)
            start = await page.evaluate(js("grid_scroll_state"))
        if not start.get("found"):
            scan = await page.evaluate(js("scan_projects"))
            projs = scan.get("projects", [])
            if not projs:
                return {"ok": False, "error": "Projects list did not render (not on the Flow home?)."}
            return {"ok": True, "new": [p for p in projs if p.get("projectId") not in known_ids],
                    "seen": projs}

        original_top = start.get("scrollTop") or 0
        await page.evaluate(js("grid_scroll_to"), 0)
        await random_delay(300, 500)

        barren = 0        # consecutive steps that added no UNKNOWN project
        last_height = 0
        for _ in range(400):
            scan = await page.evaluate(js("scan_projects"))
            added_unknown = 0
            for p in scan.get("projects", []):
                pid = p.get("projectId")
                if not pid or pid in seen:
                    continue
                seen[pid] = p
                order.append(pid)
                if pid not in known_ids:
                    new_ids.append(pid)
                    added_unknown += 1

            pos = await page.evaluate(js("grid_scroll_state"))
            top = pos.get("scrollTop") or 0
            ch = pos.get("clientHeight") or 0
            sh = pos.get("scrollHeight") or 0
            at_bottom = ch > 0 and top + ch >= sh - 4
            grew = sh > last_height + 4
            last_height = max(last_height, sh)

            if added_unknown == 0:
                barren += 1
                # Past the fresh projects into all-known territory → stop early.
                # (Unless we haven't scrolled anywhere yet and the list is still
                #  lazy-loading — keep nudging until the bottom stops growing.)
                if barren >= barren_stop and not grew:
                    break
                if at_bottom and not grew:
                    # jiggle to let the lazy loader fetch more before giving up
                    await page.evaluate(js("grid_scroll_to"), max(0, top - 400))
                    await random_delay(300, 500)
                    await page.evaluate(js("grid_scroll_to"), sh)
                    await random_delay(800, 1200)
                    pos2 = await page.evaluate(js("grid_scroll_state"))
                    if (pos2.get("scrollHeight") or 0) <= sh + 4:
                        break
            else:
                barren = 0

            if at_bottom and not grew:
                break
            await page.evaluate(js("grid_scroll_to"), top + max(240, int(ch * 0.7)))
            await random_delay(350, 550)

        await page.evaluate(js("grid_scroll_to"), original_top)

        def _dress(p: dict) -> dict:
            p["isNamed"] = not _is_default_name(p.get("name"))
            if p.get("thumbnail"):
                p["thumbnailUrl"] = f"/api/media-image?name={p['thumbnail']}&thumbnail=true"
            return p

        seen_list = [_dress(seen[pid]) for pid in order]
        new_list = [seen[pid] for pid in new_ids]
        log("success", f"Incremental scan: {len(new_list)} new project(s) "
                       f"(looked at {len(seen_list)} from the top).")
        return {"ok": True, "new": new_list, "seen": seen_list}
    except Exception as err:
        log("error", f"Failed in list_new_projects: {err}")
        await capture_failure(page, "list_new_projects", log)
        return {"ok": False, "error": str(err)}


async def create_project(log) -> dict:
    """Click 'New project' and return the new project's id/url (Flow navigates
    straight into it)."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        await _go_home(log)
        handle = await page.evaluate_handle(js("find_new_project_button"))
        button = handle.as_element()
        if not button:
            return {"ok": False, "error": "'New project' button not found on the Flow home."}

        log("info", "Creating a new project...")
        await human_move_and_click(page, button, log)

        # Flow navigates into the fresh project.
        try:
            await page.wait_for_url("**/project/**", timeout=15000)
        except Exception:
            await random_delay(1500, 2500)
        url = page.url
        m = re.search(r"/project/([a-zA-Z0-9-]+)", url or "")
        if not m:
            await capture_failure(page, "create_project", log)
            return {"ok": False, "error": f"Project creation did not open a project (now at {url})."}
        from app.engine.health import ensure_editor
        ready = await ensure_editor(page, log)
        if not ready.get("ok"):
            log("warn", f"Created project {m.group(1)}, but its page has not finished loading: {ready.get('error')}")
        log("success", f"Created project {m.group(1)}.")
        return {"ok": True, "projectId": m.group(1), "url": url, "ready": bool(ready.get("ok"))}
    except Exception as err:
        log("error", f"Failed in createProject: {err}")
        await capture_failure(page, "create_project", log)
        return {"ok": False, "error": str(err)}


async def rename_project(project_id: str, new_name: str, log) -> dict:
    """Rename a project: hover its card, click edit, retype, Enter."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        await _go_home(log)
        # Make sure the card is rendered (it may be far down the list).
        await _scroll_to_project(page, project_id, log)

        # Hover the card's link BEFORE looking for the edit/delete buttons: the
        # per-card footer (which holds those buttons) can still be a beat behind
        # the thumbnail link right after navigation/creation, and a real hover
        # plus a short settle delay gives it time to finish rendering.
        link = await _locate_project_link(page, project_id, log)
        if not link:
            return {"ok": False, "error": f"Project {project_id} is not on screen (scroll the home list first)."}
        await link.scroll_into_view_if_needed(timeout=3000)
        await link.hover(timeout=3000)
        await random_delay(400, 700)

        handle = await page.evaluate_handle(js("find_project_button"), {"projectId": project_id, "which": "edit"})
        button = handle.as_element()
        if not button:
            return {"ok": False, "error": f"Edit button for project {project_id} not found."}

        await button.scroll_into_view_if_needed()
        # Hover the CARD so the edit button reveals, then click it.
        card = await button.evaluate_handle("b => b.closest('div')")
        card_el = card.as_element()
        if card_el:
            await card_el.hover()
            await random_delay(150, 300)
        await human_move_and_click(page, button, log)
        await random_delay(400, 700)

        # An input takes focus with the current name; replace it.
        await page.keyboard.press("Control+a")
        await page.keyboard.press("Backspace")
        await page.keyboard.type(new_name, delay=25)
        await random_delay(150, 300)
        await page.keyboard.press("Enter")
        await random_delay(700, 1100)

        # Verify it stuck.
        scan = await page.evaluate(js("scan_projects"))
        proj = next((p for p in scan.get("projects", []) if p.get("projectId") == project_id), None)
        actual = proj.get("name") if proj else None
        ok = actual is not None and new_name.strip() in (actual or "")
        if not ok:
            log("warn", f"Rename verification: expected '{new_name}', grid shows '{actual}'.")
        log("success", f"Renamed project {project_id} to '{new_name}'.")
        return {"ok": True, "projectId": project_id, "name": actual or new_name, "verified": ok}
    except Exception as err:
        log("error", f"Failed in renameProject: {err}")
        await capture_failure(page, "rename_project", log)
        return {"ok": False, "error": str(err)}


async def delete_project(project_id: str, log) -> dict:
    """Delete a project: hover its card, click delete, confirm in the dialog."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        await _go_home(log)
        await _scroll_to_project(page, project_id, log)

        # Hover the card's link BEFORE looking for the edit/delete buttons: the
        # per-card footer (which holds those buttons) can still be a beat behind
        # the thumbnail link right after navigation/creation, and a real hover
        # plus a short settle delay gives it time to finish rendering.
        link = await _locate_project_link(page, project_id, log)
        if not link:
            return {"ok": False, "error": f"Project {project_id} is not on screen (scroll the home list first)."}
        await link.scroll_into_view_if_needed(timeout=3000)
        await link.hover(timeout=3000)
        await random_delay(400, 700)

        handle = await page.evaluate_handle(js("find_project_button"), {"projectId": project_id, "which": "delete"})
        button = handle.as_element()
        if not button:
            return {"ok": False, "error": f"Delete button for project {project_id} not found."}

        await button.scroll_into_view_if_needed()
        card = await button.evaluate_handle("b => b.closest('div')")
        card_el = card.as_element()
        if card_el:
            await card_el.hover()
            await random_delay(150, 300)
        await human_move_and_click(page, button, log)
        await random_delay(500, 900)  # confirmation dialog animates in

        confirm_handle = await page.evaluate_handle(js("find_delete_confirm"))
        confirm = confirm_handle.as_element()
        if not confirm:
            await capture_failure(page, "delete_project", log)
            return {"ok": False, "error": "Delete confirmation dialog did not appear."}
        await human_move_and_click(page, confirm, log)
        await random_delay(1200, 1800)

        # Verify it is gone.
        scan = await page.evaluate(js("scan_projects"))
        still = any(p.get("projectId") == project_id for p in scan.get("projects", []))
        if still:
            log("warn", f"Project {project_id} still appears after delete (may need a rescan).")
        log("success", f"Deleted project {project_id}.")
        return {"ok": True, "projectId": project_id, "verified": not still}
    except Exception as err:
        log("error", f"Failed in deleteProject: {err}")
        await capture_failure(page, "delete_project", log)
        return {"ok": False, "error": str(err)}


async def _scroll_to_project(page, project_id: str, log, max_steps: int = 60) -> bool:
    """Scroll the home list until the given project's card is rendered."""
    try:
        start = await page.evaluate(js("grid_scroll_state"))
        if not start.get("found"):
            return False
        await page.evaluate(js("grid_scroll_to"), 0)
        await random_delay(250, 400)
        for _ in range(max_steps):
            scan = await page.evaluate(js("scan_projects"))
            if any(p.get("projectId") == project_id for p in scan.get("projects", [])):
                return True
            pos = await page.evaluate(js("grid_scroll_state"))
            top = pos.get("scrollTop") or 0
            ch = pos.get("clientHeight") or 0
            sh = pos.get("scrollHeight") or 0
            if ch <= 0 or top + ch >= sh - 4:
                break
            await page.evaluate(js("grid_scroll_to"), top + max(240, int(ch * 0.7)))
            await random_delay(250, 400)
        return False
    except Exception:
        return False


async def _locate_project_link(page, project_id: str, log, max_attempts: int = 6):
    """Return the project's `<a href="/project/<id>">` element handle, or None.

    A project the caller just created (or the caller is otherwise not yet
    scrolled to) can be missing from the DOM for a beat: the virtualized grid
    needs a moment to settle after a reload before it renders the target
    card. So don't give up on the first pass — wait and rescan in place a
    few times first (a plain rescan/rescroll, no reload — reloading this
    heavy SPA repeatedly makes its virtualized grid settle SLOWER, not
    faster, because each reload restarts the fetch/hydrate cycle before the
    previous one finished), and only fall back to a full reload if the
    project still hasn't turned up after a few quiet attempts.
    """
    for attempt in range(max_attempts):
        link_handle = await page.evaluate_handle(
            "(pid) => document.querySelector('a[href*=\"/project/' + pid + '\"]')", project_id
        )
        link = link_handle.as_element()
        if link:
            return link
        if attempt == max_attempts - 1:
            break
        log("info", f"Project {project_id} not yet on the home list (attempt {attempt + 1}/{max_attempts}); "
                    "rescanning...")
        await random_delay(1200, 2000)
        found = await _scroll_to_project(page, project_id, log)
        if not found and attempt >= 2:
            # Still stuck after a few quiet attempts — try a reload as a
            # last resort (e.g. the tab's SPA state is genuinely wedged).
            await _go_home(log)
            await _scroll_to_project(page, project_id, log)
    return None
