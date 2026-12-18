"""Typing the prompt and pressing Generate.

set_prompt       types into Flow's ProseMirror prompt box and verifies the read-back
generate_prompt  presses Generate and returns Flow's own verdict: the media ids
                 of the outputs, or Flow's error (see the function).
"""
import re

from app.engine.state import STATE
from app.engine.pagectx import current_page
from app.engine.js_assets import js
from app.engine.human import random_delay, human_move_and_click, capture_failure
from app.engine.browser import refresh_active_page
from app.engine.flow_state import get_flow_state


async def set_prompt(text, log):
    """Type `text` into Flow's prompt box (cleared first). Inline mentions
    @[name] / @[name](mediaId) are picked through Flow's own "@" menu, which
    also attaches each image as a reference (app/engine/mentions.py). Line
    breaks become spaces: Enter would submit."""
    from app.engine.mentions import MentionError, mentions_in, plain_text, type_prompt

    page = await refresh_active_page(log)
    if not page:
        return {"ok": False, "error": "Browser not active."}
    flat = re.sub(r"[\r\n]+", " ", str(text or ""))
    n = len(mentions_in(flat))
    shown = plain_text(flat)
    log("info", f"Typing the prompt{f' with {n} @ reference(s)' if n else ''}: "
                f"\"{shown[:60]}{'...' if len(shown) > 60 else ''}\"")
    try:
        r = await type_prompt(page, flat, log)
        if not r.get("ok"):
            raise MentionError(r.get("error") or "the prompt could not be typed")
        verified = r.get("text") or ""
        if _squash(verified) != _squash(shown):
            log("warn", f"Flow's prompt box reads \"{verified[:80]}\" - expected \"{shown[:80]}\".")
        else:
            log("success", "Prompt typed and verified in Flow's prompt box.")
        return {"ok": True, "verifiedText": verified, "mentions": r.get("mentions") or [], "state": r.get("state")}
    except Exception as err:
        log("error", f"Could not type the prompt: {err}")
        await capture_failure(page, "set_prompt", log)
        return {"ok": False, "error": str(err)}


def _squash(text: str | None) -> str:
    return re.sub(r"[^a-z0-9]+", "", (text or "").lower())


def _chunks(squashed: str, n: int = 48) -> list[str]:
    return [squashed[i:i + n] for i in range(0, len(squashed), n)]


def prompt_keys(state: dict) -> list[str]:
    """What identifies this prompt inside Flow's generation request: the typed
    words between the @ chips (Flow sends them as separate segments) and the
    media id of every chip. Squashed to letters and digits, in 48-character
    pieces that cover the WHOLE text: several submissions are answered at once
    (images when they are done), and prompts often share their first words
    (2026-10-22: five frames starting "Photorealistic endoscope photograph
    inside a human intestine" took each other's answers)."""
    keys = [k for seg in (state.get("segments") or []) for k in _chunks(_squash(seg))]
    keys = [k for k in keys if len(k) >= 3]
    keys += [_squash(m.get("mediaId")) for m in (state.get("mentions") or []) if m.get("mediaId")]
    if not keys and state.get("text"):
        keys = _chunks(_squash(state["text"]))
    return keys


def _carries_prompt(body: str | None, keys) -> bool:
    if isinstance(keys, str):
        keys = [keys]
    keys = [k for k in (keys or []) if k]
    if not keys or not body:
        return False
    try:
        from urllib.parse import unquote_plus
        body = unquote_plus(body)
    except Exception:
        pass
    squashed = _squash(body)
    return all(k in squashed for k in keys)


def _is_generation_rpc(rpc: str | None) -> bool:
    """Flow's generation endpoints. Other RPCs carry the prompt too - its
    event log (WuwhI, "MEDIA_GENERATION") is answered at once, before the
    generation itself - and must never be taken for the submission."""
    from app.services.flow_rpc import SUBMIT_RPCS
    return bool(rpc) and rpc in SUBMIT_RPCS


def _is_submit_call(entry: dict, keys) -> bool:
    """The answered request that STARTED this generation: one of Flow's
    generation RPCs whose request body carries the prompt we just typed."""
    return (entry.get("method") == "POST" and _is_generation_rpc(entry.get("rpc"))
            and _carries_prompt(entry.get("request"), keys))


def find_submit_answer(seq: int, keys, taken=()) -> dict | None:
    """Flow's answer to the submission whose request carried `keys`, logged after NET entry `seq` (None while
    Flow has not answered); answers whose seq is in `taken` belong to other submissions. Image submissions are
    answered only when the images are done."""
    from app.services.flow_rpc import NET
    return next((e for e in NET.since(seq) if e["seq"] not in taken and _is_submit_call(e, keys)), None)


def read_verdict(verdict: dict, notice: str | None = None) -> dict:
    """Flow's answer to a generation request -> {ok, mediaIds, workflowIds, credits, rpc, httpStatus} when it
    accepted, {ok: False, error, flowError} when it refused."""
    from app.services.flow_rpc import parse_submit
    errs = verdict.get("errors") or []
    status = verdict.get("status") or 0
    sub = parse_submit(verdict.get("body"))
    if errs or status >= 400 or (not sub["mediaIds"] and status >= 300):
        e = errs[0] if errs else {"message": f"Flow answered HTTP {status}."}
        msg = e.get("message") or e.get("rawMessage") or notice or f"Flow answered HTTP {status}."
        return {"ok": False, "error": msg,
                "flowError": {**e, "httpStatus": status, "rpc": verdict.get("rpc"), "notice": notice}}
    return {"ok": True, "rpc": verdict.get("rpc"), "httpStatus": status, "mediaIds": sub["mediaIds"],
            "workflowIds": sub["workflowIds"], "credits": sub["credits"]}


async def read_flow_notice(page) -> str | None:
    """The text of a toast / snackbar / alert Flow is showing right now, if any
    (refusals like "You've reached your usage limit" appear there)."""
    try:
        return await page.evaluate(js("flow_notice"))
    except Exception:
        return None


async def generate_prompt(log, confirm_timeout_s: float = 35.0, answer_timeout_s: float = 120.0):
    """Press Generate and return Flow's OWN verdict on the submission.

    After the click Flow sends one request that carries the prompt (video
    submissions are answered within seconds; an image submission is answered
    when the images are DONE, ~20 s or more). Its answer decides:
      * accepted -> {ok: True, status: "submitted", mediaIds: [...], workflowIds: [...]}
        (one media id per requested output - the tracker follows exactly these)
      * refused  -> {ok: False, error: <Flow's message>, flowError: {code, name, message, ...}}
      * sent, but no answer within `answer_timeout_s` -> {ok: True, status: "sent",
        mediaIds: []}: Flow is still working on it; the tracker claims the outputs
        by prompt when Flow reports them.
    Both accepted answers carry `clickedAtMs`, when Generate was pressed.
    A toast Flow shows meanwhile is read as well. When no request leaves the
    page within `confirm_timeout_s`, the click did not register: that is a
    failure - the API never presses Generate again on its own (a blind retry
    could start a duplicate, paid generation)."""
    import asyncio
    import time as _time

    from app.services.flow_rpc import NET

    page = current_page()
    if not page:
        return {"ok": False, "error": "Browser not active."}

    log("info", "Pressing Generate...")
    try:
        btn_handle = await page.evaluate_handle(js("find_gen_btn"))
        button = btn_handle.as_element()
        if not button:
            raise Exception('Generate button (aria-label="Start generation") not found - is a project open?')
        if not await button.is_visible() or not await button.is_enabled() \
                or (await button.get_attribute("aria-disabled")) == "true":
            raise Exception("The Generate button is disabled - the prompt is empty, or Flow is still busy.")

        from app.engine.mentions import prompt_state
        state = await prompt_state(page)
        prompt_text = state.get("text") or ""
        prompt_key = prompt_keys(state)
        seq0, rseq0 = NET.seq, NET.req_seq
        notice_before = await read_flow_notice(page)
        # When Generate was pressed: Flow stamps the outputs at about this time,
        # so outputs claimed by prompt later are matched against it.
        clicked_ms = int(_time.time() * 1000)
        await human_move_and_click(page, button, log)

        started = _time.monotonic()
        verdict = None
        sent = None
        notice = None
        while True:
            calls = [e for e in NET.since(seq0) if _is_submit_call(e, prompt_key)]
            if calls:
                verdict = calls[0]
                break
            if sent is None:
                reqs = [r for r in NET.requests_since(rseq0)
                        if _is_generation_rpc(r.get("rpc")) and _carries_prompt(r.get("post"), prompt_key)]
                if reqs:
                    sent = reqs[0]
                    log("info", f"Flow sent the generation request ({sent['rpc']}); waiting for its answer...")
            n = await read_flow_notice(page)
            if n and n != notice_before and not notice:
                notice = n
            waited = _time.monotonic() - started
            if sent is None and waited > confirm_timeout_s:
                break
            if sent is not None and waited > answer_timeout_s:
                break
            await asyncio.sleep(0.25 if sent is None else 0.5)

        if verdict is not None:
            v = read_verdict(verdict, notice)
            if not v["ok"]:
                log("error", f"Google Flow refused the generation: {v['error']}"
                             + (f" ({v['flowError'].get('name')})" if v["flowError"].get("name") else ""))
                return v
            log("success", f"Google Flow accepted the generation ({len(v['mediaIds'])} output(s): "
                           f"{', '.join(m[:8] for m in v['mediaIds']) or 'ids not in the answer'}).")
            await random_delay(400, 700)
            return {**v, "status": "submitted", "details": verdict.get("path"), "notice": notice,
                    "prompt": prompt_text, "clickedAtMs": clicked_ms}

        if sent is not None:
            log("info" if answer_timeout_s < 60 else "warn",
                f"Flow took the generation request and has not answered after {int(answer_timeout_s)} s; "
                "it is still working on it - its answer (or the outputs, by prompt) is matched when it comes.")
            # netSeq + promptKey: the tracker reads Flow's late answer (ids, or a refusal) from NET.
            return {"ok": True, "status": "sent", "details": f"batchexecute:{sent['rpc']}", "rpc": sent["rpc"],
                    "notice": notice, "mediaIds": [], "workflowIds": [], "credits": None, "prompt": prompt_text,
                    "clickedAtMs": clicked_ms, "netSeq": seq0, "promptKey": prompt_key}

        if notice:
            log("error", f"Google Flow refused the generation: {notice}")
            return {"ok": False, "error": notice, "flowError": {"message": notice, "source": "toast"}}

        await capture_failure(page, "generate_submit", log)
        return {"ok": False, "error": (f"Flow sent no generation request within {int(confirm_timeout_s)} s of the "
                                       "Generate click, so nothing was submitted (the click did not register, or "
                                       "the page is busy). Not retried automatically to avoid a duplicate generation.")}
    except Exception as err:
        log("error", f"Failed in generatePrompt: {err}")
        await capture_failure(page, "generate_submit", log)
        return {"ok": False, "error": str(err)}
