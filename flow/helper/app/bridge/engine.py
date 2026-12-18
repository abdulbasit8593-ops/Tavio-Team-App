"""The engine's browser, when it is the user's own Chrome (config engine = "extension").

connect_browser()        what launch_browser() does with engine="extension": connect Playwright to the extension's
                         relay (connect_over_cdp, is_local=False so uploads travel as data, never as local paths), take
                         its one context, make sure a FlowPilot tab exists and shows Google Flow.
disconnect_browser()     what close_browser() does: Playwright lets go and the extension detaches from FlowPilot's tabs.
                         The user's Chrome and its tabs stay open.
on_extension_connected() the extension (re)connected: connect the engine again if it should run, then the warm-up.
"""
from __future__ import annotations

import asyncio
import secrets

from app.bridge.relay import LINK, NOT_CONNECTED, RELAY, BridgeError
from app.engine.state import STATE

RELAY_TOKEN = secrets.token_urlsafe(24)       # only this process's Playwright may use /ext/cdp
WAIT_FOR_EXTENSION_S = 8.0


def _is_flow(url: str) -> bool:
    u = url or ""
    return "flow.google.com" in u or "labs.google" in u


async def connect_browser(cfg, log) -> dict:
    """Returns {ok, error?, needs_human?}. Sets STATE.playwright / STATE.browser / STATE.context / STATE.active_page."""
    from playwright.async_api import async_playwright

    if not LINK.connected:
        log("info", "Waiting for the FlowPilot extension in Chrome...")
        if not await LINK.wait_connected(WAIT_FOR_EXTENSION_S):
            return {"ok": False, "error": NOT_CONNECTED,
                    "needs_human": "Open Google Chrome with the FlowPilot extension installed and switched on."}
    if STATE.context is not None:
        page = await ensure_flow_page(cfg, log)
        return {"ok": page is not None, "active": True}
    if STATE.playwright is None:
        STATE.playwright = await async_playwright().start()
    url = f"ws://127.0.0.1:{cfg.port}/ext/cdp?token={RELAY_TOKEN}"
    browser = await STATE.playwright.chromium.connect_over_cdp(url, timeout=60000, is_local=False)
    STATE.browser = browser

    def _gone(_b=None):
        if STATE.browser is browser:
            log("warn", "Lost the connection to Chrome through the FlowPilot extension.")
            STATE.browser = None
            STATE.context = None
            STATE.active_page = None
            STATE.scan_page = None
            STATE.project_pages.clear()

    browser.on("disconnected", _gone)
    STATE.context = browser.contexts[0] if browser.contexts else None
    if STATE.context is None:
        await browser.close()
        STATE.browser = None
        return {"ok": False, "error": "Chrome answered without a browser context."}
    log("success", f"Connected to your Chrome through the FlowPilot extension ({len(STATE.context.pages)} FlowPilot tab(s) open).")
    await _close_leftover_tabs(log)
    return {"ok": True, "context": STATE.context}


async def _close_leftover_tabs(log) -> None:
    """A new server knows none of the scan / lane tabs an earlier one opened, and would open new ones next to them:
    keep the best Flow tab (one inside a project first) and close FlowPilot's other windows. Only FlowPilot's own
    tabs are ever visible here, never the user's."""
    pages = [p for p in STATE.context.pages if not p.is_closed()]
    keep = next((p for p in pages if _is_flow(p.url) and "/project/" in p.url), None) \
        or next((p for p in pages if _is_flow(p.url)), None) or (pages[0] if pages else None)
    extra = [p for p in pages if p is not keep]
    for p in extra:
        try:
            await p.close()
        except Exception:
            pass
    if extra:
        log("info", f"Closed {len(extra)} FlowPilot window(s) left over from before; they open again when needed.")


async def ensure_flow_page(cfg, log):
    """The generation tab: an open FlowPilot tab (a Flow one first), or a new FlowPilot window on Google Flow."""
    ctx = STATE.context
    if ctx is None:
        return None
    pages = [p for p in ctx.pages if not p.is_closed()]
    page = next((p for p in pages if _is_flow(p.url) and "/project/" in p.url), None) \
        or next((p for p in pages if _is_flow(p.url)), None) or (pages[0] if pages else None)
    if page is None:
        page = await ctx.new_page()
    STATE.active_page = page
    if not _is_flow(page.url):
        target = getattr(cfg, "extensionTabUrl", None) or cfg.flowUrl
        log("info", f"Opening Google Flow in the FlowPilot window: {target}")
        await page.goto(target, wait_until="domcontentloaded")
    return page


async def disconnect_browser(log) -> dict:
    browser = STATE.browser
    STATE.browser = None
    STATE.context = None
    STATE.active_page = None
    STATE.scan_page = None
    STATE.project_pages.clear()
    if browser is not None:
        try:
            await browser.close()
        except Exception:
            pass
    try:
        await LINK.job("detachAll")
    except BridgeError:
        pass
    log("success", "Let go of Chrome (FlowPilot's tabs stay open; the extension stopped controlling them).")
    return {"ok": True}


async def on_extension_connected() -> None:
    from app.config import CFG
    from app.logger import LOG
    await asyncio.sleep(0.5)
    if not CFG.autoLaunchBrowser or STATE.context is not None:
        return
    try:
        from app.engine.browser import launch_browser
        r = await launch_browser(CFG, LOG)
        if not r.get("ok"):
            LOG.warn(f"Could not connect to Chrome through the extension: {r.get('error')}")
            return
    except Exception as err:
        LOG.warn(f"Could not connect to Chrome through the extension: {err}")
        return
    from app.services.warmup import warmup
    warmup.trigger("the FlowPilot extension connected")
    from app.ws import fire_status
    fire_status()


def status() -> dict:
    from app.config import CFG
    return {"app": "Tavio Flow helper", "engine": CFG.engine,
            "link": LINK.public(), "relay": RELAY.public(),
            "browser": {"connected": STATE.context is not None,
                        "pages": len(STATE.context.pages) if STATE.context is not None else 0,
                        "generationTab": (STATE.active_page.url if STATE.active_page is not None else None)}}
