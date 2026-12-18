"""Referencing images with "@" in Flow's prompt box.

Flow's own behaviour (verified live, 2026-10-05):
  * "@" typed at the start of the prompt or right after whitespace opens Flow's
    asset picker with its search box focused; "@" right after any other
    character is plain text.
  * Typing a name filters the picker; Enter takes the highlighted (first)
    entry, a click on another entry + "Add to prompt" takes that one.
  * Flow then puts a chip in the text
        <span class="mention-chip" data-mention-id="<media id>"
              data-reference-type="media">Name.png</span>
    and attaches the image as a reference, by mode:
        image, video ingredients  one more ingredient (Veo uses 3, more are shown
                                  disabled; Veo ingredients need an 8s duration)
        video frames              the Start frame when it is empty, else the End
                                  frame when it is empty, else it REPLACES the
                                  Start frame
    A chip whose image is no longer a reference (a replaced start frame) stays
    in the text, marked `mention-chip-invalid`.

In the API a mention is written inline in the prompt:
    @[Name.png]                 by Flow's name for the image
    @[Name.png](<media id>)     exact (two images can share a name)
"""
from __future__ import annotations

import asyncio
import re

from app.engine.human import human_move_and_click
from app.engine.js_assets import js

MENTION_RE = re.compile(r"@\[([^\]\n]{1,200})\](?:\(([0-9a-fA-F-]{36})\))?")
EDITOR = 'div.ProseMirror[contenteditable="true"]'
_EDITOR_TEXT = """() => {
  const el = document.querySelector('flow-prompt-box div.ProseMirror[contenteditable="true"]');
  if (!el) return null;
  const c = el.cloneNode(true);
  c.querySelectorAll(".ProseMirror-trailingBreak, .prosemirror-placeholder").forEach((n) => n.remove());
  return (c.textContent || "").replace(/\\u00a0/g, " ");
}"""
_IN_EDITOR = "() => !!(document.activeElement && document.activeElement.closest('.ProseMirror'))"


class MentionError(RuntimeError):
    pass


def parse_prompt(prompt: str) -> list[dict]:
    """[{text}, {mention: {name, mediaId}}, ...] in order."""
    parts: list[dict] = []
    pos = 0
    for m in MENTION_RE.finditer(prompt or ""):
        if m.start() > pos:
            parts.append({"text": prompt[pos:m.start()]})
        parts.append({"mention": {"name": m.group(1).strip(), "mediaId": m.group(2)}})
        pos = m.end()
    if pos < len(prompt or ""):
        parts.append({"text": prompt[pos:]})
    return parts


def has_mentions(prompt: str | None) -> bool:
    return bool(prompt and MENTION_RE.search(prompt))


def mentions_in(prompt: str | None) -> list[dict]:
    return [p["mention"] for p in parse_prompt(prompt or "") if "mention" in p]


def plain_text(prompt: str | None) -> str:
    """The prompt as Flow's box reads once typed: each mention becomes its name."""
    return MENTION_RE.sub(lambda m: m.group(1).strip(), prompt or "")


async def prompt_state(page) -> dict:
    """Text, @ chips, frames and ingredients of Flow's prompt box (prompt_state.js)."""
    return await page.evaluate(js("prompt_state"))


async def _menu(page, action: str, **kw):
    return await page.evaluate(js("mention_menu"), {"action": action, **kw})


async def _wait(cond, timeout_s: float, step_s: float = 0.15):
    deadline = asyncio.get_running_loop().time() + timeout_s
    while True:
        v = await cond()
        if v:
            return v
        if asyncio.get_running_loop().time() >= deadline:
            return None
        await asyncio.sleep(step_s)


async def _menu_open(page) -> bool:
    st = await _menu(page, "state")
    return bool(st.get("open"))


async def _back_to_editor(page) -> None:
    """Put the caret at the end of the prompt text. Focus only - a click could
    land on a chip and select it."""
    if not await page.evaluate(_IN_EDITOR):
        await page.locator(EDITOR).first.focus()
    await page.keyboard.press("Control+End")


async def _quiet(page, polls: int = 3, step_s: float = 0.15, timeout_s: float = 3.0) -> None:
    """Wait until Flow stops re-drawing the prompt box (after a mention it
    loads the image and re-marks the chips; typing meanwhile can land in the
    wrong place)."""
    html = "() => (document.querySelector('flow-prompt-box') || {}).innerHTML || ''"
    last, same = None, 0
    deadline = asyncio.get_running_loop().time() + timeout_s
    while asyncio.get_running_loop().time() < deadline:
        cur = await page.evaluate(html)
        same = same + 1 if cur == last else 0
        last = cur
        if same >= polls:
            return
        await asyncio.sleep(step_s)


async def _close_menu(page) -> None:
    for _ in range(3):
        if not await _menu_open(page):
            break
        await page.keyboard.press("Escape")
        await asyncio.sleep(0.3)
    await _back_to_editor(page)


async def _type_text(page, text: str, last: str, log) -> str:
    """Type plain text; returns the last character typed.

    An "@" at the start or after whitespace cannot be plain text in Flow's
    prompt: it opens the image menu, and closing the menu deletes it. Such an
    "@" is left out (with a warning) - write @[name] to reference an image."""
    out = []
    i = 0
    dropped = 0
    while i < len(text):
        ch = text[i]
        prev = out[-1] if out else last
        if ch == "@" and (not prev or prev.isspace()):
            dropped += 1
            i += 1
            if i < len(text) and text[i] == " " and (not prev or prev.isspace()):
                i += 1                         # no double space where the "@" was
            continue
        out.append(ch)
        i += 1
    if dropped:
        log("warn", f'Left out {dropped} "@" that would open Flow\'s image menu (an "@" at the start or after a '
                    "space references an image there) - write @[name] to reference one.")
    typed = "".join(out)
    if typed:
        await page.keyboard.type(typed, delay=12)
        return typed
    return ""


async def _type_mention(page, mention: dict, log) -> dict:
    """Pick one image through Flow's own "@" menu. Returns the chip Flow made."""
    from app.services.flow_rpc import STORE as RPC

    name = (mention.get("name") or "").strip()
    mid = mention.get("mediaId")
    before = await prompt_state(page)
    n_before = len(before.get("mentions") or [])

    text = await page.evaluate(_EDITOR_TEXT) or ""
    if text and not text[-1].isspace():
        await page.keyboard.type(" ")
    await page.keyboard.type("@")
    if not await _wait(lambda: _menu_open(page), 3.0):
        raise MentionError(f'Typing "@" did not open Flow\'s image menu (for "{name}").')

    async def settled(query: str) -> dict:
        await page.keyboard.press("Control+A")
        await page.keyboard.type(query, delay=20)
        last, same = None, 0
        st: dict = {}
        for _ in range(16):            # up to ~3 s for the filtered list to settle
            await asyncio.sleep(0.2)
            st = await _menu(page, "state")
            key = (st.get("search"), st.get("count"), tuple(i.get("title") for i in st.get("items") or []))
            same = same + 1 if key == last else 0
            last = key
            if same >= 2 and st.get("count"):
                break
        return st

    cands = ([mid] + RPC.locators_for(mid)) if mid else []
    queries = [name]
    short = re.split(r"…|\.\.\.", name)[0].strip()
    if short and short != name:
        queries.append(short)
    found: dict = {}
    for q in queries:
        await settled(q)
        found = await _menu(page, "find", cands=cands, name=name)
        if found.get("index", -1) >= 0:
            break
    idx = found.get("index", -1)
    if idx < 0:
        shown = [i.get("title") for i in (found.get("items") or [])][:8]
        await _close_menu(page)              # closing the menu deletes the "@"
        now = await page.evaluate(_EDITOR_TEXT) or ""
        if now != text and now.startswith(text) and len(now) - len(text) <= 2:
            await page.keyboard.press("Backspace")   # the space typed before it
        raise MentionError(f'No image called "{name}" in this project\'s @ menu'
                           + (f" (it shows: {', '.join(shown)})" if shown else " (no match)") + ".")
    if found.get("sameTitle", 0) > 1 and not mid:
        log("warn", f'{found["sameTitle"]} images are called "{found.get("title")}" - took the first; '
                    "write @[name](mediaId) to pick an exact one.")

    if idx == found.get("activeIndex", 0):
        await page.keyboard.press("Enter")
        via = "enter"
    else:
        item = (await page.evaluate_handle(js("mention_menu"), {"action": "item", "index": idx})).as_element()
        if not item:
            raise MentionError(f'The @ menu entry for "{name}" disappeared.')
        await human_move_and_click(page, item, log)
        await asyncio.sleep(0.3)
        add = (await page.evaluate_handle(js("mention_menu"), {"action": "add"})).as_element()
        if not add:
            raise MentionError('Flow\'s @ menu shows no "Add to prompt" button.')
        await human_move_and_click(page, add, log)
        via = "click"

    async def new_chip():
        st = await prompt_state(page)
        ms = st.get("mentions") or []
        return st if len(ms) > n_before else None

    after = await _wait(new_chip, 4.0)
    if not after:
        raise MentionError(f'Flow did not add a chip for "{name}".')
    chip = after["mentions"][-1]
    if mid and chip.get("mediaId") != mid:
        raise MentionError(f'Flow referenced a different image for "{name}" '
                           f'({chip.get("mediaId")} instead of {mid}).')
    await _back_to_editor(page)
    return {**chip, "via": via}


async def type_prompt(page, prompt: str, log) -> dict:
    """Clear Flow's prompt text and type `prompt`; each @[name](id) is picked
    through Flow's own "@" menu, so Flow makes the chip and attaches the image
    exactly as a person typing would. Line breaks become spaces (Enter would
    submit). The result is checked against Flow's box: the words between the
    chips and the chips themselves must be what was asked for, otherwise
    nothing may be generated from it.
    Returns {ok, text, mentions, state} or {ok: False, error, state}."""
    from app.engine.health import ensure_editor
    flat = re.sub(r"[\r\n]+", " ", prompt or "")
    parts = parse_prompt(flat)
    ready = await ensure_editor(page, log)
    if not ready.get("ok"):
        return ready
    if not await clear_text(page):
        return {"ok": False, "error": "Could not empty Flow's prompt box before typing."}

    picked: list[dict] = []
    words: list[str] = []          # the text typed between the chips
    last = ""
    after_mention = False
    for part in parts:
        if "text" in part:
            t = part["text"]
            if t:
                await _back_to_editor(page)
                ends_space = (await page.evaluate(_EDITOR_TEXT) or "")[-1:].isspace()
                if after_mention and ends_space:
                    if t.startswith(" "):
                        t = t[1:]                       # Flow already put a space after the chip
                    elif not t[0].isspace():
                        await page.keyboard.press("Backspace")   # "chip," not "chip ,"
                typed = await _type_text(page, t, last, log) if t else ""
                if typed:
                    words.append(typed)
                    last = typed[-1]
                    tail = (await page.evaluate(_EDITOR_TEXT) or "").replace("\u00a0", " ")
                    if _squash(tail)[-len(_squash(typed)):] != _squash(typed) and _squash(typed):
                        state = await prompt_state(page)
                        return {"ok": False, "state": state,
                                "error": f'Flow\'s prompt box did not take "{typed.strip()[:40]}" where it belongs '
                                         f'(it reads "{(state.get("text") or "")[:120]}").'}
            after_mention = False
        else:
            chip = await _type_mention(page, part["mention"], log)
            log("info", f'Referenced "{chip.get("name")}" with @ ({chip.get("mediaId")}).')
            picked.append(chip)
            await settled_state(page)
            await _quiet(page)
            last = " "
            after_mention = True
    try:
        await page.evaluate(js("prosemirror_dispatch_input"), EDITOR)
    except Exception:
        pass
    state = await settled_state(page)
    got_words = _squash("".join(state.get("segments") or []))
    want_words = _squash("".join(words))
    got_ids = [m.get("mediaId") for m in state.get("mentions") or []]
    want_ids = [c.get("mediaId") for c in picked]
    if got_words != want_words or got_ids != want_ids:
        return {"ok": False, "state": state,
                "error": "Flow's prompt box does not read as the prompt: "
                         f'it shows "{(state.get("text") or "")[:160]}" with {len(got_ids)} @ reference(s) '
                         f"(expected {len(want_ids)})."}
    return {"ok": True, "text": state.get("text", ""), "mentions": picked, "state": state}


def _squash(text: str | None) -> str:
    return re.sub(r"[^a-z0-9]+", "", (text or "").lower())


async def clear_text(page) -> bool:
    """Empty the prompt text (the attached references stay). Verified: a
    click can land on a chip or an overlay can still be closing, so it is
    re-tried until Flow's box reads empty."""
    box = await page.wait_for_selector(EDITOR, timeout=8000)
    if not box:
        return False
    for attempt in range(3):
        await box.focus()
        if not await page.evaluate(_IN_EDITOR):
            await box.click(position={"x": 4, "y": 4})
        await asyncio.sleep(0.25 + 0.25 * attempt)
        await page.keyboard.press("Control+A")
        await asyncio.sleep(0.1)
        await page.keyboard.press("Backspace")
        await asyncio.sleep(0.25)
        st = await prompt_state(page)
        if st.get("ok") and not st.get("text") and not st.get("mentions"):
            return True
    return False


async def clear_prompt_box(page, log) -> dict:
    """Flow's own "Clear prompt" (the x in the prompt box): empties the text AND
    takes off every frame / ingredient. Falls back to clearing the text and
    removing the references one by one when the button is not shown."""
    from app.engine.health import ensure_editor
    ready = await ensure_editor(page, log)
    if not ready.get("ok"):
        return ready
    btn = page.locator('flow-prompt-box button[aria-label="Clear prompt"]').first
    if await btn.count():
        handle = await btn.element_handle()
        await human_move_and_click(page, handle, log)

        async def empty():
            st = await prompt_state(page)
            refs = [v for v in ((st.get("frames") or {}).get("start"), (st.get("frames") or {}).get("end")) if v]
            return st if (st.get("ok") and not st.get("text") and not st.get("mentions")
                          and not refs and not st.get("ingredients") and not st.get("loading")) else None
        if await _wait(empty, 3.0, 0.2):
            return {"ok": True, "via": "clear button"}
    from app.engine.media import clear_references
    if not await clear_text(page):
        return {"ok": False, "error": "Could not empty Flow's prompt box."}
    r = await clear_references(log)
    return {**r, "via": "one by one"} if r.get("ok") else r


async def settled_state(page, timeout_s: float = 4.0) -> dict:
    """prompt_state once every attached image has loaded (a chip shows its
    image a moment after Flow attaches it; until then its id is unknown)."""
    async def ready():
        st = await prompt_state(page)
        return st if not st.get("ok") or not st.get("loading") else None
    return await _wait(ready, timeout_s, 0.25) or await prompt_state(page)
