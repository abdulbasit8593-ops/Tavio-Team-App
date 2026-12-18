"""Turn what the agent writes into Flow media ids.

A reference is one of:
    <tag>          the best / approved / first complete output of that shot
    <tag>#n        output n of that shot
    <tag>@4k       the 4K upscale of the shot's best output (fetched and made a project media)
    <media id>     a 36-char Flow media UUID
    <prefix>       a unique prefix (>= 6 chars) of a media id in the project
    <file path>    an absolute path to an image on this PC (uploaded once per project, sha256 dedup)

Unnamed uploads go up under content-hash file names (ref_<sha12>.png), because Flow's
upload answer and its project listing name an upload only by its file name. A named
upload (upload_once(..., name='Tavio_Bottle.jpg')) goes up under that file name instead,
so Flow shows the image under it and its "@" menu finds it by it (a UGC kit's standard
names). Several uploads travel at once (2026-10-29; at most the user's "uploads at once"),
but never two of one file name: see "uploads, several at once" below.
"""
from __future__ import annotations

import asyncio
import contextlib
import hashlib
import json
import re
import time
from pathlib import Path

from app.config import CFG
from app.logger import LOG
from app.mcp import backend
from app.mcp.ledger import ledger

UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$", re.I)
HEX_PREFIX_RE = re.compile(r"^[0-9a-f]{6,36}$", re.I)
TAG_REF_RE = re.compile(r"^([A-Za-z0-9][A-Za-z0-9_.\-]{0,63}?)(?:#(\d+))?(@4k)?$")


class RefError(ValueError):
    def __init__(self, msg: str, candidates: list | None = None):
        super().__init__(msg)
        self.candidates = candidates or []


def short(media_id: str | None, n: int = 8) -> str | None:
    return media_id[:n] if media_id else None


def _project_media_ids(project_id: str) -> dict[str, str]:
    """mediaId -> title/prompt40 from the registry (no browser)."""
    return backend.registry_media_titles(project_id)


async def _live_media_ids(project_id: str) -> dict[str, str]:
    c = await backend.project_contents(project_id)
    if not c.get("ok"):
        return {}
    return {m["mediaId"].lower(): (m.get("title") or (m.get("prompt") or "")[:40]) for m in c.get("media") or []}


async def resolve_media_prefix(project_id: str, prefix: str) -> str:
    prefix = prefix.lower()
    if UUID_RE.match(prefix):
        return prefix
    known = _project_media_ids(project_id)
    for p in ledger.project(project_id)["shots"].values():
        for a in p["attempts"]:
            for o in a.get("outputs") or []:
                if o.get("mediaId"):
                    known.setdefault(o["mediaId"].lower(), "")
    for mid in ledger.project(project_id)["assets"]:
        known.setdefault(mid, "")
    hits = [m for m in known if m.startswith(prefix)]
    if not hits:
        live = await _live_media_ids(project_id)
        hits = [m for m in live if m.startswith(prefix)]
        known = live
    if len(hits) == 1:
        return hits[0]
    if not hits:
        raise RefError(f"No media in this project starts with '{prefix}'.")
    raise RefError(f"'{prefix}' is ambiguous ({len(hits)} media); give more characters.",
                   [{"id8": h[:8], "id12": h[:12], "title": known.get(h, "")} for h in hits[:8]])


def parse_ref(ref: str) -> dict:
    """{kind: 'file'|'media'|'tag', ...}"""
    s = str(ref or "").strip()
    if not s:
        raise RefError("empty reference")
    if Path(s).is_absolute() or (len(s) > 2 and s[1] == ":"):
        return {"kind": "file", "path": s}
    if UUID_RE.match(s):
        return {"kind": "media", "id": s.lower()}
    m = TAG_REF_RE.match(s)
    if m and (m.group(2) or m.group(3)) and not HEX_PREFIX_RE.match(s):
        return {"kind": "tag", "tag": m.group(1), "n": int(m.group(2)) if m.group(2) else None, "upscale": bool(m.group(3))}
    if HEX_PREFIX_RE.match(s) and not ledger_has_tag(s):
        return {"kind": "media", "id": s.lower(), "prefix": True}
    if m:
        return {"kind": "tag", "tag": m.group(1), "n": None, "upscale": False}
    raise RefError(f"'{s}' is not a tag, a media id/prefix or an absolute file path.")


_current_project_for_tags: list[str | None] = [None]


def ledger_has_tag(s: str) -> bool:
    pid = _current_project_for_tags[0]
    return bool(pid and ledger.shot(pid, s))


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# ------------------------------------------------------------------ uploads, several at once (2026-10-29)
# The user: "make sure that we can easily do many uploads at the same time". Before, every MCP upload held a lock (one
# for all named uploads, one per project for the rest) from the hand-over until Flow had finished it, so pictures went
# up one by one. Now the hand-over to Flow's file chooser still takes turns (one chooser per tab), but the waits for
# Flow's answers overlap: up to the user's "uploads at once" pictures travel together (app/mcp/safety.py).
#
# Safe matching (the 2026-10-29 audit): Flow names a new upload only by its FILE NAME, in its answer to the upload
# (UploadImage) and in the project listing. So
#   * one upload per file name at a time, in any project (_titles): a name is unique among the uploads in flight, so
#     two uploads of one name can never swap media ids; unnamed uploads are named after their content (ref_<sha12>);
#   * a picture is taken from the listing only when it is NEW: not in the listing read just before the hand-over, not
#     an upload the ledger already knows, never matched before - and, when that "before" listing could not be read,
#     only when Flow made it after the hand-over (an older picture of that name is never taken).
LIST_EVERY_S = 4.0                       # Flow's project listing is read at most this often per project while uploads wait
POLL_S = 1.0                             # how often a waiting upload looks at Flow's answers
SKEW_S = 120.0                           # Flow's clock against ours, for "made after the hand-over"
_busy_titles: set[str] = set()           # file names (lower case) with an upload in flight, any project
_in_flight = [0]                         # pictures handed to Flow and not matched yet (MCP uploads)
_claimed: dict[str, str] = {}            # media id -> file name of uploads matched lately: never matched twice
_waiting: dict[str, set[str]] = {}       # project id -> file names waiting for Flow (a refusal that names no file)
_listing: dict[str, tuple[float, dict]] = {}   # project id -> (monotonic, answer): one listing read shared by every waiter
_listing_busy: set[str] = set()


def uploads_in_flight() -> int:
    """MCP uploads travelling to Flow now (a relaunch waits for them like for the tracked uploads)."""
    return _in_flight[0]


def uploads_at_once() -> int:
    from app.mcp import safety
    return int(safety.load(ledger.root)["uploads_at_once"])


@contextlib.asynccontextmanager
async def _titles(names: list[str]):
    """One upload per file name at a time, in any project (see above). All the names of a call are taken together or
    not at all, so two calls never wait on each other in a circle."""
    keys = sorted({n.lower() for n in names})
    while any(k in _busy_titles for k in keys):
        await asyncio.sleep(0.2)
    _busy_titles.update(keys)
    try:
        yield
    finally:
        _busy_titles.difference_update(keys)


@contextlib.asynccontextmanager
async def _upload_slots(n: int):
    """At most the user's "uploads at once" pictures travelling to Flow together (a call larger than that goes alone)."""
    while _in_flight[0] and _in_flight[0] + n > uploads_at_once():
        await asyncio.sleep(0.25)
    _in_flight[0] += n
    try:
        yield
    finally:
        _in_flight[0] -= n


def named_assets(project_id: str, sha: str, name: str) -> list[str]:
    """Media ids of the uploads of exactly this content under exactly this file name (Flow's name for it), newest first."""
    out = [mid for mid, a in (ledger.project(project_id).get("assets") or {}).items()
           if a.get("sha256") == sha and a.get("title") == name and a.get("kind") == "upload"]
    return [m.lower() for m in reversed(out)]


def _sha_assets(project_id: str, sha: str) -> set[str]:
    return {mid.lower() for mid, a in (ledger.project(project_id).get("assets") or {}).items() if a.get("sha256") == sha}


async def live_snapshot(project_id: str) -> dict | None:
    """{media id: title} of everything in the Flow project now, or None when Flow's listing is not available."""
    try:
        c = await backend.project_contents(project_id)
    except Exception:  # noqa: BLE001 - the browser busy or closed: the caller decides without the listing
        return None
    if not c.get("ok"):
        return None
    return {m["mediaId"].lower(): (m.get("title") or "") for m in c.get("media") or [] if m.get("mediaId")}


async def _listing_now(project_id: str) -> dict | None:
    """Flow's listing of the project for the uploads waiting in it: one read every few seconds, shared."""
    pid = project_id.lower()
    while pid in _listing_busy:
        await asyncio.sleep(0.1)
    hit = _listing.get(pid)
    if hit and time.monotonic() - hit[0] < LIST_EVERY_S - 0.5:
        return hit[1]
    _listing_busy.add(pid)
    try:
        c = await backend.project_contents(project_id)
    except Exception:  # noqa: BLE001 - the browser busy or closed: Flow's answers may still name the upload
        c = None
    finally:
        _listing_busy.discard(pid)
    if c and c.get("ok"):
        _listing[pid] = (time.monotonic(), c)
        return c
    return None


def _upload_answers(seq0: int) -> list[tuple[str, str, str]]:
    """(file name, media id, project id) from Flow's answers to its upload requests (UploadImage, maseQ) after seq0:
    [[mediaId, projectId, workflowId, ...], [workflowId, null, null, [<file name>, [sec, nanos], null, null, mediaId], projectId]]."""
    from app.services.flow_rpc import NET, _envelope_items, _walk_workflows
    out: list[tuple[str, str, str]] = []
    for entry in NET.since(seq0, "batchexecute:maseQ"):
        for item in _envelope_items(entry.get("body") or ""):
            if len(item) > 2 and isinstance(item[2], str):
                try:
                    obj = json.loads(item[2])
                except Exception:  # noqa: BLE001 - not an answer with workflows
                    continue
                wfs: list = []
                _walk_workflows(obj, wfs)
                for w in wfs:
                    try:
                        out.append((str(w[3][0] or ""), str(w[3][4]).lower(), str(w[4]).lower()))
                    except Exception:  # noqa: BLE001 - another shape
                        continue
    return out


def _upload_refusals(seq0: int) -> list[dict]:
    from app.services.flow_rpc import NET
    return [{"message": e.get("message") or "Flow refused the upload", "text": str(e.get("rawMessage") or e.get("message") or "")}
            for e in NET.recent_errors(100) if e.get("seq", 0) > seq0 and "maseQ" in (e.get("path") or "")]


async def _await_media(project_id: str, names: list[str], before: dict | None, seq0: int, handed_at: float,
                       timeout_s: float) -> dict[str, dict]:
    """Wait until Flow names each handed-over file's new media: its answer to the upload first (exact), else its project
    listing (only NEW pictures, see above). Returns {name: {ok, mediaId} | {ok: False, error, refused?}}."""
    pid = project_id.lower()
    loop = asyncio.get_running_loop()
    deadline = loop.time() + timeout_s
    want = set(names)
    found: dict[str, str] = {}
    refused: dict[str, str] = {}
    waiting = _waiting.setdefault(pid, set())
    waiting.update(want)
    known = {m.lower() for m in (ledger.project(project_id).get("assets") or {})}

    def new(mid: str) -> bool:
        return bool(mid) and mid not in _claimed and mid not in known and (before is None or mid not in before)

    def take(name: str, mid: str) -> None:
        found[name] = mid
        _claimed[mid] = name
        while len(_claimed) > 2000:
            _claimed.pop(next(iter(_claimed)))

    def left() -> list[str]:
        return [n for n in names if n not in found and n not in refused]

    last_list = -1e9
    try:
        while left():
            # 1. Flow's own answer to each upload: the file's name and its new media id
            for name, mid, p in _upload_answers(seq0):
                if name in left() and p == pid and new(mid):
                    take(name, mid)
            for e in _upload_refusals(seq0):
                todo = left()
                hit = next((n for n in todo if n and n in e["text"]), None)
                if hit is None and todo and len(waiting) == 1:      # names no file, but only one upload waits here
                    hit = todo[0]
                if hit:
                    refused[hit] = e["message"]
            if not left() or loop.time() >= deadline:
                break
            # 2. Flow's project listing, every few seconds
            if loop.time() - last_list >= LIST_EVERY_S:
                last_list = loop.time()
                c = await _listing_now(project_id)
                for m in (c or {}).get("media") or []:
                    name, mid = m.get("title") or "", (m.get("mediaId") or "").lower()
                    if name not in left() or not new(mid):
                        continue
                    if before is None and float(m.get("createdSec") or 0) < handed_at - SKEW_S:
                        continue                          # no "before" listing: an older picture of that name is never ours
                    if m.get("state") in (None, "complete"):
                        take(name, mid)
                    elif m.get("state") == "failed" or m.get("errorName"):
                        refused[name] = m.get("errorName") or "Flow failed the upload"
            await asyncio.sleep(POLL_S)
    finally:
        waiting.difference_update(want)
    out: dict[str, dict] = {}
    for n in names:
        if n in found:
            out[n] = {"ok": True, "mediaId": found[n]}
        elif n in refused:
            out[n] = {"ok": False, "error": refused[n], "refused": True}
        else:
            out[n] = {"ok": False, "error": f"{n} did not appear in the project within {int(timeout_s)} s"}
    return out


async def _send(project_id: str, files: list[Path], timeout_s: float) -> dict[str, dict]:
    """Hand the staged `files` to Flow in one pick of its file chooser (Flow names each after its file) and wait for each
    one's new media. The caller holds _titles() for every file name. Returns {file name: {ok, mediaId} | {ok: False, error}}."""
    names = [f.name for f in files]
    async with _upload_slots(len(files)):
        try:
            async with backend.upload_lock(project_id):          # hand-overs take turns per project (one chooser per tab)
                before = await live_snapshot(project_id)
                if before is None:
                    before = await live_snapshot(project_id)
                handed_at = time.time()
                r = await backend.upload_files(project_id, files)
        except Exception as err:  # noqa: BLE001 - the browser busy or closed: every file of this pick failed
            return {n: {"ok": False, "error": f"{type(err).__name__}: {str(err)[:160]}"} for n in names}
        out: dict[str, dict] = {u["filename"]: {"ok": False, "error": u.get("error")} for u in r.get("uploads") or [] if u.get("error")}
        handed = [u["filename"] for u in r.get("uploads") or [] if not u.get("error") and u.get("filename") in names]
        for n in names:
            if n not in handed and n not in out:
                out[n] = {"ok": False, "error": r.get("error") or f"{n} was not handed to Flow"}
        if handed:
            out.update(await _await_media(project_id, handed, before, int(r.get("netSeq") or 0), handed_at, timeout_s))
        return out


def _upload_error(why: str | None, project_id: str, sha: str, path: Path) -> dict:
    from app.mcp import errors as E
    err = E.from_text(why or "upload did not complete", context="upload")
    if err["kind"] == "policy" or err["code"] == "UPLOAD_REFUSED":
        ledger.reject_asset(project_id, sha, err, str(path))
    return err


async def _upload_named(project_id: str, path: Path, name: str, sha: str, *, tag: str | None, timeout_s: float,
                        live: dict | None, trust_ledger: bool) -> dict:
    """Upload a picture under the file name `name`, so Flow shows it - and its @ menu finds it - under that name.
    An upload of the same content under the same name is reused while it is still in the project (live listing; a deleted
    one is uploaded again). Without a listing, trust_ledger=True reuses the newest recorded upload, False uploads again.
    The checks run while this call holds the name, so two calls for the same picture upload it once."""
    from app.services.registry import registry
    known = set(named_assets(project_id, sha, name))
    staged = CFG.uploads_dir / "named" / sha[:12] / name          # one folder per content: two versions never overwrite
    async with _titles([name]):
        cands = named_assets(project_id, sha, name)
        fresh = [m for m in cands if m not in known]               # uploaded by another call while this one waited
        if fresh:
            return {"ok": True, "mediaId": fresh[0], "deduped": True, "sha256": sha, "name": name}
        snap = live if live is not None else (await live_snapshot(project_id) if cands else None)
        if cands:
            alive = [m for m in cands if snap is not None and m in snap]
            if alive:
                return {"ok": True, "mediaId": alive[0], "deduped": True, "sha256": sha, "name": name}
            if snap is None and trust_ledger:
                return {"ok": True, "mediaId": cands[0], "deduped": True, "sha256": sha, "name": name, "unverified": True}
        staged.parent.mkdir(parents=True, exist_ok=True)
        if not staged.exists():
            staged.write_bytes(path.read_bytes())
        got = (await _send(project_id, [staged], timeout_s))[name]
    if not got.get("ok"):
        return {"ok": False, "error": _upload_error(got.get("error"), project_id, sha, path)}
    mid = got["mediaId"]
    ledger.remember_asset(project_id, mid, sha256=sha, title=name, path=str(path), kind="upload", tag=tag)
    registry.mark_image_hash(project_id, mid, sha)
    return {"ok": True, "mediaId": mid, "deduped": False, "sha256": sha, "name": name}


def _chunks(todo: list[tuple], size: int) -> list[list[tuple]]:
    """Picks of the file chooser: at most `size` files each, and a file name at most once per pick (two pictures under
    one name go up one after the other, so each gets its own media id)."""
    chunks: list[list[tuple]] = []
    for item in todo:
        name = item[2].lower()
        for ch in chunks:
            if len(ch) < size and all(c[2].lower() != name for c in ch):
                ch.append(item)
                break
        else:
            chunks.append([item])
    return chunks


async def upload_named_many(project_id: str, items: list[tuple[Path, str]], *, tag: str | None = None,
                            timeout_s: float = 600) -> list[dict]:
    """Named uploads (see _upload_named) handed to Flow together - one pick of the file chooser for up to 10 files (and
    at most the user's "uploads at once") - and tracked to completion together (the user, 2026-10-24: "you can upload 10
    images at a time ... keep track of them getting completed"); several picks overlap. Same reuse rules as
    _upload_named. Returns one result per item, in order."""
    from app.mcp import errors as E
    from app.services.registry import registry
    res: list[dict | None] = [None] * len(items)
    todo: list[tuple[int, Path, str, str, Path, set]] = []
    snap = None
    for i, (path, name) in enumerate(items):
        if not path.is_file():
            res[i] = {"ok": False, "error": E.make("input", "FILE_NOT_FOUND", f"No such file: {path}",
                                                   meaning="The file path does not exist on this PC.", next_action="fix_input")}
            continue
        if not re.match(r"^[A-Za-z0-9][A-Za-z0-9_.\-]{0,80}\.(png|jpg|jpeg|webp|gif)$", name, re.I) or ".." in name:
            res[i] = {"ok": False, "error": E.make("input", "BAD_NAME", f"'{name}' is not a plain image file name.",
                                                   meaning="A named upload needs letters, digits, _ - . and an image extension.",
                                                   next_action="fix_input")}
            continue
        sha = sha256_file(path)
        rej = ledger.asset_rejected(project_id, sha)
        if rej:
            res[i] = {"ok": False, "error": E.make("policy", rej.get("code") or "UPLOAD_REFUSED", f"{path.name} was refused by Flow before ({rej.get('at')}).",
                                                   meaning="This exact file was already refused by Flow's upload filters.",
                                                   next_action="change_image", do="Use a different image.", started=False, charged=False)}
            continue
        cands = named_assets(project_id, sha, name)
        if cands:
            if snap is None:
                snap = await live_snapshot(project_id) or {}
            alive = [m for m in cands if m in snap]
            if alive or not snap:
                res[i] = {"ok": True, "mediaId": (alive or cands)[0], "deduped": True, "sha256": sha, "name": name}
                continue
        staged = CFG.uploads_dir / "named" / sha[:12] / name
        staged.parent.mkdir(parents=True, exist_ok=True)
        if not staged.exists():
            staged.write_bytes(path.read_bytes())
        todo.append((i, path, name, sha, staged, set(cands)))

    async def pick(chunk: list[tuple]) -> None:
        async with _titles([c[2] for c in chunk]):
            send = []
            for i, path, name, sha, staged, known in chunk:
                fresh = [m for m in named_assets(project_id, sha, name) if m not in known]
                if fresh:                                  # another call uploaded this very picture meanwhile
                    res[i] = {"ok": True, "mediaId": fresh[0], "deduped": True, "sha256": sha, "name": name}
                else:
                    send.append((i, path, name, sha, staged))
            got = await _send(project_id, [c[4] for c in send], timeout_s) if send else {}
        for i, path, name, sha, staged in send:
            r = got.get(name) or {"ok": False, "error": f"{name} did not appear in the project within {int(timeout_s)} s"}
            if r.get("ok"):
                ledger.remember_asset(project_id, r["mediaId"], sha256=sha, title=name, path=str(path), kind="upload", tag=tag)
                registry.mark_image_hash(project_id, r["mediaId"], sha)
                res[i] = {"ok": True, "mediaId": r["mediaId"], "deduped": False, "sha256": sha, "name": name}
            else:
                res[i] = {"ok": False, "error": _upload_error(r.get("error"), project_id, sha, path)}

    if todo:
        await asyncio.gather(*(pick(ch) for ch in _chunks(todo, max(1, min(10, uploads_at_once())))))
    return res  # type: ignore[return-value]


async def upload_once(project_id: str, path: Path, *, tag: str | None = None, timeout_s: float = 300, name: str | None = None,
                      live: dict | None = None, trust_ledger: bool = True) -> dict:
    """Upload a local image once per project (sha256 dedup against the ledger and
    the registry's image-hash index); returns {ok, mediaId, deduped, sha256} or {ok:False, error}.
    name='Tavio_Bottle.jpg': a named upload (_upload_named) - live / trust_ledger are for it only.
    An unnamed upload goes up as ref_<sha12>.<ext>: a name only this content has."""
    from app.mcp import errors as E
    from app.services.registry import registry
    if not path.is_file():
        return {"ok": False, "error": E.make("input", "FILE_NOT_FOUND", f"No such file: {path}",
                                             meaning="The file path does not exist on this PC.", next_action="fix_input")}
    if name is not None and (not re.match(r"^[A-Za-z0-9][A-Za-z0-9_.\-]{0,80}\.(png|jpg|jpeg|webp|gif)$", name, re.I) or ".." in name):
        return {"ok": False, "error": E.make("input", "BAD_NAME", f"'{name}' is not a plain image file name.",
                                             meaning="A named upload needs letters, digits, _ - . and an image extension.", next_action="fix_input")}
    sha = sha256_file(path)
    rej = ledger.asset_rejected(project_id, sha)
    if rej:
        return {"ok": False, "error": E.make("policy", rej.get("code") or "UPLOAD_REFUSED", f"{path.name} was refused by Flow before ({rej.get('at')}).",
                                             meaning="This exact file was already refused by Flow's upload filters.",
                                             next_action="change_image", do="Use a different image.", started=False, charged=False)}
    if name is not None:
        return await _upload_named(project_id, path, name, sha, tag=tag, timeout_s=timeout_s, live=live, trust_ledger=trust_ledger)
    known = _sha_assets(project_id, sha)
    existing = ledger.asset_by_sha(project_id, sha) or registry.find_by_hash(project_id, sha)
    if existing:
        live_ids = await _live_media_ids(project_id)
        if existing.lower() in live_ids or not live_ids:
            return {"ok": True, "mediaId": existing.lower(), "deduped": True, "sha256": sha}
        registry.forget_image_hash(project_id, existing)
    ext = path.suffix.lower() if path.suffix.lower() in (".png", ".jpg", ".jpeg", ".webp", ".gif", ".mp4", ".mov", ".webm") else ".png"
    staged = CFG.uploads_dir / f"ref_{sha[:12]}{ext}"
    CFG.uploads_dir.mkdir(parents=True, exist_ok=True)
    if not staged.exists():
        staged.write_bytes(path.read_bytes())
    async with _titles([staged.name]):
        fresh = _sha_assets(project_id, sha) - known
        if fresh:                                          # uploaded by another call while this one waited
            return {"ok": True, "mediaId": sorted(fresh)[0], "deduped": True, "sha256": sha}
        got = (await _send(project_id, [staged], timeout_s))[staged.name]
    if not got.get("ok"):
        return {"ok": False, "error": _upload_error(got.get("error"), project_id, sha, path)}
    mid = got["mediaId"]
    ledger.remember_asset(project_id, mid, sha256=sha, title=staged.name, path=str(path), kind="upload", tag=tag)
    registry.mark_image_hash(project_id, mid, sha)
    return {"ok": True, "mediaId": mid, "deduped": False, "sha256": sha}


async def upscale_as_media(project_id: str, media_id: str, *, timeout_s: float = 600) -> dict:
    """The 4K upscale of a media as a project media the reference picker can SELECT: always the uploaded 4K file
    (sha256-deduplicated, so a repeat costs nothing), never Flow's own upscale copy. Flow keeps an "upscaleOf" copy
    in the project, but its media picker does not list it (live, 2026-10-10: `No picker entry matched <upscaledMediaId>`
    -> REFERENCES_REJECTED), so handing that id to a start frame fails. Order: a 4K file recorded earlier -> a 4K job
    already running for this media (flow_download as_frame still in flight) -> a fresh upscale; then the upload."""
    import asyncio
    from app.mcp import errors as E
    mid = media_id.lower()
    # 1. a 4K file recorded earlier (flow_download 4k / an earlier @4k) -> upload it (sha dedup inside)
    for a in list(ledger.project(project_id)["assets"].values()):
        if a.get("kind") == "4k" and (a.get("sourceMediaId") or "").lower() == mid and a.get("path") and Path(a["path"]).exists():
            up = await upload_once(project_id, Path(a["path"]))
            if up.get("ok"):
                return {**up, "via": "recorded 4K file", "path": a["path"]}
    # 2. a 4K job for this media already running (or done) -> wait for it instead of asking Flow for a second upscale
    found = backend.find_download_item(project_id, mid, "4k")
    if found:
        batch_id, via = found[0], "4K job already running + upload"
    else:
        batch_id, via = backend.start_download_jobs(project_id, [mid], "4k", 1, False).batchId, "fresh upscale + upload"
    # 3. wait for the item, then UPLOAD the file (the picker selects uploads)
    deadline = asyncio.get_event_loop().time() + timeout_s
    item = None
    while asyncio.get_event_loop().time() < deadline:
        b = backend.download_batch(batch_id)
        item = next((i for i in (b or {}).get("items") or [] if (i.get("mediaId") or "").lower() == mid), None)
        if item and item.get("status") in ("done", "failed"):
            break
        await asyncio.sleep(2)
    if not item or item.get("status") != "done" or not item.get("path"):
        err = E.from_text((item or {}).get("error") or "4K upscale did not finish", context="download",
                          flow_error=(item or {}).get("flowError"), shot=((item or {}).get("screenshot") or {}).get("url"))
        return {"ok": False, "error": err}
    ledger.remember_asset(project_id, item.get("upscaledMediaId") or f"file:{item['path']}", sha256=None, title=item.get("filename"),
                          path=item["path"], kind="4k", sourceMediaId=mid)
    up = await upload_once(project_id, Path(item["path"]))
    extra = {"via": via, "path": item["path"], "upscaled_media8": (item.get("upscaledMediaId") or "")[:8] or None}
    return {**up, **extra} if up.get("ok") else up


async def resolve(project_id: str, ref: str, *, want_upscale_copy: bool = True) -> dict:
    """-> {ok, mediaId, via} or {ok:False, error}"""
    from app.mcp import errors as E
    _current_project_for_tags[0] = project_id
    try:
        p = parse_ref(ref)
    except RefError as e:
        return {"ok": False, "error": E.make("input", "BAD_REFERENCE", str(e), meaning="The reference could not be read.",
                                             next_action="fix_input", do="Use a tag, tag#n, tag@4k, a media id/prefix or an absolute file path.")}
    try:
        if p["kind"] == "file":
            return await upload_once(project_id, Path(p["path"]))
        if p["kind"] == "media":
            mid = await resolve_media_prefix(project_id, p["id"])
            return {"ok": True, "mediaId": mid, "via": "media id"}
        shot = ledger.shot(project_id, p["tag"])
        if not shot:
            # maybe a media prefix that looked like a tag
            if HEX_PREFIX_RE.match(p["tag"]):
                mid = await resolve_media_prefix(project_id, p["tag"])
                return {"ok": True, "mediaId": mid, "via": "media id"}
            raise RefError(f"No shot tagged '{p['tag']}' in this project.",
                           [{"tag": t} for t in list(ledger.project(project_id)["shots"])[:10]])
        if p["n"]:
            outs = ledger.outputs_of(project_id, p["tag"])
            if p["n"] > len(outs):
                raise RefError(f"Shot '{p['tag']}' has {len(outs)} finished output(s), not #{p['n']}.")
            base = outs[p["n"] - 1]
        else:
            base = ledger.best_output(project_id, p["tag"])
            if not base:
                raise RefError(f"Shot '{p['tag']}' has no finished output yet - flow_wait for it first.")
        if p["upscale"]:
            return await upscale_as_media(project_id, base["mediaId"])
        return {"ok": True, "mediaId": base["mediaId"].lower(), "via": f"{p['tag']}#{base.get('attempt', '')}"}
    except RefError as e:
        return {"ok": False, "error": E.make("input", "REF_NOT_FOUND", str(e), meaning="The reference does not resolve to a media of this project.",
                                             next_action="fix_input", do="Check flow_recall(what='media') or the tag's outputs.") | ({"candidates": e.candidates} if e.candidates else {})}
