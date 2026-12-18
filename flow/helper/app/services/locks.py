"""Single-flight access per browser tab.

Two asyncio.Locks, one per tab (a Playwright page must never receive
concurrent evaluates/clicks):

  engine_lock — the GENERATION tab: settings, prompt, Generate, uploads,
                reference attach, generation-tracker reads.
  scan_lock   — the SCAN tab: project lists/sync, project scans, gallery
                sweeps, archive/gallery-sync, thumbnails.

Because scans have their own tab + lock, a long project sweep no longer
blocks a generation (and vice versa), and a scan can never navigate the tab
the user is generating in.

One more lock spans a whole submission:

  submit_lock — settings -> references -> prompt -> Generate for ONE
                generation. The browser has one settings panel and one prompt
                box, so two submissions preparing at once would mix their
                settings. Held across several engine_lock sections.

Locks are acquired ONLY at service boundaries (route handlers, job steps,
loops). Engine functions must NEVER acquire them — internal composition
(set_settings -> get_flow_state, scan_project -> ensure_batch_view) would
deadlock.
"""
import asyncio


class PageLock:
    """2026-10-24 rebuild: an engine/submit lock per TAB. The tab is the one the task installed with
    pagectx.use_page (a project lane), else the generation tab - so two project tabs prepare and submit side by side,
    while each tab still takes one thing at a time. Same interface as asyncio.Lock (acquire, release, locked,
    async with); a task never switches tab between acquire and release."""

    def __init__(self, name: str) -> None:
        self.name = name
        self._locks: dict = {}

    def _lock(self) -> asyncio.Lock:
        from app.engine.pagectx import _page_var
        from app.engine.state import STATE
        page = _page_var.get() or STATE.active_page
        key = id(page) if page is not None else 0
        lock = self._locks.get(key)
        if lock is None:
            lock = self._locks[key] = asyncio.Lock()
        return lock

    async def acquire(self) -> bool:
        return await self._lock().acquire()

    def release(self) -> None:
        self._lock().release()

    def locked(self) -> bool:
        return self._lock().locked()

    async def __aenter__(self):
        await self.acquire()
        return self

    async def __aexit__(self, *exc) -> None:
        self.release()


engine_lock = PageLock("engine")
scan_lock = asyncio.Lock()
submit_lock = PageLock("submit")
