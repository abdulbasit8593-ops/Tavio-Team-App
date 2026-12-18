"""The user's own rules for Flow's warnings and for speed (2026-10-29), kept in <dataDir>/mcp/flow_safety.json.

The user: "for unusual activity, I want the time for pause to be selected by me in my application. Rather than
automatically waiting for 10, 20 or 40 minutes, for too much traffic same thing". So the dispatcher no longer picks a
pause by itself; it does what this file says, and the dashboard (Settings, and the banner shown when Flow warns)
edits it through GET / PUT /api/flow-safety.

    flow49 / flow50      what to do on Flow's "unusual activity" (code 49) / "too much traffic" (code 50) on OUR submission:
                           action  "wait"     wait for the user: the queue stops until Resume (the default)
                                   "pause"    pause `minutes`, then go on by itself
                                   "refresh"  refresh FlowPilot's Flow tabs and go on at once
                           minutes the N of "pause" (also what the banner's "Pause N min" offers)
                         A 49 always gets ONE refresh of FlowPilot's own Flow tabs first; a 50 none (unless "refresh").
    slow_minutes         after the queue resumes from such a warning, one generation at a time for N minutes (0 = off)
    stop_after_hits      stop and wait for the user after N warnings (49s and 50s together) ...
    stop_window_minutes  ... within M minutes of work (time spent paused is not counted); stop_after_hits 0 = off
    pro_fallback         Nano Banana Pro's daily cap -> its items go as Nano Banana 2.1 until Pro is tried again
    max_in_flight        generations in flight on the account at once, every project lane together (Flow's own
                         limit, config flowMaxConcurrent = 25, by default; it was a fixed 6)
    pacing_seconds       seconds between two Generate clicks, account-wide (config mcpPacingSeconds = 8 by default)
    uploads_at_once      pictures FlowPilot's MCP uploads may have travelling to Flow at the same time (1-10)

Reading never fails: a missing or broken file gives the defaults, and a bad value in a hand-edited file falls back to its
default. Writing (save) refuses bad values with a plain sentence, so the dashboard can show it."""
from __future__ import annotations

import copy
import json
from pathlib import Path

from app.config import CFG
from app.logger import iso_now_z

FILE = "flow_safety.json"
ACTIONS = ("wait", "pause", "refresh")
EVENTS = {49: "flow49", 50: "flow50"}
NAMES = {49: "unusual activity", 50: "too much traffic"}
MAX_MINUTES = 24 * 60
UPLOADS_MAX = 10

_cache: dict[str, tuple[tuple, dict]] = {}      # path -> ((mtime_ns, size), settings)


def flow_limit() -> int:
    """Flow's own limit of generations at once (config flowMaxConcurrent): the most max_in_flight may be."""
    return max(1, int(CFG.flowMaxConcurrent or 25))


def defaults() -> dict:
    return {
        "flow49": {"action": "wait", "minutes": 10},
        "flow50": {"action": "wait", "minutes": 15},
        "slow_minutes": 0,
        "stop_after_hits": 3,
        "stop_window_minutes": 30,
        "pro_fallback": True,
        "max_in_flight": flow_limit(),
        "pacing_seconds": float(CFG.mcpPacingSeconds or 8),
        "uploads_at_once": 5,
    }


def path(root: Path | None = None) -> Path:
    return Path(root or CFG.mcp_dir) / FILE


def _int(v, lo: int, hi: int) -> int:
    n = int(float(v))
    if n < lo or n > hi:
        raise ValueError
    return n


def _clean(raw: dict, strict: bool) -> dict:
    """Defaults overlaid with the valid values of `raw`. strict: a bad value raises ValueError(plain sentence)."""
    out = defaults()

    def bad(msg: str) -> None:
        if strict:
            raise ValueError(msg)

    for code, key in EVENTS.items():
        rule = raw.get(key)
        if rule is None:
            continue
        if not isinstance(rule, dict):
            bad(f"{key} must be an object like {{\"action\": \"wait\", \"minutes\": 10}}.")
            continue
        if "action" in rule:
            if rule["action"] in ACTIONS:
                out[key]["action"] = rule["action"]
            else:
                bad(f"{key}.action must be one of {', '.join(ACTIONS)} (what to do on Flow's '{NAMES[code]}').")
        if "minutes" in rule:
            try:
                out[key]["minutes"] = _int(rule["minutes"], 1, MAX_MINUTES)
            except (TypeError, ValueError):
                bad(f"{key}.minutes must be a whole number of minutes from 1 to {MAX_MINUTES}.")
    for key, lo, hi, what in (("slow_minutes", 0, MAX_MINUTES, "minutes of one-at-a-time after a resume (0 = off)"),
                              ("stop_after_hits", 0, 50, "warnings before FlowPilot stops and waits for you (0 = off)"),
                              ("stop_window_minutes", 1, MAX_MINUTES, "minutes of work the warnings are counted in"),
                              ("max_in_flight", 1, flow_limit(), "generations at once (Flow allows at most "
                                                                  f"{flow_limit()})"),
                              ("uploads_at_once", 1, UPLOADS_MAX, "uploads at once")):
        if key in raw and raw[key] is not None:
            try:
                out[key] = _int(raw[key], lo, hi)
            except (TypeError, ValueError):
                bad(f"{key} must be a whole number from {lo} to {hi}: {what}.")
    if raw.get("pacing_seconds") is not None:
        try:
            v = float(raw["pacing_seconds"])
            if not 1 <= v <= 300:
                raise ValueError
            out["pacing_seconds"] = round(v, 1)
        except (TypeError, ValueError):
            bad("pacing_seconds must be a number of seconds from 1 to 300 (the gap between two Generate clicks).")
    if "pro_fallback" in raw and raw["pro_fallback"] is not None:
        if isinstance(raw["pro_fallback"], bool):
            out["pro_fallback"] = raw["pro_fallback"]
        else:
            bad("pro_fallback must be true or false.")
    if raw.get("updatedAt"):
        out["updatedAt"] = raw["updatedAt"]
    return out


def load(root: Path | None = None) -> dict:
    """The settings now (a copy): the file's valid values over the defaults. Cached until the file changes."""
    p = path(root)
    try:
        st = p.stat()
        sig = (st.st_mtime_ns, st.st_size)
    except OSError:
        return defaults()
    hit = _cache.get(str(p))
    if hit and hit[0] == sig:
        return copy.deepcopy(hit[1])
    try:
        raw = json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        raw = {}
    s = _clean(raw if isinstance(raw, dict) else {}, strict=False)
    _cache[str(p)] = (sig, s)
    return copy.deepcopy(s)


def save(patch: dict, root: Path | None = None) -> dict:
    """Merge `patch` (any subset, e.g. {"flow49": {"action": "pause"}}) into the saved settings and write them.
    Raises ValueError with a plain sentence for a bad value; nothing is written then."""
    if not isinstance(patch, dict):
        raise ValueError("The settings must be a JSON object.")
    cur = load(root)
    merged = copy.deepcopy(cur)
    for k, v in patch.items():
        if k in ("updatedAt",):
            continue
        if k not in merged:
            raise ValueError(f"Unknown setting '{k}'.")
        if isinstance(merged[k], dict) and isinstance(v, dict):
            merged[k] = {**merged[k], **v}
        else:
            merged[k] = v
    clean = _clean(merged, strict=True)
    clean["updatedAt"] = iso_now_z()
    from app.mcp.ledger import _atomic_write
    _atomic_write(path(root), clean)
    _cache.pop(str(path(root)), None)
    return load(root)


def action_text(rule: dict, code: int | None = None) -> str:
    """What a rule does, in plain words: 'wait for you', 'pause 10 min, then go on', 'refresh and go on at once'."""
    a = (rule or {}).get("action")
    first = "refresh once, then " if code == 49 and a != "refresh" else ""
    if a == "pause":
        return f"{first}pause {rule.get('minutes')} min, then go on"
    if a == "refresh":
        return "refresh and go on at once"
    return f"{first}wait for you (Resume)"
