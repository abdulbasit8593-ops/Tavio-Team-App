"""A finished take in a bigger size: POST /api/takes/{id}/bigger.

    a picture   2k or 4k: Flow's own "Download -> 2K / 4K Upscaled" of the picture's tile (app/engine/batch_download.py:
                request_upscale, wait_upscale, save_upscale). Flow upscales on its side; its answer carries the picture.
    a video     1080p or 4k: the same menu's entry for that size, when Flow offers it (download_with_quality).

What is asked is kept ON the take (`bigger`: one job per size, in takes.json), so GET /api/takes/{id} shows how it is
doing and where the file is, also after a restart. A job that was running when the helper stopped is marked stopped;
asking again starts it again.

Three answers are the helper's own, with a clear code:
    BIGGER_COSTS_CREDITS   Flow's menu shows a credits price for this size, and allow_credits was not sent. Nothing was
                           clicked. `credits` is the number Flow shows (when it shows one), `entry` the menu's own words.
    BIGGER_LIMIT           Flow refused because its limit for upscaled / 4K downloads is reached. `flow_says` is Flow's
                           own sentence when it gave one. How it is recognised: `_limit_words` below.
    BIGGER_NOT_OFFERED     Flow's menu has no entry of this size for this take. `offered` lists what it has.
Every other failure is one of FlowPilot's own codes (UPSCALE_FAILED, DOWNLOAD_FAILED, MEDIA_NOT_FETCHABLE, FLOW_49 ...).
"""
from __future__ import annotations

import asyncio
import re
import time
from pathlib import Path

from app.logger import LOG, iso_now_z
from tavio import texts as T

IMAGE_SIZES = ("2k", "4k")
VIDEO_SIZES = ("1080p", "4k")
GAP_S = 8.0                         # at least this long between two openings of Flow's download menu
TRIES = 3                           # an upscale the browser dropped is asked again, as FlowPilot does

# Flow's words for "you have used up your upscales / 4K downloads" are not written down anywhere in FlowPilot (it never
# met that limit while its notes were kept). So the limit is recognised by what such an answer must carry.
LIMIT_RE = re.compile(
    r"quota|resource[_ ]exhausted|usage limit|daily limit|limit (?:is |was |has been )?(?:reached|exceeded)"
    r"|reached (?:your|the|its|a|this)\b[^.]{0,60}\blimit|too many (?:downloads|upscales|requests)", re.I)
RPC_RESOURCE_EXHAUSTED = 8          # the status number of Google's RPCs for "quota used up"


def label(size: str) -> str:
    return size.upper() if size.endswith("k") else size


def credits_in(entry: str) -> int | None:
    """The price in a menu entry such as "4K Upscaled · 50 credits": the first number that is not a size."""
    rest = re.sub(r"\b\d{3,4}p\b|\b[1248]k\b", " ", entry or "", flags=re.I)
    m = re.search(r"\d[\d,.]*", rest)
    if not m:
        return None
    digits = re.sub(r"\D", "", m.group(0))
    return int(digits) if digits else None


def _limit_words(flow_error: dict | None, text: str, notices: list[str]) -> str | None:
    """None: this failure is not Flow's limit. Else Flow's own sentence about it ("" when it gave none).

    It is the limit when any of these is true:
      * Flow's answer to the upscale names one of its quota errors (codes 2, 32, 34, 48, 70, 71: PUBLIC_ERROR_*QUOTA*);
      * the answer's RPC status is 8 (RESOURCE_EXHAUSTED), or its HTTP status is 429;
      * the answer's text, or a notice Flow's page showed while the helper waited, says quota / "usage limit" /
        "limit reached" / RESOURCE_EXHAUSTED / "too many downloads".
    """
    from app.services.flow_errors import QUOTA_CODES
    fe = flow_error or {}
    raw = " ".join(str(fe.get(k) or "") for k in ("name", "message", "rawMessage"))
    notice = next((n for n in notices if LIMIT_RE.search(n)), None)
    hit = (fe.get("code") in QUOTA_CODES or fe.get("status") == RPC_RESOURCE_EXHAUSTED or fe.get("httpCode") == 429
           or bool(LIMIT_RE.search(raw)) or bool(LIMIT_RE.search(text or "")))
    if not hit and not notice:
        return None
    if notice:
        return notice
    said = str(fe.get("message") or "")
    # FlowPilot writes "Google Flow refused the request (RPC status 8)." itself when Flow gave no words: not Flow's own
    return "" if not said or said.startswith("Google Flow refused the request") or said.startswith("Google Flow answered") else said


def public(job: dict) -> dict:
    keys = ("state", "size", "step", "path", "bytes", "chosen", "error", "note", "asked_at", "finished_at")
    return {k: job[k] for k in keys if job.get(k) is not None}


class Bigger:
    def __init__(self) -> None:
        self._lock = asyncio.Lock()          # one opening of Flow's download menu at a time
        self._last = 0.0
        self._tasks: set = set()

    # ---------- after a restart
    @staticmethod
    def on_load(all_takes: dict) -> None:
        for t in all_takes.values():
            for job in (t.get("bigger") or {}).values():
                if job.get("state") == "working":
                    job.update(state="failed", step=None, finished_at=iso_now_z(), error=T.make_error(
                        "BIGGER_STOPPED", "The helper stopped while it was getting this. Ask for it again.", "lost", "retry_once"))

    # ---------- the request
    def start(self, takes, t: dict, body: dict) -> tuple[int, dict]:
        from tavio.status import queue_view

        def refuse(status: int, code: str, text: str, kind: str = "input", nxt: str = "fix_input", **extra):
            return status, {"ok": False, "error": T.make_error(code, text, kind, nxt, **extra)}

        kind = t["kind"]
        size = str(body.get("size") or "").strip().lower()
        sizes = IMAGE_SIZES if kind == "image" else VIDEO_SIZES
        if size not in sizes:
            return refuse(422, "SIZE", f"size must be {' or '.join(sizes)} for a {'picture' if kind == 'image' else 'video'}.", field="size")
        if t["state"] != "done":
            return refuse(409, "NOT_FINISHED", "Only a finished take can be fetched in a bigger size.", "busy", "wait_retry")
        out = next((o for o in t.get("outputs") or [] if o.get("media_id")), None)
        if not out or not t.get("flow_project"):
            return refuse(409, "NO_OUTPUT", "The helper does not know this take's file on Google Flow.", "lost", "give_up")
        jobs = t.setdefault("bigger", {})
        job = jobs.get(size)
        if job and (job.get("state") == "working" or (job.get("state") == "done" and job.get("path") and Path(job["path"]).is_file())):
            return 200, {"ok": True, "repeat": True, "bigger": public(job)}
        now = iso_now_z()
        if kind == "image" and out.get("size") == size and out.get("path") and Path(out["path"]).is_file():
            # the take itself was made in this size: its own file is the answer, nothing is asked of Flow
            job = jobs[size] = {"state": "done", "size": size, "path": out["path"], "asked_at": now, "finished_at": now,
                                "note": f"The take was made in {label(size)}."}
            takes.save()
            return 200, {"ok": True, "repeat": True, "bigger": public(job)}
        flow = takes.flow or {}
        if not flow.get("ready"):
            return refuse(409, flow.get("code") or "STARTING", flow.get("text") or T.WAIT["STARTING"], "waiting", "wait_retry")
        q = queue_view()
        if q.get("paused"):
            # Flow's warning (or the person's own pause) stops every click of the helper, this one too
            return refuse(409, q.get("code") or "PAUSED_BY_YOU", q.get("text") or T.WAIT["PAUSED_BY_YOU"], "waiting", "pause")
        allow = bool(body.get("allow_credits"))
        job = jobs[size] = {"state": "working", "size": size, "step": "Waiting for Google Flow's download menu",
                            "asked_at": now, "allow_credits": allow}
        t["updated_at"] = now
        takes.save()
        LOG.info(f"Take {t['id']}: asked for its {label(size)} {'picture' if kind == 'image' else 'video'}"
                 + (" (credits allowed)." if allow else "."))
        task = asyncio.get_running_loop().create_task(self._run(takes, t, out, job, allow))
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)
        return 200, {"ok": True, "repeat": False, "bigger": public(job)}

    # ---------- the work
    def _step(self, takes, t: dict, job: dict, step: str) -> None:
        job["step"] = step
        t["updated_at"] = iso_now_z()
        takes.save()

    async def _gap(self) -> None:
        wait = self._last + GAP_S - time.monotonic()
        if wait > 0:
            await asyncio.sleep(wait)

    async def _watch_notices(self, seen: list[str]) -> None:
        """Every notice Flow's page shows while the helper waits is kept and written to the log: a limit that Flow only
        says in a notice is caught here, and its words are learned."""
        from app.engine.js_assets import js
        from app.engine.state import STATE
        while True:
            await asyncio.sleep(1.0)
            page = STATE.scan_page
            try:
                if page is None or page.is_closed():
                    continue
                text = await asyncio.wait_for(page.evaluate(js("flow_notice")), 3)
            except asyncio.CancelledError:
                raise
            except Exception:  # noqa: BLE001 - the page is busy: looked again in a second
                continue
            if text and text not in seen and len(seen) < 20:
                seen.append(text)
                LOG.info(f"Google Flow's page shows: {text[:240]}")

    async def _run(self, takes, t: dict, out: dict, job: dict, allow: bool) -> None:
        from app.engine.batch_download import download_with_quality, request_upscale, save_upscale, wait_upscale
        pid, mid, size = t["flow_project"], str(out["media_id"]).lower(), job["size"]
        notices: list[str] = []
        watch = asyncio.create_task(self._watch_notices(notices))
        result: dict = {}
        try:
            if t["kind"] == "image":
                for attempt in range(TRIES):
                    async with self._lock:
                        await self._gap()
                        self._step(takes, t, job, "Opening Google Flow's download menu")
                        result = await request_upscale(pid, mid, size, LOG, allow_paid=allow)
                        self._last = time.monotonic()
                    if not result.get("ok"):
                        break
                    job["chosen"] = result.get("chosen")
                    self._step(takes, t, job, f"Google Flow is making the {label(size)} version")
                    answer = await wait_upscale(result["mediaId"], result["since"])
                    if answer.get("ok"):
                        self._step(takes, t, job, "Saving the file")
                        path = await asyncio.to_thread(save_upscale, pid, mid, answer["data"], size, None)
                        result = {"ok": True, "path": str(path), "bytes": answer.get("bytes"), "chosen": result.get("chosen")}
                        break
                    result = {**answer, "chosen": result.get("chosen")}
                    if not answer.get("retryable") or attempt == TRIES - 1:
                        break
                    LOG.warn(f"Take {t['id']}: {answer.get('error')} Asking Google Flow again ({attempt + 2}/{TRIES}).")
            else:
                async with self._lock:
                    await self._gap()
                    self._step(takes, t, job, f"Getting the {label(size)} video from Google Flow")
                    result = await download_with_quality(pid, mid, size, allow_paid=allow, log=LOG)
                    self._last = time.monotonic()
        except asyncio.CancelledError:
            raise
        except Exception as err:  # noqa: BLE001 - said to the app as a failure of this job
            LOG.error(f"Take {t['id']}: getting {label(size)} failed: {type(err).__name__}: {err}")
            result = {"ok": False, "error": f"{type(err).__name__}: {str(err)[:200]}"}
        finally:
            watch.cancel()
        if result.get("ok") and result.get("path"):
            job.update(state="done", step=None, path=result["path"], bytes=result.get("bytes"),
                       chosen=result.get("chosen") or job.get("chosen"), error=None, finished_at=iso_now_z())
            LOG.success(f"Take {t['id']}: its {label(size)} file is saved: {Path(result['path']).name}.")
        else:
            error = self._error(t, job, result, notices)
            job.update(state="failed", step=None, error=error, finished_at=iso_now_z())
            LOG.warn(f"Take {t['id']}: no {label(size)} file: {error.get('code')}: {str(result.get('error') or '')[:200]}")
        t["updated_at"] = iso_now_z()
        takes.save()

    def _error(self, t: dict, job: dict, r: dict, notices: list[str]) -> dict:
        from app.mcp import errors as E
        text = str(r.get("error") or "Google Flow did not hand over the file.")
        fe = r.get("flowError") or {}
        size = label(job["size"])
        noun = "picture" if t["kind"] == "image" else "video"
        # 1. Flow's menu shows a price and credits were not allowed: nothing was clicked
        priced = re.match(r"'(.+?)' costs credits on Google Flow", text)
        if priced:
            entry = priced.group(1)
            n = credits_in(entry)
            words = f"Google Flow asks {n} credits for the {size} {noun}." if n else f"Google Flow asks credits for the {size} {noun}."
            return T.make_error("BIGGER_COSTS_CREDITS", f"{words} Nothing was spent. Allow credits for it to get it.",
                                "paid_guard", "set_allow_paid", credits=n, entry=entry)
        # 2. the menu has no such size
        if re.search(r"offers no '.*' download|offers no quality choice", text):
            offered = [str(o) for o in r.get("options") or []]
            more = f" It offers: {', '.join(offered)}." if offered else ""
            return T.make_error("BIGGER_NOT_OFFERED", f"Google Flow does not offer {size} for this {noun}.{more}",
                                "download", "fix_input", offered=offered or None)
        # 3. Flow's limit for upscaled / 4K downloads
        says = _limit_words(fe, text, notices)
        if says is not None:
            return T.make_error("BIGGER_LIMIT", f"Google Flow's limit for {size} downloads is reached. Try again later.",
                                "quota", "retry_later", flow_says=says or None, flow_code=fe.get("code"),
                                detail=(str(fe.get("rawMessage") or "") or text)[:300])
        # 4. Flow's warnings stop the whole queue, as they do after a Generate click
        if fe.get("code") in (49, 50):
            try:
                from app.mcp.dispatcher import dispatcher
                dispatcher._on_flow_code(fe["code"], t.get("flow_project"))
            except Exception as err:  # noqa: BLE001
                LOG.warn(f"Could not pause the queue after Flow's code {fe.get('code')}: {err}")
        out = T.public_error(E.from_text(text, context="download", flow_error=fe or None)) or T.make_error(
            "DOWNLOAD_FAILED", "Google Flow did not hand over the file. Try again once.", "download", "retry_once")
        shown = [n for n in notices if not re.search(r"upscaling|download will start", n, re.I)]
        if shown:
            out["flow_says"] = shown[-1][:300]
        return out


bigger = Bigger()
