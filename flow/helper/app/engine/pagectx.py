"""Which browser tab an engine function should drive.

FlowPilot runs TWO tabs in one logged-in Chrome:
  * the GENERATION tab (STATE.active_page) — settings, prompt, Generate,
    uploads, reference attach, and the generation tracker's reads;
  * the SCAN tab (STATE.scan_page) — project lists, project scans, gallery
    sweeps, archive/gallery-sync, thumbnails.

Engine functions never pick a tab themselves: they call `current_page()`,
which returns the tab installed by the caller through `use_page(...)` (a
contextvar, so it is safe across concurrent asyncio tasks) and falls back to
the generation tab. Scans wrap themselves in `scan_scope()` (see
app/services/scanner.py); everything else keeps working on the generation tab
exactly as before.
"""
from __future__ import annotations

import contextvars
from contextlib import contextmanager

from app.engine.state import STATE

_page_var: contextvars.ContextVar = contextvars.ContextVar("flowpilot_page", default=None)


def current_page():
    """The tab the current task should drive (scan tab inside scan_scope,
    otherwise the generation tab)."""
    page = _page_var.get()
    if page is not None:
        try:
            if page.is_closed():
                return STATE.active_page
        except Exception:
            return STATE.active_page
        return page
    return STATE.active_page


@contextmanager
def use_page(page):
    """Install `page` as the current tab for the enclosed block."""
    token = _page_var.set(page)
    try:
        yield page
    finally:
        _page_var.reset(token)
