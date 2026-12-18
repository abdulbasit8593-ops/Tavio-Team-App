"""The extension link and the DevTools relay (FlowPilot-Extension, 2026-10-28).

    Playwright (engine)  --CDP over ws://127.0.0.1:<port>/ext/cdp-->  CdpRelay  --JSON over /ext/ws-->  extension
                                                                                  (chrome.debugger on FlowPilot's tabs)

ExtensionLink   the one WebSocket of the extension's service worker. Requests carry an id and get one answer:
                  {"type":"cmd","id","tabId","sessionId"?,"method","params"}   a DevTools command for a tab
                  {"type":"job","id","name","args"}                            tabs, windows, attach/detach, cookies
                and the extension pushes {"type":"event"|"detached"|"tab"|"hello"|"ping"|"status"}.
CdpRelay        looks like a whole Chrome to Playwright: it answers the browser-level commands itself (Browser.*,
                Target.*, Storage.getCookies) and forwards every page-level command to the tab it belongs to. Only the
                tabs FlowPilot opened (Target.createTarget -> a new FlowPilot window) are ever announced; the user's
                own tabs are never attached.
"""
from __future__ import annotations

import asyncio
import base64
import itertools
import json
import time
from collections import deque
from dataclasses import dataclass, field

from fastapi import WebSocket, WebSocketDisconnect

from app.logger import LOG

CMD_TIMEOUT_S = 180.0
TRACE_RPCS: tuple = ()     # diagnostics: e.g. ("rpcids=ogiZ0b",) logs every relayed network event of those requests
JOB_TIMEOUT_S = 45.0
EXT_PROTOCOL = 1


class BridgeError(RuntimeError):
    pass


NOT_CONNECTED = ("The FlowPilot extension is not connected. Open Chrome (the one with the FlowPilot extension) - "
                 "it connects by itself within a few seconds.")


class ExtensionLink:
    def __init__(self) -> None:
        self.ws: WebSocket | None = None
        self.info: dict = {}
        self.status: dict = {}
        self.connected_at: float | None = None
        self.last_seen: float = 0.0
        self._seq = itertools.count(1)
        self._pending: dict[int, asyncio.Future] = {}
        self._send_lock: asyncio.Lock | None = None
        self.relay: CdpRelay | None = None
        self.stats = {"commands": 0, "jobs": 0, "events": 0, "errors": 0, "connects": 0}
        self._waiters: list[asyncio.Future] = []

    @property
    def connected(self) -> bool:
        return self.ws is not None

    def public(self) -> dict:
        return {"connected": self.connected, "since": self.connected_at, "lastSeen": self.last_seen,
                "extension": {k: self.info.get(k) for k in ("version", "product", "userAgent", "protocol")},
                "stats": dict(self.stats)}

    async def wait_connected(self, timeout_s: float) -> bool:
        if self.connected:
            return True
        fut = asyncio.get_running_loop().create_future()
        self._waiters.append(fut)
        try:
            await asyncio.wait_for(fut, timeout_s)
            return True
        except asyncio.TimeoutError:
            return False
        finally:
            if fut in self._waiters:
                self._waiters.remove(fut)

    async def serve(self, ws: WebSocket) -> None:
        await ws.accept()
        if self._send_lock is None:
            self._send_lock = asyncio.Lock()
        if self.ws is not None and time.time() - self.last_seen < 45:
            # one Chrome at a time: a second Chrome with the extension would otherwise keep taking over from the first
            await ws.close(code=4409, reason="Another Chrome is already connected to FlowPilot.")
            return
        old, self.ws = self.ws, ws
        if old is not None:
            try:
                await old.close(code=4000, reason="replaced by a newer connection")
            except Exception:
                pass
        self.connected_at = time.time()
        self.last_seen = time.time()
        self.stats["connects"] += 1
        try:
            while True:
                text = await ws.receive_text()
                self.last_seen = time.time()
                try:
                    msg = json.loads(text)
                except Exception:
                    continue
                await self._on_message(ws, msg)
        except WebSocketDisconnect:
            pass
        except Exception as err:
            LOG.warn(f"Extension link error: {err}")
        finally:
            if self.ws is ws:
                self.ws = None
                self.connected_at = None
                for fut in list(self._pending.values()):
                    if not fut.done():
                        fut.set_result({"error": "The FlowPilot extension disconnected."})
                self._pending.clear()
                LOG.warn("The FlowPilot extension disconnected (Chrome closed, or the extension restarted).")
                if self.relay:
                    await self.relay.on_extension_gone()
                _fire_status()

    async def _on_message(self, ws: WebSocket, msg: dict) -> None:
        kind = msg.get("type")
        if kind == "res":
            fut = self._pending.pop(int(msg.get("id") or 0), None)
            if fut is not None and not fut.done():
                fut.set_result(msg)
        elif kind == "event":
            self.stats["events"] += 1
            if self.relay:
                await self.relay.on_event(msg)
        elif kind == "detached":
            if self.relay:
                await self.relay.on_detached(msg)
        elif kind == "tab":
            if self.relay:
                self.relay.on_tab_update(msg)
        elif kind == "download":
            if self.relay:
                await self.relay.on_download(msg)
        elif kind == "hello":
            self.info = msg
            LOG.success(f"The FlowPilot extension connected ({msg.get('product') or 'Chrome'}, extension "
                        f"{msg.get('version') or '?'}).")
            for fut in list(self._waiters):
                if not fut.done():
                    fut.set_result(True)
            _fire_status()
            from app.bridge import engine
            asyncio.get_running_loop().create_task(engine.on_extension_connected())
        elif kind == "log":
            LOG.info(f"Extension: {str(msg.get('text'))[:300]}")
        elif kind == "ping":
            await self._send({"type": "pong", "t": msg.get("t")})
        elif kind == "status":
            self.status = msg.get("status") or {}

    async def _send(self, msg: dict) -> None:
        ws = self.ws
        if ws is None:
            raise BridgeError(NOT_CONNECTED)
        async with self._send_lock:
            await ws.send_text(json.dumps(msg, separators=(",", ":")))

    async def request(self, msg: dict, timeout_s: float) -> dict:
        if self.ws is None:
            raise BridgeError(NOT_CONNECTED)
        mid = next(self._seq)
        msg["id"] = mid
        fut = asyncio.get_running_loop().create_future()
        self._pending[mid] = fut
        try:
            await self._send(msg)
            return await asyncio.wait_for(fut, timeout_s)
        except asyncio.TimeoutError:
            self.stats["errors"] += 1
            return {"error": f"The extension did not answer {msg.get('method') or msg.get('name')} within {int(timeout_s)} s."}
        finally:
            self._pending.pop(mid, None)

    async def job(self, name: str, timeout_s: float = JOB_TIMEOUT_S, **args) -> dict:
        self.stats["jobs"] += 1
        res = await self.request({"type": "job", "name": name, "args": args}, timeout_s)
        if res.get("error"):
            self.stats["errors"] += 1
            raise BridgeError(str(res["error"]))
        return res.get("result") or {}

    async def cdp(self, tab_id: int, method: str, params: dict | None, session_id: str | None = None,
                  timeout_s: float = CMD_TIMEOUT_S) -> dict:
        """Raw answer {result} or {error}; never raises."""
        self.stats["commands"] += 1
        msg = {"type": "cmd", "tabId": tab_id, "method": method, "params": params or {}}
        if session_id:
            msg["sessionId"] = session_id
        try:
            return await self.request(msg, timeout_s)
        except BridgeError as err:
            return {"error": str(err)}


@dataclass
class Tab:
    tab_id: int
    target_id: str
    session: str                       # the session id Playwright knows this tab by
    url: str = ""
    title: str = ""
    window_id: int | None = None
    announced: bool = False
    extra: set = field(default_factory=set)


def _err(message: str, code: int = -32000) -> dict:
    return {"code": code, "message": message}


class CdpRelay:
    """One Playwright connection at a time (the engine's)."""

    def __init__(self, link: ExtensionLink) -> None:
        self.link = link
        link.relay = self
        self.pw: WebSocket | None = None
        self.tabs: dict[int, Tab] = {}
        self.sessions: dict[str, int] = {}        # Playwright-facing session (primary or extra) -> tab
        self.children: dict[str, int] = {}        # Chrome's child sessions (iframes, workers) -> tab
        self._send_lock: asyncio.Lock | None = None
        self._extra_seq = itertools.count(1)
        self.browser_sessions: set[str] = set()   # Target.attachToBrowserTarget sessions: answered like the root
        self.auto_attach = False
        self.download_path: str | None = None      # Playwright's Browser.setDownloadBehavior
        self.download_events = False
        self.downloads: dict[str, dict] = {}       # guid -> {url, at} for downloads the engine is waiting for
        self._traced: dict[str, float] = {}
        self._feed: dict[tuple, dict] = {}         # (tab, requestId) -> a Flow answer being copied as it arrives
        self.feed_stats = {"streamed": 0, "read": 0, "fallback": 0, "missed": 0, "lastMiss": None,
                           "failed": 0, "lastFailed": None, "salvaged": 0}
        self.feed_log: deque = deque(maxlen=40)    # generation requests of the page: what the relay saw of each
        try:
            from app.services import flow_rpc
            flow_rpc.EXTERNAL_FEED = True
        except Exception:  # noqa: BLE001
            pass

    def public(self) -> dict:
        return {"playwright": self.pw is not None, "feed": dict(self.feed_stats), "feedLog": list(self.feed_log),
                "tabs": [{"tabId": t.tab_id, "url": t.url[:200], "title": t.title[:120], "windowId": t.window_id}
                         for t in self.tabs.values()]}

    # ------------------------------------------------------------------ Playwright side
    async def serve(self, ws: WebSocket) -> None:
        await ws.accept()
        if self._send_lock is None:
            self._send_lock = asyncio.Lock()
        old, self.pw = self.pw, ws
        if old is not None:
            try:
                await old.close()
            except Exception:
                pass
        self.tabs.clear()
        self.sessions.clear()
        self.children.clear()
        self.browser_sessions.clear()
        self.auto_attach = False
        try:
            while True:
                text = await ws.receive_text()
                try:
                    msg = json.loads(text)
                except Exception:
                    continue
                asyncio.get_running_loop().create_task(self._handle(ws, msg))
        except WebSocketDisconnect:
            pass
        except Exception as err:
            LOG.warn(f"DevTools relay: Playwright connection error: {err}")
        finally:
            if self.pw is ws:
                self.pw = None
                self.auto_attach = False

    async def _to_pw(self, msg: dict, ws: WebSocket | None = None) -> None:
        ws = ws or self.pw
        if ws is None:
            return
        try:
            async with self._send_lock:
                await ws.send_text(json.dumps(msg, separators=(",", ":")))
        except Exception:
            pass

    async def _handle(self, ws: WebSocket, msg: dict) -> None:
        mid = msg.get("id")
        method = msg.get("method") or ""
        params = msg.get("params") or {}
        sid = msg.get("sessionId")
        try:
            if not sid or sid in self.browser_sessions:
                res = await self._root(method, params)
            else:
                res = await self._session(sid, method, params)
        except BridgeError as err:
            res = {"error": _err(str(err))}
        except Exception as err:
            LOG.warn(f"DevTools relay: {method} failed: {err}")
            res = {"error": _err(f"{method}: {err}")}
        out = {"id": mid}
        if sid:
            out["sessionId"] = sid
        if "error" in res and res["error"] is not None:
            e = res["error"]
            out["error"] = e if isinstance(e, dict) else _err(str(e))
        else:
            out["result"] = res.get("result") or {}
        await self._to_pw(out, ws)

    def _tab_by_target(self, target_id: str | None) -> Tab | None:
        return next((t for t in self.tabs.values() if t.target_id == target_id), None)

    def _target_info(self, t: Tab) -> dict:
        return {"targetId": t.target_id, "type": "page", "title": t.title, "url": t.url or "about:blank",
                "attached": True, "canAccessOpener": False, "browserContextId": "flowpilot-default"}

    async def _announce(self, t: Tab) -> None:
        if t.announced or not self.auto_attach:
            return
        t.announced = True
        await self._to_pw({"method": "Target.attachedToTarget", "params": {
            "sessionId": t.session, "targetInfo": self._target_info(t), "waitingForDebugger": False}})

    async def _adopt(self, info: dict) -> Tab:
        """Attach (or re-attach, which resets what an earlier Playwright left behind) and register a tab."""
        tab_id = int(info["tabId"])
        r = await self.link.job("attach", tabId=tab_id, fresh=True)
        t = Tab(tab_id=tab_id, target_id=r.get("targetId") or info.get("targetId") or f"tab-{tab_id}",
                session=f"fp-tab-{tab_id}-{int(time.time() * 1000) % 100000}", url=r.get("url") or info.get("url") or "",
                title=r.get("title") or info.get("title") or "", window_id=r.get("windowId") or info.get("windowId"))
        self.tabs[tab_id] = t
        self.sessions[t.session] = tab_id
        return t

    async def _root(self, method: str, p: dict) -> dict:
        if method == "Browser.getVersion":
            info = self.link.info
            if not self.link.connected:
                raise BridgeError(NOT_CONNECTED)
            return {"result": {"protocolVersion": "1.3", "product": info.get("product") or "Chrome/140.0.0.0",
                               "revision": "", "userAgent": info.get("userAgent") or "Mozilla/5.0 Chrome",
                               "jsVersion": ""}}
        if method == "Browser.setDownloadBehavior":
            self.download_path = p.get("downloadPath")
            self.download_events = bool(p.get("eventsEnabled"))
            return {"result": {}}
        if method == "Browser.cancelDownload":
            self.downloads.pop(p.get("guid"), None)
            return {"result": {}}
        if method in ("Browser.grantPermissions", "Browser.resetPermissions",
                      "Browser.setPermission", "Target.setDiscoverTargets", "Storage.setCookies",
                      "Storage.clearCookies", "Browser.crash"):
            return {"result": {}}
        if method == "Browser.close":
            return {"result": {}}                          # never closes the user's Chrome
        if method.startswith("Browser."):
            return await self._browser_method(None, method, p)
        if method == "Target.setAutoAttach":
            self.auto_attach = bool(p.get("autoAttach"))
            if self.auto_attach:
                try:
                    owned = (await self.link.job("listTabs")).get("tabs") or []
                except BridgeError:
                    owned = []
                for info in owned:
                    try:
                        t = await self._adopt(info)
                        await self._announce(t)
                    except BridgeError as err:
                        LOG.warn(f"DevTools relay: could not attach FlowPilot tab {info.get('tabId')}: {err}")
            return {"result": {}}
        if method == "Target.getTargetInfo":
            t = self._tab_by_target(p.get("targetId"))
            if t:
                return {"result": {"targetInfo": self._target_info(t)}}
            return {"result": {"targetInfo": {"targetId": "flowpilot-browser", "type": "browser", "title": "",
                                              "url": "", "attached": True, "canAccessOpener": False}}}
        if method == "Target.getTargets":
            return {"result": {"targetInfos": [self._target_info(t) for t in self.tabs.values()]}}
        if method == "Target.getBrowserContexts":
            return {"result": {"browserContextIds": []}}
        if method == "Target.createTarget":
            r = await self.link.job("createTab", timeout_s=60, url=p.get("url") or "about:blank",
                                    newWindow=p.get("newWindow", True), background=bool(p.get("background")))
            t = await self._adopt(r)
            await self._announce(t)
            return {"result": {"targetId": t.target_id}}
        if method == "Target.closeTarget":
            t = self._tab_by_target(p.get("targetId"))
            if not t:
                return {"result": {"success": False}}
            try:
                await self.link.job("closeTab", tabId=t.tab_id)
            except BridgeError:
                pass
            await self._forget(t.tab_id)
            return {"result": {"success": True}}
        if method == "Target.activateTarget":
            t = self._tab_by_target(p.get("targetId"))
            if t:
                await self.link.job("activateTab", tabId=t.tab_id)
            return {"result": {}}
        if method == "Target.attachToBrowserTarget":
            sid = f"fp-browser-{next(self._extra_seq)}"
            self.browser_sessions.add(sid)
            return {"result": {"sessionId": sid}}
        if method == "Target.attachToTarget":
            t = self._tab_by_target(p.get("targetId"))
            if not t:
                return {"error": _err(f"No FlowPilot tab with target {p.get('targetId')}")}
            sid = f"fp-extra-{next(self._extra_seq)}"
            self.sessions[sid] = t.tab_id
            t.extra.add(sid)
            return {"result": {"sessionId": sid}}
        if method == "Target.detachFromTarget":
            sid = p.get("sessionId")
            self.browser_sessions.discard(sid)
            tab_id = self.sessions.get(sid)
            if tab_id is not None and tab_id in self.tabs and sid != self.tabs[tab_id].session:
                self.sessions.pop(sid, None)
                self.tabs[tab_id].extra.discard(sid)
            return {"result": {}}
        if method == "Storage.getCookies":
            t = next(iter(self.tabs.values()), None)
            if not t:
                return {"result": {"cookies": []}}
            r = await self.link.cdp(t.tab_id, "Network.getCookies", {})
            return {"result": {"cookies": (r.get("result") or {}).get("cookies") or []}}
        if method == "Target.createBrowserContext":
            return {"error": _err("FlowPilot's extension works in the user's own Chrome profile only.")}
        return {"error": _err(f"'{method}' is not available through the FlowPilot extension.", -32601)}

    async def _browser_method(self, tab: Tab | None, method: str, p: dict) -> dict:
        """Chrome's Browser domain is not open to extensions; windows are handled with chrome.windows instead."""
        if method == "Browser.getWindowForTarget":
            t = self._tab_by_target(p.get("targetId")) if p.get("targetId") else tab
            if not t:
                return {"error": _err("No such FlowPilot tab.")}
            r = await self.link.job("windowForTab", tabId=t.tab_id)
            t.window_id = r.get("windowId")
            return {"result": {"windowId": r.get("windowId"), "bounds": r.get("bounds") or {}}}
        if method == "Browser.getWindowBounds":
            r = await self.link.job("windowBounds", windowId=p.get("windowId"))
            return {"result": {"bounds": r.get("bounds") or {}}}
        if method == "Browser.setWindowBounds":
            await self.link.job("setWindowBounds", windowId=p.get("windowId"), bounds=p.get("bounds") or {})
            return {"result": {}}
        if method == "Browser.getVersion":
            return await self._root(method, p)
        return {"result": {}}

    async def _session(self, sid: str, method: str, p: dict) -> dict:
        tab_id = self.sessions.get(sid)
        child = None
        if tab_id is None:
            tab_id = self.children.get(sid)
            child = sid
        if tab_id is None or tab_id not in self.tabs:
            return {"error": _err(f"Session {sid} is gone (the tab was closed or detached).")}
        tab = self.tabs[tab_id]
        if method.startswith("Browser."):
            return await self._browser_method(tab, method, p)
        if method == "Page.bringToFront" and not child:
            # activate the tab inside its own FlowPilot window, never pull the window in front of the user's work
            await self.link.job("activateTab", tabId=tab_id)
            return {"result": {}}
        if method == "Page.close" and not child:
            try:
                await self.link.job("closeTab", tabId=tab_id)
            finally:
                await self._forget(tab_id)
            return {"result": {}}
        if method == "Target.setAutoAttach":
            # never leave a frame or worker paused on start: a lost child session would freeze Flow's page
            p = {**p, "waitForDebuggerOnStart": False}
        if method == "DOM.setFileInputFiles":
            return {"error": _err("Local file paths cannot be handed to Chrome through the extension; "
                                  "files are sent as data instead (connect_over_cdp is_local=False).")}
        timeout = CMD_TIMEOUT_S
        if method in ("Runtime.runIfWaitingForDebugger", "Target.setAutoAttach", "Page.setLifecycleEventsEnabled"):
            timeout = 20.0
        return await self.link.cdp(tab_id, method, p, session_id=child, timeout_s=timeout)

    # ------------------------------------------------------------------ extension side
    async def on_event(self, msg: dict) -> None:
        tab_id = msg.get("tabId")
        t = self.tabs.get(tab_id) if tab_id is not None else None
        if t is None or not t.announced:
            return
        method = msg.get("method") or ""
        params = msg.get("params") or {}
        child = msg.get("sessionId")
        if method == "Target.attachedToTarget" and params.get("sessionId"):
            self.children[params["sessionId"]] = tab_id
        elif method == "Target.detachedFromTarget" and params.get("sessionId"):
            self.children.pop(params["sessionId"], None)
        elif method == "Page.frameNavigated" and not child and not (params.get("frame") or {}).get("parentId"):
            t.url = (params.get("frame") or {}).get("url") or t.url
        elif method == "Page.downloadWillBegin":
            await self._download_began(params)
        if child and method == "Network.requestWillBeSent" and "rpcids=ogiZ0b" in ((params.get("request") or {}).get("url") or ""):
            self.feed_log.append({"at": time.strftime("%H:%M:%S"), "rid": params.get("requestId"), "tab": tab_id,
                                  "ev": ["sent from a child session (a worker or frame): not read"]})
        if not child and method.startswith("Network."):
            self._feed_event(t, method, params)
            if method == "Network.dataReceived" and "data" in params:
                params = {k: v for k, v in params.items() if k != "data"}     # Playwright never needs the bytes
        if TRACE_RPCS:
            rid = params.get("requestId")
            if method == "Network.requestWillBeSent" and any(r in ((params.get("request") or {}).get("url") or "") for r in TRACE_RPCS):
                self._traced[rid] = time.time()
            if rid in self._traced:
                LOG.info(f"[trace] {method} {rid} child={bool(child)} +{time.time() - self._traced[rid]:.1f}s "
                         f"{str({k: params.get(k) for k in ('type', 'hasExtraInfo', 'errorText', 'encodedDataLength')})[:160]}")
        elif method == "Page.downloadProgress" and params.get("guid") in self.downloads \
                and params.get("state") == "inProgress":
            await self._to_pw({"method": "Browser.downloadProgress", "params": params})
        await self._to_pw({"method": method, "params": params, "sessionId": child or t.session})

    # ------------------------------------------------------------------ Flow's answers, copied as they arrive
    FEED_PART = "/data/batchexecute"

    def _feed_event(self, t: Tab, method: str, params: dict) -> None:
        rid = params.get("requestId")
        if not rid:
            return
        key = (t.tab_id, rid)
        if method == "Network.requestWillBeSent":
            req = params.get("request") or {}
            url = req.get("url") or ""
            if self.FEED_PART not in url or req.get("method") != "POST":
                return
            if key in self._feed:
                self._note(self._feed[key], "sent again with the same id")
                return
            from app.services import flow_rpc
            if flow_rpc._is_own_call(url):
                return                                   # call_rpc reads its own answers
            rec = {"url": url, "post": req.get("postData"), "hasPost": bool(req.get("hasPostData")), "chunks": [],
                   "status": 0, "streaming": False, "at": time.time()}
            m = flow_rpc.RPCID_RE.search(url)
            if m and (m.group(1) in flow_rpc.SUBMIT_RPCS or m.group(1) == "SPrCad"):    # upscales are traced too
                q = flow_rpc.REQID_RE.search(url)
                rec["log"] = {"at": time.strftime("%H:%M:%S"), "rpc": m.group(1), "reqid": q.group(1) if q else None,
                              "rid": rid, "tab": t.tab_id, "ev": []}
                self.feed_log.append(rec["log"])
            rec["start"] = asyncio.get_running_loop().create_task(self._feed_stream(t.tab_id, rid, rec))
            self._feed[key] = rec
            if len(self._feed) > 400:                    # answers that never finished (a tab closed mid-way)
                for k in [k for k, v in self._feed.items() if time.time() - v["at"] > 900]:
                    self._feed.pop(k, None)
            return
        rec = self._feed.get(key)
        if rec is None:
            return
        if method != "Network.dataReceived":
            self._note(rec, method.split(".", 1)[1] + (f" {(params.get('response') or {}).get('status')}"
                                                       if method == "Network.responseReceived" else ""))
        if method == "Network.responseReceived":
            rec["status"] = (params.get("response") or {}).get("status") or 0
        elif method == "Network.dataReceived":
            if params.get("data"):
                rec["chunks"].append(params["data"])
        elif method == "Network.loadingFinished":
            self._feed.pop(key, None)
            asyncio.get_running_loop().create_task(self._feed_done(t.tab_id, rid, rec))
        elif method == "Network.loadingFailed":
            self._feed.pop(key, None)
            came = 200 <= int(rec.get("status") or 0) < 300 and bool(rec["chunks"])
            self._feed_failed(rec, params, came)
            if came:
                asyncio.get_running_loop().create_task(self._feed_salvage(t.tab_id, rid, rec))

    @staticmethod
    def _note(rec: dict, what: str) -> None:
        if rec.get("log") is not None and len(rec["log"]["ev"]) < 30:
            rec["log"]["ev"].append(f"+{time.time() - rec['at']:.1f}s {what}")

    def _feed_failed(self, rec: dict, params: dict, came: bool = False) -> None:
        """A request of Flow's page that ended without an answer (2026-10-28: about 1 in 6 answers to Generate never
        reached the feed). Counted in relay.feed; a generation request is also logged. `came`: its answer's bytes had
        arrived first (_feed_salvage reads them)."""
        from app.services import flow_rpc
        m = flow_rpc.RPCID_RE.search(rec.get("url") or "")
        rpc = m.group(1) if m else "?"
        why = (f"{params.get('errorText') or 'failed'}{' (canceled)' if params.get('canceled') else ''}"
               f"{' blocked: ' + str(params.get('blockedReason')) if params.get('blockedReason') else ''}")
        self._note(rec, f"failed: {why}" + (f" after {sum(len(c) for c in rec['chunks']) * 3 // 4} bytes of the answer came"
                                             if came else ""))
        self.feed_stats["failed"] = self.feed_stats.get("failed", 0) + 1
        self.feed_stats["lastFailed"] = f"{rpc} after {time.time() - rec['at']:.0f} s: {why}"
        if rpc in flow_rpc.SUBMIT_RPCS and not came:
            LOG.warn(f"Flow's page got no answer to a generation request ({rpc}, {time.time() - rec['at']:.0f} s after it "
                     f"was sent: {why}); its outputs are read from the project's records.")

    async def _feed_salvage(self, tab_id: int, rid: str, rec: dict) -> None:
        """Chrome called the request canceled after its answer had come (2026-10-29: about 1 in 6 answers to Generate,
        and upscale answers whose picture Flow's page still downloaded - the upscale was then asked again). Flow's page
        reads what it needs and lets go, so an answer whose envelope is whole is handed in like any other."""
        from app.services import flow_rpc
        try:
            await asyncio.wait_for(asyncio.shield(rec["start"]), 15)
        except Exception:  # noqa: BLE001
            pass
        try:
            text = b"".join(base64.b64decode(c) for c in rec["chunks"]).decode("utf-8", "replace")
        except Exception:  # noqa: BLE001
            text = ""
        m = flow_rpc.RPCID_RE.search(rec.get("url") or "")
        rpc = m.group(1) if m else "?"
        if not flow_rpc.whole_answer(text):
            self._note(rec, f"{len(text)} chars came, not a whole answer: not used")
            if rpc in flow_rpc.SUBMIT_RPCS:
                LOG.warn(f"Flow's page got no whole answer to a generation request ({rpc}); its outputs are read from "
                         f"the project's records.")
            return
        self.feed_stats["salvaged"] = self.feed_stats.get("salvaged", 0) + 1
        self._note(rec, f"read {len(text)} chars that came before the cancel")
        await self._hand_in(tab_id, rid, rec, text)

    async def _feed_stream(self, tab_id: int, rid: str, rec: dict) -> None:
        """Ask Chrome to send this answer's bytes with its dataReceived events (and what it already has)."""
        r = await self.link.cdp(tab_id, "Network.streamResourceContent", {"requestId": rid}, timeout_s=15)
        res = r.get("result")
        if res is not None:
            rec["streaming"] = True
            if res.get("bufferedData"):
                rec["chunks"].insert(0, res["bufferedData"])
        else:
            rec["streamError"] = str((r.get("error") or {}).get("message") or r.get("error") or "")[:160]
        self._note(rec, "streaming on" if res is not None else f"no streaming: {rec['streamError']}")

    async def _feed_done(self, tab_id: int, rid: str, rec: dict) -> None:
        try:
            await asyncio.wait_for(asyncio.shield(rec["start"]), 15)
        except Exception:  # noqa: BLE001
            pass
        text = None
        if rec.get("streaming"):
            try:
                text = b"".join(base64.b64decode(c) for c in rec["chunks"]).decode("utf-8", "replace")
                self.feed_stats["streamed"] += 1
            except Exception:  # noqa: BLE001
                text = None
        if text is None:                                 # no streaming (it finished first): ask for it afterwards
            r = await self.link.cdp(tab_id, "Network.getResponseBody", {"requestId": rid}, timeout_s=20)
            res = r.get("result")
            if res is not None:
                body = res.get("body") or ""
                text = base64.b64decode(body).decode("utf-8", "replace") if res.get("base64Encoded") else body
                self.feed_stats["fallback"] += 1
        self._note(rec, f"read {len(text)} chars" if text is not None else "body not readable")
        if text is None:
            self.feed_stats["missed"] += 1
            self.feed_stats["lastMiss"] = f"{rec['url'][60:110]} ({rec.get('streamError') or 'no body'})"
            return
        await self._hand_in(tab_id, rid, rec, text)

    async def _hand_in(self, tab_id: int, rid: str, rec: dict, text: str) -> None:
        post = rec.get("post")
        if post is None and rec.get("hasPost"):
            r = await self.link.cdp(tab_id, "Network.getRequestPostData", {"requestId": rid}, timeout_s=10)
            post = (r.get("result") or {}).get("postData")
        self.feed_stats["read"] += 1
        try:
            from app.services import flow_rpc
            await flow_rpc.ingest_answer(rec["url"], int(rec.get("status") or 200), post or "", text)
            self._note(rec, "handed to the tracker")
        except Exception as err:  # noqa: BLE001
            self._note(rec, f"not taken: {err}")
            LOG.warn(f"Flow data feed: could not take an answer from the extension: {err}")

    # ------------------------------------------------------------------ downloads
    # Chrome's Browser domain (where Playwright hears about downloads) is closed to extensions. A download the ENGINE
    # is waiting for (STATE.capturing_downloads > 0) is rebuilt from the tab's Page.downloadWillBegin and the
    # extension's chrome.downloads report: the finished file is moved from the user's Downloads folder to where
    # Playwright expects it (<downloadPath>/<guid>), then Playwright gets Browser.downloadProgress "completed". Any other
    # download (the user's own) stays an ordinary Chrome download.
    async def _download_began(self, params: dict) -> None:
        from app.engine.state import STATE
        guid = params.get("guid")
        LOG.info(f"Download started in a FlowPilot tab: {params.get('suggestedFilename') or params.get('url', '')[:60]} "
                 f"({'FlowPilot takes it' if STATE.capturing_downloads > 0 else 'left to Chrome'}).")
        if not guid or not self.download_path or not self.download_events or STATE.capturing_downloads <= 0:
            return
        self.downloads[guid] = {"url": params.get("url"), "at": time.time()}
        await self._to_pw({"method": "Browser.downloadWillBegin", "params": {
            "frameId": params.get("frameId"), "guid": guid, "url": params.get("url"),
            "suggestedFilename": params.get("suggestedFilename") or ""}})

    async def on_download(self, msg: dict) -> None:
        guid = msg.get("guid")
        d = self.downloads.get(guid)
        if d is None:
            return
        state = msg.get("state")
        if state == "in_progress":
            d["itemId"] = msg.get("id")
            return
        self.downloads.pop(guid, None)
        if state != "complete" or not msg.get("filename"):
            await self._to_pw({"method": "Browser.downloadProgress", "params": {
                "guid": guid, "totalBytes": 0, "receivedBytes": 0, "state": "canceled"}})
            return
        import shutil
        from pathlib import Path
        src, dst = Path(msg["filename"]), Path(self.download_path) / guid
        try:
            dst.parent.mkdir(parents=True, exist_ok=True)
            await asyncio.to_thread(shutil.move, str(src), str(dst))
            size = dst.stat().st_size
        except Exception as err:
            LOG.warn(f"Could not take the downloaded file {src.name}: {err}")
            await self._to_pw({"method": "Browser.downloadProgress", "params": {
                "guid": guid, "totalBytes": 0, "receivedBytes": 0, "state": "canceled"}})
            return
        await self._to_pw({"method": "Browser.downloadProgress", "params": {
            "guid": guid, "totalBytes": size, "receivedBytes": size, "state": "completed"}})
        LOG.info(f"FlowPilot took the download {src.name} ({size:,} bytes); it is not left in your Downloads folder.")

        async def _erase() -> None:          # only the line in Chrome's download list; never waited for
            try:
                await self.link.job("eraseDownload", timeout_s=10, id=msg.get("id"))
            except BridgeError:
                pass
        asyncio.get_running_loop().create_task(_erase())

    async def on_detached(self, msg: dict) -> None:
        tab_id = msg.get("tabId")
        if tab_id in self.tabs:
            LOG.warn(f"FlowPilot tab {tab_id} was detached ({msg.get('reason') or 'no reason'}).")
            await self._forget(tab_id)

    def on_tab_update(self, msg: dict) -> None:
        t = self.tabs.get(msg.get("tabId"))
        if t:
            t.url = msg.get("url") or t.url
            t.title = msg.get("title") or t.title
            t.window_id = msg.get("windowId") or t.window_id

    async def _forget(self, tab_id: int) -> None:
        t = self.tabs.pop(tab_id, None)
        if not t:
            return
        for sid in [t.session, *t.extra]:
            self.sessions.pop(sid, None)
        for sid in [s for s, tid in self.children.items() if tid == tab_id]:
            self.children.pop(sid, None)
        if t.announced:
            await self._to_pw({"method": "Target.detachedFromTarget",
                               "params": {"sessionId": t.session, "targetId": t.target_id}})

    async def on_extension_gone(self) -> None:
        for tab_id in list(self.tabs):
            await self._forget(tab_id)
        ws, self.pw = self.pw, None
        if ws is not None:
            try:
                await ws.close()
            except Exception:
                pass


def _fire_status() -> None:
    try:
        from app.ws import fire_status
        fire_status()
    except Exception:
        pass


LINK = ExtensionLink()
RELAY = CdpRelay(LINK)
