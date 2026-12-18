"""Human-like interaction helpers: short random delays, a real pointer move and
click on an element (Angular Material ignores synthetic clicks on some
triggers), and failure screenshots into debug/screenshots.
"""
import asyncio
import random
import re
import time
from contextvars import ContextVar

from app.config import CFG


# Helpers for human-like delays
async def random_delay(min_ms: int = 800, max_ms: int = 2000) -> None:
    ms = int(random.random() * (max_ms - min_ms)) + min_ms
    await asyncio.sleep(ms / 1000)


# Smooth human-like mouse movement
async def human_move_and_click(page, element, log) -> None:
    try:
        box = await element.bounding_box()
        if not box:
            log("warn", "Element bounding box not found, executing direct click")
            await element.click()
            return

        target_x = box["x"] + box["width"] / 2
        target_y = box["y"] + box["height"] / 2

        # Smooth movement steps
        steps = 8 + int(random.random() * 5)
        start_x = int(random.random() * 200)
        start_y = int(random.random() * 200)

        for i in range(1, steps + 1):
            current_x = start_x + (target_x - start_x) * (i / steps)
            current_y = start_y + (target_y - start_y) * (i / steps)
            await page.mouse.move(current_x, current_y)
            # Small sleep between movements
            await asyncio.sleep((10 + random.random() * 15) / 1000)

        # Hover
        await page.mouse.move(target_x, target_y)
        await asyncio.sleep((100 + random.random() * 100) / 1000)

        # Natural click duration
        await page.mouse.down()
        await asyncio.sleep((60 + random.random() * 50) / 1000)
        await page.mouse.up()
    except Exception as err:
        log("error", f"Failed in humanMoveAndClick: {err}")
        # Native click fallback
        await element.click()


def prune_screenshots(max_age_days: int = 30, max_files: int = 1000) -> int:
    """Keep debug/screenshots bounded: drop files older than max_age_days and the
    oldest beyond max_files. Returns the number removed."""
    import time as _t
    from app.config import CFG
    d = CFG.debug_screenshots_path
    if not d.is_dir():
        return 0
    files = sorted(d.glob("*.png"), key=lambda p: p.stat().st_mtime)
    cutoff = _t.time() - max_age_days * 86400
    removed = 0
    for i, p in enumerate(files):
        if p.stat().st_mtime < cutoff or len(files) - i > max_files:
            try:
                p.unlink()
                removed += 1
            except OSError:
                pass
    return removed


# ------------------------------------------------------------ failure screenshots
# Every failure that involves the browser comes back with a screenshot of the
# page at that moment (`screenshot: {url, path, tab, label, takenAt}`), so an
# error like "the media picker did not open" can be judged by looking at Flow.
# capture_failure() records each shot in a per-request holder (a context
# variable the HTTP middleware / a job sets up, shared with the tasks it
# starts); the middleware attaches the latest one to the failed response.
_SHOTS: ContextVar[list | None] = ContextVar("flowpilot_failure_shots", default=None)
_RECENT: dict = {}            # tab -> (monotonic time, shot) for reuse within a second or two


def collect_failure_shots() -> list:
    """Collect the failure screenshots taken from now on in this task (and the
    tasks it starts). Returns the list they are appended to."""
    holder: list = []
    _SHOTS.set(holder)
    return holder


def failure_shots() -> list:
    return list(_SHOTS.get() or [])


def _tab_of(page) -> str:
    from app.engine.state import STATE
    if page is not None and page is STATE.scan_page:
        return "scan"
    return "gen"


async def capture_failure(page, action_name: str, log, *, reuse_s: float = 0.0) -> dict | None:
    """Screenshot `page` into debug/screenshots and record it for the current
    request / job. Returns {url, path, file, tab, label, takenAt} or None.
    `reuse_s`: hand back a shot of the same tab taken that recently instead of
    taking another (fallback captures for back-to-back failures)."""
    if page is None:
        return None
    tab = _tab_of(page)
    try:
        info = None
        if reuse_s:
            t, shot = _RECENT.get(tab, (0.0, None))
            if shot and time.monotonic() - t <= reuse_s:
                info = shot
        if info is None:
            debug_dir = CFG.debug_screenshots_path
            debug_dir.mkdir(parents=True, exist_ok=True)
            safe = re.sub(r"[^A-Za-z0-9_.-]+", "_", action_name)[:60] or "failure"
            filename = f"fail_{safe}_{int(time.time() * 1000)}.png"
            filepath = debug_dir / filename
            await page.screenshot(path=str(filepath), full_page=False, timeout=8000)
            from app.logger import iso_now_z
            info = {"url": f"/debug/screenshots/{filename}", "path": str(filepath), "file": filename,
                    "tab": tab, "label": action_name, "takenAt": iso_now_z()}
            _RECENT[tab] = (time.monotonic(), info)
            log("info", f"Screenshot of the failure: /debug/screenshots/{filename}")
        holder = _SHOTS.get()
        if holder is not None and info not in holder:
            holder.append(info)
        return info
    except Exception as err:
        log("warn", f"Could not take a failure screenshot: {err}")
        return None
