"""GET /api/status in plain words: is Chrome connected through the extension, is someone signed in to Google Flow,
is the queue paused (why, until when), and what a person can do about it."""
from __future__ import annotations

import time
from datetime import datetime, timezone

from tavio import APP_NAME, VERSION
from tavio import texts as T

STARTED_AT = time.time()
_probe: dict = {"at": 0.0, "value": None}

# What the Flow tab shows when nobody is signed in: Google's sign-in page, or Flow's public landing page (no account
# header, a "Sign in" control). Read-only, on the helper's own tab.
PAGE_PROBE = """() => {
  const txt = ((document.body && document.body.innerText) || "").replace(/\\s+/g, " ").trim();
  const href = location.href || "";
  const els = [...document.querySelectorAll("a, button")];
  const signIn = els.some((e) => /^(sign in|log in|sign in with google|create with flow|get started)$/i.test((e.textContent || "").trim())
                              || /accounts\\.google\\.com\\/(ServiceLogin|signin|v3\\/signin|AccountChooser)/i.test(e.getAttribute("href") || ""));
  return {
    url: href, title: document.title || "",
    googleSignIn: /accounts\\.google\\.com|ServiceLogin/i.test(href),
    accountHeader: !!document.querySelector("flow-header-user-icon"),
    promptBox: !!document.querySelector("flow-prompt-box"),
    projectCards: !!document.querySelector("flow-project-card"),
    signInControl: signIn,
    text: txt.slice(0, 400),
  };
}"""


def _iso(wall: float | None) -> str | None:
    return datetime.fromtimestamp(wall, tz=timezone.utc).isoformat(timespec="seconds") if wall else None


async def page_probe(max_age_s: float = 3.0) -> dict | None:
    """What the helper's Flow tab shows right now (cached a few seconds); None without a tab."""
    from app.engine.state import STATE
    now = time.monotonic()
    if _probe["value"] is not None and now - _probe["at"] < max_age_s:
        return _probe["value"]
    page = STATE.active_page
    if page is None:
        return None
    try:
        if page.is_closed():
            return None
        import asyncio
        v = await asyncio.wait_for(page.evaluate(PAGE_PROBE), 5)
    except Exception as err:  # noqa: BLE001 - a page that is navigating answers a moment later
        v = {"url": getattr(page, "url", "") or "", "error": str(err)[:120]}
    _probe.update(at=now, value=v)
    return v


def looks_signed_out(p: dict | None) -> bool:
    if not p or p.get("error"):
        return False
    if p.get("googleSignIn") or "flow.google.com/about" in (p.get("url") or ""):
        return True                       # Google's sign-in page, or Flow's public page (where a signed-out tab lands)
    on_flow ="flow.google.com" in (p.get("url") or "") or "labs.google" in (p.get("url") or "")
    return bool(on_flow and not p.get("accountHeader") and not p.get("promptBox") and not p.get("projectCards")
                and p.get("signInControl"))


async def flow_view() -> dict:
    """{state, ready, text, chrome_connected, signed_in, account, ...}. state: no_chrome | starting | checking |
    signed_out | account_unknown | ready."""
    from app.bridge.relay import LINK, RELAY
    from app.engine.account import ACCOUNT
    from app.engine.state import STATE
    from app.services.accounts import accounts
    from app.services.warmup import warmup

    ext = LINK.info or {}
    out: dict = {"chrome_connected": bool(LINK.connected),
                 "extension": {"version": ext.get("version"), "browser": ext.get("product")} if LINK.connected else None,
                 "signed_in": None, "account": None}
    if not LINK.connected:
        return {**out, "state": "no_chrome", "ready": False, "code": "NO_CHROME", "text": T.WAIT["NO_CHROME"]}
    if STATE.context is None or STATE.active_page is None:
        return {**out, "state": "starting", "ready": False, "code": "STARTING", "text": T.WAIT["STARTING"]}
    out["window"] = {"tabs": len(RELAY.tabs), "url": (getattr(STATE.active_page, "url", None) or "")[:200]}
    if accounts.confirmed:
        acc = accounts.current() or {}
        out.update(signed_in=True, account={"email": acc.get("email") or ACCOUNT.get("email"), "name": acc.get("name"),
                                            "plan": ACCOUNT.get("tier"), "credits": ACCOUNT.get("credits")})
        if warmup.state == "running":
            return {**out, "state": "checking", "ready": False, "code": "STARTING", "text": T.WAIT["STARTING"]}
        return {**out, "state": "ready", "ready": True, "text": f"Signed in to Google Flow as {out['account']['email']}."}
    probe = await page_probe()
    if warmup.state == "signed-out" or looks_signed_out(probe):
        return {**out, "signed_in": False, "state": "signed_out", "ready": False, "code": "SIGNED_OUT",
                "text": T.WAIT["SIGNED_OUT"]}
    if warmup.state in ("running", "idle"):
        return {**out, "state": "checking", "ready": False, "code": "CHECKING", "text": T.WAIT["CHECKING"]}
    return {**out, "state": "account_unknown", "ready": False, "code": "ACCOUNT_UNKNOWN", "text": T.WAIT["ACCOUNT_UNKNOWN"]}


PAUSE_CODES = {"signed_out": "SIGNED_OUT", "wrong_account": "WRONG_ACCOUNT", "ui_changed": "PAGE_CHANGED",
               "browser": "CHROME_BUSY", "flow_down": "FLOW_DOWN", "flow49_stop": "FLOW_STOP", "quota": "MODEL_QUOTA"}


def queue_view() -> dict:
    """The queue: paused or not, why, until when, and which buttons make sense."""
    from app.mcp import safety
    from app.mcp.dispatcher import dispatcher
    from app.mcp.ledger import ledger

    p = dispatcher.paused()
    ev = dispatcher.safety or {}
    s = safety.load(ledger.root)
    out: dict = {"paused": bool(p), "queued": len(dispatcher.queue), "running": len(dispatcher.running),
                 "max_at_once": dispatcher.max_in_flight(s), "seconds_between_takes": s["pacing_seconds"]}
    if p:
        reason = p["reason"]
        left = p.get("for_s")
        if reason in ("unusual_activity", "human"):
            code = {49: "FLOW_49", 50: "FLOW_50"}.get(ev.get("code"), "PAUSED_BY_YOU")
        else:
            code = PAUSE_CODES.get(reason, "PAUSED_BY_YOU")
        text = T.WAIT.get(code, T.WAIT["PAUSED_BY_YOU"])
        if left is not None:
            until = time.time() + left
            first = {"FLOW_49": "Google Flow said \"unusual activity\" for the company's account.",
                     "FLOW_50": "Google Flow said \"too much traffic\" for the company's account."}.get(code, "")
            # the time of day as the app writes it everywhere: "4:19 AM"
            at = datetime.fromtimestamp(until)
            clock = f"{at.hour % 12 or 12}:{at.minute:02d} {'AM' if at.hour < 12 else 'PM'}"
            text = (f"{first} The queue is paused until {clock} "
                    f"({max(1, round(left / 60))} min), then goes on by itself.").strip()
            out["until"] = _iso(until)
            out["left_s"] = int(left)
        # needs_you: a person must do something (sign in, look at Flow, press Resume); false = it goes on by itself
        needs_you = left is None and reason not in ("browser", "flow_down")
        out.update(code=code, reason=reason, text=text, needs_you=needs_you,
                   flow_code=ev.get("code") if reason in ("unusual_activity", "human", "flow49_stop") else None,
                   since=_iso(ev.get("at")) if ev.get("at") else None,
                   actions=["resume", "pause", "wait"] if reason in ("unusual_activity", "human", "flow49_stop")
                   else (["resume"] if reason in ("ui_changed", "quota", "browser", "flow_down") else []))
    else:
        out["actions"] = ["pause", "wait"]
    if dispatcher.slow():
        out["one_at_a_time_s"] = int(dispatcher.slow_until - time.monotonic())
    blocks = [{"model": m, "code": b.get("code"), "until": _iso(b.get("until")),
               "text": f"{m} reached its limit for today on Google Flow (the whole team shares it). Its takes wait; "
                       "other models still work."}
              for m, b in dispatcher.model_blocks.items() if b.get("until", 0) > time.time()]
    if blocks:
        out["blocked_models"] = blocks
    pf = dispatcher.pro_view()
    if pf:
        out["pro_fallback"] = {"model": pf["model"], "goes_as": pf["goes_as"], "since": pf.get("since"),
                               "tries_again_at": pf.get("probe_at"),
                               "text": "Nano Banana Pro reached the team's limit for today. Its takes are made with "
                                       "Nano Banana 2.1 until Pro works again."}
    return {k: v for k, v in out.items() if v is not None}


async def status_view() -> dict:
    from app.config import CFG
    flow = await flow_view()
    queue = queue_view()
    # one sentence for the app's status line: what blocks work right now, if anything
    if not flow["ready"]:
        headline, code = flow["text"], flow.get("code")
    elif queue.get("paused"):
        headline, code = queue["text"], queue.get("code")
    else:
        headline, code = flow["text"], None
    return {"ok": True, "app": APP_NAME, "version": VERSION, "port": CFG.port, "uptime_s": int(time.time() - STARTED_AT),
            "ready": bool(flow["ready"] and not queue.get("paused")), "code": code, "text": headline,
            "chrome_connected": flow["chrome_connected"], "extension": flow.get("extension"),
            "signed_in": flow.get("signed_in"), "account": flow.get("account"),
            "flow": {k: flow[k] for k in ("state", "text", "window") if k in flow},
            "queue": queue}
