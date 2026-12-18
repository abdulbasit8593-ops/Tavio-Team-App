"""scan_scope() — run a block on the dedicated SCAN tab, under the scan lock.

    async with scan_scope(LOG) as page:
        await ensure_in_project(project_id, LOG)   # navigates the SCAN tab
        result = await scan_project(LOG)          # reads the SCAN tab

Inside the block every engine function that calls `current_page()` drives the
scan tab. The generation tab (and engine_lock) is untouched, so a 60-second
project sweep no longer delays a generation, and — the bug this fixes — a
project sync can never navigate the user's generation tab back to the home
page. The scan tab is brought to the front for the duration (Chrome pauses
requestAnimationFrame in hidden tabs, which stalls Flow's virtualized grid
while scrolling) and the generation tab is re-fronted afterwards.
"""
from __future__ import annotations

from contextlib import asynccontextmanager

from app.engine.browser import get_scan_page
from app.engine.pagectx import use_page
from app.engine.state import STATE
from app.services.locks import scan_lock


class ScanTabUnavailable(RuntimeError):
    pass


@asynccontextmanager
async def scan_scope(log=lambda *_: None):
    async with scan_lock:
        page = await get_scan_page(log)
        if page is None:
            raise ScanTabUnavailable("Browser not active — launch it first.")
        try:
            await page.bring_to_front()
        except Exception:
            pass
        try:
            with use_page(page):
                yield page
        finally:
            gen = STATE.active_page
            if gen is not None:
                try:
                    await gen.bring_to_front()
                except Exception:
                    pass


def current_project_id() -> str | None:
    """The project open in the GENERATION tab (the one the user is working in).
    Scan routes default to it, then navigate the SCAN tab there."""
    from app.engine.location import classify_location

    page = STATE.active_page
    return classify_location(page.url if page else None).get("projectId")
