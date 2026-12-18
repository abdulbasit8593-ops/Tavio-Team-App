"""Durable memory for the MCP server (dataDir/mcp).

    state.json           current project, batch counter, dispatcher state, done_unread, relaunch log
    projects/<pid>.json  shots (tag -> attempts -> outputs), approvals, refused prompts,
                         rejected assets, uploaded assets, cost cache, durations, events
    events.jsonl         append-only log of what happened (rotated at 20 MB)

Everything the API keeps only in memory (sessions, jobs, uploads, download
batches) is mirrored here, so a new Claude Code session - or a restarted
server - can tell what was generated before, what failed and why, and what
is still unfinished. Writes are atomic (tmp + replace) and happen on the
event loop, so no file lock is needed.
"""
from __future__ import annotations

import json
import os
import re
import statistics
import time
from pathlib import Path

from app.config import CFG
from app.logger import iso_now_z

SCHEMA = 1
EVENTS_ROTATE_BYTES = 20 * 1024 * 1024
TAG_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.\-]{0,63}$")
UNFINISHED = ("queued", "preparing", "submitting", "submitted", "queued_flow", "generating", "reconciling", "blocked")
ORPHAN_STATUSES = ("queued", "preparing", "blocked", "reconciling")   # nothing known to run on Flow for these


def _atomic_write(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=0), encoding="utf-8")
    # Windows refuses the replace while another process has the file open (a kit page script reading the ledger,
    # 2026-10-28): try again for up to ~1 s
    for i in range(20):
        try:
            os.replace(tmp, path)
            return
        except PermissionError:
            if i == 19:
                raise
            time.sleep(0.05)


def _load(path: Path, default):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return default


def normalize_prompt(text: str | None) -> str:
    return re.sub(r"\s+", " ", (text or "")).strip().lower()


def refusal_key(prompt: str, refs: list[str] | None, mode: str | None) -> str:
    return normalize_prompt(prompt) + "|" + ",".join(sorted(r.lower() for r in (refs or []) if r)) + "|" + (mode or "")


class Ledger:
    def __init__(self, root: Path | None = None) -> None:
        self.root = Path(root) if root else CFG.mcp_dir
        self._state: dict | None = None
        self._projects: dict[str, dict] = {}

    # ---------------- state
    @property
    def state(self) -> dict:
        if self._state is None:
            self._state = _load(self.root / "state.json", {})
            self._state.setdefault("schema", SCHEMA)
            self._state.setdefault("batch_seq", 0)
            self._state.setdefault("recovery_seq", 0)
            self._state.setdefault("current_project", None)
            self._state.setdefault("dispatcher", {"paused_until": None, "pause_reason": None, "max_parallel": None})
            self._state.setdefault("batches", {})          # bid -> {project, created, items:[tag], params}
            self._state.setdefault("done_unread", [])
            self._state.setdefault("relaunches", [])
            self._state.setdefault("projects_worked", {})  # pid -> last iso
            self._state.setdefault("last_error", None)
            self._state.setdefault("last_recovery", None)
        return self._state

    def save_state(self) -> None:
        self.state["updatedAt"] = iso_now_z()
        _atomic_write(self.root / "state.json", self.state)

    def next_batch_id(self) -> str:
        self.state["batch_seq"] += 1
        self.save_state()
        return f"b{self.state['batch_seq']}"

    def next_recovery_id(self) -> str:
        self.state["recovery_seq"] += 1
        self.save_state()
        return f"r{self.state['recovery_seq']}"

    def set_current_project(self, pid: str | None) -> None:
        self.state["current_project"] = pid
        if pid:
            self.state["projects_worked"][pid] = iso_now_z()
        self.save_state()

    # ---------------- per-project
    def project(self, pid: str) -> dict:
        if pid not in self._projects:
            p = _load(self.root / "projects" / f"{pid}.json", {})
            p.setdefault("schema", SCHEMA)
            p.setdefault("projectId", pid)
            p.setdefault("account_email", None)
            p.setdefault("brief", None)
            p.setdefault("defaults", {})
            p.setdefault("shots", {})            # tag -> shot
            p.setdefault("refused_prompts", {})  # key -> {code, name, reasons, at, tag, prompt60}
            p.setdefault("rejected_assets", {})  # sha256 -> {code, at, path}
            p.setdefault("assets", {})           # mediaId -> {sha256, title, path, kind, at}
            p.setdefault("cost_cache", {})       # settings signature -> {creditCost, at}
            p.setdefault("durations", {})        # modelKey|secs -> [seconds]
            p.setdefault("events", [])
            p.setdefault("createdAt", iso_now_z())
            self._projects[pid] = p
        return self._projects[pid]

    def save_project(self, pid: str) -> None:
        p = self.project(pid)
        p["updatedAt"] = iso_now_z()
        _atomic_write(self.root / "projects" / f"{pid}.json", p)

    def known_projects(self) -> list[str]:
        d = self.root / "projects"
        return [f.stem for f in d.glob("*.json")] if d.is_dir() else []

    # ---------------- shots / attempts
    def shot(self, pid: str, tag: str) -> dict | None:
        return self.project(pid)["shots"].get(tag)

    def new_shot(self, pid: str, tag: str, kind: str) -> dict:
        p = self.project(pid)
        s = p["shots"].get(tag)
        if not s:
            s = {"tag": tag, "kind": kind, "attempts": [], "approved": [], "rejected": [], "best": None,
                 "labels": [], "note": None, "createdAt": iso_now_z()}
            p["shots"][tag] = s
        s["kind"] = kind
        s["updatedAt"] = iso_now_z()
        return s

    def add_attempt(self, pid: str, tag: str, attempt: dict) -> dict:
        s = self.new_shot(pid, tag, attempt.get("mode") or "video")
        attempt = dict(attempt)
        attempt["n"] = len(s["attempts"]) + 1
        attempt.setdefault("status", "queued")
        attempt.setdefault("queuedAt", iso_now_z())
        attempt.setdefault("server_did", [])
        attempt.setdefault("retries", 0)
        s["attempts"].append(attempt)
        s["updatedAt"] = iso_now_z()
        self.save_project(pid)
        return attempt

    def find_attempt(self, pid: str, tag: str, n: int | None = None) -> dict | None:
        s = self.shot(pid, tag)
        if not s or not s["attempts"]:
            return None
        if n is None:
            return s["attempts"][-1]
        for a in s["attempts"]:
            if a.get("n") == n:
                return a
        return None

    def find_by_generation(self, pid: str, generation_id: str) -> tuple[str, dict] | None:
        for tag, s in self.project(pid)["shots"].items():
            for a in s["attempts"]:
                if a.get("generationId") == generation_id:
                    return tag, a
        return None

    def active_attempts(self, pid: str | None = None) -> list[tuple[str, str, dict]]:
        out = []
        for p in ([pid] if pid else self.known_projects()):
            for tag, s in self.project(p)["shots"].items():
                for a in s["attempts"]:
                    if a.get("status") in UNFINISHED:
                        out.append((p, tag, a))
        return out

    def unfinished_attempt(self, pid: str, tag: str) -> dict | None:
        """The take of this tag that is still queued or working, if any."""
        s = self.shot(pid, tag)
        for a in reversed((s or {}).get("attempts") or []):
            if a.get("status") in UNFINISHED:
                return a
        return None

    def orphaned_attempts(self, pid: str | None = None) -> list[tuple[str, str, dict]]:
        """Attempts stuck 'queued' or 'reconciling' (or preparing / blocked) behind a newer take of the same tag. Until
        2026-10-29 the queue and the tracker followed only a tag's newest attempt, so no job will ever finish these (each
        restart only added another 'reconciling' line); queued by attempt now, they would be SENT again. One with a
        generation still running (submitted / generating) is not one of them: the restart reconciles it. Pure read."""
        out = []
        for p in ([pid] if pid else self.known_projects()):
            for tag, s in self.project(p)["shots"].items():
                for a in (s.get("attempts") or [])[:-1]:
                    if a.get("status") in ORPHAN_STATUSES:
                        out.append((p, tag, a))
        return out

    def fail_orphans(self, pid: str | None = None, dry_run: bool = False) -> list[dict]:
        """Mark the orphaned attempts failed ('orphaned after restart'); dry_run only lists them."""
        rows: list[dict] = []
        touched: set[str] = set()
        for p, tag, a in self.orphaned_attempts(pid):
            rows.append({"project": p, "tag": tag, "n": a.get("n"), "status": a.get("status")})
            if dry_run:
                continue
            a["error"] = {"code": "ORPHANED", "kind": "lost", "msg": "orphaned after restart",
                          "meaning": "A newer take of this tag replaced it before it finished; no job was following it.",
                          "next": "check_outputs_then_retry",
                          "do": "Nothing to do: the tag's newer take stands. Its outputs, if any, are in flow_recall(what='media').",
                          "was": a.get("status")}
            a["status"] = "failed"
            a["phase"] = None
            a["completedAt"] = iso_now_z()
            a.setdefault("server_did", []).append("orphaned after restart: no job was following it (a newer take of the tag exists)")
            touched.add(p)
        for p in touched:
            self.save_project(p)
        return rows

    def outputs_of(self, pid: str, tag: str) -> list[dict]:
        s = self.shot(pid, tag)
        if not s:
            return []
        out = []
        for a in s["attempts"]:
            for o in a.get("outputs") or []:
                if o.get("state") == "complete":
                    out.append({**o, "attempt": a.get("n")})
        return out

    def best_output(self, pid: str, tag: str) -> dict | None:
        s = self.shot(pid, tag)
        if not s:
            return None
        outs = self.outputs_of(pid, tag)
        if s.get("best"):
            for o in outs:
                if o.get("mediaId") == s["best"]:
                    return o
        for mid in s.get("approved") or []:
            for o in outs:
                if o.get("mediaId") == mid:
                    return o
        return outs[0] if outs else None

    # ---------------- memory of refusals / assets / costs / durations
    def remember_refusal(self, pid: str, prompt: str, refs: list[str], mode: str, err: dict, tag: str) -> None:
        p = self.project(pid)
        fl = err.get("flow") or {}
        p["refused_prompts"][refusal_key(prompt, refs, mode)] = {
            "code": err.get("code"), "name": fl.get("name"), "reasons": fl.get("reasons") or [],
            "at": iso_now_z(), "tag": tag, "prompt60": (prompt or "")[:60]}
        self.save_project(pid)

    def refused(self, pid: str, prompt: str, refs: list[str], mode: str) -> dict | None:
        return self.project(pid)["refused_prompts"].get(refusal_key(prompt, refs, mode))

    def reject_asset(self, pid: str, sha256: str, err: dict, path: str | None = None) -> None:
        self.project(pid)["rejected_assets"][sha256] = {"code": err.get("code"), "at": iso_now_z(), "path": path}
        self.save_project(pid)

    def asset_rejected(self, pid: str, sha256: str) -> dict | None:
        return self.project(pid)["rejected_assets"].get(sha256)

    def remember_asset(self, pid: str, media_id: str, **fields) -> None:
        self.project(pid)["assets"][media_id.lower()] = {**fields, "at": iso_now_z()}
        self.save_project(pid)

    def asset_by_sha(self, pid: str, sha256: str) -> str | None:
        for mid, a in self.project(pid)["assets"].items():
            if a.get("sha256") == sha256:
                return mid
        return None

    @staticmethod
    def settings_signature(settings: dict) -> str:
        keys = ("mode", "subMode", "modelName", "aspectRatio", "seconds", "quantity", "resolution")
        return "|".join(str(settings.get(k) or "") for k in keys)

    def cached_cost(self, pid: str, settings: dict, max_age_s: float = 86400) -> int | None:
        c = self.project(pid)["cost_cache"].get(self.settings_signature(settings))
        if c and time.time() - c.get("ts", 0) < max_age_s:
            return c.get("creditCost")
        return None

    def remember_cost(self, pid: str, settings: dict, credit_cost: int | None) -> None:
        if credit_cost is None:
            return
        self.project(pid)["cost_cache"][self.settings_signature(settings)] = {"creditCost": credit_cost, "ts": time.time(),
                                                                           "at": iso_now_z()}
        self.save_project(pid)

    def remember_duration(self, pid: str, key: str, seconds: float) -> None:
        d = self.project(pid)["durations"].setdefault(key, [])
        d.append(round(float(seconds), 1))
        del d[:-20]
        self.save_project(pid)

    def eta(self, pid: str, key: str) -> float | None:
        d = self.project(pid)["durations"].get(key) or []
        return statistics.median(d) if d else None

    # ---------------- events
    def event(self, pid: str | None, kind: str, text: str, **fields) -> None:
        e = {"ts": iso_now_z(), "type": kind, "text": text, **fields}
        if pid:
            p = self.project(pid)
            p["events"].append(e)
            del p["events"][:-100]
            self.save_project(pid)
        path = self.root / "events.jsonl"
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            if path.exists() and path.stat().st_size > EVENTS_ROTATE_BYTES:
                n = 1
                while (self.root / f"events.{n}.jsonl").exists():
                    n += 1
                os.replace(path, self.root / f"events.{n}.jsonl")
            with path.open("a", encoding="utf-8") as fh:
                fh.write(json.dumps({**e, "project": pid}, ensure_ascii=False) + "\n")
        except Exception:
            pass

    # ---------------- unread
    def mark_done_unread(self, ref: str) -> None:
        du = self.state["done_unread"]
        if ref not in du:
            du.append(ref)
            del du[:-200]
        self.save_state()

    def take_done_unread(self, refs: list[str] | None = None) -> list[str]:
        du = self.state["done_unread"]
        if refs is None:
            taken, self.state["done_unread"] = list(du), []
        else:
            taken = [r for r in du if r in refs]
            self.state["done_unread"] = [r for r in du if r not in refs]
        if taken:
            self.save_state()
        return taken


ledger = Ledger()
