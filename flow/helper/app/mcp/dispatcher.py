"""The single background worker behind flow_generate / flow_wait / flow_recover.

    queue (ledger attempts) -> preflight (browser, sign-in, project) -> resolve
    references -> credit gate -> submit_generation() -> track the session ->
    classify the outcome -> retry / pause / requeue per the error model ->
    ledger + notices.

Rules it enforces (docs/MCP_PLAN.md §7-8): never more than Flow's slots (config flowMaxConcurrent),
at most the user's "max generations at once" (dashboard, app/mcp/safety.py; Flow's 25 by default) in flight on the
account across every project lane, at most `max_parallel` per batch, >= the user's "seconds between submits" between
Generate clicks, one submission per project tab at a time, automatic
resubmits only on free or approved-routine models, a lost or unconfirmed click is verified against Flow's
records before anything is resubmitted, and every mechanical recovery is written into `server_did`.

Queue entries and the running list are keyed by ATTEMPT - (project, tag, attempt n) - never by tag alone: a tag
sent twice used to leave its first attempt queued forever or drop its finish (2026-10-29).

Flow's warnings - code 49 "unusual activity" and code 50 "too much traffic" on our own submission - are handled the way
the USER chose in the FlowPilot dashboard (app/mcp/safety.py, <dataDir>/mcp/flow_safety.json; 2026-10-29, replacing the
automatic 10/20/40-min ladder, the fixed 15-min code-50 pause and the fixed hour of slow mode): wait for the user (the
default), pause N minutes, or refresh and go on at once. A 49 always gets ONE refresh of FlowPilot's own Flow tabs; a 50
never restarts anything. After a resume, optionally one generation at a time for N minutes; N warnings within M minutes
of work stop the queue for the user. A model's quota blocks only that model - except Nano Banana Pro's daily cap, whose
items go as Nano Banana 2.1 until Pro is tried again (pro_fallback).
"""
from __future__ import annotations

import asyncio
import copy
from contextlib import nullcontext as _nullcontext
import time
from datetime import datetime, timedelta, timezone

from app.config import CFG
from app.logger import LOG, iso_now_z
from app.mcp import backend, errors as E, refs as R, safety
from app.mcp.ledger import ledger, normalize_prompt

ACTIVE = ("queued", "preparing", "submitting", "submitted", "generating", "reconciling", "blocked")
TERMINAL = ("complete", "partial", "failed", "canceled", "lost", "retried")
CAPACITY_BACKOFF_S = (60, 180, 600)
RELAUNCH_CAP = (2, 900)          # at most 2 relaunch cycles per 15 minutes
FLAKE_LIMIT = 3                  # consecutive UI flakes before the queue pauses as ui_changed
SLOW_GAP_S = 30.0                     # in the user's one-at-a-time minutes after a warning: 30 s between submits
SAFETY_REASONS = ("unusual_activity", "flow49_stop")   # the pauses Flow's 49 / 50 cause (the dashboard's banner)
WAIT_QUIET_S = 12 * 3600              # the tracker polls slowly while the queue waits for the user (until Resume)
BANNER_KEEP_S = 15 * 60               # the banner still shows an event this long after the queue went on
QUOTA_BLOCK_S = 6 * 3600              # a model's quota (daily cap) blocks that model this long; flow_recover(resume) lifts it
QUOTA_PHASE = "blocked: model quota"
RECONCILE_GIVE_UP_S = 24 * 3600       # Tavio helper: an in-flight take whose Flow records stay unreadable this long fails
PRO_MODEL, PRO_FALLBACK = "Nano Banana Pro", "Nano Banana 2.1"
PRO_PROBE_AFTER_S = 6 * 3600          # Pro is tried again with one item after 6 h, or at local midnight if sooner
PRO_REFAILED_S = 1800                 # Pro items the cap failed this recently are sent again as 2.1 when it is reached
RANK_FRONT, RANK_HIGH, RANK_NORMAL = 0, 1, 2   # queue sections: retries / reconciles, priority='high', the rest (FIFO in each)
STOP_TEXT = ("Google Flow said '{what}' {hits} times within {window} minutes of work, so FlowPilot stopped sending work. "
             "Please look at the Flow window in Chrome. When it looks normal again, press Resume in the FlowPilot app, "
             "or tell Claude to resume (flow_recover(level='resume')).")


def _settings() -> dict:
    """The user's Flow-safety and speed settings (app/mcp/safety.py), next to the ledger this dispatcher writes."""
    return safety.load(ledger.root)


def _iso(wall: float | None) -> str | None:
    return datetime.fromtimestamp(wall, tz=timezone.utc).isoformat(timespec="seconds") if wall else None


def _hhmm(wall: float | None) -> str:
    return datetime.fromtimestamp(wall).strftime("%H:%M") if wall else "?"


def _pro_probe_at(since: float) -> float:
    """When Nano Banana Pro is tried again after its daily cap: Flow does not say when the cap resets, so 6 hours later,
    or at the next local midnight when that comes sooner."""
    t = datetime.fromtimestamp(since)
    midnight = (t + timedelta(days=1)).replace(hour=0, minute=0, second=0, microsecond=0).timestamp()
    return min(since + PRO_PROBE_AFTER_S, midnight)


def _is_pro(model: str | None) -> bool:
    from app.engine.settings import canonical_model
    return canonical_model(model) == PRO_MODEL


def _now() -> float:
    return time.monotonic()


def _wall(mono: float | None) -> float | None:
    """A monotonic time as wall-clock seconds (what the ledger keeps across restarts)."""
    return None if not mono else time.time() + (mono - _now())


def _mono(wall: float | None) -> float:
    return 0.0 if not wall else _now() + (float(wall) - time.time())


def _ts_to_sec(iso: str | None) -> float:
    if not iso:
        return 0.0
    try:
        return datetime.fromisoformat(iso.replace("Z", "+00:00")).timestamp()
    except Exception:
        return 0.0


class Dispatcher:
    def __init__(self) -> None:
        self.queue: list[tuple[str, str, int | None]] = []        # (project, tag, attempt n) in order
        self.rank: dict[tuple, int] = {}                          # queue key -> RANK_* (its section of the queue)
        self.not_before: dict[tuple, float] = {}                  # queue key -> monotonic time
        self.running: dict[str, tuple[str, str, int | None]] = {}  # generationId -> (project, tag, attempt n)
        self.paused_until: float | None = None
        self.pause_reason: str | None = None
        self.max_parallel_override: int | None = None
        self.last_submit_at: float = 0.0
        self.consecutive_flakes = 0
        self.notices: list[dict] = []
        self.version = 0
        self.cond = asyncio.Condition()
        self.recoveries: dict[str, dict] = {}
        self._task: asyncio.Task | None = None
        self._busy_item: tuple | None = None
        self._lanes: dict[str, tuple] = {}                # project id -> the item its tab is working on
        self._loaded = False
        self.last_error: dict | None = None
        self.safety_hits: list[float] = []                # Flow's 49s and 50s on the submitting clock (the user's window)
        self.waited_s = 0.0                               # time spent in finished pauses (off the submitting clock)
        self._waiting_since: float | None = None          # the pause running now, if any
        self.safety: dict | None = None                   # the last 49 / 50 (wall times): what happened, what was done
        self.flow49_busy = False                          # the refresh after a warning is running
        self.slow_until = 0.0                             # monotonic: x1 and SLOW_GAP_S between submits until then
        self.model_blocks: dict[str, dict] = {}           # model name -> {until (wall), code, at}: that model waits, the rest runs
        self.pro_fallback: dict | None = None             # Nano Banana Pro's daily cap: its items go as 2.1 (since, probe_at, probe)

    # ------------------------------------------------------------ lifecycle
    async def run(self) -> None:
        backend.tracker().subscribe(self._on_session)
        self._load()
        try:
            while True:
                try:
                    await self._tick()
                except asyncio.CancelledError:
                    raise
                except Exception as err:
                    LOG.error(f"MCP dispatcher tick failed: {err}")
                    await asyncio.sleep(2)
                await asyncio.sleep(1.0)
        finally:
            backend.tracker().unsubscribe(self._on_session)

    def _load(self) -> None:
        """Rebuild the queue from the ledger after a restart; reconcile what was in flight."""
        if self._loaded:
            return
        self._loaded = True
        d = ledger.state["dispatcher"]
        if d.get("paused_until") and d["paused_until"] > time.time():
            self.paused_until = _now() + (d["paused_until"] - time.time())
            self.pause_reason = d.get("pause_reason")
            self._waiting_since = _now()
        elif not d.get("paused_until") and d.get("pause_reason") in SAFETY_REASONS:
            # "wait for me" outlives a restart: only the user's Resume (or flow_recover(resume)) ends it (2026-10-29)
            self.paused_until = None
            self.pause_reason = d.get("pause_reason")
            self._waiting_since = _now()
        self.max_parallel_override = None         # 2026-10-24 rebuild: a parallelism cap does not outlive the server
        # Flow's anti-abuse memory survives a restart: the user restarts often, and a fresh server must not hammer
        # Flow at full speed right after a 49
        self.slow_until = _mono(d.get("slow_until"))
        self.safety = d.get("safety") or None
        clock = self.submitting_clock()
        window = _settings()["stop_window_minutes"] * 60
        hits_ago = d.get("hits_ago") if d.get("hits_ago") is not None else (d.get("flow49") or {}).get("hits_ago") or []
        self.safety_hits = [clock - ago for ago in hits_ago if ago < window]
        self.model_blocks = {m: b for m, b in (d.get("model_blocks") or {}).items() if (b or {}).get("until", 0) > time.time()}
        self.pro_fallback = d.get("pro_fallback") or None
        from app.restart import restarted_because
        why = restarted_because()
        if why:                                   # a restart the supervisor was asked for (the debug simulator)
            LOG.info(f"FlowPilot was restarted by the supervisor: {why.get('reason')}.")
        # attempts an earlier server left unfinished behind a newer take of their tag: nothing ever followed them
        orphans = ledger.fail_orphans()
        if orphans:
            LOG.warn(f"Marked {len(orphans)} orphaned attempt(s) failed: " + ", ".join(f"{o['tag']}#{o['n']}" for o in orphans[:12]))
            self.notice("error", f"{len(orphans)} take(s) an earlier server left unfinished behind a newer take of the same tag "
                                 f"were marked failed (orphaned after restart).", code="ORPHANED")
        for pid, tag, a in ledger.active_attempts():
            st = a.get("status")
            n = a.get("n")
            if st in ("queued", "preparing", "blocked"):
                a["status"] = "queued"
                # priority='high' keeps its place ahead of the rest, in its order (2026-10-22: rebuilt in plain order)
                self._enqueue(pid, tag, priority=a.get("priority"), n=n)
            elif st in ("submitting", "submitted", "generating", "reconciling"):
                a["status"] = "reconciling"
                a.setdefault("server_did", []).append("server restarted while in flight - reconciling with Flow's records")
                self.not_before[(pid, tag, n)] = _now() + 30     # give Flow's records time to show up
                self._enqueue(pid, tag, front=True, n=n)
            ledger.save_project(pid)
        self._changed()

    def _persist_pause(self) -> None:
        ledger.state["dispatcher"] = {
            "paused_until": (time.time() + (self.paused_until - _now())) if self.paused_until else None,
            "pause_reason": self.pause_reason, "max_parallel": self.max_parallel_override,
            "slow_until": _wall(self.slow_until) if self.slow_until > _now() else None,
            "hits_ago": [round(self.submitting_clock() - t, 1) for t in self.safety_hits],
            "safety": self.safety, "model_blocks": self.model_blocks, "pro_fallback": self.pro_fallback}
        ledger.save_state()

    def _changed(self) -> None:
        self.version += 1
        async def _notify():
            async with self.cond:
                self.cond.notify_all()
        try:
            asyncio.get_running_loop().create_task(_notify())
        except RuntimeError:
            pass

    def notice(self, kind: str, text: str, **fields) -> None:
        n = {"ts": iso_now_z(), "kind": kind, "text": text, **{k: v for k, v in fields.items() if v is not None}}
        self.notices.append(n)
        del self.notices[:-50]
        ledger.event(fields.get("project"), kind, text, **{k: v for k, v in fields.items() if k != "project"})
        self._changed()

    def take_notices(self) -> list[dict]:
        out, self.notices = list(self.notices), []
        return [{k: v for k, v in n.items() if k != "project"} for n in out]

    # ------------------------------------------------------------ queue
    @staticmethod
    def _unpack(v: tuple) -> tuple[str, str, int | None]:
        """A queue key / running entry -> (project, tag, attempt n); an old 2-tuple means the tag's newest attempt."""
        return (v[0], v[1], v[2]) if len(v) > 2 else (v[0], v[1], None)

    @staticmethod
    def _attempt(pid: str, tag: str, n: int | None, gid: str | None = None) -> dict | None:
        """The attempt a queue key or running entry stands for; a generation id that moved finds its attempt by id."""
        a = ledger.find_attempt(pid, tag, n)
        if gid and (not a or a.get("generationId") != gid):
            hit = ledger.find_by_generation(pid, gid)
            if hit:
                return hit[1]
        return a

    def _enqueue(self, pid: str, tag: str, front: bool = False, priority: str | None = None, n: int | None = None) -> None:
        """Queue one ATTEMPT. Retries and reconciles go first, then priority='high', then the rest - first in, first out
        inside each (2026-10-29: every high item was put at the very front, so a high batch came out backwards)."""
        if n is None:
            a = ledger.find_attempt(pid, tag)
            n = a.get("n") if a else None
        key = (pid, tag, n)
        if key in self.queue:
            return
        rank = RANK_FRONT if front else (RANK_HIGH if priority == "high" else RANK_NORMAL)
        self.rank[key] = rank
        at = next((i for i, k in enumerate(self.queue) if self.rank.get(k, RANK_NORMAL) > rank), len(self.queue))
        self.queue.insert(at, key)

    def _dequeue(self, key: tuple) -> None:
        if key in self.queue:
            self.queue.remove(key)
        self.rank.pop(key, None)

    def enqueue(self, pid: str, tag: str, priority: str = "normal", n: int | None = None) -> None:
        self._enqueue(pid, tag, priority=priority, n=n)
        self._changed()

    def cancel(self, pid: str, tags: list[str] | None = None, batch: str | None = None) -> dict:
        out = {"canceled_queued": 0, "not_cancellable": []}
        for key in list(self.queue):
            p, tag, n = self._unpack(key)
            if p != pid:
                continue
            a = ledger.find_attempt(p, tag, n)
            if tags is not None and tag not in tags:
                continue
            if batch and (a or {}).get("batch") != batch:
                continue
            if a and a.get("status") in ("queued", "blocked", "preparing"):
                self._dequeue(key)
                a["status"] = "canceled"
                a["completedAt"] = iso_now_z()
                a.setdefault("server_did", []).append("removed from the queue by flow_cancel")
                out["canceled_queued"] += 1
            else:
                out["not_cancellable"].append({"tag": tag, "status": (a or {}).get("status")})
        ledger.save_project(pid)
        self._changed()
        return out

    def forget_running(self, pid: str, tags: list[str] | None = None, batch: str | None = None) -> int:
        count = 0
        for gid, v in list(self.running.items()):
            p, tag, n = self._unpack(v)
            if p != pid or (tags is not None and tag not in tags):
                continue
            a = self._attempt(p, tag, n, gid)
            if batch and (a or {}).get("batch") != batch:
                continue
            backend.tracker().abandon(gid, "forgotten by flow_cancel")
            count += 1
        return count

    # ------------------------------------------------------------ pause
    def pause(self, reason: str, seconds: float | None, text: str, needs_human: bool = False, project: str | None = None) -> None:
        self._settle_waiting()
        self.pause_reason = reason
        self.paused_until = (_now() + seconds) if seconds else None
        self._waiting_since = _now()                   # paused time does not count toward the warnings' window
        self._persist_pause()
        self.notice("pause", text, reason=reason, needs_human=needs_human or None, retry_after_s=int(seconds) if seconds else None,
                    project=project)

    def resume(self, why: str = "resumed") -> None:
        was = self.pause_reason
        self._settle_waiting()
        if self.pause_reason:
            self.notice("resume", f"Queue resumed ({why}).")
        self.pause_reason = None
        self.paused_until = None
        self.consecutive_flakes = 0
        if was in SAFETY_REASONS or (was == "human" and self.safety and not self.safety.get("resumed_at")):
            self._after_safety_resume(was, why)
        self._persist_pause()
        self._release_blocked()
        self._changed()

    def _release_blocked(self, phase: str | None = None) -> None:
        """Items a pause blocked go back to the queue (front) when it ends. 2026-10-22: B063 was blocked by a
        browser pause that cleared itself, and nothing put it back - it waited forever. A policy stop is the agent's
        call and a model's quota block ends with its own timer; `phase` releases only the items blocked that way."""
        for pid, tag, a in ledger.active_attempts():
            ph = str(a.get("phase") or "")
            if a.get("status") != "blocked":
                continue
            if phase is not None and not ph.startswith(phase):
                continue
            if phase is None and (ph.startswith("blocked: a policy") or ph.startswith(QUOTA_PHASE)):
                continue
            a["status"] = "queued"
            a["phase"] = None
            self._enqueue(pid, tag, front=True, n=a.get("n"))
            ledger.save_project(pid)

    # ------------------------------------------------------------ Flow's warnings (49 / 50): what the user chose
    def slow(self) -> bool:
        """In the user's one-at-a-time minutes after a warning: one generation at a time, SLOW_GAP_S between submits."""
        return _now() < self.slow_until

    def _slow_for(self, seconds: float) -> None:
        self.slow_until = max(self.slow_until, _now() + seconds)
        self._quiet(seconds)

    @staticmethod
    def _quiet(seconds: float, exact: bool = False) -> None:
        """The generation tracker reads Flow less often for `seconds` (exact: from now, also shorter than before)."""
        try:
            backend.tracker().quiet(seconds, exact=exact)
        except Exception:
            pass

    def _same_burst(self, a: dict | None = None) -> bool:
        """A 49 / 50 answering a submission sent before the warning it already caused counts once: while that warning's
        pause lasts, and after it (e.g. 'refresh and go on') by the submission's time."""
        if self.pause_reason in SAFETY_REASONS + ("human",) and self.paused():
            return True
        ev = self.safety or {}
        sent = _ts_to_sec((a or {}).get("submittedAt"))
        return bool(ev.get("at") and sent and sent <= float(ev["at"]))

    def _settle_waiting(self) -> None:
        """Close the running pause on the submitting clock (at its timer's end when it expired by itself)."""
        if self._waiting_since is not None:
            end = min(_now(), self.paused_until) if self.paused_until else _now()
            self.waited_s += max(0.0, end - self._waiting_since)
            self._waiting_since = None

    def submitting_clock(self) -> float:
        """Seconds of time NOT spent paused. The user's 'N warnings within M minutes' window runs on this clock: on the
        wall clock the pauses themselves would fill it (2026-10-29)."""
        live = (_now() - self._waiting_since) if self._waiting_since is not None else 0.0
        return _now() - self.waited_s - live

    def _on_flow49(self, pid: str | None, a: dict | None = None) -> None:
        self._on_flow_code(49, pid, a)

    def _on_flow50(self, pid: str | None, a: dict | None = None) -> None:
        self._on_flow_code(50, pid, a)

    def _on_flow_code(self, code: int, pid: str | None, a: dict | None = None) -> None:
        """Flow's code 49 ("unusual activity") or 50 ("too much traffic") on OUR submission: what the user chose in the
        FlowPilot dashboard (app/mcp/safety.py) - wait for them (the default), pause N minutes, or refresh and go on at
        once. A 49 gets ONE refresh of FlowPilot's own Flow tabs first; a 50 none (unless 'refresh'); never a restart.
        N warnings within M minutes of work stop the queue for the user (flow49_stop)."""
        if self._same_burst(a):
            return
        s = _settings()
        rule = s[safety.EVENTS[code]]
        what = safety.NAMES[code]
        clock = self.submitting_clock()
        self.safety_hits = [t for t in self.safety_hits if clock - t < s["stop_window_minutes"] * 60] + [clock]
        hits = len(self.safety_hits)
        stop = bool(s["stop_after_hits"]) and hits >= s["stop_after_hits"]
        action = "stop" if stop else rule["action"]
        now = time.time()
        self.safety = {"code": code, "what": what, "at": now, "action": action,
                       "minutes": rule["minutes"] if action == "pause" else None, "hits": hits,
                       "window_min": s["stop_window_minutes"], "refresh": None, "resumed_at": None, "dismissed": False,
                       "project": pid}
        if stop:
            # its own reason: only the user's Resume (or flow_recover(level='resume')) ends it; no refresh
            self.safety["text"] = STOP_TEXT.format(what=what, hits=hits, window=s["stop_window_minutes"])
            self._quiet(WAIT_QUIET_S, exact=True)
            self.pause("flow49_stop", None, self.safety["text"], needs_human=True, project=pid)
            return
        refresh = code == 49 or action == "refresh"
        head = f"Google Flow said '{what}' (code {code}) at {_hhmm(now)}: " + ("one refresh, then " if refresh and action != "refresh" else "")
        if action == "pause":
            text = head + f"the queue waits {rule['minutes']} min, as set in the FlowPilot app, then goes on by itself."
            self.safety["text"] = text
            self._quiet(rule["minutes"] * 60, exact=True)
            self.pause("unusual_activity", rule["minutes"] * 60, text, project=pid)
        elif action == "refresh":
            text = head + "refreshing FlowPilot's Flow tabs once, then the queue goes on at once (as set in the FlowPilot app)."
            self.safety["text"] = text
            self.pause("unusual_activity", None, text, project=pid)
        else:
            text = head + ("the queue waits for you, as set in the FlowPilot app. Press Resume there when Flow looks normal "
                           "(or tell Claude to resume).")
            self.safety["text"] = text
            self._quiet(WAIT_QUIET_S, exact=True)
            self.pause("unusual_activity", None, text, needs_human=True, project=pid)
        if refresh and not self.flow49_busy:
            try:
                asyncio.get_running_loop().create_task(self._safety_refresh(pid))
            except RuntimeError:
                pass

    def _after_safety_resume(self, was: str | None, why: str) -> None:
        """The queue goes on after a warning: the user's one-at-a-time minutes start now; after a stop the warnings are
        counted afresh (the user looked and said go on)."""
        if self.safety is not None:
            self.safety["resumed_at"] = time.time()
            self.safety["resumed_by"] = why
        if was == "flow49_stop":
            self.safety_hits = []
        mins = int(_settings().get("slow_minutes") or 0)
        if mins > 0:
            self.slow_until = _now() + mins * 60
        self._quiet(mins * 60, exact=True)

    def safety_action(self, action: str, minutes: int | None = None) -> dict:
        """The dashboard banner's buttons (POST /api/flow-safety/action): 'resume' (Resume now), 'pause' (Pause N min),
        'wait' (Wait for me) and 'dismiss' (hide a finished event). Pausing works for a Flow warning, or on purpose."""
        reason = self.pause_reason
        ours = reason in SAFETY_REASONS or reason == "human"
        other = {"signed_out": "sign in to Google in the Chrome window; the queue goes on by itself",
                 "wrong_account": "switch Chrome to the project's Google account",
                 "ui_changed": "Flow's page looks different: flow_recover(level='refresh') after a look",
                 "browser": "the browser is being relaunched; it goes on by itself",
                 "flow_down": "Flow itself is down; it is tried again in 5 min",
                 "quota": "flow_recover(level='resume')"}
        if action not in ("resume", "pause", "wait", "dismiss"):
            return {"ok": False, "error": "action must be resume, pause, wait or dismiss."}
        if action == "dismiss":
            if self.safety:
                self.safety["dismissed"] = True
                self._persist_pause()
                self._changed()
            return {"ok": True, "did": "hidden", "event": self.safety_view()}
        if reason and not ours:
            return {"ok": False, "error": f"The queue is paused for '{reason}', not for a Flow warning: "
                                          f"{other.get(reason, 'flow_recover fixes it')}."}
        if action == "resume":
            if not reason:
                return {"ok": True, "did": "The queue was not paused.", "event": self.safety_view()}
            self.resume("you pressed Resume in the FlowPilot app")
            return {"ok": True, "did": "The queue goes on.", "event": self.safety_view()}
        ev = self.safety
        if not ev or not (reason or time.time() - float(ev.get("resumed_at") or ev.get("at") or 0) < BANNER_KEEP_S):
            ev = self.safety = {"code": None, "what": "paused by you", "at": time.time(), "hits": 0, "refresh": None,
                                "project": ledger.state.get("current_project")}
        if action == "pause":
            try:
                m = int(minutes if minutes is not None else ev.get("minutes") or _settings()["flow49"]["minutes"])
            except (TypeError, ValueError):
                m = 0
            if not 1 <= m <= safety.MAX_MINUTES:
                return {"ok": False, "error": f"minutes must be a whole number from 1 to {safety.MAX_MINUTES}."}
            ev.update(action="pause", minutes=m, resumed_at=None, dismissed=False)
            ev["text"] = (f"Paused {m} min from the FlowPilot app"
                          + (f" after Flow's '{ev['what']}' (code {ev['code']})" if ev.get("code") else "")
                          + f"; the queue goes on by itself at {_hhmm(time.time() + m * 60)}.")
            self._quiet(m * 60, exact=True)
            self.pause("unusual_activity", m * 60, ev["text"], project=ev.get("project"))
        else:
            ev.update(action="wait", minutes=None, resumed_at=None, dismissed=False)
            ev["text"] = ("Waiting for you" + (f" after Flow's '{ev['what']}' (code {ev['code']})" if ev.get("code") else "")
                          + ": the queue goes on when you press Resume in the FlowPilot app (or tell Claude to resume).")
            self._quiet(WAIT_QUIET_S, exact=True)
            self.pause("unusual_activity", None, ev["text"], needs_human=True, project=ev.get("project"))
        self._persist_pause()
        return {"ok": True, "did": ev["text"], "event": self.safety_view()}

    def safety_view(self, full: bool = False) -> dict | None:
        """The last Flow warning for flow_status / flow_wait and the dashboard's banner: what happened and when, what the
        user's setting did, and how long until the queue goes on (left_s; none = it waits for the user). None when there
        is nothing to show (no event, or one that ended over 15 min ago or was dismissed; full=True shows it anyway)."""
        ev = self.safety
        if not ev:
            return None
        self.paused()                                  # a pause that just ran out resumes here
        waiting = self.pause_reason in SAFETY_REASONS or (self.pause_reason == "human" and not ev.get("resumed_at"))
        recent = time.time() - float(ev.get("resumed_at") or ev.get("at") or 0) < BANNER_KEEP_S
        if not waiting and not full and (ev.get("dismissed") or not recent):
            return None
        left = int(max(0.0, self.paused_until - _now())) if waiting and self.paused_until else None
        refreshing = waiting and ev.get("action") == "refresh" and self.pause_reason == "unusual_activity" and left is None
        out = {"code": ev.get("code"), "event": ev.get("what"), "at": _iso(ev.get("at")), "action": ev.get("action"),
               "minutes": ev.get("minutes"), "text": ev.get("text"), "paused": waiting,
               "reason": self.pause_reason if waiting else None, "left_s": left,
               "until": _iso(time.time() + left) if left is not None else None,
               "waits_for_you": bool(waiting and left is None and not refreshing),
               "hits": ev.get("hits"), "window_min": ev.get("window_min"), "refresh": ev.get("refresh"),
               "resumed_at": _iso(ev.get("resumed_at")), "dismissed": ev.get("dismissed") or None}
        if self.slow():
            out["one_at_a_time_s"] = int(self.slow_until - _now())
        return {k: v for k, v in out.items() if v is not None}

    def simulate_flow_code(self, code: int, project: str | None = None) -> dict:
        """The debug simulator (POST /api/debug/flow-error): what a 49 / 50 on our own submission does."""
        pid = project or ledger.state.get("current_project")
        if code in (49, 50):
            self._on_flow_code(code, pid)
        return self.queue_view()

    # ------------------------------------------------------------ one model's quota
    def model_blocked(self, model: str | None) -> dict | None:
        b = self.model_blocks.get(model or "")
        if b and b.get("until", 0) > time.time():
            return b
        return None

    def _block_model(self, model: str | None, e: dict, pid: str | None) -> None:
        """A quota error stops only the model that hit it (2026-10-29: Nano Banana Pro's daily cap paused every model)."""
        if not model:
            return
        fresh = not self.model_blocked(model)
        until = time.time() + QUOTA_BLOCK_S
        self.model_blocks[model] = {"until": until, "code": e.get("code"), "at": iso_now_z()}
        self._persist_pause()
        n = self._block_model_items(model)
        if fresh:
            text = (f"{model}: quota reached ({e.get('code')}). Only this model waits {QUOTA_BLOCK_S // 3600} h ({n} item(s) "
                    f"blocked); other models keep running. Switch model, or flow_recover(level='resume') to try it again sooner.")
            if model == PRO_FALLBACK and self.pro_fallback and self.pro_fallback_on():
                # the 2.1 switch hit a cap too: say so plainly (2026-10-29)
                text = (f"Nano Banana 2.1 also reached its daily cap ({e.get('code')}). Nano Banana Pro is capped too, so "
                        f"FlowPilot cannot switch its items any more: every Nano Banana Pro and 2.1 item now waits (blocked) "
                        f"for {QUOTA_BLOCK_S // 3600} h. Nano Banana 2 Lite and the video models still work; "
                        f"flow_recover(level='resume') tries again sooner.")
            self.notice("model_blocked", text, model=model, code=e.get("code"), until=_iso(until), project=pid)

    def _block_model_items(self, model: str) -> int:
        n = 0
        for key in list(self.queue):
            p, t, k = self._unpack(key)
            a = ledger.find_attempt(p, t, k)
            if a and a.get("status") == "queued" and (a.get("settings") or {}).get("modelName") == model:
                a["status"] = "blocked"
                a["phase"] = f"{QUOTA_PHASE}: {model}"
                ledger.save_project(p)
                n += 1
        return n

    def _expire_model_blocks(self) -> None:
        for model, b in list(self.model_blocks.items()):
            if b.get("until", 0) <= time.time():
                self.model_blocks.pop(model, None)
                self._persist_pause()
                self._release_blocked(f"{QUOTA_PHASE}: {model}")
                self.notice("resume", f"{model}: the quota block ended; its items are back in the queue.", model=model)

    def clear_model_blocks(self) -> list[str]:
        names = list(self.model_blocks)
        self.model_blocks = {}
        if self.pro_fallback:
            self.pro_fallback["probe_at"] = time.time()      # the next Nano Banana Pro item tries Pro again
        self._persist_pause()
        self._release_blocked(QUOTA_PHASE)
        return names

    # ------------------------------------------------------------ Nano Banana Pro's daily cap -> Nano Banana 2.1
    def pro_fallback_on(self) -> bool:
        """The user's setting (default on): Nano Banana Pro's daily cap sends its items as Nano Banana 2.1."""
        return bool(_settings().get("pro_fallback"))

    def _pro_probe_due(self) -> bool:
        pf = self.pro_fallback
        return bool(pf) and not pf.get("probe") and time.time() >= float(pf.get("probe_at") or 0)

    def _is_probe(self, pid: str, tag: str, a: dict) -> bool:
        probe = (self.pro_fallback or {}).get("probe")
        return bool(probe) and list(probe) == [pid, tag, a.get("n")]

    def _pro_why(self) -> str:
        pf = self.pro_fallback or {}
        return (f"Nano Banana Pro reached its daily cap ({pf.get('code')}) at {_hhmm(pf.get('last_cap'))}: sent as "
                f"{PRO_FALLBACK} (same prompt and settings) until Pro is tried again at {_hhmm(pf.get('probe_at'))}")

    def _switch_to_fallback(self, pid: str, tag: str, a: dict, why: str) -> None:
        """A Nano Banana Pro item not sent yet goes as Nano Banana 2.1, same prompt and settings; the switch is recorded
        on the attempt (model_requested, model_switch; model_used when it is sent)."""
        st = a.setdefault("settings", {})
        a["model_requested"] = a.get("model_requested") or st.get("modelName") or PRO_MODEL
        st["modelName"] = PRO_FALLBACK
        a["model_switch"] = why
        if self.pro_fallback is not None:
            self.pro_fallback["switched"] = int(self.pro_fallback.get("switched") or 0) + 1
        ledger.save_project(pid)

    def _resubmit_as(self, pid: str, tag: str, a: dict, model: str, why: str) -> dict:
        """A new attempt of the tag with another model: same prompt, settings and references (a deep copy: the old
        attempt keeps what it was sent with)."""
        a["status"] = "retried"
        a["completedAt"] = a.get("completedAt") or iso_now_z()
        a["phase"] = None
        a.setdefault("server_did", []).append(why)
        nxt = {k: copy.deepcopy(a.get(k)) for k in ("ref", "batch", "prompt", "settings", "refs", "allow_paid", "force",
                                                    "mode", "priority", "auto_retry")}
        nxt["settings"] = {**(nxt.get("settings") or {}), "modelName": model}
        nxt["retries"] = a.get("retries", 0)
        nxt["model_requested"] = a.get("model_requested") or (a.get("settings") or {}).get("modelName")
        nxt["model_switch"] = why
        nxt["server_did"] = [f"resubmitted: {why}"]
        nxt["status"] = "queued"
        b = ledger.add_attempt(pid, tag, nxt)
        self._enqueue(pid, tag, front=True, n=b.get("n"))
        if self.pro_fallback is not None:
            self.pro_fallback["switched"] = int(self.pro_fallback.get("switched") or 0) + 1
        ledger.save_project(pid)
        return b

    def _pro_cap(self, pid: str, tag: str, a: dict, e: dict) -> None:
        """Nano Banana Pro reached its daily cap (FLOW_32 / its quota error): this item, every Pro item waiting and the
        Pro items the cap failed in the last half hour go again as Nano Banana 2.1 - same prompt and settings - and new
        Pro items go as 2.1 until Pro is tried again with one item (after 6 h, or at local midnight if sooner).
        The user, 2026-10-29: "whenever there is a daily limit on the image model ... we shift to nano banana 2.1"."""
        now = time.time()
        pf = self.pro_fallback
        fresh = pf is None
        self.pro_fallback = {"since": (pf or {}).get("since") or now, "last_cap": now, "code": e.get("code"),
                             "probe_at": _pro_probe_at(now), "probe": None, "switched": int((pf or {}).get("switched") or 0)}
        self.model_blocks.pop(PRO_MODEL, None)              # the switch replaces Pro's block
        why = self._pro_why()
        a["model_requested"] = a.get("model_requested") or PRO_MODEL
        a["model_used"] = PRO_MODEL
        a["error"] = e
        self._resubmit_as(pid, tag, a, PRO_FALLBACK, why)
        n = 1 + self._switch_waiting_pro(why) + self._resubmit_failed_pro(why)
        self._persist_pause()
        when = _hhmm(self.pro_fallback["probe_at"])
        text = (f"Nano Banana Pro reached its daily cap ({e.get('code')}). {n} Pro item(s) go as Nano Banana 2.1 now - same "
                f"prompt and settings - and new Pro items go as 2.1 too; one item tries Pro again at {when}." if fresh else
                f"Nano Banana Pro is still capped ({e.get('code')}): {n} item(s) go as Nano Banana 2.1; Pro is tried again at {when}.")
        self.notice("model_switched", text, model=PRO_MODEL, to=PRO_FALLBACK, code=e.get("code"),
                    until=_iso(self.pro_fallback["probe_at"]), tag=tag, project=pid)
        self._changed()

    def _switch_waiting_pro(self, why: str) -> int:
        """Pro items still waiting in the queue (or blocked by Pro's own quota block) go as 2.1."""
        n = 0
        for p, t, a in ledger.active_attempts():
            if a.get("status") not in ("queued", "blocked") or not _is_pro((a.get("settings") or {}).get("modelName")):
                continue
            if a.get("status") == "blocked" and not str(a.get("phase") or "").startswith(QUOTA_PHASE):
                continue                                  # blocked by a pause: switched when it is sent
            self._switch_to_fallback(p, t, a, why)
            if a.get("status") == "blocked":
                a["status"] = "queued"
                a["phase"] = None
                self._enqueue(p, t, front=True, n=a.get("n"))
                ledger.save_project(p)
            n += 1
        return n

    def _resubmit_failed_pro(self, why: str) -> int:
        """The Pro takes the cap failed in the last half hour (the newest attempt of their tag) go again as 2.1."""
        n = 0
        cutoff = time.time() - PRO_REFAILED_S
        for p in ledger.known_projects():
            for t, shot in list((ledger.project(p).get("shots") or {}).items()):
                last = (shot.get("attempts") or [None])[-1]
                if not last or last.get("status") != "failed" or (last.get("error") or {}).get("kind") != "quota":
                    continue
                if not _is_pro((last.get("settings") or {}).get("modelName")) or _ts_to_sec(last.get("completedAt")) < cutoff:
                    continue
                last["model_requested"] = last.get("model_requested") or PRO_MODEL
                self._resubmit_as(p, t, last, PRO_FALLBACK, why)
                n += 1
        return n

    def _end_pro_fallback(self, pid: str | None) -> None:
        """Nano Banana Pro worked again (the probe finished): Pro items go as Pro again, waiting ones switched back."""
        self.pro_fallback = None
        back = 0
        for p, t, a in ledger.active_attempts():
            if a.get("status") == "queued" and a.get("model_switch") and _is_pro(a.get("model_requested")) \
                    and (a.get("settings") or {}).get("modelName") == PRO_FALLBACK:
                a["settings"]["modelName"] = PRO_MODEL
                a.pop("model_switch", None)
                ledger.save_project(p)
                back += 1
        self._persist_pause()
        self.notice("model_restored", f"Nano Banana Pro works again: Pro items go as Pro ({back} waiting item(s) switched "
                                      f"back).", model=PRO_MODEL, project=pid)

    def pro_view(self) -> dict | None:
        """The Nano Banana Pro -> 2.1 switch for flow_status / flow_wait and the dashboard (None when Pro is not capped)."""
        pf = self.pro_fallback
        if not pf or not self.pro_fallback_on():
            return None
        probe_in = max(0, int(float(pf.get("probe_at") or 0) - time.time()))
        return {"model": PRO_MODEL, "goes_as": PRO_FALLBACK, "code": pf.get("code"), "capped_at": _iso(pf.get("last_cap")),
                "since": _iso(pf.get("since")), "probe_at": _iso(pf.get("probe_at")), "probe_in_s": probe_in,
                "probing": bool(pf.get("probe")) or None, "switched": pf.get("switched") or 0,
                "fallback_blocked": bool(self.model_blocked(PRO_FALLBACK)) or None,
                "text": (f"Nano Banana Pro reached its daily cap ({pf.get('code')}) at {_hhmm(pf.get('last_cap'))}. Its items go "
                         f"as Nano Banana 2.1 (same prompt and settings)"
                         + (", and one item is trying Pro now." if pf.get("probe") else
                            f" until {_hhmm(pf.get('probe_at'))}, when one item tries Pro again.")
                         + (" Nano Banana 2.1 is capped too: those items wait." if self.model_blocked(PRO_FALLBACK) else ""))}

    def paused(self) -> dict | None:
        if not self.pause_reason:
            return None
        if self.paused_until and _now() >= self.paused_until:
            self.resume("pause expired")
            return None
        return {"reason": self.pause_reason, "for_s": int(self.paused_until - _now()) if self.paused_until else None}

    # ------------------------------------------------------------ the loop
    async def _tick(self) -> None:
        if self.model_blocks:
            self._expire_model_blocks()
        p = self.paused()
        if p:
            if p["reason"] in ("signed_out", "browser", "wrong_account") and _now() % 30 < 1.5:
                if await self._environment_ok(auto=False):
                    self.resume(f"{p['reason']} cleared")
            return
        if not self.queue:
            return
        # 2026-10-24 rebuild: one item in flight PER PROJECT, each project in its own Flow tab, so a frames project
        # and a videos project submit side by side; the account-wide pacing gap is reserved when a lane starts.
        key = self._next_admissible(skip_projects={v[0] for v in self._lanes.values()})
        if not key:
            return
        pid, tag, n = self._unpack(key)
        a = ledger.find_attempt(pid, tag, n)
        if not a:
            self._dequeue(key)
            return
        self._lanes[pid] = key
        self._busy_item = key
        self.last_submit_at = _now()
        asyncio.get_running_loop().create_task(self._run_lane(pid, tag, a))

    async def _run_lane(self, pid: str, tag: str, a: dict) -> None:
        from app.engine.pagectx import use_page
        try:
            page = await backend.lane_page(pid)
            with use_page(page) if page is not None else _nullcontext():
                if a.get("status") == "reconciling":
                    self._dequeue((pid, tag, a.get("n")))
                    await self._reconcile_attempt(pid, tag, a)
                else:
                    await self._process(pid, tag, a)
        except Exception as err:
            LOG.error(f"MCP lane for project {pid[:8]} failed on {tag}: {err}")
        finally:
            self._lanes.pop(pid, None)
            self._busy_item = next(iter(self._lanes.values()), None)
            self._changed()

    def _batch_params(self, pid: str, a: dict) -> dict:
        b = ledger.state["batches"].get(a.get("batch") or "", {})
        return b.get("params") or {}

    def _prune_running(self) -> None:
        """Drop generations that already ended but are still counted as running (their end was broadcast before they
        were registered, or the tracker forgot them): each one holds a place of its batch's max_parallel forever.
        2026-10-22, project 9cbe57b2: 16 such entries filled every batch and 119 frames waited two hours."""
        from app.services.generation_tracker import TERMINAL as T
        done = ("complete", "partial", "failed", "canceled", "lost", "retried")
        for gid, v in list(self.running.items()):
            pid, tag, n = self._unpack(v)
            s = backend.session_public(gid)
            a = self._attempt(pid, tag, n, gid)
            current = bool(a) and a.get("generationId") == gid
            if s is not None and s.get("status") in T:
                self.running.pop(gid, None)
                if current and a.get("status") not in done:
                    self._apply_session(pid, tag, a, s)
                    asyncio.get_running_loop().create_task(self._on_terminal(pid, tag, a, s))
            elif s is None and (not current or a.get("status") in done):
                self.running.pop(gid, None)

    def max_in_flight(self, s: dict | None = None) -> int:
        """Generations in flight on the account at once, every project lane together: the user's "max generations at
        once" (dashboard setting, Flow's own limit of 25 by default; a fixed 6 until 2026-10-29); 1 in the user's
        one-at-a-time minutes after a warning."""
        if self.slow():
            return 1
        return max(1, min(int((s or _settings())["max_in_flight"]), safety.flow_limit()))

    def _next_admissible(self, skip_projects: set | None = None) -> tuple | None:
        self._prune_running()
        sl = backend.slots()
        if sl["free"] <= 0:
            return None
        s = _settings()
        # the user's "seconds between submits" (dashboard; config mcpPacingSeconds by default), account-wide
        pacing = max(float(s["pacing_seconds"]), SLOW_GAP_S if self.slow() else 0.0)
        gap = pacing - (_now() - self.last_submit_at)
        if gap > 0:
            return None
        # Flow's sessions (ours, other callers', hand-made) plus lanes still submitting: never past the account cap
        full = sl["in_flight"] + len(self._lanes) >= self.max_in_flight(s)
        pro_switch = bool(self.pro_fallback) and bool(s.get("pro_fallback"))
        cur = ledger.state.get("current_project")
        ordered = sorted(self.queue, key=lambda k: (0 if k[0] == cur else 1))
        for key in ordered:
            pid, tag, n = self._unpack(key)
            if skip_projects and pid in skip_projects:
                continue                                  # that project's tab is busy with another item
            if self.not_before.get(key, 0) > _now():
                continue
            a = ledger.find_attempt(pid, tag, n)
            if a and a.get("status") == "blocked":
                continue                                  # stays queued until the pause that blocked it ends
            if not a or a.get("status") not in ("queued", "reconciling"):
                self._dequeue(key)
                continue
            if a.get("status") == "reconciling":
                return key                                # a reconcile reads Flow's records; it never submits
            if full:
                continue
            model = (a.get("settings") or {}).get("modelName")
            probe = False
            if pro_switch and _is_pro(model):
                if self._pro_probe_due():
                    probe = True                          # this one tries Nano Banana Pro again
                else:
                    self._switch_to_fallback(pid, tag, a, self._pro_why())   # Pro is capped: it goes as 2.1
                    model = PRO_FALLBACK
            if self.model_blocked(model):
                a["status"] = "blocked"                   # only this model waits for its quota; the rest runs
                a["phase"] = f"{QUOTA_PHASE}: {model}"
                ledger.save_project(pid)
                continue
            params = self._batch_params(pid, a)
            cap = min(int(params.get("max_parallel") or CFG.mcpMaxParallel), self.max_parallel_override or 99)
            running_in_batch = sum(1 for g, v in self.running.items()
                                   if (self._attempt(*self._unpack(v), g) or {}).get("batch") == a.get("batch"))
            if running_in_batch >= cap:
                continue
            if probe:
                self.pro_fallback["probe"] = [pid, tag, n]
                a.setdefault("server_did", []).append("tries Nano Banana Pro again after its daily cap (the probe)")
                self._persist_pause()
            return key
        return None

    # ------------------------------------------------------------ one item
    async def _process(self, pid: str, tag: str, a: dict) -> None:
        params = self._batch_params(pid, a)
        a["status"] = "preparing"
        a["phase"] = "checking the browser"
        self._changed()
        key = (pid, tag, a.get("n"))
        ok = await self._environment_ok(auto=True, project=pid)
        if not ok:
            # back in the queue: blocked while a pause lasts (resume releases it), else retried in 30 s
            a["status"] = "blocked" if self.pause_reason else "queued"
            a["phase"] = f"waiting: {self.pause_reason or 'browser'}"
            if not self.pause_reason:
                self.not_before[key] = _now() + 30
            self._enqueue(pid, tag, front=True, n=a.get("n"))
            ledger.save_project(pid)
            return
        # references
        wanted = await self._resolve_refs(pid, tag, a)
        if wanted is None:
            self._dequeue(key)
            return
        # submit
        from app.services.submit import SubmitError, submit_generation
        a["status"] = "submitting"
        a["phase"] = "submitting"
        a["submittedAt"] = iso_now_z()
        a["submitted_mono"] = _now()
        ledger.save_project(pid)
        self._changed()
        self._dequeue(key)
        settings = dict(a.get("settings") or {})
        # what was asked for and what goes to Flow (they differ when Nano Banana Pro's cap sent it as 2.1)
        a["model_requested"] = a.get("model_requested") or settings.get("modelName")
        a["model_used"] = settings.get("modelName")
        allow_paid = bool(a.get("allow_paid") or params.get("allow_paid"))

        async def gate(project: str, state: dict | None) -> None:
            cost = (state or {}).get("creditCost") if state else None
            if cost is not None:
                ledger.remember_cost(pid, settings, int(cost))
                a["panel_cost"] = int(cost)           # what Flow's panel showed for this submission (Lite LP shows 0, yet costs)
            from app.engine.settings import is_free, is_routine
            paid = (cost or 0) > 0 or (cost is None and not is_free(settings.get("modelName")))
            # an approved routine model (Veo Lite LP) runs without allow_paid although it uses credits: Flow's panel
            # shows 0 for it. CHANGED from FlowPilot (Tavio, 2026-11-25): a price that Flow's panel SHOWS is never
            # spent without allow_paid, for any model (FlowPilot let a routine or free model through).
            if paid and not allow_paid and (not is_routine(settings.get("modelName")) or (cost or 0) > 0):
                raise SubmitError(f"'{settings.get('modelName')}' would cost {cost if cost is not None else 'some'} credits on Google Flow. "
                                  f"Pass allow_paid=true to spend them.", status=422)
            bal = backend.account().get("credits")
            if isinstance(bal, (int, float)):
                a["credits_before"] = int(bal)        # the balance just before the click (Flow's answer carries the one after)

        def phase(t: str) -> None:
            a["phase"] = t
            self._changed()

        from app.engine.human import collect_failure_shots
        shots = collect_failure_shots()
        self.last_submit_at = _now()
        try:
            session, res = await submit_generation(a["prompt"], settings, project_id=pid, log=LOG, wait_for_slot=True,
                                                   slot_timeout_s=30, references=wanted, keep_references=False,
                                                   before_prompt=gate, on_phase=phase)
        except SubmitError as err:
            shot = (shots[-1] if shots else {}) or {}
            e = E.from_text(str(err), flow_error=getattr(err, "flow_error", None), context="submit",
                            shot=shot.get("url"), retries=a.get("retries", 0),
                            ref={"tag": tag, "item": a.get("ref")})
            await self._on_submit_error(pid, tag, a, e)
            return
        except Exception as err:
            e = E.from_text(str(err), context="submit", retries=a.get("retries", 0), ref={"tag": tag, "item": a.get("ref")})
            await self._on_submit_error(pid, tag, a, e)
            return
        self.consecutive_flakes = 0
        pub = backend.tracker().public(session)
        a["generationId"] = session.generationId
        a["mediaIds"] = list(session.mediaIds)
        a["submitStatus"] = res.get("status")
        a["credits_after"] = res.get("credits")
        if isinstance(a.get("credits_before"), int) and isinstance(a.get("credits_after"), int) \
                and a["credits_before"] >= a["credits_after"]:
            # approximate: the balance moves with every charge on the account, other generations' included
            a["balance_drop"] = a["credits_before"] - a["credits_after"]
        from app.engine.settings import is_free
        cc = ledger.cached_cost(pid, settings)
        # free = a free model whose panel shows no cost; Veo Lite LP's panel says 0 but it is billed (2026-10-29)
        a["cost"] = "free" if is_free(settings.get("modelName")) and not (cc or 0) > 0 else "credits"
        if isinstance(cc, (int, float)) and cc > 0:
            a["cost_credits"] = cc                  # the number Flow showed for this model, so the agent can add up a batch
        self.running[session.generationId] = (pid, tag, a.get("n"))
        self._apply_session(pid, tag, a, pub)
        ledger.save_project(pid)
        ledger.event(pid, "submitted", f"{tag}: Flow accepted ({len(session.mediaIds) or '?'} output(s))", tag=tag,
                     generationId=session.generationId)
        # An image can finish while submit_generation still waits for Flow's answer: its end was broadcast before the
        # generation was in self.running, so _on_session ignored it. Finish it here, or it stays counted as running.
        from app.services.generation_tracker import TERMINAL as T
        if pub.get("status") in T:
            self.running.pop(session.generationId, None)
            await self._on_terminal(pid, tag, a, pub)
            ledger.save_project(pid)

    async def _resolve_refs(self, pid: str, tag: str, a: dict) -> dict | None:
        raw = a.get("refs") or {}
        if not raw:
            return {}
        a["phase"] = "resolving references"
        self._changed()
        wanted: dict = {}
        resolved: dict = {}
        # every reference at once (2026-10-29): a file path is an upload, and uploads travel in parallel now
        jobs = [(role, raw[role]) for role in ("start", "end") if raw.get(role)] +                [("ingredient", ref) for ref in raw.get("ingredients") or []]
        results = await asyncio.gather(*(R.resolve(pid, ref) for _, ref in jobs), return_exceptions=True)
        ids = []
        for (role, _ref), r in zip(jobs, results):
            if isinstance(r, BaseException):
                r = {"ok": False, "error": E.from_text(f"{type(r).__name__}: {str(r)[:160]}", context="upload")}
            if not r.get("ok"):
                return self._fail_item(pid, tag, a, {**r["error"], "ref": {"tag": tag, "role": role}})
            if role == "ingredient":
                ids.append(r["mediaId"])
            else:
                wanted[role] = r["mediaId"]
                resolved[role] = r["mediaId"]
        if raw.get("ingredients"):
            wanted["ingredients"] = ids
            resolved["ingredients"] = ids
        a["resolved_refs"] = resolved
        # refused-prompt check with the resolved ids (the enqueue check used raw refs)
        ref_ids = [v for k, v in resolved.items() if k != "ingredients"] + list(resolved.get("ingredients") or [])
        rej = ledger.refused(pid, a["prompt"], ref_ids, (a.get("settings") or {}).get("mode"))
        if rej and not a.get("force"):
            return self._fail_item(pid, tag, a, E.make("policy", rej.get("code") or "FLOW_POLICY",
                                                        f"This prompt with these references was refused by Flow on {rej.get('at')}.",
                                                        meaning="Flow already refused exactly this prompt and reference set.", next_action="rephrase",
                                                        do="Change the prompt or the references (or pass force=true).",
                                                        dont="Do not resubmit unchanged.", started=False, charged=False))
        return wanted

    def _fail_item(self, pid: str, tag: str, a: dict, err: dict) -> None:
        a["status"] = "failed"
        a["error"] = err
        a["completedAt"] = iso_now_z()
        a["phase"] = None
        self.last_error = err
        ledger.state["last_error"] = {"at": iso_now_z(), "tag": tag, "code": err.get("code")}
        ledger.save_state()
        ledger.save_project(pid)
        ledger.mark_done_unread(tag)
        self.notice("error", f"{tag}: {err.get('code')} - {err.get('meaning', '')[:80]} -> {err.get('next')}", tag=tag,
                    code=err.get("code"), next=err.get("next"), project=pid)
        return None

    def _requeue(self, pid: str, tag: str, a: dict, why: str, delay_s: float = 0, new_attempt: bool = False,
                 count_retry: bool = True) -> None:
        if new_attempt:
            a["status"] = "retried"
            a["completedAt"] = iso_now_z()
            nxt = {k: a.get(k) for k in ("ref", "batch", "prompt", "settings", "refs", "allow_paid", "force", "mode", "priority")}
            nxt["retries"] = a.get("retries", 0) + (1 if count_retry else 0)
            nxt["server_did"] = [f"resubmitted: {why}"]
            nxt["status"] = "queued"
            a = ledger.add_attempt(pid, tag, nxt)
        else:
            a["status"] = "queued"
            if count_retry:
                a["retries"] = a.get("retries", 0) + 1
            a.setdefault("server_did", []).append(why)
            a["phase"] = f"retry in {int(delay_s)} s" if delay_s else None
        if delay_s:
            self.not_before[(pid, tag, a.get("n"))] = _now() + delay_s
        self._enqueue(pid, tag, front=True, n=a.get("n"))
        ledger.save_project(pid)
        self._changed()

    def _block_batch(self, pid: str, batch: str, reason: str) -> None:
        for key in list(self.queue):
            p, t, n = self._unpack(key)
            a = ledger.find_attempt(p, t, n)
            if p == pid and a and a.get("batch") == batch and a.get("status") == "queued":
                a["status"] = "blocked"
                a["phase"] = reason
        ledger.save_project(pid)

    async def _on_submit_error(self, pid: str, tag: str, a: dict, e: dict) -> None:
        kind = e["kind"]
        retries = a.get("retries", 0)
        params = self._batch_params(pid, a)
        from app.engine.settings import is_routine
        # automatic resubmits: free models and the paid ones the user approved for routine use (Veo Lite LP)
        free = is_routine((a.get("settings") or {}).get("modelName"))
        auto = bool(a.get("auto_retry", params.get("auto_retry", CFG.mcpAutoRetry)))
        self.last_error = e
        if kind != "quota" and self._is_probe(pid, tag, a):
            self.pro_fallback["probe"] = None          # the Pro probe failed for another reason: the next Pro item tries
            self._persist_pause()
        if kind == "policy":
            ref_ids = [v for k, v in (a.get("resolved_refs") or {}).items() if k != "ingredients"] + list((a.get("resolved_refs") or {}).get("ingredients") or [])
            ledger.remember_refusal(pid, a["prompt"], ref_ids, (a.get("settings") or {}).get("mode"), e, tag)
            self._fail_item(pid, tag, a, e)
            if params.get("on_policy") == "stop_batch" and a.get("batch"):
                self._block_batch(pid, a["batch"], "blocked: a policy refusal stopped the batch (on_policy='stop_batch')")
            return
        if kind == "quota":
            model = (a.get("settings") or {}).get("modelName")
            if _is_pro(model) and self.pro_fallback_on():
                self._pro_cap(pid, tag, a, e)          # Nano Banana Pro's daily cap: it (and its kind) go as Nano Banana 2.1
                return
            # only this model waits (a daily cap is per model); the item goes back in front for when the block ends
            a["status"] = "blocked"
            a["error"] = e
            a["phase"] = f"{QUOTA_PHASE}: {model}"
            self._enqueue(pid, tag, front=True, n=a.get("n"))
            ledger.save_project(pid)
            self._block_model(model, e, pid)
            return
        if kind == "unusual_activity":
            a["status"] = "blocked"
            a["error"] = e
            self._enqueue(pid, tag, front=True, n=a.get("n"))
            if (e.get("flow") or {}).get("code") == 50:
                self._on_flow50(pid, a)
            else:
                self._on_flow49(pid, a)
            ledger.save_project(pid)
            return
        if kind == "capacity":
            if (e.get("flow") or {}).get("code") == 51:
                return self._requeue(pid, tag, a, "Flow's concurrency cap (51) - waiting for a free slot", 60, count_retry=False)
            if auto and retries < len(CAPACITY_BACKOFF_S):
                return self._requeue(pid, tag, a, f"Flow is busy ({e['code']}) - retry with backoff", CAPACITY_BACKOFF_S[retries])
            return self._fail_item(pid, tag, a, {**e, "server_did": a.get("server_did", []) + ["retried 3 times with backoff"]})
        if kind == "slot":
            return self._requeue(pid, tag, a, "no free slot - back in the queue", 10, count_retry=False)
        if kind == "click_unconfirmed":
            found = await self._find_started(pid, a)
            if found:
                self._adopt(pid, tag, a, found, "the click did register: adopted the generation Flow started")
                return
            if auto and free and retries < 1:
                return self._requeue(pid, tag, a, "no request left the page and nothing started on Flow - resubmitting once", 5, new_attempt=True)
            return self._fail_item(pid, tag, a, {**e, "server_did": a.get("server_did", []) + ["checked Flow's sessions and the project's media: nothing started"]})
        if kind in ("prompt", "settings", "references", "generate_blocked"):
            self.consecutive_flakes += 1
            if self.consecutive_flakes >= FLAKE_LIMIT:
                a["status"] = "blocked"
                a["error"] = e
                self._enqueue(pid, tag, front=True, n=a.get("n"))
                self.pause("ui_changed", None, f"{FLAKE_LIMIT} consecutive prompt-box failures ({e['code']}): Flow's UI may have changed. "
                                               f"flow_inspect(what='selftest'), then flow_recover(level='refresh') to resume.", needs_human=True, project=pid)
                ledger.save_project(pid)
                return
            picker = e.get("code") == "PICKER_FAILED"
            if retries < 1 and e.get("next") != "fix_input" or (retries < 1 and kind == "generate_blocked"):
                did = "cleared the prompt box"
                if picker:
                    # a picker that did not open, or listed a stale set of pictures: Esc closes it, the retry opens it again
                    try:
                        await backend.dismiss_overlays()
                        did = "pressed Esc on Flow's picker and cleared the prompt box (the retry opens the picker again)"
                    except Exception:
                        pass
                try:
                    await backend.clear_prompt()
                except Exception:
                    pass
                return self._requeue(pid, tag, a, f"{e['code']}: {did}, retrying once", 3)
            if picker and retries >= 1:
                e = {**e, "server_did": a.get("server_did", []) + ["the picker failed again after Esc and one retry"]}
            return self._fail_item(pid, tag, a, e)
        if kind in ("page", "browser", "flow_down"):
            did = await self._recover_environment(pid, e)
            if did.get("ok") and retries < 2:
                return self._requeue(pid, tag, a, f"{e['code']}: " + "; ".join(did.get("did") or []), 5)
            return self._fail_item(pid, tag, a, {**e, "server_did": a.get("server_did", []) + (did.get("did") or [])})
        if kind in ("signed_out", "profile_locked", "wrong_account"):
            a["status"] = "blocked"
            a["error"] = e
            self._enqueue(pid, tag, front=True, n=a.get("n"))
            self.pause(kind if kind != "profile_locked" else "human", None, e.get("do") or e["meaning"], needs_human=True, project=pid)
            ledger.save_project(pid)
            return
        if kind in ("paid_guard", "project", "input"):
            return self._fail_item(pid, tag, a, e)
        if kind == "busy":
            return self._requeue(pid, tag, a, "browser busy - retry", 15, count_retry=False)
        # flow_refused_unknown / server / timeout at submit
        if retries < 1 and auto and (free or kind == "server"):
            return self._requeue(pid, tag, a, f"{e['code']} - retrying once", 10, new_attempt=(kind != "server"))
        return self._fail_item(pid, tag, a, e)

    # ------------------------------------------------------------ environment
    async def _environment_ok(self, auto: bool, project: str | None = None) -> bool:
        """Browser up, page usable, signed in, right account. Pauses the queue otherwise."""
        if not backend.browser_running():
            if not auto:
                return False
            r = await self._recover_environment(project, None)
            if not r.get("ok"):
                return False
        health = await backend.gen_tab_health()
        w = backend.warmup_public()
        if health.get("state") == "auth" or w.get("state") == "signed-out":
            self.pause("signed_out", None, "Google asks for a sign-in: sign in inside the Chrome window; the queue resumes by itself.",
                       needs_human=True, project=project)
            return False
        acc = backend.account()
        if project and acc.get("confirmed") and acc.get("email"):
            want = ledger.project(project).get("account_email")
            if want and want.lower() != acc["email"].lower():
                self.pause("wrong_account", None, f"Flow is signed in as {acc['email']} but this project was worked on as {want}. "
                                                  f"Switch the Google account in Chrome (or flow_project with brief=... to adopt).", needs_human=True, project=project)
                return False
            if not want:
                ledger.project(project)["account_email"] = acc["email"]
                ledger.save_project(project)
        if health.get("state") in ("error", "loading", "unknown") and auto:
            r = await self._recover_environment(project, E.make("page", "PAGE_NOT_READY", health.get("detail") or "page not usable"))
            return bool(r.get("ok"))
        return True

    def _relaunch_allowed(self) -> bool:
        rl = [t for t in ledger.state["relaunches"] if time.time() - t < RELAUNCH_CAP[1]]
        ledger.state["relaunches"] = rl
        return len(rl) < RELAUNCH_CAP[0]

    async def _recover_environment(self, project: str | None, cause: dict | None, force: bool = False,
                                   level: str = "auto") -> dict:
        """reopen -> relaunch (capped) -> warm-up account step -> reopen project. Returns {ok, did, blocker}."""
        did: list[str] = []
        pid = project or ledger.state.get("current_project")
        try:
            if backend.browser_running() and level in ("auto", "refresh"):
                if pid:
                    r = await backend.open_project(pid)
                    did.append(f"re-opened project {pid[:8]} ({r.get('method', '?')})" if r.get("ok") else f"re-open failed: {str(r.get('error'))[:80]}")
                    if r.get("ok"):
                        try:
                            await backend.clear_prompt()
                            did.append("cleared the prompt box")
                        except Exception:
                            pass
                        return {"ok": True, "did": did}
                    txt = str(r.get("error") or "")
                    if "deleted, or belongs to another account" in txt:
                        return {"ok": False, "did": did, "blocker": E.from_text(txt, context="project")}
                    if "home did not render" in txt:
                        self.pause("flow_down", 300, "Google Flow itself does not render; pausing 5 minutes.", project=pid)
                        return {"ok": False, "did": did, "blocker": E.from_text(txt)}
                if level == "refresh":
                    return {"ok": bool(pid), "did": did}
            if not self._relaunch_allowed() and not force:
                self.pause("browser", 600, "Chrome was relaunched twice in 15 minutes without success; pausing 10 minutes. "
                                           "flow_recover(level='relaunch', force=true) overrides.", project=pid)
                return {"ok": False, "did": did, "blocker": E.make("browser", "RELAUNCH_CAP", "relaunch cap reached",
                                                                   meaning="Two relaunches in 15 minutes did not help.", next_action="recover_browser")}
            busy = backend.processes_counts()
            if (busy["uploads"] or busy["downloads"] or backend.upscales_in_flight()) and not force:
                return {"ok": False, "did": did, "blocker": E.make("busy", "BUSY", "uploads/downloads/upscales are in flight",
                                                                   meaning="A relaunch now would kill running uploads or 4K upscales.",
                                                                   next_action="wait_retry", do="Wait for them or pass force=true.")}
            ledger.state["relaunches"].append(time.time())
            ledger.save_state()
            if backend.browser_running():
                try:
                    await backend.close(force=force)
                    did.append("closed Chrome")
                except Exception as err:
                    did.append(f"close failed: {str(err)[:60]}")
            r = await backend.launch()
            if not r.get("ok"):
                txt = str(r.get("error") or "launch failed")
                did.append(f"launch failed: {txt[:80]}")
                e = E.from_text(txt, context="browser")
                if e["kind"] == "profile_locked":
                    self.pause("human", None, e["do"], needs_human=True, project=pid)
                return {"ok": False, "did": did, "blocker": e}
            did.append("launched Chrome")
            for _ in range(30):
                h = await backend.gen_tab_health()
                if h.get("state") == "ok":
                    break
                if h.get("state") == "auth":
                    self.pause("signed_out", None, "Google asks for a sign-in in the Chrome window.", needs_human=True, project=pid)
                    return {"ok": False, "did": did + ["Flow asks for sign-in"], "blocker": E.from_text("Google is asking for sign-in.")}
                await asyncio.sleep(1)
            did.append(f"page {h.get('state')}")
            backend.warmup_run("mcp relaunch")
            for _ in range(60):
                st = backend.warmup_step("account")
                w = backend.warmup_public()
                if st == "done":
                    did.append("account confirmed")
                    break
                if w.get("state") == "signed-out":
                    self.pause("signed_out", None, "Google asks for a sign-in in the Chrome window.", needs_human=True, project=pid)
                    return {"ok": False, "did": did, "blocker": E.from_text("Not signed in")}
                await asyncio.sleep(1)
            if pid:
                r = await backend.open_project(pid)
                did.append(f"re-opened project {pid[:8]}" if r.get("ok") else f"re-open failed: {str(r.get('error'))[:80]}")
                if not r.get("ok"):
                    return {"ok": False, "did": did, "blocker": E.from_text(str(r.get("error")))}
            if self.pause_reason in ("browser", "signed_out"):
                self.resume("browser recovered")
            ledger.state["last_recovery"] = {"at": iso_now_z(), "did": did}
            ledger.save_state()
            return {"ok": True, "did": did}
        except backend.BusyError as err:
            return {"ok": False, "did": did, "blocker": E.from_text(str(err))}
        except Exception as err:
            return {"ok": False, "did": did + [f"recovery error: {str(err)[:80]}"], "blocker": E.from_text(str(err))}

    # ------------------------------------------------------------ tracking
    def _on_session(self, pub: dict) -> None:
        gid = pub.get("generationId")
        hit = self.running.get(gid)
        if not hit:
            return
        pid, tag, n = self._unpack(hit)
        # the attempt this generation belongs to - an older take of the tag included (2026-10-29: its finish was
        # dropped because only the tag's newest attempt was looked at)
        a = self._attempt(pid, tag, n, gid)
        if not a or a.get("generationId") != gid:
            self.running.pop(gid, None)
            return
        self._apply_session(pid, tag, a, pub)
        from app.services.generation_tracker import TERMINAL as T
        if pub.get("status") in T:
            self.running.pop(gid, None)
            asyncio.get_running_loop().create_task(self._on_terminal(pid, tag, a, pub))
        else:
            ledger.save_project(pid)
            self._changed()

    def _apply_session(self, pid: str, tag: str, a: dict, pub: dict) -> None:
        st = pub.get("status")
        a["status"] = {"submitted": "submitted", "queued": "submitted", "generating": "generating"}.get(st, st)
        a["progress"] = pub.get("progress")
        a["mediaIds"] = pub.get("mediaIds") or a.get("mediaIds") or []
        a["expected"] = pub.get("expectedCount")
        a["done"] = pub.get("completedCount")
        a["modelKey"] = pub.get("modelKey") or a.get("modelKey")
        a["tracking_age_s"] = pub.get("trackingAgeS")
        a["outputs"] = [{"mediaId": t.get("mediaId"), "state": t.get("state"), "error": t.get("errorMessage")}
                        for t in pub.get("tiles") or []]
        if pub.get("screenshot"):
            a["shot"] = (pub["screenshot"] or {}).get("url")
        a["phase"] = None

    async def _on_terminal(self, pid: str, tag: str, a: dict, pub: dict) -> None:
        st = pub.get("status")
        probe = self._is_probe(pid, tag, a)
        a["completedAt"] = iso_now_z()
        bal = backend.account().get("credits")
        if isinstance(bal, (int, float)):
            a["credits_at_end"] = int(bal)           # the balance when this take ended (a charge may land on completion)
        from app.engine.settings import is_routine
        params = self._batch_params(pid, a)
        auto = bool(a.get("auto_retry", params.get("auto_retry", CFG.mcpAutoRetry)))
        free = is_routine((a.get("settings") or {}).get("modelName"))
        if st in ("complete", "partial"):
            secs = _ts_to_sec(pub.get("completedAt")) - _ts_to_sec(pub.get("createdAt"))
            if secs > 0:
                ledger.remember_duration(pid, self._eta_key(a), secs)
        if st == "complete":
            a["status"] = "complete"
            a["error"] = None
            ledger.mark_done_unread(tag)
            self.notice("done", f"{tag}: complete ({pub.get('completedCount')} output(s))", tag=tag, project=pid)
        elif st == "partial":
            a["status"] = "partial"
            a["error"] = E.from_session(pub, ref={"tag": tag, "gen": pub.get("generationId")}, shot=(pub.get("screenshot") or {}).get("url"))
            a["missing"] = pub.get("missingCount")
            ledger.mark_done_unread(tag)
            self.notice("error", f"{tag}: partial - {pub.get('completedCount')}/{pub.get('expectedCount')} finished", tag=tag,
                        code=(a["error"] or {}).get("code"), next=(a["error"] or {}).get("next"), project=pid)
        elif st == "failed" and pub.get("flowError"):
            # Flow refused the submission itself, answering after submit_generation stopped waiting (images are
            # answered when done): handled like a refusal at submit time (backoff, quota pause, policy memory).
            e = E.from_text(pub.get("error") or "", flow_error=pub["flowError"], context="submit",
                            retries=a.get("retries", 0), ref={"tag": tag, "gen": pub.get("generationId")})
            await self._on_submit_error(pid, tag, a, e)
        elif st == "failed":
            e = E.from_session(pub, ref={"tag": tag, "gen": pub.get("generationId")}, shot=(pub.get("screenshot") or {}).get("url"))
            if e["kind"] == "policy":
                ref_ids = [v for k, v in (a.get("resolved_refs") or {}).items() if k != "ingredients"] + list((a.get("resolved_refs") or {}).get("ingredients") or [])
                ledger.remember_refusal(pid, a["prompt"], ref_ids, (a.get("settings") or {}).get("mode"), e, tag)
                self._fail_item(pid, tag, a, e)
                if params.get("on_policy") == "stop_batch" and a.get("batch"):
                    self._block_batch(pid, a["batch"], "blocked: a policy refusal stopped the batch")
            elif e["kind"] in ("timeout", "flow_failed", "canceled") and auto and free and a.get("retries", 0) < 1:
                self._requeue(pid, tag, a, f"{e['code']} on a free model - resubmitting once", 5, new_attempt=True)
            elif e["kind"] == "quota":
                model = (a.get("settings") or {}).get("modelName")
                if _is_pro(model) and self.pro_fallback_on():
                    self._pro_cap(pid, tag, a, e)      # Nano Banana Pro's daily cap: sent again as Nano Banana 2.1
                else:
                    self._fail_item(pid, tag, a, e)
                    self._block_model(model, e, pid)   # only this model waits
            else:
                self._fail_item(pid, tag, a, e)
        elif st in ("lost", "timeout"):
            # Flow's answer carried no ids (the outputs were to be claimed by
            # prompt): look by prompt + time, or the outputs that DO exist on
            # Flow are generated a second time.
            found = await self._find_started(pid, a, by_ids=bool(a.get("mediaIds")))
            if found:
                self._adopt(pid, tag, a, found, f"tracking said {st}, but Flow's records have the outputs")
            else:
                e = E.from_session(pub, ref={"tag": tag, "gen": pub.get("generationId")})
                if auto and free and a.get("retries", 0) < 1 and st == "lost":
                    self._requeue(pid, tag, a, "lost on Flow's side (no record) - resubmitting once", 10, new_attempt=True)
                else:
                    self._fail_item(pid, tag, a, e)
        elif st == "abandoned":
            a["status"] = "canceled"
            a["error"] = None
        if probe and self._is_probe(pid, tag, a):     # still the probe: a cap would have moved it to 2.1
            if st in ("complete", "partial"):
                self._end_pro_fallback(pid)
            elif self.pro_fallback is not None:
                self.pro_fallback["probe"] = None      # it ended another way: the next Pro item tries again
                self._persist_pause()
        ledger.save_project(pid)
        self._changed()

    def _eta_key(self, a: dict) -> str:
        s = a.get("settings") or {}
        return f"{a.get('modelKey') or s.get('modelName')}|{s.get('seconds') or ''}|{s.get('mode') or ''}"

    def eta_s(self, pid: str, a: dict) -> int | None:
        med = ledger.eta(pid, self._eta_key(a))
        if med is None:
            return None
        started = _ts_to_sec(a.get("submittedAt"))
        if not started:
            return int(med)
        return max(0, int(med - (time.time() - started)))

    # ------------------------------------------------------------ reconciliation
    @staticmethod
    def _taken_elsewhere(pid: str, a: dict) -> set[str]:
        """Media ids that other attempts in this project already own (any tag,
        earlier attempts of this tag included): never adopted by prompt."""
        out: set[str] = set()
        for shot in (ledger.project(pid).get("shots") or {}).values():
            for other in shot.get("attempts") or []:
                if other is a:
                    continue
                out.update(m.lower() for m in other.get("mediaIds") or [] if m)
        return out

    async def _find_started(self, pid: str, a: dict, by_ids: bool = False) -> dict | None:
        """Flow's records for this attempt: by media ids, else by prompt + time."""
        since = _ts_to_sec(a.get("submittedAt")) - 30 if a.get("submittedAt") else time.time() - 600
        taken = self._taken_elsewhere(pid, a) if not by_ids else set()
        # 1. a tracker session (API or external) with this prompt created after submission
        if not by_ids:
            np = normalize_prompt(a["prompt"])
            for s in backend.all_sessions_public():
                if s.get("generationId") in self.running:
                    continue
                if normalize_prompt(s.get("prompt")) == np and (s.get("projectId") in (None, pid)) \
                        and _ts_to_sec(s.get("createdAt")) >= since and s.get("mediaIds") \
                        and not taken & {m.lower() for m in s["mediaIds"]}:
                    return {"session": s, "mediaIds": s["mediaIds"]}
        c = await backend.project_contents(pid)
        if not c.get("ok"):
            return None
        rows = backend.media_rows(c)
        if a.get("mediaIds"):
            hits = [r for r in rows if r["mediaId"] in {m.lower() for m in a["mediaIds"]}]
            if hits:
                return {"rows": hits, "mediaIds": [r["mediaId"] for r in hits]}
        if not by_ids:
            np = normalize_prompt(a["prompt"])
            hits = [r for r in rows if normalize_prompt(r.get("prompt")) == np and (r.get("createdSec") or 0) >= since
                    and r.get("source") == "generated" and r["mediaId"].lower() not in taken]
            if not hits and "@" in (a.get("prompt") or "") and not self._same_words_in_flight(pid, a):
                # @ references: Flow keeps each one as a caption of the picture - match the words around them
                from app.services.generation_tracker import prompt_matches
                hits = [r for r in rows if prompt_matches(a["prompt"], r.get("prompt")) and (r.get("createdSec") or 0) >= since
                        and r.get("source") == "generated" and r["mediaId"].lower() not in taken]
            if hits:
                return {"rows": hits, "mediaIds": [r["mediaId"] for r in hits]}
        return None

    @staticmethod
    def _same_words_in_flight(pid: str, a: dict) -> bool:
        """Another unfinished attempt in this project whose prompt differs only in its @ references."""
        from app.services.generation_tracker import prompt_skeleton
        sk = prompt_skeleton(a.get("prompt"))
        for shot in (ledger.project(pid).get("shots") or {}).values():
            for other in shot.get("attempts") or []:
                if other is a or other.get("status") in ("complete", "failed", "canceled", "cancelled"):
                    continue
                if prompt_skeleton(other.get("prompt")) == sk:
                    return True
        return False

    def _adopt(self, pid: str, tag: str, a: dict, found: dict, why: str) -> None:
        a.setdefault("server_did", []).append(why)
        if found.get("session"):
            s = found["session"]
            a["generationId"] = s["generationId"]
            a["mediaIds"] = s["mediaIds"]
            self.running[s["generationId"]] = (pid, tag, a.get("n"))
            self._apply_session(pid, tag, a, s)
            from app.services.generation_tracker import TERMINAL as T
            if s.get("status") in T:
                self.running.pop(s["generationId"], None)
                asyncio.get_running_loop().create_task(self._on_terminal(pid, tag, a, s))
        else:
            rows = found["rows"]
            a["mediaIds"] = [r["mediaId"] for r in rows]
            a["outputs"] = [{"mediaId": r["mediaId"], "state": r["state"], "error": (r.get("error") or {}).get("message")} for r in rows]
            states = {r["state"] for r in rows}
            if states <= {"complete"}:
                a["status"] = "complete"
                a["error"] = None
                a["completedAt"] = iso_now_z()
                ledger.mark_done_unread(tag)
                self.notice("done", f"{tag}: complete (adopted from Flow's records)", tag=tag, project=pid)
            elif states & {"queued", "generating"}:
                a["status"] = "generating"
                a["phase"] = "adopted from Flow's records; waiting for the outputs"
                self.not_before[(pid, tag, a.get("n"))] = _now() + 20
                a["status"] = "reconciling"
                self._enqueue(pid, tag, front=True, n=a.get("n"))
            else:
                bad = next((r for r in rows if r.get("error")), None)
                err = E.from_flow_code((bad or {}).get("error", {}).get("code"), (bad or {}).get("error", {}).get("name"),
                                       (bad or {}).get("error", {}).get("message"), reasons=(bad or {}).get("error", {}).get("reasons"),
                                       source="output", started=True) if bad else E.make("flow_failed", "FLOW_FAILED", "Flow's records show the outputs failed.", next_action="retry_once")
                a["status"] = "partial" if "complete" in states else "failed"
                a["error"] = err
                a["completedAt"] = iso_now_z()
                ledger.mark_done_unread(tag)
                self.notice("error", f"{tag}: {a['status']} (from Flow's records) {err.get('code')}", tag=tag, code=err.get("code"), project=pid)
        ledger.save_project(pid)
        self._changed()

    async def _reconcile_attempt(self, pid: str, tag: str, a: dict) -> None:
        """An attempt that was in flight when the server restarted (or lost its tracker session)."""
        gid = a.get("generationId")
        if gid and backend.session_public(gid):
            s = backend.session_public(gid)
            self.running[gid] = (pid, tag, a.get("n"))
            from app.services.generation_tracker import TERMINAL as T
            if s.get("status") not in T and len(s.get("mediaIds") or []) < (s.get("expectedCount") or 1):
                # The session still claims its outputs by prompt: read the
                # project's records from Flow (read-only) and let it take the
                # ones that already exist.
                try:
                    await backend.project_contents(pid)
                except Exception:
                    pass
                claimed = backend.tracker().reclaim(gid)
                if claimed:
                    a.setdefault("server_did", []).append(f"reconciled: claimed {claimed} output(s) already in Flow's records")
                if gid not in self.running:       # it finished: _on_session took it from here
                    ledger.save_project(pid)
                    return
                s = backend.session_public(gid) or s
            self._apply_session(pid, tag, a, s)
            if s.get("status") in T:
                self.running.pop(gid, None)
                await self._on_terminal(pid, tag, a, s)
            ledger.save_project(pid)
            return
        # Tavio helper (changed from FlowPilot): Flow's records must be READABLE before "nothing found" is believed.
        # With Chrome closed or signed out after a restart the read fails; FlowPilot then took that for "not on Flow"
        # and sent a free take again (or failed a paid one that Flow had made). The attempt waits instead, up to
        # RECONCILE_GIVE_UP_S.
        try:
            readable = bool((await backend.project_contents(pid)).get("ok"))
        except Exception:
            readable = False
        if not readable:
            since = a.setdefault("reconcile_since", time.time())
            if time.time() - float(since) < RECONCILE_GIVE_UP_S:
                a["status"] = "reconciling"
                a["phase"] = "waiting: Flow's records cannot be read yet (Chrome not connected, or signed out)"
                self.not_before[(pid, tag, a.get("n"))] = _now() + 30
                self._enqueue(pid, tag, front=True, n=a.get("n"))
                ledger.save_project(pid)
                return
            self._fail_item(pid, tag, a, E.make("lost", "LOST", "Flow's records could not be read for a day after a restart.",
                                                 meaning="The helper restarted while this take was being made and could not read Google Flow since.",
                                                 next_action="check_outputs_then_retry", started=None))
            return
        a.pop("reconcile_since", None)
        found = await self._find_started(pid, a, by_ids=bool(a.get("mediaIds")))
        if not found and a.get("mediaIds"):
            found = await self._find_started(pid, a, by_ids=False)
        if found:
            self._adopt(pid, tag, a, found, "reconciled with Flow's records after a restart")
            return
        from app.engine.settings import is_routine
        if a.get("status") == "reconciling" and not a.get("generationId") and is_routine((a.get("settings") or {}).get("modelName")):
            self._requeue(pid, tag, a, "restart during submission; nothing found on Flow - resubmitting once", 5, new_attempt=True)
            return
        self._fail_item(pid, tag, a, E.make("lost", "LOST", "The server restarted while this item was in flight and Flow's records do not show it.",
                                             meaning="Tracking was lost in a restart; nothing matching was found on Flow.",
                                             next_action="check_outputs_then_retry",
                                             do="Check flow_recall(what='media') for the outputs; generate again if truly missing.", started=None))

    async def reconcile_all(self, pid: str | None = None) -> dict:
        out = {"adopted": 0, "requeued": 0, "lost": 0, "unchanged": 0}
        for p, tag, a in ledger.active_attempts(pid):
            before = a.get("status")
            if before in ("submitted", "generating", "submitting", "reconciling"):
                self._dequeue((p, tag, a.get("n")))
                await self._reconcile_attempt(p, tag, a)
                after = a.get("status")
                if after == "retried":                    # resubmitted as the tag's next attempt
                    after = (ledger.find_attempt(p, tag) or {}).get("status")
                if after in ("complete", "partial", "failed"):
                    out["adopted" if after != "failed" else "lost"] += 1
                elif after == "queued":
                    out["requeued"] += 1
                else:
                    out["unchanged"] += 1
            elif before in ("queued", "blocked"):
                if before == "blocked" and str(a.get("phase") or "").startswith(QUOTA_PHASE) \
                        and self.model_blocked((a.get("settings") or {}).get("modelName")):
                    continue                              # its model's quota block still lasts
                a["status"] = "queued"
                self._enqueue(p, tag, priority=a.get("priority"), n=a.get("n"))
                out["requeued"] += 1
        self._changed()
        return out

    # ------------------------------------------------------------ recoveries (async jobs for flow_recover)
    async def _safety_refresh(self, pid: str | None) -> None:
        """ONE refresh of FlowPilot's Flow tabs after a warning (every 49; a 50 only with 'refresh and go on'). With
        'refresh and go on' the queue then goes on at once; otherwise the user's pause keeps its timer, or keeps waiting
        for them (2026-10-29: two hard reloads and an immediate resume made hours of reload, submit, 49). A page the
        refresh cannot bring back waits for a human."""
        self.flow49_busy = True
        ev = self.safety if self.safety is not None else {}
        ev["refresh"] = "running"
        what = f"Flow reported {ev.get('what') or 'unusual activity'} (code {ev.get('code') or 49})"
        try:
            r = await backend.hard_reload(pid, 0.0, times=1)
            if r.get("ok"):
                ev["refresh"] = "done"
                ledger.event(pid, "flow49", f"refreshed once after code {ev.get('code')}: " + "; ".join(r.get("did") or []))
                if self.safety is ev and ev.get("action") == "refresh" and self.pause_reason == "unusual_activity" \
                        and self.paused_until is None:
                    self.resume("refreshed after Flow's warning; setting: refresh and go on at once")
            elif self.pause_reason == "unusual_activity":
                ev["refresh"] = "failed"
                self.pause("human", None, f"{what} and the refresh did not bring the page back: " + "; ".join(r.get("did") or [])
                           + ". Look at the Chrome window, then press Resume in the FlowPilot app (or flow_recover(level='resume')).",
                           needs_human=True, project=pid)
        except Exception as err:
            ev["refresh"] = "failed"
            if self.pause_reason == "unusual_activity":
                self.pause("human", None, f"{what}; the refresh failed: {str(err)[:80]}. Press Resume in the FlowPilot app "
                                          f"after a look at the Chrome window.", needs_human=True, project=pid)
        finally:
            self.flow49_busy = False
            self._persist_pause()
            self._changed()

    def start_recovery(self, level: str, project: str | None, force: bool) -> str:
        rid = ledger.next_recovery_id()
        self.recoveries[rid] = {"id": rid, "level": level, "status": "running", "did": [], "startedAt": iso_now_z()}
        asyncio.get_running_loop().create_task(self._run_recovery(rid, level, project, force))
        return rid

    async def _run_recovery(self, rid: str, level: str, project: str | None, force: bool) -> None:
        rec = self.recoveries[rid]
        try:
            if level == "resume":
                lifted = self.clear_model_blocks()
                if lifted:
                    rec["did"].append(f"lifted the quota block of {', '.join(lifted)}")
                if self.pro_fallback:
                    rec["did"].append("the next Nano Banana Pro item tries Pro again")
                rec["resumed"] = await self.reconcile_all(project)
                if self.pause_reason in ("quota", "human", "ui_changed", "unusual_activity", "browser", "flow49_stop"):
                    self.resume("flow_recover(resume)")
                rec["did"].append("reconciled the ledger with Flow's records; queue resumed")
            elif level == "hard_refresh":
                r = await backend.hard_reload(project or ledger.state.get("current_project"), 15.0)
                rec["did"].extend(r.get("did") or [])
                # a code-49 pause keeps its timer and the 49 stop waits for 'resume': a refresh is not a reason to go
                # back to submitting (2026-10-29: refresh, submit, 49 loops)
                if r.get("ok") and self.pause_reason in ("human", "browser"):
                    self.resume("flow_recover(hard_refresh)")
                    rec["did"].append("queue resumed")
            elif level == "forget_stuck":
                n = 0
                for s in backend.all_sessions_public():
                    if s.get("status") not in ("complete", "partial", "failed", "lost", "timeout", "abandoned") and \
                            (not s.get("mediaIds") or (s.get("trackingAgeS") or 0) > 300) and s.get("generationId") not in self.running:
                        backend.tracker().abandon(s["generationId"], "forget_stuck")
                        n += 1
                rec["did"].append(f"abandoned {n} stalled session(s)")
            else:
                r = await self._recover_environment(project, None, force=force, level=level)
                rec["did"].extend(r.get("did") or [])
                if r.get("blocker"):
                    rec["blocker"] = r["blocker"]
                if r.get("ok"):
                    if self.pause_reason in ("browser", "signed_out", "ui_changed", "flow_down", "human", "wrong_account"):
                        self.resume(f"flow_recover({level})")
                    rec["did"].append("queue resumed")
            rec["status"] = "done" if not rec.get("blocker") else "blocked"
        except Exception as err:
            rec["status"] = "failed"
            rec["error"] = E.from_text(str(err))
        rec["finishedAt"] = iso_now_z()
        self._changed()

    # ------------------------------------------------------------ views for the tools
    def item_view(self, pid: str, tag: str, a: dict, include_error: bool = True) -> dict:
        s = a.get("settings") or {}
        v = {"ref": a.get("ref"), "tag": tag if tag != a.get("ref") else None, "status": a.get("status"),
             "mode": s.get("mode"), "model": _short_model(s.get("modelName")), "ratio": s.get("aspectRatio"),
             "secs": s.get("seconds"), "q": s.get("quantity"), "prompt40": (a.get("prompt") or "")[:40]}
        if a.get("attempt_of"):
            v["attempt"] = a.get("n")
        if a.get("n", 1) > 1:
            v["attempt"] = a.get("n")
        if a.get("phase"):
            v["phase"] = a["phase"]
        if a.get("progress") is not None and a.get("status") in ("submitted", "generating"):
            v["progress"] = a["progress"]
        if a.get("status") in ("submitted", "generating", "queued", "preparing", "submitting"):
            eta = self.eta_s(pid, a)
            if eta is not None:
                v["eta_s"] = eta
        if a.get("submittedAt"):
            v["age_s"] = int(time.time() - _ts_to_sec(a["submittedAt"]))
        if a.get("status") == "queued" and (pid, tag, a.get("n")) in self.queue:
            v["position"] = self.queue.index((pid, tag, a.get("n"))) + 1
        outs = [o for o in (a.get("outputs") or []) if o.get("state") == "complete"]
        if outs:
            v["outputs"] = [{"id8": (o.get("mediaId") or "")[:8], "file": bool(backend.local_media(pid, o["mediaId"]))} for o in outs if o.get("mediaId")]
        if a.get("missing"):
            v["missing"] = a["missing"]
        if a.get("cost"):
            v["cost"] = a["cost"]
        if a.get("cost_credits") is not None:
            v["cost_credits"] = a["cost_credits"]
        if a.get("model_switch"):
            # Nano Banana Pro's daily cap: asked for Pro, sent as 2.1 (or going to be), and why
            v["model_requested"] = _short_model(a.get("model_requested"))
            v["model_switch"] = a["model_switch"]
        if include_error and a.get("error"):
            v["error"] = a["error"]
        if a.get("tracking_age_s") and a.get("tracking_age_s") > 120 and a.get("status") in ("submitted", "generating"):
            v["tracking_stale_s"] = a["tracking_age_s"]
        return {k: v2 for k, v2 in v.items() if v2 not in (None, "", [], {})}

    def queue_view(self) -> dict:
        p = self.paused()
        running = len(self.running)
        out = {"queued": len(self.queue), "running": running, "paused": p["reason"] if p else None,
               "paused_for_s": p.get("for_s") if p else None, "max_parallel": self.max_parallel_override,
               "max_in_flight": self.max_in_flight(), "preparing": self._busy_item[1] if self._busy_item else None}
        if self.slow():
            out["slow_for_s"] = int(self.slow_until - _now())       # x1, SLOW_GAP_S between submits (after a 49 / 50)
        blocks = [{"model": _short_model(m), "code": b.get("code"), "for_s": int(b["until"] - time.time())}
                  for m, b in self.model_blocks.items() if b.get("until", 0) > time.time()]
        if blocks:
            out["blocked_models"] = blocks                          # only these models wait for their quota
        ev = self.safety_view()
        if ev:
            out["flow_safety"] = ev                                 # Flow's last 49 / 50: what the user's setting did, time left
        pro = self.pro_view()
        if pro:
            out["pro_fallback"] = pro                               # Nano Banana Pro capped: its items go as 2.1
        return out


def _short_model(name: str | None) -> str | None:
    if not name:
        return None
    return (name.replace("Veo 3.1 - Lite [Lower Priority]", "Veo-Lite-LP").replace("Veo 3.1 - ", "Veo-")
            .replace("Nano Banana", "NanoBanana").replace("Omni 1.1 Flash", "Omni-Flash"))


dispatcher = Dispatcher()
