"""One error object for everything the agent sees.

    {code, kind, flow:{code,name,category,reasons,source}, msg, meaning, next, do, dont,
     started, charged, retry_after_s, needs_human, server_did, retries, shot, ref}

`kind` and `next` come from closed sets so an agent never has to interpret
prose. The same tables build the flowpilot://errors resource and the error
chapter of docs/MCP_GUIDE.md (tools/docs), so the inline object, the resource
and the documentation can never disagree.

Sources of truth: app/services/flow_errors.py (Flow's own 68 codes and texts)
plus the API's error texts (regex table below, kept in step with the engine).
"""
from __future__ import annotations

import re

from app.services import flow_errors as FE

NEXT_ACTIONS = (
    "rephrase", "change_reference", "change_image", "convert_image", "resize_image", "switch_model",
    "stop_quota", "wait_retry", "retry_once", "pause", "human_signin", "human_close_other_chrome",
    "human_switch_account", "recover_browser", "check_outputs_then_retry", "fix_input", "set_allow_paid",
    "retry_later", "give_up",
)
KINDS = (
    "policy", "quota", "capacity", "unusual_activity", "timeout", "flow_failed", "canceled", "lost",
    "click_unconfirmed", "generate_blocked", "flow_refused_unknown", "prompt", "settings", "references",
    "upload", "download", "upscale", "page", "browser", "profile_locked", "signed_out", "wrong_account",
    "project", "paid_guard", "ui_changed", "busy", "flow_down", "slot", "input", "server",
)

# ---------------------------------------------------------------- Flow codes
# code -> (kind, next, meaning, do, dont)   (texts/categories come from flow_errors)
_CHANGE_REF = ("Remove or replace that reference image, then generate again under the same tag.",
               "Do not resubmit with the same reference; Flow repeats the refusal.")
_CHANGE_IMG = ("Use a different image (this one is remembered as rejected and will not be re-sent).",
               "Do not upload the same file again.")
_REPHRASE = ("Change the prompt, then generate again under the same tag.",
             "Do not resubmit the prompt unchanged; Flow repeats the refusal and the prompt is now in refused_prompts.")

FLOW_RULES: dict[int, tuple[str, str, str, str, str]] = {
    0: ("flow_failed", "retry_once", "Flow failed without saying why.", "Retry once unchanged; if it repeats, change the prompt or give up.", ""),
    1: ("policy", "rephrase", "Flow's content filter blocked the output.", *_REPHRASE),
    2: ("quota", "stop_quota", "The account's usage limit is reached.", "Stop generating until the balance renews (see account.renews_h) or use a free model.", "Do not loop retries; every attempt is refused."),
    3: ("capacity", "wait_retry", "Flow is rate-limiting or busy.", "Wait a few minutes and resubmit the same request.", ""),
    4: ("capacity", "wait_retry", "Flow is overloaded.", "Wait a few minutes and resubmit.", ""),
    5: ("capacity", "switch_model", "This model is switched off under load.", "Wait, or pick another model.", ""),
    7: ("flow_failed", "rephrase", "Flow only accepts English prompts.", "Rewrite the prompt in English.", ""),
    8: ("policy", "change_image", "The uploaded image was refused by Flow's filters.", *_CHANGE_IMG),
    9: ("flow_failed", "wait_retry", "A duplicate submission while one is still running.", "Wait for the running generation, then resubmit if still wanted.", ""),
    11: ("flow_failed", "switch_model", "This account may not use that model.", "Pick another model.", "Do not retry this model."),
    12: ("policy", "rephrase", "Flow saw a famous person in the prompt or a reference image.", "Remove the person (name, likeness, famous role), then generate again.", _REPHRASE[1]),
    14: ("policy", "rephrase", "Flow's violence filter blocked the prompt.", *_REPHRASE),
    15: ("policy", "rephrase", "Flow's harmful-content filter blocked the prompt.", *_REPHRASE),
    16: ("policy", "rephrase", "Flow's sexual-content filter blocked the prompt.", *_REPHRASE),
    17: ("policy", "change_image", "Flow detected a minor in the uploaded image.", *_CHANGE_IMG),
    18: ("policy", "change_image", "Sexual content in the uploaded image.", *_CHANGE_IMG),
    19: ("policy", "change_image", "A famous face in the uploaded image.", *_CHANGE_IMG),
    20: ("policy", "change_image", "A photoreal person in the uploaded image was refused.", *_CHANGE_IMG),
    21: ("policy", "rephrase", "The prompt is about minors.", *_REPHRASE),
    22: ("policy", "change_image", "Minor-harm filter on the uploaded image.", *_CHANGE_IMG),
    23: ("policy", "change_reference", "The reference image shows a photoreal person.", *_CHANGE_REF),
    24: ("policy", "change_reference", "The reference image shows a famous person.", *_CHANGE_REF),
    25: ("policy", "change_reference", "The reference image shows a minor.", *_CHANGE_REF),
    26: ("flow_failed", "convert_image", "The image format is not supported.", "Convert the file to PNG or JPEG and upload again.", ""),
    27: ("timeout", "retry_once", "Flow gave up rendering this generation.", "Resubmit once (the server already did when the model is free).", ""),
    28: ("capacity", "wait_retry", "The model is overloaded.", "Wait a few minutes and resubmit, or use another model.", ""),
    29: ("flow_failed", "give_up", "Not a generation error (user handle).", "Ignore.", ""),
    30: ("flow_failed", "give_up", "Not a generation error (user handle taken).", "Ignore.", ""),
    31: ("flow_failed", "resize_image", "The uploaded image is too large.", "Downscale the image and upload again.", ""),
    32: ("quota", "switch_model", "The daily cap for this model is reached.", "Only this model is blocked (its items wait as 'blocked'); the others keep running. To switch: flow_cancel its blocked tags, then send them with another model. Or wait.", "Do not retry this model today."),
    33: ("policy", "rephrase", "The audio part was filtered (speech or lyrics).", "Rephrase the spoken/sung content, then generate again.", _REPHRASE[1]),
    34: ("quota", "switch_model", "The daily cap for this model is reached (upgrade offered).", "Only this model is blocked (its items wait as 'blocked'); the others keep running. To switch: flow_cancel its blocked tags, then send them with another model. Or wait.", "Do not retry this model today."),
    35: ("flow_failed", "retry_once", "Unknown failure on Flow's side.", "Retry once; if it repeats, change inputs or give up.", ""),
    36: ("flow_failed", "give_up", "Collection (folder) error, not a generation.", "Ignore.", ""),
    39: ("flow_failed", "give_up", "Collection full.", "Ignore.", ""),
    40: ("flow_failed", "give_up", "Collection depth exceeded.", "Ignore.", ""),
    41: ("policy", "change_reference", "Third-party content (IP) in the reference image or prompt.", "Remove that reference or the protected content, then generate again.", _CHANGE_REF[1]),
    42: ("flow_failed", "wait_retry", "Flow is unavailable right now.", "Wait a few minutes, then retry.", ""),
    44: ("flow_failed", "resize_image", "The uploaded image is too small.", "Upload a larger image.", ""),
    45: ("flow_failed", "give_up", "Flow is not available in this region.", "Give up and tell the user.", ""),
    46: ("flow_failed", "give_up", "The account is a minor.", "Give up and tell the user.", ""),
    47: ("policy", "rephrase", "The output hit the IP filter.", *_REPHRASE),
    48: ("quota", "stop_quota", "The workspace quota is reached.", "Stop; an administrator must raise it or it renews.", "Do not loop retries."),
    49: ("unusual_activity", "pause", "Flow suspects automation (anti-abuse).", "Wait: the server refreshed once and does what the user chose in the FlowPilot app - waits for them (the default), pauses N min, or goes on at once; queue.flow_safety shows which and the time left. The user's N warnings in M min stop the queue for them.", "Do not refresh, resume or resubmit to skip the pause - that risks a lock-out; resume only when the user says so."),
    50: ("unusual_activity", "pause", "Too many requests in a short time (anti-abuse).", "Wait: the server does what the user chose in the FlowPilot app - waits for them (the default), pauses N min, or refreshes and goes on; queue.flow_safety shows which and the time left. It never restarts on 50.", "Do not resubmit immediately; resume only when the user says so."),
    51: ("capacity", "wait_retry", "Flow's own concurrency cap was hit.", "Wait until a slot is free (the server does), then resubmit.", ""),
    52: ("flow_failed", "give_up", "Flow refused to cancel the generation.", "Nothing to do; let it finish.", ""),
    53: ("policy", "change_image", "The uploaded video was refused by Flow's filters.", "Use a different video.", "Do not upload it again."),
    54: ("flow_failed", "retry_once", "The video upload timed out.", "Upload again.", ""),
    55: ("flow_failed", "fix_input", "The uploaded video is too long.", "Trim the video and upload again.", ""),
    56: ("flow_failed", "give_up", "Applet (tool) size limit - not a generation.", "Ignore.", ""),
    57: ("flow_failed", "give_up", "Applet storage limit - not a generation.", "Ignore.", ""),
    58: ("flow_failed", "retry_once", "The video upload failed.", "Upload once more.", ""),
    59: ("flow_failed", "rephrase", "Speech edit failed.", "Rephrase the speech, then retry.", ""),
    60: ("flow_failed", "give_up", "Video editing is not available in this region.", "Give up on the edit.", ""),
    61: ("policy", "rephrase", "Reputational / current-events filter.", *_REPHRASE),
    63: ("flow_failed", "fix_input", "The prompt is too vague about the animal.", "Name the animal explicitly, then retry.", ""),
    64: ("flow_failed", "fix_input", "The response would be too long.", "Shorten the prompt or ask for less.", ""),
    65: ("flow_failed", "give_up", "Enterprise: project not allow-listed.", "Administrator action needed.", ""),
    66: ("flow_failed", "give_up", "Enterprise: role not granted.", "Administrator action needed.", ""),
    67: ("flow_failed", "give_up", "Enterprise: Flow not enabled for the project.", "Administrator action needed.", ""),
    68: ("policy", "rephrase", "Enterprise safety filter on the prompt or reference.", "Adjust the prompt or drop reference media.", _REPHRASE[1]),
    69: ("flow_failed", "fix_input", "Unsupported input (media format/resolution or prompt length).", "Fix the media or shorten the prompt.", ""),
    70: ("quota", "stop_quota", "Enterprise quota for this model is exhausted.", "Wait a moment and retry, or ask the administrator.", ""),
    71: ("quota", "give_up", "Enterprise project quota exhausted.", "An administrator must request more quota.", ""),
    72: ("capacity", "wait_retry", "Flow cannot reach its generation service.", "Retry in a few minutes (the server does).", ""),
    73: ("policy", "fix_input", "The picker search text was filtered.", "Use different search text.", ""),
    74: ("flow_failed", "give_up", "Enterprise IAM policy problem.", "Administrator action needed.", ""),
}
# Codes that mean nothing was started on Flow when they arrive at submit time.
_NOTHING_STARTED_KINDS = {"quota", "capacity", "unusual_activity"}
_UPLOAD_CODES = {8, 17, 18, 19, 20, 22, 26, 31, 44, 53, 54, 55, 58}

# ---------------------------------------------------------------- API texts
# (regex, code, kind, next, meaning, do, dont)
TEXT_RULES: list[tuple[str, str, str, str, str, str, str]] = [
    (r"profile is currently locked", "PROFILE_LOCKED", "profile_locked", "human_close_other_chrome",
     "Another Chrome window uses the automation profile (user_data).", "Ask the human to close the other Chrome using this profile, then flow_recover(level='relaunch').", "Never delete user_data/."),
    (r"Browser not active|No Google Flow tab is open|Browser window was closed|Target closed|Target page, context or browser has been closed|browser has been closed",
     "BROWSER_CLOSED", "browser", "recover_browser", "Chrome is not running (or the Flow tab is gone).", "The server relaunches Chrome by itself; if this persists call flow_recover(level='relaunch').", ""),
    (r"asking for sign-in|not a signed-in Google Flow page|Not signed in|signed-in Google account is not known|Signed-in account unknown|did not report a signed-in account",
     "SIGNED_OUT", "signed_out", "human_signin", "Google asks for a sign-in; the automation never logs in.", "Ask the human to sign in inside the Chrome window; the server resumes by itself once the account is confirmed.", "Do not retry generations meanwhile."),
    (r"Flow home did not render either|Google Flow may be down", "FLOW_DOWN", "flow_down", "wait_retry",
     "Flow itself does not render, even its home page.", "Wait about 5 minutes, then flow_status; the server retries by itself.", ""),
    (r"may have been deleted, or belongs to another account|ownedByOtherAccount|belongs to .* not the account", "PROJECT_NOT_FOUND", "project", "fix_input",
     "The project is not in this account's list (deleted, or owned by another Google account).", "Pick another project (flow_recall(what='projects')) or create one.", ""),
    (r"did not finish loading|did not render project|Something went wrong|Could not open the project|Could not open project|project page .* loading|stuck \(loading",
     "PAGE_NOT_READY", "page", "recover_browser", "Flow's page is stuck or crashed.", "The server reloads and re-opens the project by itself; if it still fails call flow_recover(level='refresh'), then 'relaunch'.", ""),
    (r"Not inside a (Flow )?project|open a project first|Open a Flow project first|prompt box is only inside a project|is not on the page - open a project",
     "NOT_IN_PROJECT", "project", "fix_input", "The generation tab is not inside a project.", "Call flow_project(action='use', project=...) or pass project.", ""),
    (r"did not take these settings|Settings were not applied", "SETTINGS_REJECTED", "settings", "fix_input",
     "Flow did not offer or did not take a setting (the message lists what it has).", "Use a value from the 'has:'/'allowed:' list in the message; the server already retried once.", ""),
    (r"settings panel did not open|could not read Flow's settings", "SETTINGS_PANEL", "settings", "retry_once",
     "Flow's settings panel did not open (UI flake).", "Retry once; if it repeats call flow_recover(level='refresh').", ""),
    (r"must be one of|is invalid for|is not valid in image mode|is not available (for|in)|is required\.|prompt is required",
     "INVALID_SETTINGS", "input", "fix_input", "The request breaks Flow's settings rules.", "Fix the named field (see flowpilot://models).", ""),
    (r"No image called|did not open Flow's image menu|@ menu|did not add a chip|referenced a different image|Add to prompt",
     "MENTION_NOT_FOUND", "prompt", "fix_input", "An @ reference names an image Flow's menu does not show for this project.", "Use start/end/ingredients with a media id from flow_recall(what='media') instead of the @ name.", ""),
    (r"Could not type the prompt|prompt box does not read|did not take \"|Could not empty Flow's prompt box|Could not clear|did not take a reference off",
     "PROMPT_MISMATCH", "prompt", "retry_once", "Flow's prompt box did not end up with the text/references asked for (UI race).", "Retry once; avoid line breaks and a bare '@'.", ""),
    # a picker that did not open or listed a stale set of pictures is a UI flake: the server presses Esc and retries once
    # (2026-10-29: it was fix_input, so nothing retried while the hint said it had). Before REFERENCES_REJECTED: the
    # flake's text arrives inside "References were not attached: ..."
    (r"media picker did not open|No picker entry matched|No media trigger|Media picker is not open",
     "PICKER_FAILED", "references", "retry_once", "Flow's media picker did not open, or did not list the picture (UI flake or a stale picker).",
     "The server pressed Esc and retried once. If it still fails: flow_recover(level='refresh'), and check the picture is in this project (flow_recall(what='media')).", ""),
    (r"References were not attached|frames need video frames mode|Ingredients need image mode|already set on Flow",
     "REFERENCES_REJECTED", "references", "fix_input", "The references could not be attached (mode mismatch, or the picker attached another picture).", "Check mode vs role (frames: start/end in video frames mode; ingredients otherwise).", ""),
    (r"Generate button .* not found|Generate button is disabled", "GENERATE_BLOCKED", "generate_blocked", "retry_once",
     "Flow's Generate button was missing or disabled (empty prompt, page busy, or not in a project).", "Retry once; if it repeats call flow_recover(level='refresh').", ""),
    (r"sent no generation request within", "CLICK_UNCONFIRMED", "click_unconfirmed", "check_outputs_then_retry",
     "The Generate click did not register (or the page was busy); nothing was confirmed as submitted.", "Check flow_recall(what='media') for a new row with this prompt before resubmitting (the server already checked once).", "Never resubmit blind - a late click may have started a generation."),
    (r"Timed out waiting for a free generation slot|already runs \d+/", "SLOT_TIMEOUT", "slot", "wait_retry",
     "All 6 Flow slots were busy for the whole wait.", "Nothing started; the item is back in the queue.", ""),
    (r"costs credits on Google Flow|would cost \d+ credit", "PAID_REFUSED", "paid_guard", "set_allow_paid",
     "This action costs credits and allow_paid is false.", "Pass allow_paid=true only with the user's intent, or pick a free quality/model.", ""),
    (r"offers no .* download|offers no quality choice|offered no free download", "NO_FREE_QUALITY", "download", "fix_input",
     "Flow's download menu does not offer that quality for this item.", "Pick one of the offered qualities (listed in the message).", ""),
    (r"refused the upscale", "UPSCALE_REFUSED", "upscale", "give_up", "Flow refused to upscale this image.", "Use the original or try another image.", "Do not retry the same upscale."),
    (r"did not deliver the upscaled|did not make Google Flow start the upscale|upscale request was cancelled|upscale did not finish",
     "UPSCALE_FAILED", "upscale", "retry_later", "The upscale did not finish (the API already re-asked up to 3 times).", "Retry later with flow_download(quality='4k').", ""),
    (r"did not hand over media|not fetchable without the browser|no fresh signed URL|not found anywhere in the grid|Clip not found|no thumbnail token known|gave no thumbnail",
     "MEDIA_NOT_FETCHABLE", "download", "retry_later", "Flow did not hand over the file yet (no fresh URL, tile not on screen).", "Retry in a minute; the API archives finished outputs by itself.", ""),
    (r"did not start \(or did not finish\) the|no Download entry|options button", "DOWNLOAD_FAILED", "download", "retry_once",
     "Flow's download menu did not deliver the file (menu flake).", "Retry once; for videos prefer quality='original'.", ""),
    (r"shows no \"Upload media\"|Upload of .* failed|file chooser|did not open Flow's media picker|Clicked Flow's .* but its media picker",
     "UPLOAD_FAILED", "upload", "retry_once", "Flow's upload picker did not open or did not take the file.", "Retry once; if it repeats call flow_recover(level='refresh').", ""),
    (r"Upload tracking timed out|Tracked tile was not found", "UPLOAD_LOST", "upload", "retry_once",
     "Flow never confirmed the upload.", "The server checked the project for the file name first; upload again if it is not there.", ""),
    (r"reported the upload as Failed|refused the upload", "UPLOAD_REFUSED", "upload", "change_image",
     "Flow refused the upload.", "Use a different image (format/size/content).", "Do not upload the same file again."),
    (r"never reported this generation's outputs", "LOST", "lost", "retry_once",
     "Flow never reported the outputs of this generation.", "The server looked for them in the project first; resubmit once if truly missing.", "Do not resubmit before checking flow_recall(what='media')."),
    (r"did not finish this generation within 40 minutes|Generation tracking timed out|tracking ended as", "TIMEOUT", "lost", "retry_once",
     "Tracking gave up (40 min); Flow may still finish it.", "Check flow_recall(what='media') later before resubmitting.", ""),
    (r"This generation was canceled", "CANCELED", "canceled", "retry_once", "Someone cancelled the generation in Chrome.", "Resubmit if still wanted.", ""),
    (r"refused the request \(RPC status|Flow answered HTTP|Google Flow answered HTTP|did not accept the generation|refused the generation",
     "FLOW_REFUSED_UNKNOWN", "flow_refused_unknown", "retry_once", "Flow refused the submission without a known code.", "Retry once; if it repeats inspect it with flow_inspect(what='error', id=<msg>).", ""),
    (r"already being created", "CREATE_IN_PROGRESS", "busy", "wait_retry", "A project is already being created.", "Wait a few seconds and retry.", ""),
    (r"refresh of this project is already running", "REFRESH_BUSY", "busy", "wait_retry", "A refresh of this project is running.", "Wait and retry.", ""),
    (r"did not return the project's contents|did not answer the project list|not an allowed read-only Flow call|answer had an unexpected shape",
     "FLOW_DATA", "page", "retry_once", "A read-only Flow data call failed (signed out, no Flow tab, or Flow changed).", "Retry once; check flow_status.", ""),
    (r"is not on screen|Edit button for project|Delete button for project|confirmation dialog did not appear|'New project' button not found|did not open a project",
     "PROJECT_UI", "page", "retry_once", "Flow's home page did not show the project control.", "Retry once; the server re-syncs the project list first.", ""),
    (r"ffmpeg|ffprobe", "MEDIA_TOOL", "server", "retry_once", "ffmpeg/ffprobe failed or is missing.", "Install ffmpeg (winget install Gyan.FFmpeg) or set config.json ffmpegPath.", ""),
    (r"Lock .* busy|is held by", "BUSY", "busy", "wait_retry", "A browser tab is busy with another operation.", "Wait and retry; flow_status(detail='full') shows what holds it.", ""),
]
_COMPILED = [(re.compile(rx, re.I), *rest) for rx, *rest in TEXT_RULES]


def make(kind: str, code: str, msg: str, *, meaning: str = "", next_action: str = "retry_once", do: str = "",
         dont: str = "", flow: dict | None = None, started: bool | None = None, charged: bool | None = None,
         retry_after_s: int | None = None, needs_human: bool = False, server_did: list | None = None,
         retries: int = 0, shot: str | None = None, ref: dict | None = None) -> dict:
    """The error object, nulls/empties omitted."""
    out = {"code": code, "kind": kind, "msg": (msg or "")[:300], "meaning": meaning, "next": next_action}
    if flow:
        out["flow"] = {k: v for k, v in flow.items() if v not in (None, "", [], {})}
    if do:
        out["do"] = do
    if dont:
        out["dont"] = dont
    if started is not None:
        out["started"] = started
    if charged is not None:
        out["charged"] = charged
    if retry_after_s:
        out["retry_after_s"] = retry_after_s
    if needs_human:
        out["needs_human"] = True
    if server_did:
        out["server_did"] = list(server_did)
    if retries:
        out["retries"] = retries
    if shot:
        out["shot"] = shot
    if ref:
        out["ref"] = {k: v for k, v in ref.items() if v}
    out["catalogue"] = f"flowpilot://errors/{code}"
    return out


def from_flow_code(code: int | None, name: str | None = None, message: str | None = None, *,
                   reasons: list | None = None, source: str = "output", kind_hint: str | None = None,
                   not_charged: bool | None = None, **extra) -> dict:
    """Error object for a Flow PUBLIC_ERROR code (per-output failure, submit refusal or upload)."""
    desc = FE.describe(code if code is not None else (name or 0), kind_hint)
    code_i = desc.get("code")
    rule = FLOW_RULES.get(code_i if isinstance(code_i, int) else -1)
    if rule:
        kind, nxt, meaning, do, dont = rule
    else:
        cat = desc.get("category") or "failed"
        kind = {"quota": "quota", "policy": "policy", "capacity": "capacity", "timeout": "timeout",
                "canceled": "canceled"}.get(cat, "flow_failed")
        nxt = {"quota": "stop_quota", "policy": "rephrase", "capacity": "wait_retry"}.get(cat, "retry_once")
        meaning, do, dont = f"Flow reported {desc.get('name') or code}.", "Retry once; if it repeats change the inputs.", ""
    if source == "upload" and code_i in _UPLOAD_CODES and kind == "policy":
        nxt = "change_image"
    started = extra.pop("started", None)
    if started is None:
        started = False if source in ("submit", "toast", "upload") or kind in _NOTHING_STARTED_KINDS else True
    charged = extra.pop("charged", None)
    if charged is None:
        charged = False if (not started or not_charged) else None
    retry_after = extra.pop("retry_after_s", None)
    if retry_after is None:
        retry_after = {49: 600, 50: 900, 3: 180, 4: 180, 28: 180, 72: 180, 51: 60, 42: 300}.get(code_i)
    # a single 49 is the server's to handle (refresh + pause); only the stop after 3 in 30 min needs a human, and that
    # pause carries needs_human itself (2026-10-29)
    return make(kind, f"FLOW_{code_i}" if isinstance(code_i, int) else (name or "FLOW_UNKNOWN"),
                message or desc.get("message") or "", meaning=meaning, next_action=nxt, do=do, dont=dont,
                flow={"code": code_i, "name": desc.get("name") or name, "category": desc.get("category"),
                      "reasons": reasons or [], "source": source},
                started=started, charged=charged, retry_after_s=retry_after, **extra)


def from_text(text: str | None, *, context: str | None = None, flow_error: dict | None = None,
              status: int | None = None, **extra) -> dict:
    """Error object for an API/engine error text (and the flowError it may carry)."""
    text = (text or "").strip() or "Unknown error."
    fe = flow_error or {}
    if fe.get("code") is not None or fe.get("name"):
        return from_flow_code(fe.get("code"), fe.get("name"), fe.get("message") or text,
                              reasons=fe.get("reasons"), source="submit" if context in (None, "submit") else context,
                              **extra)
    if fe.get("source") == "toast":
        low = (fe.get("message") or text).lower()
        if "usage limit" in low or "quota" in low:
            return from_flow_code(2, None, fe.get("message") or text, source="toast", **extra)
        if "demand" in low or "busy" in low or "try again" in low:
            return from_flow_code(3, None, fe.get("message") or text, source="toast", **extra)
        return make("flow_refused_unknown", "FLOW_TOAST", fe.get("message") or text,
                    meaning="Flow showed a notice instead of accepting the submission; nothing was sent.",
                    next_action="retry_once", do="Read the notice text; retry once, else inspect with flow_inspect(what='error').",
                    started=False, charged=False, **extra)
    # Flow's own message texts (e.g. a toast quoting "You've reached your usage limit")
    low = text.lower()
    for fcode, (fname, fmsg) in FE.CODES.items():
        if fmsg and fmsg.lower()[:60] in low:
            return from_flow_code(fcode, fname, text, source=context or "submit", **extra)
    names = FE.names_in(text)
    if names:
        return from_flow_code(None, names[0], text, source=context or "submit", **extra)
    for rx, code, kind, nxt, meaning, do, dont in _COMPILED:
        if rx.search(text):
            started = extra.pop("started", None)
            if started is None and kind in ("slot", "paid_guard", "input", "settings", "prompt", "references",
                                            "generate_blocked", "project", "browser", "signed_out", "page",
                                            "profile_locked", "flow_down", "busy", "upload", "download", "upscale"):
                started = False
            return make(kind, code, text, meaning=meaning, next_action=nxt, do=do, dont=dont,
                        started=started, charged=(False if started is False else extra.pop("charged", None)),
                        needs_human=kind in ("signed_out", "profile_locked"),
                        retry_after_s=300 if kind == "flow_down" else None, **extra)
    return make("server", "SERVER_ERROR", text, meaning="An unexpected error.",
                next_action="retry_once", do="Retry once; if it repeats inspect with flow_inspect(what='error', id=<msg>).", **extra)


def from_session(sess: dict, **extra) -> dict | None:
    """Error object for a terminal generation session that did not fully succeed."""
    st = sess.get("status")
    errs = sess.get("errors") or []
    if st in ("failed", "partial") and errs:
        e = errs[0]
        return from_flow_code(e.get("code"), e.get("name"), e.get("message"), reasons=e.get("reasons"),
                              source="output", kind_hint=e.get("kind"), not_charged=e.get("notCharged"),
                              started=True, **extra)
    if st in ("lost", "timeout", "abandoned", "partial", "failed"):
        return from_text(sess.get("error") or st, context="track", started=True, **extra)
    return None


def nothing_started(err: dict) -> bool:
    return err.get("started") is False


# ---------------------------------------------------------------- catalogue
def catalogue() -> list[dict]:
    rows: list[dict] = []
    for code, (name, msg) in sorted(FE.CODES.items()):
        e = from_flow_code(code, name, msg)
        rows.append({"code": e["code"], "kind": e["kind"], "flow_code": code, "name": name,
                     "message": msg or FE.describe(code).get("message"),
                     "category": FE.category(code), "meaning": e["meaning"], "next": e["next"],
                     "do": e.get("do", ""), "dont": e.get("dont", ""),
                     "server": _server_text(e["kind"], code), "charged": "no" if e.get("started") is False else "see tile"})
    for rx, code, kind, nxt, meaning, do, dont in TEXT_RULES:
        rows.append({"code": code, "kind": kind, "flow_code": None, "name": None, "message": "API text matching /" + rx + "/",
                     "category": None, "meaning": meaning, "next": nxt, "do": do, "dont": dont,
                     "server": _server_text(kind, None), "charged": "no"})
    return rows


def _server_text(kind: str, code: int | None) -> str:
    if kind == "capacity":
        return "retries with backoff 60/180/600 s (3x); code 51 waits for a free slot"
    if kind == "unusual_activity":
        return ("the user's setting in the FlowPilot app: wait for them (default), pause N min, or refresh and go on; "
                "49: one refresh first; 50: no restart; N warnings in M min stop for the user; optional one-at-a-time minutes")
    if kind == "quota":
        return "blocks only that model (6 h, or until flow_recover(resume)); other models keep running"
    if kind in ("timeout", "flow_failed", "canceled", "lost"):
        return "one automatic resubmit on free models; paid models ask first"
    if kind == "click_unconfirmed":
        return "checks external sessions and the project's media before any resubmit"
    if kind in ("prompt", "settings", "references", "generate_blocked"):
        return "clears the prompt box and retries once (a picker flake: Esc first); mode mismatches are not retried"
    if kind in ("page", "browser"):
        return "reopens the project, relaunches Chrome (max 2 per 15 min)"
    if kind in ("signed_out", "profile_locked", "wrong_account"):
        return "pauses; resumes when the human fixed it"
    if kind == "upscale":
        return "the API re-asks up to 3 times"
    return "nothing automatic"


def explain(query: str | int) -> list[dict]:
    """Rows of the catalogue matching a code ('FLOW_12', 12, 'PUBLIC_ERROR_…', 'SIGNED_OUT') or a text."""
    q = str(query).strip()
    rows = catalogue()
    hits = [r for r in rows if r["code"].lower() == q.lower() or str(r.get("flow_code")) == q
            or (r.get("name") and r["name"].lower() == q.lower())]
    if hits:
        return hits
    low = q.lower()
    hits = [r for r in rows if r.get("name") and low in r["name"].lower()]
    if hits:
        return hits
    e = from_text(q)
    return [r for r in rows if r["code"] == e["code"]] or [
        {"code": e["code"], "kind": e["kind"], "meaning": e["meaning"], "next": e["next"], "do": e.get("do", "")}]


def catalogue_markdown() -> str:
    lines = ["# FlowPilot error catalogue", "",
             "Every error object carries `code`, `kind`, `next` (what you do), `do`/`dont`, `started`, `charged`, "
             "`server_did` and `shot`. `next` is one of: " + ", ".join(NEXT_ACTIONS) + ".", "",
             "| code | kind | Flow's text / API text | meaning | next | do | server does |",
             "|------|------|------------------------|---------|------|----|-------------|"]
    for r in catalogue():
        msg = (r.get("message") or "").replace("|", "\\|")
        lines.append(f"| {r['code']} | {r['kind']} | {msg[:110]} | {r['meaning']} | {r['next']} | {r.get('do','')} | {r['server']} |")
    return "\n".join(lines)
