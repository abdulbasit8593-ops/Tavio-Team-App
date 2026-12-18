"""Page health: is the Flow page we just navigated to actually usable?

Flow is a heavy SPA. After a navigation it can sit on a "Loading…" splash for
several seconds, and it sometimes crashes to a full-screen "Something went
wrong. / Back to projects" page. A fixed sleep after `goto` is therefore not
enough: clicks fired into a loading/crashed page fail with confusing errors
("Settings button not found"). Every "make sure we are on page X" path waits
for `ok` here and RECOVERS from `error` by reloading / re-navigating.
"""
from __future__ import annotations

import asyncio

from app.engine.js_assets import js
from app.engine.pagectx import current_page


async def page_health(page=None) -> dict:
    """{state: ok|loading|error|unknown, detail} for the given (or current) page."""
    page = page or current_page()
    if not page:
        return {"state": "closed", "detail": "no page"}
    try:
        res = await page.evaluate(js("page_health"))
        return res if isinstance(res, dict) else {"state": "unknown", "detail": str(res)}
    except Exception as err:
        return {"state": "unknown", "detail": str(err)[:120]}


async def wait_page_healthy(log, url: str | None = None, timeout_s: float = 40.0,
                            recoveries: int = 3, page=None,
                            stuck_loading_s: float = 12.0) -> dict:
    """Wait until the page reports `ok`. Recovers from BOTH failure modes:
      * "Something went wrong." crash page  → reload / re-navigate immediately;
      * a splash that stays "Loading…" for `stuck_loading_s` → reload as well
        (Flow sometimes never finishes without a nudge).
    Up to `recoveries` reloads. Returns the final health dict; callers treat
    anything but `ok` as failure."""
    import time as _t
    page = page or current_page()
    if not page:
        return {"state": "closed", "detail": "no page"}
    loop = asyncio.get_event_loop()
    deadline = loop.time() + timeout_s
    used = 0
    loading_since = None
    last = {"state": "unknown", "detail": ""}

    async def _recover(reason: str):
        nonlocal used, loading_since
        used += 1
        log("warn", f"Flow page {reason} — reloading (attempt {used}/{recoveries})…")
        try:
            from app.services.flow_rpc import wait_upscales_done
            await wait_upscales_done(page, log, timeout_s=60)
            if url:
                await page.goto(url, wait_until="domcontentloaded")
            else:
                await page.reload(wait_until="domcontentloaded")
        except Exception as err:
            log("warn", f"Recovery navigation failed: {err}")
        loading_since = None
        await asyncio.sleep(2.0)

    while loop.time() < deadline:
        last = await page_health(page)
        st = last.get("state")
        if st == "ok":
            return last
        if st == "error":
            if used >= recoveries:
                break
            await _recover(f"crashed ('{last.get('detail')}')")
            continue
        if st == "auth":
            # Only a human can fix this; retrying is pointless.
            return last
        if st in ("loading", "unknown"):
            now = loop.time()
            if loading_since is None:
                loading_since = now
            elif now - loading_since >= stuck_loading_s and used < recoveries:
                await _recover(f"stuck ({st}: {str(last.get('detail'))[:40]})")
                continue
        else:
            loading_since = None
        await asyncio.sleep(0.7)
    return last


_HAS_PROMPT_BOX = "() => !!document.querySelector('flow-prompt-box')"


async def ensure_editor(page, log, timeout_s: float = 35.0) -> dict:
    """Inside a project, wait for Flow's prompt box: a project that was just
    created or opened can still show its "Loading..." splash (or crash), and a
    click into it would fail with a confusing error. A stuck or crashed page
    is reloaded (wait_page_healthy). Returns {ok} or {ok: False, error}."""
    if page is None:
        return {"ok": False, "error": "Browser not active - launch it first (POST /api/launch)."}
    try:
        if await page.evaluate(_HAS_PROMPT_BOX):
            return {"ok": True}
    except Exception:
        pass
    if "/project/" not in (page.url or ""):
        return {"ok": False, "error": "Not inside a Flow project - open one first (POST /api/open-project)."}
    log("info", "Flow's project page is still loading - waiting for its prompt box...")
    health = await wait_page_healthy(log, page=page, timeout_s=timeout_s)
    for _ in range(20):                       # the prompt box renders right after
        try:
            if await page.evaluate(_HAS_PROMPT_BOX):
                return {"ok": True}
        except Exception:
            pass
        await asyncio.sleep(0.5)
    return {"ok": False, "error": f"Flow's project page did not finish loading "
                                  f"({health.get('state')}: {health.get('detail') or ''}).".replace(": )", ")")}
