"""Stable media identity, read from Google Flow's OWN data traffic.

Flow's Angular grid (rewrite of 2026-09) shows a VIDEO tile only as a signed CDN
thumbnail, /asb/<token>, and that token is re-signed on every page load. The
clip's real id -- the UUID that media.getMediaUrlRedirect downloads, that the
/edit/<id> route uses, that survives reloads -- appears nowhere in the DOM.
(Image tiles still carry it as img[data-media-id].)

It does appear in the project data Flow fetches over /_/.../data/batchexecute
(rpc "Zzl0ze" and friends): one record per media item, shaped

    [mediaId, projectId, editId, status, null,
     [[createdSec, nanos], prompt, null, null, null, thumbnailUrl,
      [ ... generation params: model key, [null, slot, referenceMediaId] ... ]],
     ...]

A context-wide response listener (attached at browser launch, so it covers the
generation tab, the scan tab and any page Flow opens itself) feeds every such
record into STORE. Scanners then translate what they can SEE (the token) into
what Flow actually calls the clip (the UUID): identity becomes stable across
sessions and videos download by URL again instead of through the menu.

Verified live 2026-09-05 on a 132-row project: rec[0] == img[data-media-id]
for every image tile, and rec[0] of a video tile downloads as video/mp4.

Since 2026-09-06 the records also carry SIGNED full-media URLs
(https://flow-content.google/<kind>/<uuid>?Expires=…&Signature=…), which are the
only way left to fetch bytes by URL: media.getMediaUrlRedirect answers 401. Every
such URL in every payload is indexed by its media UUID (signed_urls / signed_url()),
and thumb_url() rebuilds Flow's own thumbnail URL from the record's token.
"""
from __future__ import annotations

import asyncio
import json
import random
import re
import threading
import time
from collections import deque
from datetime import datetime, timezone

from app.logger import LOG

UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$", re.I)
ASB_RE = re.compile(r"/asb/([A-Za-z0-9_\-]+)")
MODEL_RE = re.compile(r"^[a-z0-9]+(?:_[a-z0-9]+)+$")
VIDEO_MODEL_RE = re.compile(r"(^|_)(i2v|t2v|r2v|v2v|veo)(_|$)")

# Signed full-media URLs Flow's records carry since 2026-09-06 (fetchable
# without cookies until `Expires`). Path: /<kind>/<media uuid>?Expires=…
SIGNED_URL_RE = re.compile(
    r"^https://flow-content\.google/([a-z]+)/"
    r"([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\?", re.I)
EXPIRES_RE = re.compile(r"[?&]Expires=(\d+)")
THUMB_URL_BASE = "https://flow.google.com/asb/"


def is_uuid(v) -> bool:
    return isinstance(v, str) and bool(UUID_RE.match(v))


def _leaves(x):
    if isinstance(x, list):
        for v in x:
            yield from _leaves(v)
    else:
        yield x


def _envelopes(body: str):
    """Yield (rpcId, payloadJsonString) for every wrb.fr envelope in a
    batchexecute response body ( )]}' prefix, length-prefixed chunks )."""
    dec = json.JSONDecoder()
    i = 0
    while True:
        j = body.find('[["wrb.fr"', i)
        if j < 0:
            return
        try:
            obj, end = dec.raw_decode(body[j:])
        except Exception:
            i = j + 10
            continue
        for item in obj:
            if isinstance(item, list) and len(item) > 2 and item[0] == "wrb.fr" and isinstance(item[2], str):
                yield item[1], item[2]
        i = j + end


def _envelope_items(body: str):
    """Every wrb.fr item of a batchexecute body, successful or not:
    ["wrb.fr", rpcId, payloadString|None, null, null, errorStatus|None, ...]."""
    dec = json.JSONDecoder()
    i = 0
    while True:
        j = body.find('[["wrb.fr"', i)
        if j < 0:
            return
        try:
            obj, end = dec.raw_decode(body[j:])
        except Exception:
            i = j + 10
            continue
        for item in obj:
            if isinstance(item, list) and len(item) > 1 and item[0] == "wrb.fr":
                yield item
        i = j + end


def whole_answer(body: str | None) -> bool:
    """Does `body` hold at least one complete wrb.fr envelope? A request Chrome reported canceled can still carry its
    whole answer (Flow's page read it and let go, 2026-10-29); a cut-off one never parses."""
    return bool(body) and next(_envelope_items(body), None) is not None


# Flow's media generation status (record meta[8][0]). The mapping is Flow's
# own (its bundle: 6 "scheduled", 1/2 "pending", 3 "success", 4/7 "failed",
# 5 "canceled"); 6 is what a fresh submission reports, 3 a finished one.
STATUS_QUEUED, STATUS_ACTIVE, STATUS_DONE = 6, 2, 3
_STATE_BY_CODE = {6: "queued", 1: "generating", 2: "generating", 3: "complete",
                  4: "failed", 7: "failed", 5: "canceled"}
TERMINAL_STATES = {"complete", "failed", "canceled"}


def media_state(status_code) -> str | None:
    """Flow's status code -> queued | generating | complete | failed | canceled."""
    if status_code is None:
        return None
    return _STATE_BY_CODE.get(status_code, "generating")


def batch_errors(body: str | None, http_status: int = 200) -> list[dict]:
    """Every error in a batchexecute response, with Flow's own message:
      * an error envelope (the RPC itself was refused: quota, throttling, a
        prompt blocked before generation started);
      * a media record carrying a PUBLIC_ERROR_* name (a generation that failed
        while rendering) - reported with that media's ids."""
    from app.services.flow_errors import describe, names_in
    out: list[dict] = []
    if not body:
        return out
    for item in _envelope_items(body):
        rpc = item[1] if len(item) > 1 else None
        payload = item[2] if len(item) > 2 else None
        err_status = item[5] if len(item) > 5 else None
        if payload is None and err_status is not None:
            raw = json.dumps(err_status)
            names = names_in(raw)
            d = describe(names[0]) if names else None
            nums = [v for v in _leaves(err_status) if isinstance(v, int) and not isinstance(v, bool)]
            out.append({
                "rpc": rpc, "code": d["code"] if d else None, "name": d["name"] if d else None,
                "message": d["message"] if d else f"Google Flow refused the request (RPC status {nums[0] if nums else '?'}).",
                "rawMessage": raw[:500], "httpCode": http_status, "status": nums[0] if nums else None,
                "context": {},
            })
            continue
        if isinstance(payload, str) and "PUBLIC_ERROR" in payload:
            try:
                obj = json.loads(payload)
            except Exception:
                obj = None
            recs: list = []
            if obj is not None:
                _walk_records(obj, recs)
            hit = False
            for r in recs:
                names = names_in(json.dumps(r))
                if not names:
                    continue
                hit = True
                parsed = parse_record(r) or {}
                kind = "video" if parsed.get("isVideo") else ("image" if parsed else None)
                d = describe(names[0], kind)
                out.append({
                    "rpc": rpc, "code": d["code"], "name": d["name"], "message": d["message"],
                    "rawMessage": names[0], "httpCode": http_status, "status": parsed.get("statusCode"),
                    "context": {"mediaId": r[0].lower(), "projectId": r[1].lower(), "workflowId": r[2].lower(),
                                "prompt": parsed.get("prompt")},
                })
            if not hit:
                for name in names_in(payload):
                    d = describe(name)
                    out.append({"rpc": rpc, "code": d["code"], "name": d["name"], "message": d["message"],
                                "rawMessage": name, "httpCode": http_status, "status": None, "context": {}})
    if not out and http_status >= 400:
        out.append({"rpc": None, "code": None, "name": None, "message": f"Google Flow answered HTTP {http_status}.",
                    "rawMessage": body[:300], "httpCode": http_status, "status": None, "context": {}})
    return out


def parse_submit(body: str | None) -> dict:
    """What Flow says right after a generation was submitted: the new media
    ids (one per requested output), their workflow ids and the credit balance.

    Video submissions answer with in-flight media records; image submissions
    (BatchGenerateImages) answer with the finished images themselves. Both
    carry workflow entries that name each output's media id."""
    out = {"mediaIds": [], "workflowIds": [], "credits": None, "images": 0}
    if not body:
        return out

    def add(mid: str | None, wid: str | None) -> None:
        if mid and mid.lower() not in out["mediaIds"]:
            out["mediaIds"].append(mid.lower())
        if wid and wid.lower() not in out["workflowIds"]:
            out["workflowIds"].append(wid.lower())

    for item in _envelope_items(body):
        payload = item[2] if len(item) > 2 else None
        if not isinstance(payload, str):
            continue
        try:
            obj = json.loads(payload)
        except Exception:
            continue
        if isinstance(obj, list) and len(obj) > 1 and isinstance(obj[1], int) and not isinstance(obj[1], bool):
            out["credits"] = obj[1]
        recs: list = []
        _walk_records(obj, recs)
        for r in recs:
            add(r[0], r[2])
        imgs = image_records(obj)
        out["images"] += len(imgs)
        for r in imgs:
            add(r["mediaId"], r["editId"])
        wfs: list = []
        _walk_workflows(obj, wfs)
        for w in wfs:
            add(w[3][4], w[0])
    return out


def _walk_workflows(x, out: list) -> None:
    """Workflow entries: [workflowId, null, null, [title, [sec, nanos], null,
    null, mediaId, clientId, [sec, nanos]], projectId]."""
    if isinstance(x, list):
        if (len(x) >= 5 and is_uuid(x[0]) and x[1] is None and isinstance(x[3], list) and len(x[3]) > 4
                and is_uuid(x[3][4]) and is_uuid(x[4])):
            out.append(x)
        for v in x:
            _walk_workflows(v, out)


def _walk_images(x, out: list) -> None:
    """Finished images in an image-generation answer:
    [mediaId, null, workflowId, null, null, null, [[... prompt, signed url ...]], null, [width, height]]."""
    if isinstance(x, list):
        if len(x) >= 7 and is_uuid(x[0]) and x[1] is None and is_uuid(x[2]) and isinstance(x[6], list):
            out.append(x)
        for v in x:
            _walk_images(v, out)


def image_records(obj) -> list[dict]:
    """Records (same shape as parse_record's) for the finished images of an
    image-generation answer; the project id comes from the workflow entries."""
    wfs: list = []
    _walk_workflows(obj, wfs)
    by_media = {w[3][4].lower(): w for w in wfs}
    imgs: list = []
    _walk_images(obj, imgs)
    out = []
    for it in imgs:
        mid = it[0].lower()
        w = by_media.get(mid)
        if not w:
            continue
        info = w[3]
        meta = it[6][0] if it[6] and isinstance(it[6][0], list) else []
        prompt = meta[7] if len(meta) > 7 and isinstance(meta[7], str) else None
        ts = info[1] if len(info) > 1 and isinstance(info[1], list) and info[1] else None
        sec = ts[0] if ts and isinstance(ts[0], int) else None
        nanos = ts[1] if ts and len(ts) > 1 and isinstance(ts[1], int) else 0
        dims = it[6][2] if len(it[6]) > 2 and isinstance(it[6][2], list) else None
        out.append({
            "mediaId": mid, "projectId": w[4].lower(), "editId": it[2].lower(), "status": None,
            "createdAt": _iso(sec, nanos) if sec else None, "createdSec": sec, "prompt": prompt,
            "sourceMediaId": None, "thumbToken": None, "modelKey": None, "referenceMediaIds": [],
            "isVideo": False, "isUpload": False, "statusCode": STATUS_DONE, "state": "complete",
            "errorName": None, "errorReasons": [], "title": info[0] if isinstance(info[0], str) else None,
            "dimensions": dims, "seenAt": time.time(),
        })
    return out


def _walk_records(x, out: list) -> None:
    if isinstance(x, list):
        if len(x) >= 3 and is_uuid(x[0]) and is_uuid(x[1]) and is_uuid(x[2]):
            out.append(x)
        for v in x:
            _walk_records(v, out)


def parse_record(rec: list) -> dict | None:
    """Turn one raw media record into a flat dict. Returns None for triples that
    are not media (no thumbnail and no creation time)."""
    meta = rec[5] if len(rec) > 5 and isinstance(rec[5], list) else []
    created_sec = None
    nanos = 0
    if meta and isinstance(meta[0], list) and meta[0] and isinstance(meta[0][0], int):
        created_sec = meta[0][0]
        if len(meta[0]) > 1 and isinstance(meta[0][1], int):
            nanos = meta[0][1]
    prompt = meta[1] if len(meta) > 1 and isinstance(meta[1], str) else None
    thumb = None
    for s in _leaves(meta):
        if isinstance(s, str):
            m = ASB_RE.search(s)
            if m:
                thumb = m.group(1)
                break
    if not thumb and created_sec is None:
        return None
    model = next((s for s in _leaves(rec) if isinstance(s, str) and not is_uuid(s) and MODEL_RE.match(s)), None)
    refs: list[dict] = []
    params = meta[6] if len(meta) > 6 else None

    def find_refs(x):
        if isinstance(x, list):
            # [null, slot, mediaId(, options)] - slot 1 start frame, 2 end frame, else reference
            if 3 <= len(x) <= 4 and x[0] is None and isinstance(x[1], int) and is_uuid(x[2]):
                refs.append({"slot": x[1], "mediaId": x[2].lower()})
            for v in x:
                find_refs(v)

    find_refs(params)
    # An upscaled copy (Flow's UpsampleImage): [null, null, null, [[[null, null, <source media id>]]], 1]
    upscale_of = None
    try:
        if (isinstance(params, list) and len(params) > 4 and params[:3] == [None, None, None]
                and params[4] == 1 and params[3][0][0][:2] == [None, None] and is_uuid(params[3][0][0][2])):
            upscale_of = params[3][0][0][2].lower()
    except (IndexError, TypeError):
        upscale_of = None
    status_code = None
    error_reasons: list[str] = []
    if len(meta) > 8 and isinstance(meta[8], list) and meta[8] and isinstance(meta[8][0], int):
        status_code = meta[8][0]
        # A failed record: [4, [<n>, "PUBLIC_ERROR_..."], ["PROMINENT_PERSON", ...]]
        if len(meta[8]) > 2 and isinstance(meta[8][2], list):
            error_reasons = [r for r in meta[8][2] if isinstance(r, str)]
    error_name = None
    for s_ in _leaves(rec):
        if isinstance(s_, str) and s_.startswith("PUBLIC_ERROR_"):
            error_name = s_
            break
    # An uploaded file: no generation parameters, and rec[6] describes the file
    # itself: [null, [null, null, null, thumbUrl, 0, null, "image/jpeg"], [w, h]].
    upload_mime = None
    dims = None
    extra = rec[6] if len(rec) > 6 and isinstance(rec[6], list) else None
    if extra and extra[0] is None and len(extra) > 1 and isinstance(extra[1], list):
        upload_mime = next((v for v in extra[1] if isinstance(v, str) and v.startswith(("image/", "video/"))), None)
    if extra and len(extra) > 2 and isinstance(extra[2], list) and len(extra[2]) == 2 \
            and all(isinstance(v, int) for v in extra[2]):
        dims = extra[2]
    is_upload = rec[3] == "CAI" or (prompt is not None and is_uuid(prompt)) or bool(upload_mime and not model)
    if prompt is None and not is_upload:
        # Image generations keep the prompt in their parameters, not in meta[1].
        prompt = next((v for v in _leaves(params) if isinstance(v, str) and v.strip() and not is_uuid(v)
                       and not MODEL_RE.match(v)), None)
    created_iso = None
    if created_sec is not None:
        created_iso = datetime.fromtimestamp(created_sec + nanos / 1e9, tz=timezone.utc) \
            .isoformat(timespec="milliseconds").replace("+00:00", "Z")
    return {
        "mediaId": rec[0].lower(),
        "projectId": rec[1].lower(),
        "editId": rec[2].lower(),
        "status": rec[3] if isinstance(rec[3], str) else None,
        "createdAt": created_iso,
        "createdSec": created_sec,
        "prompt": None if (is_upload and prompt and is_uuid(prompt)) else prompt,
        "sourceMediaId": prompt.lower() if (is_upload and prompt and is_uuid(prompt)) else None,
        "thumbToken": thumb,
        "modelKey": model,
        "referenceMediaIds": refs,
        "isVideo": bool(model and VIDEO_MODEL_RE.search(model)) or bool(upload_mime and upload_mime.startswith("video/")),
        "isUpload": bool(is_upload),
        "upscaleOf": upscale_of,
        "mimeType": upload_mime,
        "dimensions": dims,
        "statusCode": status_code,
        "state": media_state(status_code),
        "errorName": error_name,
        "errorReasons": error_reasons,
        "seenAt": time.time(),
    }


def _iso(sec, nanos: int = 0) -> str | None:
    if not isinstance(sec, (int, float)) or isinstance(sec, bool):
        return None
    try:
        return datetime.fromtimestamp(sec + (nanos or 0) / 1e9, tz=timezone.utc) \
            .isoformat(timespec="milliseconds").replace("+00:00", "Z")
    except (OverflowError, OSError, ValueError):
        return None


EMAIL_RE = re.compile(r"^[^@\s]+@[^@\s]+\.[a-z]{2,}$", re.I)


def parse_me(payload) -> dict | None:
    """The signed-in Google account from Flow's "me" people record:
    [[["me", 1, [gaiaId, meta, names, photos, ..., emails, ...]]]].
    The record is searched rather than indexed, so a reshuffle of the
    optional blocks does not break it."""
    try:
        rec = payload[0][0]
    except (TypeError, IndexError, KeyError):
        return None
    if not (isinstance(rec, list) and len(rec) >= 3 and rec[0] == "me" and isinstance(rec[2], list)):
        return None
    person = rec[2]
    gaia = person[0] if person and isinstance(person[0], str) and person[0].isdigit() else None
    name = email = avatar = None
    for block in person[1:]:
        if not isinstance(block, list):
            continue
        for item in block:
            if not (isinstance(item, list) and len(item) > 1 and isinstance(item[1], str)):
                continue
            v = item[1]
            if email is None and EMAIL_RE.match(v):
                email = v
            elif avatar is None and v.startswith("https://") and "googleusercontent.com" in v:
                avatar = v
            elif name is None and not v.startswith("http") and "@" not in v and 0 < len(v) < 120:
                name = v
    if not gaia and not email:
        return None
    return {"gaiaId": gaia, "email": email, "name": name, "avatar": avatar}


def parse_credits(payload) -> dict | None:
    """Flow's credit balance: [credits, tierCode, ?, ?, null, credits, [renewSec, nanos]]."""
    if not (isinstance(payload, list) and len(payload) >= 6 and isinstance(payload[0], int)
            and not isinstance(payload[0], bool)):
        return None
    last = payload[-1]
    if not (isinstance(last, list) and len(last) >= 1 and isinstance(last[0], int)
            and not isinstance(last[0], bool)):
        return None
    return {
        "credits": payload[0],
        "tierCode": payload[1] if isinstance(payload[1], int) else None,
        "renewsAt": _iso(last[0], last[1] if len(last) > 1 and isinstance(last[1], int) else 0),
        "raw": payload,
    }


def parse_project_page(payload) -> dict | None:
    """One page of Flow's project list, most recently modified first:
    [[[projectId, [title, null, [updatedSec, nanos], coverUrl?, coverMediaId?]], ...], nextToken, ...]."""
    if not (isinstance(payload, list) and payload and isinstance(payload[0], list)):
        return None
    rows = payload[0]
    if not rows:
        return None
    out = []
    for r in rows:
        if not (isinstance(r, list) and len(r) >= 2 and is_uuid(r[0]) and isinstance(r[1], list)
                and r[1] and isinstance(r[1][0], (str, type(None)))):
            return None
        info = r[1]
        ts = info[2] if len(info) > 2 and isinstance(info[2], list) and info[2] else None
        sec = ts[0] if ts and isinstance(ts[0], int) else None
        if sec is None:
            return None   # every project row carries its update time; anything else is not this payload
        nanos = ts[1] if len(ts) > 1 and isinstance(ts[1], int) else 0
        cover = info[3] if len(info) > 3 and isinstance(info[3], str) else None
        cover_mid = info[4] if len(info) > 4 and is_uuid(info[4]) else None
        out.append({
            "projectId": r[0].lower(),
            "name": info[0],
            "updatedSec": sec,
            "updatedAt": _iso(sec, nanos),
            "coverUrl": cover,
            "coverMediaId": cover_mid.lower() if cover_mid else None,
        })
    token = payload[1] if len(payload) > 1 and isinstance(payload[1], str) and payload[1] else None
    return {"projects": out, "nextToken": token}


class FlowRpcStore:
    """Everything Flow has told us about media, keyed three ways."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.by_project: dict[str, dict[str, dict]] = {}   # projectId -> mediaId -> record
        self.token_index: dict[str, str] = {}              # thumb token -> mediaId
        self.tokens_by_media: dict[str, list[str]] = {}    # mediaId -> its thumb tokens, newest first
        # (Flow signs thumbnail tokens per request: the generation tab, the scan
        # tab and the API's own reads each see different tokens for one media.)
        self.edit_index: dict[str, str] = {}               # editId -> mediaId
        self.signed_urls: dict[str, dict] = {}          # mediaId -> {url, kind, expires, seenAt}
        self.signed_by_kind: dict[tuple, dict] = {}     # (mediaId, "image"|"video") -> same
        self.titles: dict[str, str] = {}                # mediaId -> Flow's name for it (workflow title)
        self.stats = {"responses": 0, "records": 0, "signedUrls": 0, "lastIngestAt": None}
        # Who is signed in, their credits, and the project-list pages Flow sent.
        self.account: dict | None = None                # {gaiaId, email, name, avatar, seenAt}
        self.credits: dict | None = None                # {credits, tierCode, renewsAt, raw, seenAt}
        self.project_pages: deque = deque(maxlen=300)   # {seq, seenAt, projects, nextToken}
        self.project_page_seq = 0
        self.projects_seen: dict[str, dict] = {}        # projectId -> latest list row
        self._events: list[tuple[str, dict]] = []       # drained by the async ingest wrapper

    # ---------- ingest ----------
    def ingest_body(self, body: str) -> int:
        if '"wrb.fr"' not in body:
            return 0
        found: list[list] = []
        parsed: list = []
        ready: list[dict] = []
        for rpc, payload in _envelopes(body):
            try:
                obj = json.loads(payload)
            except Exception:
                continue
            if self._ingest_meta(obj):
                continue
            # Submit and status answers carry the credit balance: [null, credits, [...]].
            if rpc in BALANCE_RPCS and isinstance(obj, list) and len(obj) > 1 \
                    and isinstance(obj[1], int) and not isinstance(obj[1], bool):
                self.set_credits(obj[1])
            if "-" not in payload:
                continue
            parsed.append(obj)
            _walk_records(obj, found)
            ready.extend(image_records(obj))
            wfs: list = []
            _walk_workflows(obj, wfs)
            for w in wfs:
                try:
                    if isinstance(w[3][0], str) and isinstance(w[3][4], str):
                        self.titles[w[3][4].lower()] = w[3][0]
                except (IndexError, TypeError):
                    pass
        new = 0
        with self._lock:
            self.stats["responses"] += 1
            for raw in found + ready:
                rec = parse_record(raw) if isinstance(raw, list) else raw
                if not rec:
                    continue
                tok = rec.get("thumbToken")          # this reading's token (before the merge)
                proj = self.by_project.setdefault(rec["projectId"], {})
                prev = proj.get(rec["mediaId"])
                prev_code = prev.get("statusCode") if prev else None
                if prev is None:
                    proj[rec["mediaId"]] = rec
                    new += 1
                else:
                    # keep the fullest reading (a status always takes the newest)
                    for k, v in rec.items():
                        if v not in (None, [], "") or k not in prev:
                            prev[k] = v
                    rec = prev
                code = rec.get("statusCode")
                fresh = bool(rec.get("createdSec")) and time.time() - rec["createdSec"] < 600
                if code is not None and not rec.get("isUpload") and (
                        (prev is None and (rec.get("state") not in TERMINAL_STATES or fresh))
                        or (prev is not None and code != prev_code)):
                    self._events.append(("media", dict(rec)))
                if tok:
                    self.token_index[tok] = rec["mediaId"]
                    lst = self.tokens_by_media.setdefault(rec["mediaId"], [])
                    if tok in lst:
                        lst.remove(tok)
                    lst.insert(0, tok)
                    del lst[8:]
                self.edit_index[rec["editId"]] = rec["mediaId"]
            for obj in parsed:
                self._index_signed_urls(obj)
            self.stats["records"] = sum(len(p) for p in self.by_project.values())
            self.stats["signedUrls"] = len(self.signed_urls)
            self.stats["lastIngestAt"] = time.time()
        return new

    def _ingest_meta(self, obj) -> bool:
        """Account / credits / project-list payloads. True when `obj` was one."""
        now = time.time()
        me = parse_me(obj)
        if me:
            with self._lock:
                prev = self.account
                self.account = {**me, "seenAt": now}
                if not prev or prev.get("gaiaId") != me.get("gaiaId") or prev.get("email") != me.get("email"):
                    self._events.append(("account", dict(self.account)))
            return True
        cr = parse_credits(obj)
        if cr:
            with self._lock:
                prev = self.credits
                self.credits = {**cr, "seenAt": now}
                if not prev or prev.get("credits") != cr.get("credits"):
                    self._events.append(("credits", dict(self.credits)))
            return True
        page = parse_project_page(obj)
        if page:
            with self._lock:
                self.project_page_seq += 1
                entry = {**page, "seq": self.project_page_seq, "seenAt": now}
                self.project_pages.append(entry)
                for p in page["projects"]:
                    self.projects_seen[p["projectId"]] = {**p, "seenAt": now}
                self._events.append(("projects", {"seq": entry["seq"], "count": len(page["projects"]),
                                                  "more": bool(page["nextToken"])}))
            return True
        return False

    def set_credits(self, credits: int) -> None:
        """A balance read from a submit/status answer (no tier/renewal info)."""
        with self._lock:
            prev = self.credits or {}
            if prev.get("credits") == credits:
                prev["seenAt"] = time.time()
                return
            self.credits = {**prev, "credits": credits, "seenAt": time.time()}
            self._events.append(("credits", dict(self.credits)))

    def records(self, media_ids) -> dict[str, dict]:
        """mediaId -> a copy of its record, for every id Flow has told us about."""
        out: dict[str, dict] = {}
        want = {m.lower() for m in media_ids if m}
        with self._lock:
            for proj in self.by_project.values():
                for mid in want & proj.keys():
                    out[mid] = dict(proj[mid])
        return out

    def drain_events(self) -> list[tuple[str, dict]]:
        with self._lock:
            ev, self._events = self._events, []
        return ev

    def project_pages_since(self, seq: int) -> list[dict]:
        """Every project-list page Flow sent after page `seq`, oldest first."""
        with self._lock:
            return [dict(p) for p in self.project_pages if p["seq"] > seq]

    def _index_signed_urls(self, obj) -> int:
        """Remember every signed flow-content.google URL in a parsed payload,
        keyed by the media UUID in its path. Newest expiry wins. Caller holds
        self._lock."""
        new = 0
        for s in _leaves(obj):
            if not isinstance(s, str) or not s.startswith("https://flow-content.google/"):
                continue
            m = SIGNED_URL_RE.match(s)
            if not m:
                continue
            em = EXPIRES_RE.search(s)
            expires = int(em.group(1)) if em else None
            mid = m.group(2).lower()
            kind = m.group(1).lower()
            entry = {"url": s, "kind": kind, "expires": expires, "seenAt": time.time()}
            prev = self.signed_urls.get(mid)
            if prev is None:
                new += 1
            if prev is None or (expires or 0) >= (prev.get("expires") or 0):
                self.signed_urls[mid] = entry
            pk = self.signed_by_kind.get((mid, kind))
            if pk is None or (expires or 0) >= (pk.get("expires") or 0):
                self.signed_by_kind[(mid, kind)] = entry
        return new

    # ---------- lookups ----------
    def count(self, project_id: str | None) -> int:
        with self._lock:
            return len(self.by_project.get((project_id or "").lower(), {}))

    def record(self, project_id: str | None, media_id: str | None) -> dict | None:
        if not media_id:
            return None
        with self._lock:
            if project_id:
                r = self.by_project.get(project_id.lower(), {}).get(media_id.lower())
                if r:
                    return r
            for proj in self.by_project.values():
                r = proj.get(media_id.lower())
                if r:
                    return r
        return None

    def project_records(self, project_id: str | None) -> list[dict]:
        """A copy of every record Flow's data feed holds for this project."""
        with self._lock:
            return [dict(r) for r in self.by_project.get((project_id or "").lower(), {}).values()]

    def media_ids(self, project_id: str | None) -> list[str]:
        """Every media id Flow's data feed knows for this project (under the
        lock) — lets callers report a count without reaching into by_project."""
        with self._lock:
            return list(self.by_project.get((project_id or "").lower(), {}).keys())

    def media_id_for_token(self, token: str | None) -> str | None:
        if not token:
            return None
        with self._lock:
            return self.token_index.get(token)

    def title_for(self, media_id: str | None) -> str | None:
        """Flow's name for a media item (an upload's file name, a generation's
        short caption) - what its pickers and "@" menu list it by."""
        if not media_id:
            return None
        with self._lock:
            return self.titles.get(media_id.lower())

    def token_for(self, media_id: str | None) -> str | None:
        rec = self.record(None, media_id)
        return rec.get("thumbToken") if rec else None

    def locators_for(self, media_id: str | None) -> list[str]:
        """Everything a tile of this media can be recognised by on a Flow page:
        the media id (images carry it, signed image URLs contain it) and every
        thumbnail token seen for it (videos on the grid show only a token, and
        each page load signs new ones)."""
        if not media_id:
            return []
        mid = media_id.lower()
        with self._lock:
            toks = list(self.tokens_by_media.get(mid, []))
        return [mid] + toks if is_uuid(mid) else [media_id] + toks

    def signed_url(self, media_id: str | None, min_ttl_s: int = 30, kind: str | None = None) -> dict | None:
        """The freshest signed full-media URL Flow has shown us for a media id
        (a copy), or None when we have none or it expires within `min_ttl_s`.
        `kind="image"` asks for the picture (a video's poster frame);
        `kind="video"` for the clip itself."""
        if not media_id:
            return None
        with self._lock:
            rec = (self.signed_by_kind.get((media_id.lower(), kind)) if kind
                   else self.signed_urls.get(media_id.lower()))
        if not rec:
            return None
        exp = rec.get("expires")
        if exp is not None and exp - time.time() < min_ttl_s:
            return None
        return dict(rec)

    def thumb_url(self, media_id: str | None, size: str | None = None) -> str | None:
        """Flow's own thumbnail URL for a media id (needs the logged-in cookies).
        A raw CDN token from an old scan is accepted as-is."""
        if not media_id:
            return None
        token = self.token_for(media_id) if is_uuid(media_id) else media_id
        if not token:
            return None
        return f"{THUMB_URL_BASE}{token}" + (f"={size}" if size else "")

    def resolve_media_name(self, name: str | None) -> str | None:
        """A name a client (or an old scan) handed us -> the media UUID when we
        know it. UUIDs pass through; unknown tokens pass through unchanged."""
        if not name or is_uuid(name):
            return name
        return self.media_id_for_token(name) or name

    # ---------- enrichment of scanner output ----------
    def resolve_tiles(self, project_id: str | None, tiles: list[dict]) -> dict:
        """Mutate scanner tiles in place: token -> UUID identity plus the record's
        editId / createdAt / modelKey / reference ids. Returns counts."""
        resolved = unresolved = 0
        for t in tiles or []:
            if not isinstance(t, dict):
                continue
            mn = t.get("mediaName") or t.get("id")
            if not mn:
                continue
            rec = None
            if is_uuid(mn):
                rec = self.record(project_id, mn)
            else:
                mid = self.media_id_for_token(mn)
                if mid:
                    t["assetToken"] = mn
                    for k in ("mediaName", "tileId", "thumbName", "id"):
                        if t.get(k) == mn:
                            t[k] = mid
                    rec = self.record(project_id, mid)
                    resolved += 1
                else:
                    unresolved += 1
            if rec:
                if not t.get("editId"):
                    t["editId"] = rec["editId"]
                t.setdefault("createdAt", rec.get("createdAt"))
                t.setdefault("modelKey", rec.get("modelKey"))
                t.setdefault("referenceMediaIds", rec.get("referenceMediaIds") or [])
                if rec.get("isUpload"):
                    t.setdefault("sourceMediaId", rec.get("sourceMediaId"))
                t["rpcKnown"] = True
        return {"resolved": resolved, "unresolved": unresolved}

    def enrich_generation(self, project_id: str | None, gen: dict) -> None:
        tiles = gen.get("tiles") or []
        counts = self.resolve_tiles(project_id, tiles)
        edit_ids = [t.get("editId") for t in tiles if t.get("editId")]
        if edit_ids:
            gen["editIds"] = edit_ids
        model = next((t.get("modelKey") for t in tiles if t.get("modelKey")), None)
        if model:
            gen["modelKey"] = model
        created = [t.get("createdAt") for t in tiles if t.get("createdAt")]
        if created:
            gen["createdAt"] = min(created)
        refs = next((t.get("referenceMediaIds") for t in tiles if t.get("referenceMediaIds")), None)
        if refs:
            gen["referenceMediaIds"] = refs
        gen["unresolvedTiles"] = counts["unresolved"]

    def not_shown(self, project_id: str, visible_media_ids: set[str]) -> list[dict]:
        """Records Flow lists for the project that have no tile in the grid."""
        with self._lock:
            recs = list(self.by_project.get((project_id or "").lower(), {}).values())
        vis = {v.lower() for v in visible_media_ids if v}
        out = []
        for r in recs:
            if r["mediaId"] in vis:
                continue
            out.append({k: r.get(k) for k in
                        ("mediaId", "editId", "createdAt", "prompt", "modelKey", "isVideo", "isUpload", "referenceMediaIds")})
        out.sort(key=lambda r: r.get("createdAt") or "", reverse=True)
        return out


STORE = FlowRpcStore()


# ---------- Flow's generation traffic ----------
# Generations, uploads and their status checks go to aisandbox-pa.googleapis.com
# (VideoFxService / FlowService). Every response is kept in a short ring buffer
# so the API can read Flow's own verdict on a submission (accepted, or refused
# with a PUBLIC_ERROR code) and so a developer can see exactly what Flow said.
GEN_HOST = "aisandbox-pa.googleapis.com"
# Data reads that are frequent and large and never carry a generation verdict.
QUIET_RPCS = {"o30O0e", "nzlxg", "UpteDb", "cPZSdc", "Yizz8d", "NfrxTb", "KV2T2d", "xI9TVb", "Zzl0ze"}
# Flow's generation endpoints (from its bundle): video from text / start frame /
# start+end frames / references (ingredients) / experimental, extend, edit,
# upscale, and images. Their answers carry the new media ids.
SUBMIT_RPCS = {"YhhmEf", "eb1hJf", "nprQif", "MZZa6b", "IJhj9c", "fZytfe", "jIps6", "p0UkFb", "ogiZ0b"}
# RPCs whose answers carry the account's credit balance at payload[1].
BALANCE_RPCS = (SUBMIT_RPCS - {"ogiZ0b"}) | {"jwpduf"}
# Flow's read-only data endpoints the API may call itself (never a mutation):
#   jwpduf  VideoFxService.BatchCheckAsyncVideoGenerationStatus  [null, null, [[mediaId], ...]]
#   UpteDb  FlowService.GetProjects   ["projects/*", pageSize, pageToken, null, null, null, [1]]
#   as29s   FlowService.GetMedia      [mediaId]
#   nzlxg   VideoFxService.GetCredits []
#   Zzl0ze  FlowService.GetProjectContents  ["projects/<projectId>", null, null, null, [1]]
READ_ONLY_RPCS = {"jwpduf", "UpteDb", "as29s", "nzlxg", "Zzl0ze"}


class FlowNetLog:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.seq = 0
        self.entries: deque = deque(maxlen=400)   # {seq, ts, method, url, path, status, request, body, errors}
        self.errors: deque = deque(maxlen=200)    # flattened error records with Flow's message
        # Requests as they LEAVE the page (an image submission is answered only
        # when the image is done, so "sent" and "answered" are separate facts).
        self.req_seq = 0
        self.requests: deque = deque(maxlen=200)  # {rseq, ts, rpc, url, post}

    def add_request(self, entry: dict) -> None:
        with self._lock:
            self.req_seq += 1
            entry["rseq"] = self.req_seq
            self.requests.append(entry)

    def requests_since(self, rseq: int) -> list[dict]:
        with self._lock:
            return [dict(r) for r in self.requests if r["rseq"] > rseq]

    def add(self, entry: dict) -> dict:
        with self._lock:
            self.seq += 1
            entry["seq"] = self.seq
            self.entries.append(entry)
            for e in entry.get("errors") or []:
                self.errors.append({**e, "seq": self.seq, "ts": entry["ts"], "path": entry["path"],
                                    "httpStatus": entry["status"]})
        for e in entry.get("errors") or []:            # noted only: no restart on code 50 since 2026-10-29 (app/restart.py)
            from app.restart import on_flow_error
            on_flow_error(e.get("code"))
        return entry

    def since(self, seq: int, path_contains: str | None = None) -> list[dict]:
        with self._lock:
            return [dict(e) for e in self.entries
                    if e["seq"] > seq and (not path_contains or path_contains.lower() in e["path"].lower())]

    def recent(self, limit: int = 50) -> list[dict]:
        with self._lock:
            return [dict(e) for e in list(self.entries)[-limit:]]

    def recent_errors(self, limit: int = 50) -> list[dict]:
        with self._lock:
            return [dict(e) for e in list(self.errors)[-limit:]]


NET = FlowNetLog()


class UpscaleAnswers:
    """Flow's UpsampleImage answers (rpc SPrCad - what the tile menu's
    "Download -> 2K / 4K Upscaled" calls). The answer carries the upscaled
    picture itself, base64, next to the record of the upscaled copy:
        [[<record whose params name the source media>], "<base64 jpeg>"]
    so an upscale is matched to its image exactly, even with several at once.
    Kept for a while, keyed by the SOURCE media id."""

    KEEP_S = 1800

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.answers: dict[str, dict] = {}    # source id -> {data, upscaledId, qualityCode, bytes, at}
        self.failures: dict[str, dict] = {}   # source id -> {error, at, retryable?}
        self.inflight: dict[str, dict] = {}   # source id -> {page, at}: requests that left, not answered yet

    def request_sent(self, post: str | None, page_key: int | None) -> None:
        src, _q = self._source_of_request(post)
        if src:
            with self._lock:
                self.inflight[src] = {"page": page_key, "at": time.time()}

    def request_failed(self, post: str | None, reason: str | None) -> None:
        """The browser dropped the request (its tab reloaded or navigated away):
        nothing is wrong with the image - ask again."""
        src, _q = self._source_of_request(post)
        if not src:
            return
        with self._lock:
            self.inflight.pop(src, None)
            self.failures[src] = {"error": f"the upscale request was cancelled in the browser ({reason or 'no reason'})",
                                  "retryable": True, "at": time.time()}

    def in_flight(self, page_key: int | None = None, max_age_s: float = 600) -> int:
        now = time.time()
        with self._lock:
            return sum(1 for v in self.inflight.values()
                       if now - v["at"] < max_age_s and (page_key is None or v["page"] == page_key))

    @staticmethod
    def _source_of_request(post: str | None) -> tuple[str | None, int | None]:
        """["<source id>", <quality code>, [...]] in the request's f.req."""
        if not post:
            return None, None
        try:
            from urllib.parse import parse_qs
            freq = parse_qs(post).get("f.req", [""])[0]
            inner = json.loads(json.loads(freq)[0][0][1])
            return (inner[0].lower() if is_uuid(inner[0]) else None), (inner[1] if isinstance(inner[1], int) else None)
        except Exception:
            m = re.search(r"([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})", post or "")
            return (m.group(1).lower() if m else None), None

    def ingest(self, text: str, post: str | None, errors: list) -> None:
        import base64
        src_req, qcode = self._source_of_request(post)
        now = time.time()
        if src_req:
            with self._lock:
                self.inflight.pop(src_req, None)
        if errors:
            if src_req:
                e = errors[0]
                with self._lock:
                    self.failures[src_req] = {"error": e.get("message") or e.get("rawMessage") or "Flow refused the upscale.",
                                              "flowError": e, "at": now}
            return
        for _rpc, payload in _envelopes(text):
            try:
                obj = json.loads(payload)
            except Exception:
                continue
            b64 = next((v for v in _leaves(obj) if isinstance(v, str) and len(v) > 2000), None)
            if not b64:
                continue
            recs: list = []
            _walk_records(obj, recs)
            rec = parse_record(recs[0]) if recs else None
            source = (rec or {}).get("upscaleOf") or src_req
            if not source:
                continue
            try:
                data = base64.b64decode(b64)
            except Exception:
                continue
            with self._lock:
                self.answers[source] = {"data": data, "upscaledId": (rec or {}).get("mediaId"),
                                        "qualityCode": qcode, "bytes": len(data), "at": now}
                self.failures.pop(source, None)
                for k in [k for k, v in self.answers.items() if now - v["at"] > self.KEEP_S]:
                    del self.answers[k]

    def from_download(self, source_id: str, data: bytes, since: float) -> None:
        """Flow's page downloaded the upscaled picture (extension mode): it is the answer when Flow's own answer for
        this request never reached the feed."""
        now = time.time()
        with self._lock:
            a = self.answers.get(source_id.lower())
            if a and a["at"] >= since:
                return
            self.answers[source_id.lower()] = {"data": data, "upscaledId": None, "qualityCode": None, "bytes": len(data),
                                               "at": now, "from": "download"}
            self.inflight.pop(source_id.lower(), None)
            self.failures.pop(source_id.lower(), None)

    def has_bytes(self, size: int, within_s: float = 900) -> bool:
        """Is a file of this size an upscale we already took from Flow's answer?"""
        now = time.time()
        with self._lock:
            return any(a["bytes"] == size and now - a["at"] <= within_s for a in self.answers.values())

    def answer(self, source_id: str, since: float) -> dict | None:
        with self._lock:
            a = self.answers.get(source_id.lower())
            return dict(a) if a and a["at"] >= since else None

    def failure(self, source_id: str, since: float) -> dict | None:
        with self._lock:
            f = self.failures.get(source_id.lower())
            return dict(f) if f and f["at"] >= since else None


UPSCALES = UpscaleAnswers()


async def wait_upscales_done(page, log=None, timeout_s: float = 240.0) -> None:
    """An upscale runs as a request of the tab that asked for it; reloading or
    navigating that tab cancels it. Every reload / navigation of a Flow tab
    waits here first until no upscale is in flight in it (at most `timeout_s`;
    a request cancelled anyway is asked again by its download job)."""
    if page is None:
        return
    key = id(page)
    if not UPSCALES.in_flight(key):
        return
    if log:
        log("info", f"Waiting for {UPSCALES.in_flight(key)} upscale(s) in this tab to finish before it reloads...")
    deadline = time.monotonic() + timeout_s
    while UPSCALES.in_flight(key) and time.monotonic() < deadline:
        await asyncio.sleep(0.5)


def _walk_errors(obj, out: list, ctx: dict | None = None) -> None:
    """Collect every error object / PUBLIC_ERROR code in a JSON payload.
    Shapes seen in Google APIs: {"error": {"code", "message", "status", "details"}},
    operations with {"error": {...}} next to their name, and bare
    "PUBLIC_ERROR_*" strings inside details. A FAILED status with no error
    object anywhere below it still counts (Flow refused without a reason)."""
    from app.services.flow_errors import describe, names_in
    if isinstance(obj, dict):
        local = dict(ctx or {})
        for k in ("name", "mediaGenerationId", "sceneId", "mediaId", "operationName", "workflowId"):
            if isinstance(obj.get(k), str):
                local[k] = obj[k]
        mine: list = []
        err = obj.get("error")
        if isinstance(err, dict):
            msg = err.get("message") if isinstance(err.get("message"), str) else None
            codes = names_in(json.dumps(err))
            d = describe(codes[0]) if codes else None
            mine.append({
                "code": d["code"] if d else None,
                "name": d["name"] if d else None,
                "message": d["message"] if d else (msg or "Flow reported an error."),
                "rawMessage": msg,
                "httpCode": err.get("code") if isinstance(err.get("code"), int) else None,
                "status": err.get("status") if isinstance(err.get("status"), str) else None,
                "context": local,
            })
        below: list = []
        for k, v in obj.items():
            if k != "error":
                _walk_errors(v, below, local)
        st = obj.get("status")
        if isinstance(st, str) and "FAILED" in st.upper() and not mine and not below:
            mine.append({"code": None, "name": None, "message": None, "rawMessage": st,
                         "httpCode": None, "status": st, "context": local})
        out.extend(mine)
        out.extend(below)
    elif isinstance(obj, list):
        for v in obj:
            _walk_errors(v, out, ctx)


def extract_errors(status: int, body: str | None) -> list[dict]:
    """Every Flow error in one response, each with Flow's own message."""
    from app.services.flow_errors import describe, names_in
    out: list[dict] = []
    data = None
    if body:
        try:
            data = json.loads(body)
        except Exception:
            data = None
    if data is not None:
        _walk_errors(data, out)
    if not out:
        # Not JSON, or JSON without an error object: still surface any code.
        for name in names_in(body or ""):
            d = describe(name)
            out.append({**{k: d[k] for k in ("code", "name", "message")}, "rawMessage": name,
                        "httpCode": status, "status": None, "context": {}})
    if not out and status >= 400:
        out.append({"code": None, "name": None, "message": f"Flow answered HTTP {status}.",
                    "rawMessage": (body or "")[:300], "httpCode": status, "status": None, "context": {}})
    return out


async def _record_gen_response(resp) -> None:
    try:
        url = resp.url
        status = resp.status
        req = resp.request
        method = req.method
    except Exception:
        return
    if method == "OPTIONS":
        return
    body = None
    try:
        body = await resp.text()
    except Exception:
        body = None
    try:
        post = req.post_data
    except Exception:
        post = None
    path = url.split("?", 1)[0].split(GEN_HOST, 1)[-1]
    errors = extract_errors(status, body)
    entry = NET.add({
        "ts": time.time(), "method": method, "url": url[:300], "path": path, "status": status,
        "request": (post or "")[:4000], "body": (body or "")[:65536], "errors": errors,
    })
    if errors:
        first = errors[0]
        LOG.warn(f"Google Flow error on {path} (HTTP {status}): "
                 f"{first.get('name') or first.get('status') or ''} {first.get('message') or first.get('rawMessage') or ''}".strip())


# ---------- wiring ----------
RPCID_RE = re.compile(r"[?&]rpcids=([A-Za-z0-9,]+)")


REQID_RE = re.compile(r"[?&]_reqid=(\d+)")
# Requests whose body is the uploaded file itself (megabytes of base64): never decoded.
BODYLESS_RPCS = {"maseQ"}


def _request_body(req, rpc: str) -> str:
    """The first 4000 characters of a request body (none for uploads); a generation request is kept whole (up to
    20000) because its answer is matched to the submission by the full prompt text (app/engine/prompt.py)."""
    if req is None or rpc in BODYLESS_RPCS:
        return ""
    try:
        return (req.post_data or "")[:20000 if rpc in SUBMIT_RPCS else 4000]
    except Exception:
        return ""
_OWN_REQIDS: set[str] = set()


def _is_own_call(url: str) -> bool:
    m = REQID_RE.search(url or "")
    return bool(m and m.group(1) in _OWN_REQIDS)


def _dispatch_events() -> None:
    for kind, data in STORE.drain_events():
        for fn in list(_listeners.get(kind, [])):
            try:
                res = fn(data)
                if asyncio.iscoroutine(res):
                    asyncio.get_running_loop().create_task(res)
            except Exception as err:
                LOG.warn(f"Flow data feed listener for '{kind}' failed: {err}")


async def call_rpc(rpc: str, args, page=None, timeout_s: float = 20.0) -> dict:
    """Call one of Flow's READ-ONLY data endpoints from a signed-in Flow tab,
    the same request Flow's own code sends. Returns
    {ok, status, payload (decoded JSON or None), errors, error}. The answer is
    also fed to STORE (records, credits, project pages) like any Flow traffic.
    Never used for anything that changes data (submit, delete, upload...)."""
    if rpc not in READ_ONLY_RPCS:
        return {"ok": False, "status": 0, "payload": None, "errors": [],
                "error": f"{rpc} is not an allowed read-only Flow call."}
    from app.engine.js_assets import js
    from app.engine.state import STATE
    pages = [page] if page is not None else []
    if page is None:
        for p in (STATE.scan_page, STATE.active_page):
            try:
                if p is not None and not p.is_closed() and (p.url or "").startswith("https://flow.google.com") \
                        and p not in pages:
                    pages.append(p)
            except Exception:
                continue
    if not pages:
        return {"ok": False, "status": 0, "payload": None, "errors": [],
                "error": "No Google Flow tab is open (launch the browser first)."}
    last_err = "no answer"
    for pg in pages:
        res = None
        reqid = str(random.randint(100000, 9999999))
        _OWN_REQIDS.add(reqid)
        try:
            res = await asyncio.wait_for(
                pg.evaluate(js("flow_rpc_call"), {"rpc": rpc, "args": args, "reqid": reqid}), timeout_s)
        except Exception as err:
            last_err = str(err)
            continue
        finally:
            asyncio.get_running_loop().call_later(15.0, _OWN_REQIDS.discard, reqid)
        if not isinstance(res, dict):
            continue
        text = res.get("text") or ""
        status = res.get("status") or 0
        if not text:
            last_err = res.get("error") or f"HTTP {status}"
            continue
        try:
            await asyncio.to_thread(STORE.ingest_body, text)
        except Exception as err:
            LOG.warn(f"Flow data feed: could not parse an answer to {rpc}: {err}")
        _dispatch_events()
        payload = None
        for item in _envelope_items(text):
            if len(item) > 2 and item[1] == rpc and isinstance(item[2], str):
                try:
                    payload = json.loads(item[2])
                except Exception:
                    payload = None
                break
        errors = batch_errors(text, status) if payload is None else []
        for e in errors:
            from app.restart import on_flow_error
            on_flow_error(e.get("code"))
        return {"ok": payload is not None and status < 400, "status": status, "payload": payload,
                "errors": errors,
                "error": None if payload is not None else
                (errors[0]["message"] if errors else f"Flow answered HTTP {status} without data.")}
    return {"ok": False, "status": 0, "payload": None, "errors": [], "error": last_err}


ACTION_RPCS = {"SPrCad"}      # UpsampleImage: the only write call FlowPilot sends itself (2026-10-24 rebuild)


async def call_rpc_action(rpc: str, args, page=None, timeout_s: float = 240.0) -> dict:
    """Send one of Flow's ACTION calls (only the image upscale, SPrCad) from a signed-in Flow tab, exactly as Flow's
    own tile menu sends it - no menu, no grid, no scrolling. The answer is fed to the data feed and to UPSCALES like a
    page request would be. Returns {ok, status, text, errors, error}."""
    if rpc not in ACTION_RPCS:
        return {"ok": False, "status": 0, "text": "", "errors": [], "error": f"{rpc} is not an allowed Flow action."}
    from urllib.parse import quote
    from app.engine.js_assets import js
    from app.engine.state import STATE
    pages = [page] if page is not None else [p for p in (STATE.active_page, STATE.scan_page) if p is not None]
    pages = [p for p in pages if not p.is_closed() and (p.url or "").startswith("https://flow.google.com")]
    if not pages:
        return {"ok": False, "status": 0, "text": "", "errors": [], "error": "No Google Flow tab is open."}
    reqid = str(random.randint(100000, 9999999))
    _OWN_REQIDS.add(reqid)
    post = "f.req=" + quote(json.dumps([[[rpc, json.dumps(args), None, "generic"]]]))
    try:
        res = await asyncio.wait_for(pages[0].evaluate(js("flow_rpc_call"), {"rpc": rpc, "args": args, "reqid": reqid}),
                                     timeout_s)
    except Exception as err:
        return {"ok": False, "status": 0, "text": "", "errors": [], "error": str(err)}
    finally:
        asyncio.get_running_loop().call_later(15.0, _OWN_REQIDS.discard, reqid)
    text = (res or {}).get("text") or ""
    status = (res or {}).get("status") or 0
    errors = batch_errors(text, status) if text else []
    NET.add({"ts": time.time(), "method": "POST", "url": f"(FlowPilot) {rpc}", "path": f"batchexecute:{rpc}", "rpc": rpc,
             "status": status, "request": post[:4000], "body": text[:65536], "errors": errors, "readErrors": []})
    if rpc == "SPrCad":
        try:
            await asyncio.to_thread(UPSCALES.ingest, text, post, errors)
        except Exception as err:
            LOG.warn(f"Flow data feed: could not read an upscale answer: {err}")
    if text and '"wrb.fr"' in text:
        try:
            await asyncio.to_thread(STORE.ingest_body, text)
            _dispatch_events()
        except Exception:
            pass
    return {"ok": bool(text) and status < 400 and not errors, "status": status, "text": text, "errors": errors,
            "error": (errors[0].get("message") if errors else None) or (None if text else (res or {}).get("error"))}


async def _ingest(resp) -> None:
    try:
        text = await resp.text()
    except Exception:
        return
    try:
        url = resp.url
        status = resp.status
        req = resp.request
    except Exception:
        url, status, req = "", 0, None
    m = RPCID_RE.search(url or "")
    rpcids = m.group(1) if m else ""
    await ingest_answer(url, status, _request_body(req, rpcids), text)


# FlowPilot-Extension (2026-10-28): through the extension, Chrome answers "No data found" when most of Flow's answers are
# asked for after they finished (Network.getResponseBody), so app/bridge/relay.py copies them as they arrive and hands
# them in here; the Playwright response listener then leaves batchexecute answers alone.
EXTERNAL_FEED = False


def post_for(rpc: str, post: str | None) -> str:
    """A request body as the feed keeps it (see _request_body)."""
    if rpc in BODYLESS_RPCS:
        return ""
    return (post or "")[:20000 if rpc in SUBMIT_RPCS else 4000]


async def ingest_answer(url: str, status: int, post: str, text: str) -> None:
    """One batchexecute answer of Flow's page into the feed: NET (errors, the submission answers the tracker waits for),
    UPSCALES and STORE (media records, credits, projects)."""
    m = RPCID_RE.search(url or "")
    rpcids = m.group(1) if m else ""
    post = post_for(rpcids, post) if post else ""
    if rpcids and rpcids not in QUIET_RPCS:
        errors = batch_errors(text, status)
        read_errors: list = []
        if rpcids in READ_ONLY_RPCS:
            # Flow's page asks for media before it exists (GetMedia -> NOT_FOUND)
            # all the time; such answers are not generation errors.
            read_errors, errors = errors, []
        NET.add({"ts": time.time(), "method": "POST", "url": (url or "")[:300], "path": f"batchexecute:{rpcids}",
                 "rpc": rpcids, "status": status, "request": post or "", "body": (text or "")[:65536],
                 "errors": errors, "readErrors": read_errors})
        if errors:
            first = errors[0]
            LOG.warn(f"Google Flow error in {rpcids} (HTTP {status}): "
                     f"{first.get('name') or ''} {first.get('message') or first.get('rawMessage') or ''}".strip())
        if rpcids == "SPrCad":
            try:
                await asyncio.to_thread(UPSCALES.ingest, text, post, errors)
            except Exception as err:
                LOG.warn(f"Flow data feed: could not read an upscale answer: {err}")
    if not text or '"wrb.fr"' not in text:
        return
    try:
        new = await asyncio.to_thread(STORE.ingest_body, text)
    except Exception as err:
        LOG.warn(f"Flow data feed: could not parse a response: {err}")
        return
    _dispatch_events()
    if new >= 5:
        LOG.info(f"Flow data feed: learned {new} media record(s) ({STORE.stats['records']} known in total).")


_listeners: dict[str, list] = {}


def on(kind: str, fn) -> None:
    """Call `fn(data)` (sync or async) when the feed sees a new 'account',
    'credits' or 'projects' payload, or a 'media' status change (a record
    that is still in flight, or whose status just changed)."""
    _listeners.setdefault(kind, []).append(fn)


def attach(context) -> None:
    """Listen to every response in the browser context (all tabs)."""
    if getattr(context, "_flowpilot_rpc_attached", False):
        return

    def _on_request(req):
        try:
            url = req.url
            if "/data/batchexecute" not in url or req.method != "POST" or _is_own_call(url):
                return
            m = RPCID_RE.search(url)
            rpc = m.group(1) if m else ""
            if not rpc or rpc in QUIET_RPCS:
                return
            post = _request_body(req, rpc)
            NET.add_request({"ts": time.time(), "rpc": rpc, "url": url[:300], "post": post})
            if rpc == "SPrCad":
                try:
                    page_key = id(req.frame.page)
                except Exception:
                    page_key = None
                UPSCALES.request_sent(post, page_key)
        except Exception:
            pass

    def _on_request_failed(req):
        try:
            if "rpcids=SPrCad" in req.url:
                UPSCALES.request_failed(_request_body(req, "SPrCad"), req.failure)
        except Exception:
            pass

    def _on_response(resp):
        try:
            url = resp.url
        except Exception:
            return
        if "/data/batchexecute" in url:
            if _is_own_call(url) or EXTERNAL_FEED:
                return   # call_rpc ingests its own answers; through the extension the relay hands them in
            coro = _ingest(resp)
        elif GEN_HOST in url:
            coro = _record_gen_response(resp)
        else:
            return
        try:
            asyncio.get_running_loop().create_task(coro)
        except RuntimeError:
            coro.close()

    context.on("request", _on_request)
    context.on("requestfailed", _on_request_failed)
    context.on("response", _on_response)
    try:
        context._flowpilot_rpc_attached = True
    except Exception:
        pass
    LOG.info("Flow data feed attached: media identities will be read from Flow's own traffic.")


async def ensure_records(page, project_id: str, log, wait_s: float = 8.0) -> bool:
    """Make sure we hold Flow's records for `project_id`. After a server restart
    the listener missed the page's original load, so reload ONCE to hear it."""
    if STORE.count(project_id) > 0:
        return True
    log("info", "No Flow data records for this project yet - reloading the page once so clip identities can be read.")
    try:
        await wait_upscales_done(page, log)
        await page.reload(wait_until="domcontentloaded")
    except Exception as err:
        log("warn", f"Reload for identity records failed: {err}")
        return False
    try:
        from app.engine.health import wait_page_healthy
        await wait_page_healthy(log, page=page, timeout_s=30)
    except Exception:
        pass
    deadline = time.monotonic() + wait_s
    while time.monotonic() < deadline:
        if STORE.count(project_id) > 0:
            return True
        await asyncio.sleep(0.4)
    log("warn", "Flow did not send this project's media records after the reload; video identities will fall back to session tokens.")
    return False
