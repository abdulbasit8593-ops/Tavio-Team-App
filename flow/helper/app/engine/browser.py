"""Browser lifecycle and the generation tab.

launch_browser    start the persistent Chrome context (signed-in profile), attach
                  the Flow data-feed listener and the download handler, open Flow
close_browser     close it
refresh_active_page  the generation tab (re-found when Flow opened or closed tabs)
get_scan_page     the scan tab, opened on first use
"""
import asyncio
from pathlib import Path

from playwright.async_api import async_playwright

from app.engine.state import STATE


def _is_flow(url: str) -> bool:
    """Flow lives on flow.google.com since the 2026-09 rewrite; the old
    labs.google/fx/tools/flow URLs still redirect there."""
    u = url or ""
    return "flow.google.com" in u or "labs.google" in u


async def refresh_active_page(log=lambda *_: None):
    if not STATE.context:
        STATE.active_page = None
        return None

    try:
        # Inside a project lane (pagectx.use_page) the lane's own tab is the tab to drive (2026-10-24 rebuild).
        from app.engine.pagectx import _page_var
        lane = _page_var.get()
        if lane is not None and lane is not STATE.scan_page:
            try:
                if not lane.is_closed():
                    return lane
            except Exception:
                pass
        lanes = {id(p) for p in STATE.project_pages.values() if p is not STATE.active_page}
        # The dedicated SCAN tab and the lane tabs are never candidates for the generation tab.
        pages = [p for p in STATE.context.pages if p is not STATE.scan_page and id(p) not in lanes]
        if len(pages) == 0:
            STATE.active_page = None
            return None

        # 1. Prioritize Google Flow project editor pages (contains labs.google and /project/)
        target_page = next(
            (p for p in pages if _is_flow(p.url) and "/project/" in p.url),
            None,
        )

        # 2. Fallback to Google Flow dashboard or tools pages
        if not target_page:
            target_page = next(
                (
                    p
                    for p in pages
                    if _is_flow(p.url)
                    
                ),
                None,
            )

        # 3. Fallback to any page on labs.google (except 404)
        if not target_page:
            target_page = next(
                (
                    p
                    for p in pages
                    if _is_flow(p.url) and "/app/404" not in p.url
                ),
                None,
            )

        # 4. Fallback to the last page in the list
        if not target_page:
            target_page = pages[-1]

        if target_page and target_page is not STATE.active_page:
            try:
                await target_page.bring_to_front()
                log(
                    "info",
                    f"Auto-focused and switched active tab control to: {target_page.url[:80]}...",
                )
            except Exception:
                # Ignore
                pass

        STATE.active_page = target_page
        return STATE.active_page
    except Exception:
        return STATE.active_page


_LAUNCH_LOCK: asyncio.Lock | None = None


# Launch Persistent Context
async def launch_browser(cfg, log):
    """One launch at a time. 2026-10-22: the startup auto-launch (no lock) and the MCP queue's relaunch (engine lock)
    ran together; the second hit 'profile already in use', set STATE.context = None and orphaned the first Chrome, so
    every later launch failed on the locked profile and the queue paused."""
    global _LAUNCH_LOCK
    if _LAUNCH_LOCK is None:
        _LAUNCH_LOCK = asyncio.Lock()
    async with _LAUNCH_LOCK:
        return await _launch_browser(cfg, log)


async def _connect_extension(cfg, log):
    """engine = "extension" (FlowPilot-Extension, 2026-10-28): the user's own Chrome through the FlowPilot extension
    instead of a Chrome launched here. Same context/page objects afterwards, so the rest of the engine is unchanged.
    Browser downloads are not captured (they land in the user's own Downloads folder): FlowPilot fetches media through
    Flow's signed URLs and its upscale answers anyway. The exception is Flow's own download of a 2K / 4K picture
    FlowPilot asked for: the relay hands it over while the upscale holds the capture open, and it is taken here."""
    from app.bridge.engine import connect_browser, ensure_flow_page
    first = STATE.context is None
    try:
        r = await connect_browser(cfg, log)
    except Exception as err:
        log("error", f"Could not connect to Chrome through the FlowPilot extension: {err}")
        STATE.context = None
        STATE.active_page = None
        return {"ok": False, "error": str(err)}
    if not r.get("ok"):
        return {k: v for k, v in r.items() if k != "context"}
    if first:
        try:
            from app.services.flow_rpc import attach as attach_flow_data_feed
            attach_flow_data_feed(STATE.context)
        except Exception as err:
            log("warn", f"Could not attach the Flow data feed: {err}")
        if not getattr(STATE.context, "_flowpilot_upscale_files", False):
            from app.engine.batch_download import take_upscale_download

            def _catch(page):
                page.on("download", lambda d: asyncio.get_running_loop().create_task(take_upscale_download(d)))
            for _p in STATE.context.pages:
                _catch(_p)
            STATE.context.on("page", _catch)
            STATE.context._flowpilot_upscale_files = True
    try:
        page = await ensure_flow_page(cfg, log)
    except Exception as err:
        log("error", f"Could not open Google Flow in the FlowPilot window: {err}")
        return {"ok": False, "error": str(err)}
    if page is None:
        return {"ok": False, "error": "No FlowPilot tab could be opened."}
    if first:
        log("success", "Google Flow is open in the FlowPilot window of your Chrome.")
    return {"ok": True, "active": not first}


async def _launch_browser(cfg, log):
    if getattr(cfg, "engine", "playwright") == "extension":
        return await _connect_extension(cfg, log)
    if STATE.context:
        log("info", "Stealth Chrome browser is already running.")
        return {"ok": True, "active": True}

    profile_path = cfg.chromeProfilePath or str(Path.cwd() / "user_data")
    log("info", f"Launching persistent Chrome context using: {profile_path}")

    try:
        if STATE.playwright is None:
            STATE.playwright = await async_playwright().start()

        launch_args = [
            "--disable-blink-features=AutomationControlled",  # Hides navigator.webdriver
            "--start-maximized",
            # NOTE: no background-throttling flags — scan_scope() brings the scan
            # tab to the front while it works, which is enough, and extra flags
            # are one more way to look unlike a normal Chrome to Google.
        ]

        options = {
            "headless": cfg.headless is True,
            "args": launch_args,
            "timeout": 15000,  # 15 seconds launch timeout fallback
        }

        ext_path = cfg.chromeExtensionPath
        if ext_path and Path(ext_path).is_dir():
            launch_args.append(f"--disable-extensions-except={ext_path}")
            launch_args.append(f"--load-extension={ext_path}")
            options["ignore_default_args"] = ["--disable-extensions"]

        if cfg.useActualChromeChannel:
            options["channel"] = "chrome"  # Target local standard Chrome

        STATE.context = await STATE.playwright.chromium.launch_persistent_context(
            profile_path, **options
        )
        log("success", "Stealth Chrome Browser context established.")

        # Learn Flow's own media records from its data traffic, on every tab.
        # Videos have no stable id in the DOM; this is where it comes from.
        try:
            from app.services.flow_rpc import attach as attach_flow_data_feed
            attach_flow_data_feed(STATE.context)
        except Exception as err:
            log("warn", f"Could not attach the Flow data feed: {err}")

        # Downloads the USER starts by hand in this Chrome (or Flow starts on
        # its own) would otherwise sit in Playwright's temp folder as GUID files
        # without an extension, and Chrome's "show in folder" would point at a
        # file that is gone. Save them under their real name in dataDir/downloads.
        # Engine functions that capture a download themselves raise
        # STATE.capturing_downloads first, so this handler skips those.
        def _attach_download_handler(page):
            async def _on_download(download):
                if STATE.capturing_downloads > 0:
                    return
                try:
                    # Flow also hands every 2K / 4K upscale to the browser as a
                    # download; the API already saved that picture from Flow's
                    # answer (engine/batch_download.py), so the copy is dropped.
                    from app.engine.batch_download import UPSCALE_FILE
                    if UPSCALE_FILE.search(download.suggested_filename or ""):
                        import os
                        from app.services.flow_rpc import UPSCALES
                        tmp = await download.path()
                        size = os.path.getsize(tmp) if tmp else -1
                        for _ in range(20):          # the answer may still be being read
                            if UPSCALES.has_bytes(size):
                                await download.delete()
                                return
                            await asyncio.sleep(0.25)
                except Exception:
                    pass
                try:
                    from app.config import CFG as _cfg
                    _cfg.downloads_dir.mkdir(parents=True, exist_ok=True)
                    name = download.suggested_filename or "download"
                    target = _cfg.downloads_dir / name
                    n = 1
                    while target.exists():
                        n += 1
                        target = _cfg.downloads_dir / f"{target.stem.rsplit('_', 1)[0] if n > 2 else target.stem}_{n}{target.suffix}"
                    await download.save_as(str(target))
                    log("success", f"Browser download saved: {target}")
                except Exception as err:
                    log("warn", f"Could not save a browser download: {err}")
            page.on("download", lambda d: asyncio.get_running_loop().create_task(_on_download(d)))

        for _p in STATE.context.pages:
            _attach_download_handler(_p)
        STATE.context.on("page", _attach_download_handler)

        # Handle close event
        def _on_close(_context):
            log("warn", "Browser window was closed by the user or system.")
            STATE.context = None
            STATE.active_page = None
            STATE.scan_page = None

        STATE.context.on("close", _on_close)

        # Create or locate first page
        pages = STATE.context.pages
        STATE.active_page = pages[0] if len(pages) > 0 else await STATE.context.new_page()

        log("info", f"Navigating to Flow page: {cfg.flowUrl}")
        await STATE.active_page.goto(cfg.flowUrl, wait_until="domcontentloaded")
        log("success", "Navigation completed. Awaiting login/interactive session...")

        return {"ok": True}
    except Exception as err:
        log("error", f"Failed to launch browser: {err}")
        if "lock" in str(err):
            log(
                "error",
                "CRITICAL: The Chrome profile is currently locked. Close any other open Google Chrome instances using this profile and try again.",
            )
        STATE.context = None
        STATE.active_page = None
        return {"ok": False, "error": str(err)}


# Close Browser
async def close_browser(log):
    from app.config import CFG as _cfg
    if getattr(_cfg, "engine", "playwright") == "extension":
        from app.bridge.engine import disconnect_browser
        return await disconnect_browser(log)
    if not STATE.context:
        log("info", "Browser context is not running.")
        return {"ok": True}

    try:
        log("info", "Closing browser context...")
        await STATE.context.close()
        STATE.context = None
        STATE.active_page = None
        STATE.scan_page = None
        log("success", "Browser closed cleanly.")
        return {"ok": True}
    except Exception as err:
        log("error", f"Failed to close browser: {err}")
        return {"ok": False, "error": str(err)}


async def get_scan_page(log=lambda *_: None):
    """The dedicated SCAN tab (created lazily in the same logged-in context).
    Scans, syncs, sweeps and thumbnails run here so they never touch — or
    navigate away — the tab a generation is running in."""
    if not STATE.context:
        return None
    page = STATE.scan_page
    try:
        if page is not None and not page.is_closed():
            return page
    except Exception:
        pass
    page = await STATE.context.new_page()
    STATE.scan_page = page
    log("info", "Opened the dedicated scan tab (scans no longer block generation).")
    return page
