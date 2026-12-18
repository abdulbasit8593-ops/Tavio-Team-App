"""The plain sentences a person reads. FlowPilot's error table (app/mcp/errors.py, app/services/flow_errors.py) says
WHAT happened (code, kind, meaning) and what to do next as a closed word (`next`); its `do` texts are written for an
AI agent and name FlowPilot's tools, so the advice a person reads is written here, one sentence per `next`.
"""
from __future__ import annotations

EXTENSION_NAME = "Tavio Generator: Google Flow"

# ---- waiting reasons (state "waiting"): code -> sentence
WAIT = {
    "NO_CHROME": f"Chrome is not connected. Open Google Chrome with the \"{EXTENSION_NAME}\" extension switched on. "
                 "It connects by itself within a few seconds.",
    "STARTING": "Getting Google Flow ready in Chrome. This takes a few seconds.",
    "CHECKING": "Checking who is signed in to Google Flow.",
    "SIGNED_OUT": "Sign in to Google Flow with the company's Google account, in the Chrome window Tavio Generator "
                  "opened (flow.google.com). Ask a manager for the account. The work starts by itself after you sign in.",
    "ACCOUNT_UNKNOWN": "Google Flow did not say who is signed in. Look at the Flow window in Chrome: sign in if it asks, "
                       "or reload the page.",
    # one Google account for the whole team (the owner, 2026-11-25): a warning, a pause and a daily limit are shared
    "FLOW_49": "Google Flow said \"unusual activity\" for the company's account, which the whole team shares. Look at "
               "the Flow window in Chrome. When it looks normal again, press Resume.",
    "FLOW_50": "Google Flow said \"too much traffic\" for the company's account, which the whole team shares. Wait a "
               "little, then press Resume.",
    "FLOW_STOP": "Google Flow gave several warnings in a short time, so the helper stopped sending work. Look at the "
                 "Flow window in Chrome, then press Resume.",
    "PAUSED_TIMER": "The queue is paused and goes on by itself when the time is over.",
    "PAUSED_BY_YOU": "The queue is paused. Press Resume to go on.",
    "PAGE_CHANGED": "Google Flow's page looks different from what the helper expects. Look at the Flow window in Chrome, "
                    "then press Resume. If it keeps happening, the helper needs an update.",
    "WRONG_ACCOUNT": "Chrome is signed in to Google Flow with another Google account than this project was made with. "
                     "Switch back to the company's Google account in Chrome.",
    "FLOW_DOWN": "Google Flow itself does not load right now. The helper tries again in a few minutes.",
    "CHROME_BUSY": "Chrome did not answer. The helper is connecting again; keep the Flow window open and not minimized.",
    "MODEL_QUOTA": "This model reached its limit for today on Google Flow. The whole team shares this limit. The take "
                   "waits; other models still work.",
    "RETRY": "Google Flow was busy. The helper tries again shortly.",
    "DEBUG_BAR": "The helper lost control of the Flow window (was Cancel pressed on Chrome's \"debugging\" bar?). "
                 "Open the extension's button in Chrome and press Reconnect.",
}

# ---- what to do next (FlowPilot's `next` word) -> one sentence
ADVICE = {
    "rephrase": "Change the prompt and try again.",
    "change_reference": "Use a different reference picture and try again.",
    "change_image": "Use a different picture and try again.",
    "convert_image": "Save the picture as PNG or JPEG and try again.",
    "resize_image": "Use a picture of another size and try again.",
    "switch_model": "Pick another model, or try this one again tomorrow (the whole team shares this limit).",
    "stop_quota": "The company's Google Flow account has no credits or quota left (the whole team shares it). Wait "
                  "until it renews, or use another model.",
    "wait_retry": "Wait a few minutes and try again.",
    "retry_once": "Try again once.",
    "pause": "Look at the Flow window in Chrome, then press Resume.",
    "human_signin": "Sign in to Google Flow in Chrome, with the company's Google account.",
    "human_close_other_chrome": "Close the other Chrome window and try again.",
    "human_switch_account": "Switch Chrome back to the company's Google account.",
    "recover_browser": "Keep the Flow window in Chrome open and not minimized, then try again.",
    "check_outputs_then_retry": "Look in Google Flow whether the result is there; make it again if it is not.",
    "fix_input": "Change the settings of this take and try again.",
    "set_allow_paid": "Allow Flow credits for this take to make it.",
    "retry_later": "Try again later.",
    "give_up": "Google Flow cannot make this.",
}

CANCEL_RUNNING_NOTE = ("Google Flow cannot stop a take that already started. The helper stopped following it and will "
                       "not download it; it may still appear in the Flow project.")


# FlowPilot's `meaning` is used as "what happened". A few of them speak to an AI agent; those are said plainly here.
PLAIN = {
    "PAID_REFUSED": "This take would cost Google Flow credits, and credits were not allowed for it.",
    "SIGNED_OUT": "Google asks for a sign-in.",
    "SETTINGS_REJECTED": "Google Flow did not take one of the settings (model, size, length or count).",
    "SETTINGS_PANEL": "Google Flow's settings did not open.",
    "PICKER_FAILED": "Google Flow's picture picker did not open or did not show the reference picture.",
    "REFERENCES_REJECTED": "Google Flow did not take the reference pictures for this way of making.",
    "FLOW_49": "Google Flow said \"unusual activity\".",
    "FLOW_50": "Google Flow said \"too much traffic\".",
    "BROWSER_CLOSED": "Chrome is not connected, or the Flow window was closed.",
    "PAGE_NOT_READY": "Google Flow's page did not load.",
    "CLICK_UNCONFIRMED": "The Generate click did not reach Google Flow.",
    "LOST": "The helper restarted while this take was being made, and Google Flow's records do not show it.",
    "ORPHANED": "A newer try of this take replaced it.",
    "UPSCALE_FAILED": "Google Flow did not finish the bigger version.",
    "UPSCALE_REFUSED": "Google Flow refused to make this picture bigger.",
    "DOWNLOAD_FAILED": "Google Flow's download menu did not hand over the file.",
    "MEDIA_NOT_FETCHABLE": "Google Flow did not show this take in the project, so the file could not be asked for.",
}


def sentence(err: dict | None) -> str:
    """One plain sentence for a person from FlowPilot's error object: what happened + what to do."""
    e = err or {}
    what = (PLAIN.get(e.get("code") or "") or e.get("meaning") or e.get("msg") or "Google Flow could not make this take.").strip()
    if not what.endswith((".", "!", "?")):
        what += "."
    tip = ADVICE.get(e.get("next") or "", "")
    return f"{what} {tip}".strip()


def public_error(err: dict | None) -> dict | None:
    """FlowPilot's error object -> what the API returns: {code, text, kind, next, flow_code, detail}."""
    if not err:
        return None
    flow = err.get("flow") or {}
    out = {"code": err.get("code") or "FAILED", "text": sentence(err), "kind": err.get("kind"), "next": err.get("next"),
           "flow_code": flow.get("code"), "detail": (err.get("msg") or "")[:300] or None,
           "charged": err.get("charged"), "started": err.get("started")}
    return {k: v for k, v in out.items() if v is not None}


def make_error(code: str, text: str, kind: str = "input", next_action: str = "fix_input", **extra) -> dict:
    """An error of the helper's own, in the same public shape."""
    return {"code": code, "text": text, "kind": kind, "next": next_action, **{k: v for k, v in extra.items() if v is not None}}
