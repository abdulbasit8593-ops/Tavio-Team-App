"""The Google account signed in to Flow.

Most of it arrives by itself: Flow's own "me" and credits answers are read
from its traffic (app/services/accounts.py fills gaiaId, email, name, avatar,
credits, tierCode and renewsAt). The rest comes from the page:

  read_header(page)     passive: tier chip + OneGoogle avatar button of the
                        generation tab (tier text such as "ULTRA"). Free.
  refresh_credits()     asks Flow's credits endpoint directly (no clicks).
  read_panel(log)       opens Flow's account panel for the extras only it shows
                        (plan links, watermark toggle) and closes it again.
                        ~2 s on the generation tab; caller holds the engine lock.

Everything is cached in ACCOUNT and merged into every status frame."""
from __future__ import annotations

import asyncio
import time

from app.engine.human import human_move_and_click
from app.engine.js_assets import js
from app.engine.pagectx import current_page
from app.logger import SILENT, iso_now_z

ACCOUNT: dict = {
    "signedIn": None, "gaiaId": None, "name": None, "email": None, "tier": None, "tierCode": None,
    "avatar": None, "credits": None, "creditsText": None, "creditsAt": None, "renewsAt": None,
    "watermark": None, "creditsUrl": None, "upgradeUrl": None, "manageSubscriptionUrl": None,
    "switchAccountUrl": None, "headerAt": None, "error": None,
}


def public() -> dict:
    out = dict(ACCOUNT)
    try:
        from app.services.accounts import accounts
        out["confirmed"] = accounts.confirmed
        out["knownAccounts"] = len(accounts.data.get("accounts", {}))
    except Exception:
        pass
    return out


async def refresh_credits() -> dict:
    """Ask Flow's credits endpoint (a read, no clicks). The feed listener puts
    the answer into ACCOUNT; returns {ok, credits, error}."""
    from app.services.flow_rpc import call_rpc, parse_credits
    r = await call_rpc("nzlxg", [])
    if not r.get("ok"):
        return {"ok": False, "error": r.get("error")}
    cr = parse_credits(r.get("payload"))
    return {"ok": bool(cr), "credits": cr.get("credits") if cr else None,
            "error": None if cr else "Flow's credits answer had an unexpected shape."}


async def read_header(page=None, log=SILENT) -> dict:
    page = page or current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        r = await page.evaluate(js("flow_account_header"))
    except Exception as err:
        return {"ok": False, "error": str(err)}
    if r.get("ok"):
        if r.get("signedIn"):
            for k in ("name", "email", "tier", "avatar"):
                if r.get(k):
                    ACCOUNT[k] = r[k]
            ACCOUNT["signedIn"] = True
        elif r.get("signedIn") is False and "no account header" not in (r.get("reason") or ""):
            ACCOUNT["signedIn"] = False
        ACCOUNT["headerAt"] = iso_now_z()
    return r


async def read_panel(log=SILENT) -> dict:
    """Open Flow's account panel, read it, close it. Caller holds engine_lock."""
    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}
    try:
        btn = await page.query_selector('flow-header-user-icon [aria-label="Account details"]')
        if not btn:
            r = await read_header(page, log)
            return {"ok": False, "error": "No account button on this page (not signed in, or not a Flow page).", "header": r}
        await human_move_and_click(page, btn, log)
        panel = None
        for _ in range(20):
            await asyncio.sleep(0.15)
            panel = await page.query_selector("flow-account-panel .panel")
            if panel:
                break
        if not panel:
            return {"ok": False, "error": "Flow's account panel did not open."}
        await asyncio.sleep(0.4)   # credits load a moment after the panel
        r = await page.evaluate(js("flow_account_panel"))
        if not r.get("credits") and r.get("ok"):
            await asyncio.sleep(0.8)
            r = await page.evaluate(js("flow_account_panel"))
        close = await page.query_selector('flow-account-panel button[aria-label="Close account panel"]')
        try:
            if close:
                await close.click()
            else:
                await page.keyboard.press("Escape")
        except Exception:
            pass
        if r.get("ok"):
            for k in ("name", "email", "avatar", "credits", "creditsText", "watermark",
                      "creditsUrl", "upgradeUrl", "manageSubscriptionUrl", "switchAccountUrl"):
                if r.get(k) is not None:
                    ACCOUNT[k] = r[k]
            ACCOUNT["signedIn"] = True
            ACCOUNT["creditsAt"] = iso_now_z()
            ACCOUNT["error"] = None
            await read_header(page, log)   # tier chip lives in the header
            log("info", f"Account: {ACCOUNT.get('name')} <{ACCOUNT.get('email')}> · {ACCOUNT.get('tier') or '-'} · "
                        f"{ACCOUNT.get('creditsText') or 'credits unknown'}")
        else:
            ACCOUNT["error"] = r.get("error")
        return r
    except Exception as err:
        ACCOUNT["error"] = str(err)
        return {"ok": False, "error": str(err)}
