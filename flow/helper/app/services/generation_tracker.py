"""Generation tracking (images and videos), driven by Google Flow's own data.

When Generate is pressed, Flow answers with one media id per requested output
(app/engine/prompt.generate_prompt reads that answer). A session follows
exactly those ids:

  * status comes from Flow's status endpoint (BatchCheckAsyncVideoGenerationStatus),
    which the tracker asks every few seconds for every in-flight id - the same
    request Flow's page makes - so tracking does not depend on which project
    the browser shows, and nothing is scrolled or clicked;
  * a failed output carries Flow's error code (PUBLIC_ERROR_*), turned into
    Flow's own message (app/services/flow_errors.py), plus the filter reasons
    Flow names (e.g. PROMINENT_PERSON) and the text of Flow's error tile when
    the project is on screen;
  * the progress percentage is read from the generation tab when it shows the
    project (a read-only look at the grid, no scrolling) - it is Flow's own
    estimate.

Lifecycle:  submitted -> queued -> generating -> complete | partial | failed | lost | timeout

  complete  every output finished
  partial   some finished, some failed or were canceled
  failed    none finished (each failure carries Flow's message)
  lost      Flow never reported any of the ids (3 minutes of answers without them)
  timeout   still not finished after GEN_TIMEOUT_S

Generations started by hand in the Chrome window (or by another tool) are
adopted from the same data: an in-flight record nobody submitted through the
API becomes an `external` session and is followed the same way.

Flow runs at most MAX_CONCURRENT_GENERATIONS submissions at once; the count
is the number of unfinished sessions (API and external).
"""
from __future__ import annotations

import asyncio
import random
import re
import time

from pydantic import BaseModel

from app.config import CFG
from app.logger import LOG, SILENT, iso_now_z
from app.ws import manager

POLL_INTERVAL_S = 3.0
QUIET_POLL_INTERVAL_S = 15.0     # while a code 49 / 50 is recent (GenerationTracker.quiet): fewer status reads ...
QUIET_RECORDS_EVERY_S = 120      # ... and fewer project re-reads (2026-10-29: 3 s polls and 30 s re-reads during 49 loops)
STATUS_CHUNK = 20
GEN_TIMEOUT_S = 40 * 60          # low-priority video can wait in Flow's queue for a long time
LOST_AFTER_S = 180               # answered polls that never mention any of the ids
LOST_AFTER_NO_IDS_S = 900        # a submission Flow took but never answered with ids
ADOPT_GRACE_S = 4.0              # an API submission claims its ids within this time
ADOPT_MAX_AGE_S = 30 * 60        # never adopt records older than this (stuck history)
RECORDS_AFTER_S = 40             # an image session still without its answer this long after Generate reads Flow's project
RECORDS_EVERY_S = 30             # ... at most this often per project
MAX_CONCURRENT_GENERATIONS = max(1, int(CFG.flowMaxConcurrent))   # config.json flowMaxConcurrent (Flow allows 30)
TERMINAL = {"complete", "partial", "failed", "lost", "timeout", "abandoned"}
ITEM_TERMINAL = {"complete", "failed", "canceled"}
_RANK = {None: 0, "queued": 1, "generating": 2, "complete": 3, "failed": 3, "canceled": 3}


def normalize_prompt(text: str | None) -> str:
    return re.sub(r"\s+", " ", (text or "")).strip().lower()


# @ references in a prompt as FlowPilot types them (@[Name.jpg](<media id>) or a kit's @Name). Flow keeps the prompt with each
# reference written out as a caption of the picture ("the woman in Woman talking over coffee in first image, ..."), so a
# prompt with references matches Flow's record by the words around them (FlowPilot-Extension, 2026-10-28).
MENTION_RE = re.compile(r"@\[[^\]\n]{1,200}\](?:\([0-9a-fA-F-]{36}\))?|@[A-Za-z][A-Za-z0-9_.-]*")


def prompt_skeleton(text: str | None) -> str:
    """The prompt with every reference as '@' (two prompts with the same skeleton differ only in their pictures)."""
    return normalize_prompt(MENTION_RE.sub("@", text or ""))


def prompt_matches(ours: str | None, flows: str | None) -> bool:
    """Is `flows` (Flow's record) the prompt `ours` (as typed)? Exact, or - for a prompt with @ references - every piece
    of words between the references found in Flow's prompt, in order, with the same start and end."""
    a, b = normalize_prompt(ours), normalize_prompt(flows)
    if not a or not b:
        return False
    if a == b:
        return True
    if "@" not in a:
        return False
    parts = [p.strip() for p in MENTION_RE.split(a)]
    words = [p for p in parts if p]
    if not words or sum(len(p) for p in words) < 24:
        return False
    if parts[0] and not b.startswith(parts[0]):
        return False
    if parts[-1] and not b.endswith(parts[-1]):
        return False
    pos = 0
    for p in words:
        j = b.find(p, pos)
        if j < 0:
            return False
        pos = j + len(p)
    return True


def finished_image(rec: dict | None) -> bool:
    """A generated image in Flow's project records. Flow lists an image there only once it is made, with its size and no
    status code (2026-10-28: every new record read was already finished, ~16 s after Generate); normally the answer to
    Generate is what says "done", but about 1 in 6 of those answers never reached the extension's feed."""
    return bool(rec) and rec.get("statusCode") is None and not rec.get("isVideo") and not rec.get("isUpload") \
        and not rec.get("upscaleOf") and bool(rec.get("dimensions") or rec.get("thumbToken"))


def quantity_to_count(quantity: str | None) -> int | None:
    """'x2' / '2x' / '2' -> 2."""
    if not quantity:
        return None
    m = re.search(r"(\d+)", str(quantity))
    return int(m.group(1)) if m else None


class GenerationSession(BaseModel):
    generationId: str
    prompt: str
    mode: str = "video"                 # "image" | "video"
    projectId: str | None = None
    settings: dict = {}
    status: str = "submitted"
    progress: int = 0
    expectedCount: int | None = None
    mediaIds: list[str] = []            # Flow's ids for this submission's outputs
    workflowIds: list[str] = []
    tiles: list[dict] = []              # one per output: {tileId, mediaName, mediaId, state, progress, isVideo, error...}
    completedCount: int = 0
    failedCount: int = 0
    missingCount: int = 0
    errors: list[dict] = []             # one per failed output, with Flow's code, name, message and details
    flowError: dict | None = None       # Flow refused the submission itself (never reaches a session normally)
    screenshot: dict | None = None      # the generation tab when Flow reported the failure
    external: bool = False              # started outside the API (by hand in Chrome), adopted from Flow's data
    modelKey: str | None = None
    modelText: str | None = None
    aspectRatio: str | None = None
    duration: str | None = None
    credits: int | None = None          # balance Flow reported right after the submission
    rowIndex: int | None = None         # where the row is in the grid when last seen (informational)
    error: str | None = None
    createdAt: str
    updatedAt: str
    completedAt: str | None = None
    # internals (stripped from API payloads)
    createdAtMs: int = 0
    lastAnsweredMs: int = 0
    domErrors: dict = {}
    domProgress: int | None = None
    claimedAtMs: int = 0                # outputs learned by prompt (Flow's answer had no ids): last claim
    submittedAtMs: int = 0              # when Generate was pressed (the session can be created minutes later)
    typedPrompt: str | None = None      # the prompt as typed, its @ references marked (`prompt` has them as bare names)


_INTERNAL = ("createdAtMs", "lastAnsweredMs", "domErrors", "domProgress", "claimedAtMs", "submittedAtMs", "typedPrompt")
# Outputs claimed by prompt arrive one by one; a batch is only final once the
# expected count is reached or no further output turned up for this long.
CLAIM_GRACE_S = {"image": 25, "video": 90}
# An output claimed by prompt must be stamped by Flow no earlier than this
# before Generate was pressed (clock skew between Flow and this PC).
CLAIM_SLACK_S = 30


def _public(s: GenerationSession) -> dict:
    d = s.model_dump()
    for k in _INTERNAL:
        d.pop(k, None)
    d["elapsedSeconds"] = int((time.time() * 1000 - s.createdAtMs) / 1000) if s.createdAtMs else None
    # How long ago Flow last answered a status poll for this session (None =
    # never): tells a client whether tracking is alive or just Flow being slow.
    d["trackingAgeS"] = int((time.time() * 1000 - s.lastAnsweredMs) / 1000) if s.lastAnsweredMs else None
    return d


MAX_SESSIONS = 200


class GenerationTracker:
    def __init__(self) -> None:
        self.sessions: dict[str, GenerationSession] = {}
        self._task: asyncio.Task | None = None
        self._candidates: dict[str, tuple[dict, float]] = {}   # mediaId -> (record, first seen monotonic)
        self._wired = False
        self._listeners: list = []          # in-process subscribers: fn(public_session_dict)
        self._late: dict[str, tuple[int, list[str]]] = {}   # generationId -> (NET seq, prompt keys): answer still due
        self._taken: set[int] = set()                         # NET seqs of answers already given to a session
        self._records_read: dict[str, float] = {}             # projectId -> monotonic time of the last records read
        self._quiet_until = 0.0                               # monotonic: poll slowly until then (Flow's 49 / 50)

    # ---------- public API ----------

    def quiet(self, seconds: float, exact: bool = False) -> None:
        """Poll Flow slowly for a while: the dispatcher asks after Flow's code 49 / 50 (too much activity). exact=True
        sets it from now (also shorter, or 0 = poll normally again: the user resumed the queue)."""
        until = time.monotonic() + max(0.0, float(seconds))
        self._quiet_until = until if exact else max(self._quiet_until, until)

    def quiet_now(self) -> bool:
        return time.monotonic() < self._quiet_until

    def poll_interval(self) -> float:
        return QUIET_POLL_INTERVAL_S if self.quiet_now() else POLL_INTERVAL_S

    def records_every(self) -> float:
        return QUIET_RECORDS_EVERY_S if self.quiet_now() else RECORDS_EVERY_S

    def wire(self) -> None:
        """Listen to Flow's data feed (called once at startup)."""
        if self._wired:
            return
        from app.services import flow_rpc
        flow_rpc.on("media", self._on_media)
        self._wired = True

    def create_session(self, prompt: str, mode: str, settings: dict, project_id: str | None,
                       submit: dict | None = None, external: bool = False,
                       typed_prompt: str | None = None) -> GenerationSession:
        """A session for one submission. `submit` is generate_prompt's answer
        (mediaIds, workflowIds, credits, clickedAtMs).

        Without ids (Flow had not answered within generate_prompt's wait) the
        outputs are claimed by prompt; the ones Flow already reported while
        generate_prompt was waiting are claimed right here."""
        submit = submit or {}
        now_ms = int(time.time() * 1000)
        clicked_ms = submit.get("clickedAtMs")
        submitted_ms = int(clicked_ms) if isinstance(clicked_ms, (int, float)) and 0 < clicked_ms <= now_ms else now_ms
        media_ids = [m.lower() for m in submit.get("mediaIds") or []]
        settings = settings or {}
        s = GenerationSession(
            generationId=f"gen_{now_ms}_{random.randint(0, 999)}",
            prompt=prompt or "",
            mode=(mode or settings.get("mode") or "video").lower(),
            projectId=project_id,
            settings=settings,
            expectedCount=len(media_ids) or quantity_to_count(settings.get("quantity")),
            mediaIds=media_ids,
            workflowIds=[w.lower() for w in submit.get("workflowIds") or []],
            external=external,
            modelText=settings.get("modelName") or settings.get("model"),
            aspectRatio=settings.get("aspectRatio"),
            duration=settings.get("seconds"),
            credits=submit.get("credits"),
            createdAt=iso_now_z(),
            updatedAt=iso_now_z(),
            createdAtMs=now_ms,
            submittedAtMs=submitted_ms,
            typedPrompt=typed_prompt if typed_prompt and typed_prompt != prompt else None,
        )
        for mid in media_ids:
            self._candidates.pop(mid, None)
        self.sessions[s.generationId] = s
        if not media_ids and submit.get("netSeq") is not None and submit.get("promptKey"):
            self._late[s.generationId] = (int(submit["netSeq"]), list(submit["promptKey"]))
        self._prune()
        late = f", {int((now_ms - submitted_ms) / 1000)} s after the Generate click" if now_ms - submitted_ms > 5000 else ""
        LOG.info(f"Tracking generation {s.generationId}: {len(media_ids) or '?'} output(s) "
                 f"({', '.join(m[:8] for m in media_ids) or 'ids not known yet'}){late}.")
        self._claim_existing(s)
        self._apply(s)
        self._broadcast(s)
        self._ensure_loop()
        return s

    def get(self, generation_id: str) -> GenerationSession | None:
        return self.sessions.get(generation_id)

    def reclaim(self, generation_id: str) -> int:
        """Look again through Flow's records for the outputs of an unfinished
        session whose ids are (partly) unknown (flow_recover(resume) uses it).
        Returns how many outputs were newly claimed."""
        s = self.sessions.get(generation_id)
        if not s or s.status in TERMINAL:
            return 0
        n = self._claim_existing(s)
        if n:
            self._apply(s)
        return n

    def subscribe(self, fn) -> None:
        """In-process listener called with the public session dict on every
        broadcast (the MCP server tracks sessions this way, without polling)."""
        if fn not in self._listeners:
            self._listeners.append(fn)

    def unsubscribe(self, fn) -> None:
        if fn in self._listeners:
            self._listeners.remove(fn)

    def abandon(self, generation_id: str, reason: str = "abandoned by the caller") -> dict | None:
        """Stop tracking an unfinished session and free its slot. Flow keeps
        generating on its side; the outputs still appear in the project."""
        s = self.sessions.get(generation_id)
        if not s:
            return None
        if s.status not in TERMINAL:
            self._transition(s, "abandoned", reason)
            LOG.warn(f"Generation {generation_id} abandoned: {reason}")
        return _public(s)

    def all_public(self) -> list[dict]:
        return [_public(s) for s in reversed(list(self.sessions.values()))]

    def public(self, s: GenerationSession) -> dict:
        return _public(s)

    def active_sessions(self) -> list[GenerationSession]:
        return [s for s in self.sessions.values() if s.status not in TERMINAL]

    def inflight(self) -> int:
        return len(self.active_sessions())

    async def inflight_count(self) -> int:
        return self.inflight()

    async def wait_for_slot(self, timeout_s: float = 600.0, log=LOG) -> bool:
        """Block until fewer than MAX_CONCURRENT_GENERATIONS submissions are in
        flight. Returns False on timeout."""
        deadline = time.monotonic() + timeout_s
        announced = False
        while time.monotonic() < deadline:
            count = self.inflight()
            if count < MAX_CONCURRENT_GENERATIONS:
                return True
            if not announced:
                log.info(f"Google Flow already runs {count}/{MAX_CONCURRENT_GENERATIONS} generations - "
                         "waiting for one to finish...")
                announced = True
            await asyncio.sleep(2.0)
        return False

    # ---------- feed ----------

    def _owner_of(self, media_id: str) -> GenerationSession | None:
        for s in self.sessions.values():
            if media_id in s.mediaIds:
                return s
        return None

    def _on_media(self, rec: dict) -> None:
        """Flow reported an in-flight record, or a status change."""
        mid = rec.get("mediaId")
        if not mid:
            return
        s = self._owner_of(mid)
        if s is not None:
            if s.status not in TERMINAL:
                self._apply(s)
            return
        if rec.get("isUpload"):
            return
        # An API submission whose ids were not in Flow's answer claims its
        # outputs by prompt; anything else in flight becomes a candidate for adoption.
        if self._claim_by_prompt(rec):
            return
        if rec.get("state") in ITEM_TERMINAL:
            self._candidates.pop(mid, None)
            return
        created = rec.get("createdSec")
        if created and time.time() - created > ADOPT_MAX_AGE_S:
            return
        self._candidates.setdefault(mid, (rec, time.monotonic()))
        self._ensure_loop()

    def _claimable(self, s: GenerationSession, rec: dict, need_time: bool = False) -> bool:
        """Can `rec` be one of the outputs of `s`, whose ids Flow's answer did
        not carry? Same prompt and project, the batch not full yet, and stamped
        by Flow after Generate was pressed (minus CLAIM_SLACK_S). The time is
        compared with the click, never with the session's creation: an image
        submission is answered only when the images are done, so the session
        can be created minutes after Flow stamped its outputs."""
        want = normalize_prompt(rec.get("prompt"))
        if s.external or not want:
            return False
        if normalize_prompt(s.prompt) != want:
            ours = s.typedPrompt or s.prompt            # the references marked: Flow writes each one as a caption
            if not prompt_matches(ours, rec.get("prompt")):
                return False
            sk = prompt_skeleton(ours)                  # the same words around other pictures in flight: not sure
            if any(o is not s and prompt_skeleton(o.typedPrompt or o.prompt) == sk for o in self.active_sessions()):
                return False
        if rec.get("isUpload") or rec.get("upscaleOf"):
            return False
        if s.projectId and rec.get("projectId") and s.projectId != rec.get("projectId"):
            return False
        if s.expectedCount and len(s.mediaIds) >= s.expectedCount:
            return False
        created = rec.get("createdSec")
        if not created:
            return not need_time
        return created >= (s.submittedAtMs or s.createdAtMs) / 1000 - CLAIM_SLACK_S

    def _claim(self, s: GenerationSession, mid: str, how: str) -> None:
        s.mediaIds.append(mid)
        s.claimedAtMs = int(time.time() * 1000)
        self._candidates.pop(mid, None)
        LOG.info(f"Generation {s.generationId}: Flow output {mid[:8]} matched by prompt{how}.")

    def _claim_by_prompt(self, rec: dict) -> bool:
        for s in sorted(self.active_sessions(), key=lambda x: x.submittedAtMs or x.createdAtMs):
            if not self._claimable(s, rec):
                continue
            self._claim(s, rec["mediaId"], "")
            self._apply(s)
            return True
        return False

    def _claim_existing(self, s: GenerationSession) -> int:
        """Claim outputs Flow already reported for this session before it
        existed, or without an event (e.g. read by a project scan). Only
        records that carry Flow's own time stamp are taken, oldest first."""
        if s.external or not s.projectId or s.status in TERMINAL:
            return 0
        if s.expectedCount and len(s.mediaIds) >= s.expectedCount:
            return 0
        from app.services.flow_rpc import STORE
        n = 0
        for rec in sorted(STORE.project_records(s.projectId), key=lambda r: r.get("createdSec") or 0):
            mid = rec.get("mediaId")
            if not mid or mid in s.mediaIds or not self._claimable(s, rec, need_time=True):
                continue
            owner = self._owner_of(mid)
            if owner is not None and not self._mistaken_adoption(owner, s):
                continue
            if owner is not None:
                owner.mediaIds.remove(mid)
                if not owner.mediaIds:
                    self._transition(owner, "abandoned", f"This was the API's own submission ({s.generationId}); "
                                                         "Flow reported it before the API knew its ids.")
                LOG.info(f"Output {mid[:8]} was tracked as an outside generation ({owner.generationId}); "
                         f"it belongs to {s.generationId}.")
            self._claim(s, mid, " (already in Flow's records)")
            n += 1
        return n

    @staticmethod
    def _mistaken_adoption(owner: GenerationSession, s: GenerationSession) -> bool:
        """An `external` session adopted from an output of `s` that Flow
        reported while the API was still waiting for its answer."""
        return (owner.external and owner.generationId != s.generationId
                and normalize_prompt(owner.prompt) == normalize_prompt(s.prompt)
                and (not owner.projectId or owner.projectId == s.projectId)
                and owner.createdAtMs >= (s.submittedAtMs or s.createdAtMs) - CLAIM_SLACK_S * 1000)

    def _adopt_candidates(self) -> None:
        now = time.monotonic()
        ripe = [(mid, rec) for mid, (rec, seen) in list(self._candidates.items()) if now - seen >= ADOPT_GRACE_S]
        if not ripe:
            return
        groups: dict[tuple, list[dict]] = {}
        for mid, rec in ripe:
            self._candidates.pop(mid, None)
            if self._owner_of(mid):
                continue
            key = (rec.get("projectId"), rec.get("createdSec"), normalize_prompt(rec.get("prompt")))
            groups.setdefault(key, []).append(rec)
        for (pid, _sec, _p), recs in groups.items():
            first = recs[0]
            s = self.create_session(
                first.get("prompt") or "", "video" if first.get("isVideo") else "image", {}, pid,
                submit={"mediaIds": [r["mediaId"] for r in recs], "workflowIds": [r.get("editId") for r in recs if r.get("editId")]},
                external=True)
            s.modelKey = first.get("modelKey")
            LOG.warn(f"Found a generation started outside the API in project {str(pid)[:8]} "
                     f"({len(recs)} output(s), prompt \"{(first.get('prompt') or '')[:60]}\") - tracking it as {s.generationId}.")

    # ---------- the loop ----------

    def _ensure_loop(self) -> None:
        if self._task is None or self._task.done():
            try:
                self._task = asyncio.get_running_loop().create_task(self._loop())
                self._task.add_done_callback(self._on_loop_done)
            except RuntimeError:
                pass

    @staticmethod
    def _on_loop_done(task: asyncio.Task) -> None:
        if task.cancelled():
            return
        exc = task.exception()
        if exc:
            LOG.error(f"Generation tracker loop died unexpectedly: {exc}")

    def _read_late_answers(self) -> None:
        """Flow's answer to a submission generate_prompt stopped waiting for (an image submission is answered only
        when its images are done). It carries the outputs' ids - or Flow's refusal, which would otherwise show up
        only as 'lost' after LOST_AFTER_NO_IDS_S. A refusal keeps Flow's error in `flowError` (submit-time)."""
        from app.engine.prompt import find_submit_answer, read_verdict
        from app.services.flow_rpc import NET
        self._taken = {q for q in self._taken if q > NET.seq - 1000}
        for gid, (seq, keys) in list(self._late.items()):
            s = self.sessions.get(gid)
            if s is None or s.status in TERMINAL:
                self._late.pop(gid, None)
                continue
            verdict = find_submit_answer(seq, keys, self._taken)
            if verdict is None:
                continue
            self._late.pop(gid, None)
            self._taken.add(verdict["seq"])
            v = read_verdict(verdict)
            if not v["ok"]:
                fe = v["flowError"]
                LOG.warn(f"Generation {gid}: Google Flow refused it after the submission: {v['error']}")
                s.flowError = fe
                s.errors = [{"code": fe.get("code"), "name": fe.get("name"), "message": v["error"],
                             "category": "refused", "kind": s.mode, "reasons": fe.get("reasons") or [],
                             "notCharged": True}]
                self._transition(s, "failed", v["error"])
                continue
            ids = v["mediaIds"]
            if not ids:
                continue
            for other in self.sessions.values():          # an output claimed by prompt for the wrong session
                if other is not s and any(m in other.mediaIds for m in ids):
                    other.mediaIds = [m for m in other.mediaIds if m not in ids]
                    if not other.mediaIds and other.status not in TERMINAL:
                        self._transition(other, "abandoned", f"Flow's answer gives its outputs to {gid}.")
            for mid in ids:
                self._candidates.pop(mid, None)
            stray = [m[:8] for m in s.mediaIds if m not in ids]
            LOG.info(f"Generation {gid}: Flow answered with {len(ids)} output(s) ({', '.join(m[:8] for m in ids)})"
                     + (f"; dropped {', '.join(stray)} claimed by prompt" if stray else "") + ".")
            s.mediaIds = list(ids)
            s.expectedCount = len(ids)
            s.workflowIds = v["workflowIds"] or s.workflowIds
            if v.get("credits") is not None:
                s.credits = v["credits"]
            self._apply(s)

    async def _loop(self) -> None:
        while self.active_sessions() or self._candidates:
            await asyncio.sleep(self.poll_interval())
            try:
                self._adopt_candidates()
                self._read_late_answers()
                active = self.active_sessions()
                if not active:
                    continue
                await self._poll_status(active)
                await self._read_records(active)
                await self._dom_hints(active)
                for s in active:
                    if s.status not in TERMINAL:
                        self._claim_existing(s)      # outputs that turned up without a feed event
                        self._apply(s)
                        self._check_time(s)
            except asyncio.CancelledError:
                raise
            except Exception as err:
                LOG.warn(f"Generation tracker poll error: {err}")

    async def _poll_status(self, active: list[GenerationSession]) -> None:
        """Ask Flow for the status of every unfinished output (read-only)."""
        from app.services.flow_rpc import STORE, call_rpc
        ids: list[str] = []
        for s in active:
            recs = STORE.records(s.mediaIds)
            for mid in s.mediaIds:
                st = (recs.get(mid) or {}).get("state")
                if st not in ITEM_TERMINAL and mid not in ids:
                    ids.append(mid)
        if not ids:
            return
        answered = False
        for i in range(0, len(ids), STATUS_CHUNK):
            chunk = ids[i:i + STATUS_CHUNK]
            r = await call_rpc("jwpduf", [None, None, [[m] for m in chunk]])
            if r.get("ok"):
                answered = True
        if answered:
            now_ms = int(time.time() * 1000)
            for s in active:
                s.lastAnsweredMs = now_ms

    async def _read_records(self, active: list[GenerationSession]) -> None:
        """Image sessions whose answer to Generate has not come: their outputs are in Flow's project once made, so read
        the project's records (read-only, the call Flow's page makes when it opens a project); the loop then claims
        and finishes them from there."""
        now_ms = time.time() * 1000
        due = {s.projectId for s in active
               if s.mode == "image" and not s.external and s.projectId and s.status not in TERMINAL
               and now_ms - (s.submittedAtMs or s.createdAtMs) > RECORDS_AFTER_S * 1000
               and (len(s.mediaIds) < (s.expectedCount or 1) or any(t.get("state") not in ITEM_TERMINAL for t in s.tiles))}
        for pid in due:
            if time.monotonic() - self._records_read.get(pid, -1e9) < self.records_every():
                continue
            self._records_read[pid] = time.monotonic()
            try:
                from app.services.project_sync import project_contents
                r = await project_contents(pid)
                if not r.get("ok"):
                    LOG.warn(f"Could not read project {pid[:8]}'s records for an unanswered image generation: {r.get('error')}")
            except Exception as err:
                LOG.warn(f"Could not read project {pid[:8]}'s records for an unanswered image generation: {err}")

    async def _dom_hints(self, active: list[GenerationSession]) -> None:
        """Flow's progress percentage and error-tile text, read from the
        generation tab when it shows a tracked project (read-only, no scroll)."""
        from app.engine.js_assets import js
        from app.engine.location import classify_location
        from app.engine.state import STATE
        pages = [STATE.active_page] + [p for p in STATE.project_pages.values() if p is not STATE.active_page]
        for page in pages:
            if page is None:
                continue
            try:
                if page.is_closed():
                    continue
            except Exception:
                continue
            await self._dom_hints_page(page, active)

    async def _dom_hints_page(self, page, active: list) -> None:
        from app.engine.js_assets import js
        from app.engine.location import classify_location
        try:
            pid = classify_location(page.url).get("projectId")
        except Exception:
            return
        here = [s for s in active if s.projectId and s.projectId == pid]
        if not here:
            return
        try:
            scan = await asyncio.wait_for(page.evaluate(js("scan_media_tiles")), 5.0)
        except Exception:
            return
        if not isinstance(scan, dict) or not scan.get("ok"):
            return
        rows: dict[int, dict] = {}
        for t in scan.get("items") or []:
            if not isinstance(t, dict) or not t.get("isGenerationRow") or t.get("rowIndex") is None:
                continue
            if t["rowIndex"] > 12:
                continue
            row = rows.setdefault(t["rowIndex"], {"prompt": normalize_prompt(t.get("rowPrompt")), "tiles": []})
            row["tiles"].append(t)
        by_prompt: dict[str, list[GenerationSession]] = {}
        for s in sorted(here, key=lambda x: x.createdAtMs):
            by_prompt.setdefault(normalize_prompt(s.prompt), []).append(s)
        for prompt, sessions in by_prompt.items():
            matching = sorted((i for i, r in rows.items() if r["prompt"] == prompt), reverse=True)  # oldest first
            working = [i for i in matching if any(t.get("state") == "uploading" for t in rows[i]["tiles"])]
            busy = [s for s in sessions if s.status in ("submitted", "queued", "generating")]
            for s, idx in zip(busy, working):
                pcts = [t.get("progress") for t in rows[idx]["tiles"] if isinstance(t.get("progress"), int)]
                if pcts:
                    s.domProgress = max(pcts)
                s.rowIndex = idx
            # newest failure first on both sides: the top failed row is the latest attempt
            failed_rows = sorted(i for i in matching if any(t.get("state") == "failed" for t in rows[i]["tiles"]))
            with_fail = sorted((s for s in sessions if any(t.get("state") == "failed" for t in s.tiles)),
                               key=lambda x: x.createdAtMs, reverse=True)
            for s, idx in zip(with_fail, failed_rows):
                t = next(t for t in rows[idx]["tiles"] if t.get("state") == "failed")
                s.domErrors = {k: t.get(k) for k in ("errorTitle", "errorMessage", "errorNote", "errorDisclaimer")}

    def _check_time(self, s: GenerationSession) -> None:
        now_ms = int(time.time() * 1000)
        age_s = (now_ms - s.createdAtMs) / 1000
        if age_s > GEN_TIMEOUT_S:
            LOG.warn(f"Generation {s.generationId} timed out after {int(age_s // 60)} min.")
            self._transition(s, "timeout", f"Google Flow did not finish this generation within {GEN_TIMEOUT_S // 60} minutes.")
            return
        from app.services.flow_rpc import STORE
        # Without ids (Flow had not answered the submission yet) the outputs are
        # claimed by prompt when they show up: allow that much longer.
        lost_after = LOST_AFTER_S if s.mediaIds else LOST_AFTER_NO_IDS_S
        if age_s > lost_after and (not s.mediaIds or (s.lastAnsweredMs and not STORE.records(s.mediaIds))):
            LOG.warn(f"Generation {s.generationId} lost: Flow never reported its outputs.")
            self._transition(s, "lost", "Google Flow never reported this generation's outputs.")

    # ---------- state ----------

    def _apply(self, s: GenerationSession) -> None:
        """Recompute a session from Flow's records."""
        from app.services.flow_errors import GENERIC, describe
        from app.services.flow_rpc import STORE
        if s.status in TERMINAL:
            return
        recs = STORE.records(s.mediaIds)
        prev_tiles = {t.get("mediaId"): t for t in s.tiles}
        tiles: list[dict] = []
        errors: list[dict] = []
        for mid in s.mediaIds:
            rec = recs.get(mid) or {}
            prev = prev_tiles.get(mid) or {}
            state = rec.get("state")
            if state is None and s.mode == "image" and finished_image(rec):
                state = "complete"              # Flow's answer to Generate did not come; its project shows the image
            if _RANK.get(prev.get("state"), 0) > _RANK.get(state, 0):
                state = prev.get("state")       # answers can arrive out of order: never step back
            is_video = rec.get("isVideo") if rec.get("modelKey") else (s.mode == "video")
            tile = {
                "tileId": mid, "mediaId": mid, "mediaName": mid if state == "complete" else None,
                "state": state or "queued", "statusCode": rec.get("statusCode"), "isVideo": bool(is_video),
                "progress": 100 if state in ITEM_TERMINAL else prev.get("progress"),
                "modelKey": rec.get("modelKey"), "createdAt": rec.get("createdAt"),
                "errorMessage": None,
            }
            if state in ("failed", "canceled"):
                kind = "video" if is_video else "image"
                if state == "canceled":
                    d = {"code": None, "name": "CANCELED", "message": "This generation was canceled.", "category": "canceled"}
                elif rec.get("errorName"):
                    d = describe(rec["errorName"], kind)
                else:
                    d = {"code": None, "name": None, "message": GENERIC.get(kind) or GENERIC[None], "category": "failed"}
                err = {"mediaId": mid, "tileId": mid, "code": d.get("code"), "name": d.get("name"),
                       "message": d.get("message"), "category": d.get("category"), "kind": kind,
                       "reasons": rec.get("errorReasons") or [], "statusCode": rec.get("statusCode")}
                self._add_tile_text(err, s.domErrors)
                tile["errorMessage"] = err["message"]
                errors.append(err)
            if rec.get("modelKey") and not s.modelKey:
                s.modelKey = rec["modelKey"]
            tiles.append(tile)
        s.tiles = tiles
        s.errors = errors
        done = [t for t in tiles if t["state"] == "complete"]
        bad = [t for t in tiles if t["state"] in ("failed", "canceled")]
        working = [t for t in tiles if t["state"] not in ITEM_TERMINAL]
        s.completedCount, s.failedCount = len(done), len(bad)
        expected = s.expectedCount or len(tiles) or 1
        dom_pct = s.domProgress
        if tiles and not working:
            s.progress = 100
        else:
            settled_pct = int(100 * (len(done) + len(bad)) / expected)
            s.progress = max(s.progress, settled_pct, dom_pct or 0)
            s.progress = min(s.progress, 99)
            for t in tiles:
                if t["state"] == "generating" and dom_pct is not None:
                    t["progress"] = dom_pct

        if not tiles:
            return   # ids not known yet: stay "submitted"
        # Outputs claimed by prompt: more of the batch may still turn up.
        if not working and s.claimedAtMs and s.expectedCount and len(tiles) < s.expectedCount \
                and time.time() * 1000 - s.claimedAtMs < CLAIM_GRACE_S.get(s.mode, 60) * 1000:
            working = [t for t in tiles]           # keep the session open
            if s.status != "generating":
                s.status = "generating"
                s.updatedAt = iso_now_z()
            self._broadcast(s)
            return
        if working:
            new = "generating" if any(t["state"] == "generating" for t in working) or done or bad else "queued"
            if new != s.status:
                s.status = new
                s.updatedAt = iso_now_z()
            self._broadcast(s)
            return
        first = errors[0]["message"] if errors else None
        if not done:
            msg = first or "Google Flow reported every output as failed."
            LOG.error(f"Generation {s.generationId} FAILED - Google Flow says: {msg}"
                      + (f" ({errors[0].get('name')})" if errors and errors[0].get("name") else "")
                      + (f" [{', '.join(errors[0].get('reasons') or [])}]" if errors and errors[0].get("reasons") else ""))
            self._transition(s, "failed", msg)
        elif bad:
            msg = f"{len(done)} of {expected} finished; {len(bad)} failed." + (f" Google Flow says: {first}" if first else "")
            LOG.warn(f"Generation {s.generationId} PARTIAL: {msg}")
            self._transition(s, "partial", msg)
        elif s.expectedCount and len(done) < s.expectedCount:
            # outputs claimed by prompt: the rest never turned up
            s.missingCount = s.expectedCount - len(done)
            msg = f"{len(done)} of {s.expectedCount} finished; Google Flow never reported the other {s.missingCount}."
            LOG.warn(f"Generation {s.generationId} PARTIAL: {msg}")
            self._transition(s, "partial", msg)
        else:
            LOG.success(f"Generation {s.generationId} complete: {len(done)} output(s) ready "
                        f"({', '.join(t['mediaId'][:8] for t in done)}).")
            self._transition(s, "complete")

    @staticmethod
    def _add_tile_text(err: dict, dom: dict | None) -> None:
        """What Flow's error tile shows next to the message: its title, a
        settings note and the "You have not been charged" disclaimer."""
        dom = dom or {}
        if dom.get("errorMessage") and dom.get("errorMessage") != err.get("message"):
            err["flowTileText"] = dom["errorMessage"]
        if dom.get("errorDisclaimer"):
            err["disclaimer"] = dom["errorDisclaimer"]
            err["notCharged"] = "not been charged" in dom["errorDisclaimer"].lower()
        if dom.get("errorNote"):
            err["note"] = dom["errorNote"]
        if dom.get("errorTitle"):
            err["title"] = dom["errorTitle"]

    async def _late_tile_text(self, s: GenerationSession) -> None:
        """Flow draws the error tile a moment after its status answer says
        'failed': read it then, when the project is on screen, and keep a
        screenshot of it with the session."""
        for _ in range(3):
            await asyncio.sleep(2.0)
            try:
                await self._dom_hints([s])
            except Exception:
                break
            if s.domErrors:
                for e in s.errors:
                    self._add_tile_text(e, s.domErrors)
                s.updatedAt = iso_now_z()
                self._broadcast(s)
                break
        await self._failure_shot(s)

    async def _failure_shot(self, s: GenerationSession) -> None:
        """A screenshot of the generation tab showing the failed row (only when
        that tab is in the session's project)."""
        from app.engine.human import capture_failure
        from app.engine.state import STATE
        page = STATE.active_page
        try:
            if page is None or page.is_closed() or (s.projectId and s.projectId not in (page.url or "")):
                return
        except Exception:
            return
        shot = await capture_failure(page, f"generation_{s.generationId}", SILENT)
        if shot:
            s.screenshot = shot
            s.updatedAt = iso_now_z()
            self._broadcast(s)

    def _transition(self, s: GenerationSession, status: str, error: str | None = None) -> None:
        s.status = status
        s.error = error
        s.updatedAt = iso_now_z()
        if status in TERMINAL:
            s.completedAt = iso_now_z()
            if status in ("lost", "timeout"):
                s.missingCount = max(0, (s.expectedCount or 0) - s.completedCount - s.failedCount)
        self._broadcast(s)
        if status in ("failed", "partial") and s.errors and not s.domErrors:
            try:
                asyncio.get_running_loop().create_task(self._late_tile_text(s))
            except RuntimeError:
                pass

    def _broadcast(self, s: GenerationSession) -> None:
        pub = _public(s)
        for fn in list(self._listeners):
            try:
                fn(pub)
            except Exception as err:
                LOG.warn(f"Generation listener failed: {err}")
        try:
            asyncio.get_running_loop().create_task(
                manager.send_all({"type": "generation", "data": pub}))
        except RuntimeError:
            pass

    def _prune(self) -> None:
        while len(self.sessions) > MAX_SESSIONS:
            victim = next((sid for sid, x in self.sessions.items() if x.status in TERMINAL), None)
            if victim is None:
                break
            del self.sessions[victim]


generation_tracker = GenerationTracker()
