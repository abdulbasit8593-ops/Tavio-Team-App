"""Several downloads at once, each one followed to the end.

POST /api/download-jobs creates a batch: one item per media, all at one
quality. Images at 2K / 4K run IN PARALLEL: the scan tab is held only for the
few seconds it takes to click "Download -> 4K Upscaled" on a tile, then Flow
upscales on its side and its answer carries the picture
(engine/batch_download.request_upscale / wait_upscale), so up to
`concurrency` upscales run at the same time. Other qualities (an image's
original, videos) are downloaded one after another through the same menu.

Every item reports its own status:
    queued -> requesting (clicking Flow's menu) -> upscaling (Flow is working)
    -> saving -> done | failed
with timings, the saved file, Flow's error and a screenshot when it failed.
Each change is broadcast on the WebSocket as {"type": "download", "data": batch}.
"""
from __future__ import annotations

import asyncio
import random
import time

from pydantic import BaseModel

from app.logger import LOG, iso_now_z
from app.ws import manager

TERMINAL = {"done", "failed"}
MAX_CONCURRENCY = 8


class DownloadItem(BaseModel):
    itemId: str
    mediaId: str
    title: str | None = None
    quality: str = "4k"
    status: str = "queued"
    phase: str = "Waiting for a free slot"
    path: str | None = None
    filename: str | None = None
    bytes: int | None = None
    chosen: str | None = None             # the menu entry Flow offered ("4K Upscaled")
    upscaledMediaId: str | None = None    # the upscaled copy Flow keeps in the project
    error: str | None = None
    flowError: dict | None = None
    screenshot: dict | None = None
    queuedAt: str
    startedAt: str | None = None
    requestedAt: str | None = None
    finishedAt: str | None = None
    seconds: float | None = None          # start -> finish
    startedAtMono: float = 0.0


class DownloadBatch(BaseModel):
    batchId: str
    projectId: str
    quality: str
    concurrency: int
    status: str = "running"               # running | done
    items: list[DownloadItem]
    createdAt: str
    finishedAt: str | None = None

    def public(self) -> dict:
        d = self.model_dump()
        for it in d["items"]:
            it.pop("startedAtMono", None)
        d["counts"] = {s: sum(1 for i in self.items if i.status == s)
                       for s in ("queued", "requesting", "upscaling", "saving", "downloading", "done", "failed")}
        return d


class DownloadJobs:
    def __init__(self) -> None:
        self.batches: dict[str, DownloadBatch] = {}

    def get(self, batch_id: str) -> DownloadBatch | None:
        return self.batches.get(batch_id)

    def all_public(self) -> list[dict]:
        return [b.public() for b in sorted(self.batches.values(), key=lambda b: b.createdAt, reverse=True)]

    def create(self, project_id: str, media_ids: list[str], quality: str = "4k", concurrency: int = 6,
               allow_paid: bool = False) -> DownloadBatch:
        from app.services.flow_rpc import STORE as RPC
        now = int(time.time() * 1000)
        quality = (quality or "4k").lower()
        items = [DownloadItem(itemId=f"dl_{now}_{i}", mediaId=m.lower(), title=RPC.title_for(m), quality=quality,
                              queuedAt=iso_now_z())
                 for i, m in enumerate(dict.fromkeys(m for m in media_ids if m))]
        batch = DownloadBatch(batchId=f"dlb_{now}_{random.randint(0, 999)}", projectId=project_id, quality=quality,
                              concurrency=max(1, min(int(concurrency or 6), MAX_CONCURRENCY)), items=items,
                              createdAt=iso_now_z())
        self.batches[batch.batchId] = batch
        while len(self.batches) > 50:
            oldest = min((b for b in self.batches.values() if b.status == "done"), key=lambda b: b.createdAt, default=None)
            if oldest is None:
                break
            del self.batches[oldest.batchId]
        asyncio.get_running_loop().create_task(self._run(batch, allow_paid))
        return batch

    # ---------- running ----------
    def _changed(self, batch: DownloadBatch) -> None:
        try:
            asyncio.get_running_loop().create_task(manager.send_all({"type": "download", "data": batch.public()}))
        except RuntimeError:
            pass

    def _set(self, batch: DownloadBatch, item: DownloadItem, status: str, phase: str = "", **fields) -> None:
        item.status = status
        if phase:
            item.phase = phase
        for k, v in fields.items():
            setattr(item, k, v)
        if status in TERMINAL:
            item.finishedAt = iso_now_z()
            if item.startedAtMono:
                item.seconds = round(time.monotonic() - item.startedAtMono, 1)
            if status == "failed":                 # kept on disk with its date: batches live in memory only
                from app.services.auto_download import log_failure
                log_failure(item.quality, batch.projectId, item.mediaId, item.error, batch=batch.batchId,
                            seconds=item.seconds)
        self._changed(batch)

    async def _run(self, batch: DownloadBatch, allow_paid: bool) -> None:
        sem = asyncio.Semaphore(batch.concurrency)
        LOG.info(f"Download batch {batch.batchId}: {len(batch.items)} item(s) at {batch.quality}, "
                 f"{batch.concurrency} at a time.")
        self._changed(batch)
        await asyncio.gather(*(self._run_item(batch, it, sem, allow_paid) for it in batch.items),
                             return_exceptions=True)
        batch.status = "done"
        batch.finishedAt = iso_now_z()
        done = sum(1 for i in batch.items if i.status == "done")
        LOG.success(f"Download batch {batch.batchId} finished: {done}/{len(batch.items)} saved.")
        self._changed(batch)

    async def _run_item(self, batch: DownloadBatch, item: DownloadItem, sem: asyncio.Semaphore,
                        allow_paid: bool) -> None:
        from app.engine.batch_download import (UPSCALE_QUALITIES, download_with_quality, is_image,
                                               request_upscale, request_upscale_rpc, save_upscale, wait_upscale)
        from app.engine.human import collect_failure_shots
        collect_failure_shots()
        async with sem:
            item.startedAt = iso_now_z()
            item.startedAtMono = time.monotonic()
            try:
                if item.quality in UPSCALE_QUALITIES and is_image(batch.projectId, item.mediaId):
                    for attempt in range(3):
                        self._set(batch, item, "requesting", "Asking Flow for the upscale" + (f" (try {attempt + 1})" if attempt else ""))
                        r = await request_upscale_rpc(batch.projectId, item.mediaId, item.quality, LOG)
                        if r.get("no_template"):          # the first one goes through the menu, which saves the template
                            # (extension mode: always the menu - a replayed call carries a spent reCAPTCHA token)
                            self._set(batch, item, "requesting", "Opening Flow's download menu" +
                                      ("" if r.get("menuOnly") else " (first upscale: learning the call)"))
                            r = await request_upscale(batch.projectId, item.mediaId, item.quality, LOG)
                        if not r.get("ok"):
                            self._set(batch, item, "failed", "Failed", error=r.get("error"), screenshot=r.get("screenshot"))
                            return
                        self._set(batch, item, "upscaling", f"Google Flow is upscaling ({r.get('chosen')})",
                                  chosen=r.get("chosen"), requestedAt=iso_now_z())
                        a = await wait_upscale(item.mediaId, r["since"])
                        if a.get("ok") or not a.get("retryable"):
                            break
                        LOG.warn(f"Download {item.itemId}: {a.get('error')} Asking Flow again.")
                        from app.services.auto_download import log_failure
                        log_failure(f"{item.quality}-asked-again", batch.projectId, item.mediaId, a.get("error"),
                                    batch=batch.batchId)
                    if not a.get("ok"):
                        self._set(batch, item, "failed", "Failed", error=a.get("error"), flowError=a.get("flowError"))
                        return
                    self._set(batch, item, "saving", "Saving the file", upscaledMediaId=a.get("upscaledId"))
                    out = await asyncio.to_thread(save_upscale, batch.projectId, item.mediaId, a["data"],
                                                  item.quality, item.title)
                    self._set(batch, item, "done", "Saved", path=str(out), filename=out.name, bytes=a["bytes"])
                else:
                    self._set(batch, item, "downloading", f"Downloading ({item.quality})")
                    r = await download_with_quality(batch.projectId, item.mediaId, item.quality,
                                                    allow_paid=allow_paid, log=LOG)
                    if not r.get("ok"):
                        self._set(batch, item, "failed", "Failed", error=r.get("error"), chosen=r.get("chosen"),
                                  screenshot=r.get("screenshot"))
                        return
                    self._set(batch, item, "done", "Saved", path=r.get("path"), filename=r.get("filename"),
                              bytes=r.get("bytes"), chosen=r.get("chosen"))
            except Exception as err:
                LOG.error(f"Download {item.itemId} ({item.mediaId[:8]}) failed: {err}")
                self._set(batch, item, "failed", "Failed", error=str(err))


download_jobs = DownloadJobs()
