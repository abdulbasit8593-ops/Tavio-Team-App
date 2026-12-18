"""The helper's HTTP app: the small local API of docs/v2/FLOW.md, behind the token, plus the two WebSocket routes of
the bridge (/ext/ws for the extension, /ext/cdp for the helper's own Playwright).

Who may call:
  HTTP      only a program on this computer that knows the token (header X-Flow-Token). A request that carries a
            browser Origin is refused whatever its token: no web page drives the helper. The Host must be 127.0.0.1 or
            localhost (a name pointed at 127.0.0.1 by a web page's DNS is refused).
  /ext/ws   only a browser extension (Origin chrome-extension://...), as in FlowPilot (app/bridge/routes.py).
  /ext/cdp  only this process's own Playwright (no Origin + a per-process secret).
"""
from __future__ import annotations

import asyncio
import hmac
import json
import os
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse

from app.config import CFG, ENV_TOKEN
from app.logger import LOG, SILENT
from tavio import APP_NAME, TOKEN_HEADER, VERSION
from tavio import texts as T

CFG.ensure_dirs()
SERVER: dict = {"uvicorn": None}          # tavio_flow_helper.py puts the running uvicorn.Server here (POST /api/shutdown)


def _fail(status: int, code: str, text: str, **extra) -> JSONResponse:
    return JSONResponse(status_code=status, content={"ok": False, "error": T.make_error(code, text, **extra)})


class Guard:
    """Token + origin + host check for every HTTP request (WebSockets have their own checks in app/bridge/routes.py)."""

    def __init__(self, app, token: str) -> None:
        self.app = app
        self.token = token

    async def __call__(self, scope, receive, send):
        if scope["type"] != "http":
            return await self.app(scope, receive, send)
        headers = {k.decode("latin-1").lower(): v.decode("latin-1") for k, v in scope.get("headers") or []}
        host = (headers.get("host") or "").rsplit(":", 1)[0].strip("[]").lower()
        if headers.get("origin"):
            res = _fail(403, "FOREIGN_ORIGIN", "Web pages may not call the Tavio Flow helper.", kind="refused", next_action="give_up")
        elif host not in ("127.0.0.1", "localhost", "::1"):
            res = _fail(403, "FOREIGN_HOST", "The Tavio Flow helper only answers on 127.0.0.1.", kind="refused", next_action="give_up")
        elif not self.token or not hmac.compare_digest(headers.get(TOKEN_HEADER.lower(), ""), self.token):
            res = _fail(401, "BAD_TOKEN", f"The {TOKEN_HEADER} header is missing or wrong.", kind="refused", next_action="give_up")
        else:
            return await self.app(scope, receive, send)
        await res(scope, receive, send)


@asynccontextmanager
async def lifespan(app: FastAPI):
    from app.mcp.dispatcher import dispatcher
    from app.services import accounts as accounts_service
    from app.services import auto_download
    from app.services.generation_tracker import generation_tracker
    from tavio.takes import takes

    accounts_service.wire()             # Flow's own traffic says who is signed in and the credits
    generation_tracker.wire()           # ... and how every generation goes
    auto_download.wire()                # every finished output is saved by its signed URL at once
    tasks = [asyncio.create_task(dispatcher.run()), asyncio.create_task(takes.run()),
             asyncio.create_task(_connect_at_start()), asyncio.create_task(_tell_extension()),
             asyncio.create_task(_watch_sign_in())]
    try:
        from app.engine.human import prune_screenshots
        prune_screenshots()
    except Exception:  # noqa: BLE001
        pass
    LOG.success(f"{APP_NAME} {VERSION} listens on http://127.0.0.1:{CFG.port} (data: {CFG.dataDir}).")
    try:
        yield
    finally:
        for t in tasks:
            t.cancel()
        try:
            from app.engine.browser import close_browser
            from app.engine.state import STATE
            await asyncio.wait_for(close_browser(SILENT), 10)      # lets go of Chrome; its tabs stay open
            if STATE.playwright:
                await asyncio.wait_for(STATE.playwright.stop(), 10)
        except Exception:  # noqa: BLE001
            pass
        LOG.info(f"{APP_NAME} stopped.")


async def _connect_at_start() -> None:
    """Connect to Chrome when the extension is already there (it also connects by itself whenever the extension
    arrives: app/bridge/engine.on_extension_connected), then the warm-up: who is signed in, credits, the project list."""
    from app.services.warmup import warmup
    await asyncio.sleep(1.0)
    try:
        from app.engine.browser import launch_browser
        r = await launch_browser(CFG, LOG)
        if not r.get("ok"):
            LOG.info(f"Chrome is not connected yet: {r.get('error')}")
    except Exception as err:  # noqa: BLE001
        LOG.warn(f"Could not connect to Chrome: {err}")
    warmup.trigger("startup")


async def _tell_extension() -> None:
    """The extension's popup shows what the helper knows. It cannot call the HTTP API (it has no token), so the helper
    sends a few plain words over the extension's own socket every few seconds."""
    from app.bridge.relay import LINK
    from tavio.status import status_view
    last = None
    while True:
        await asyncio.sleep(3.0)
        if not LINK.connected:
            last = None
            continue
        try:
            s = await status_view()
            info = {"type": "info", "app": "Tavio Generator", "helper": VERSION, "ready": s["ready"], "text": s["text"],
                    "signedIn": s.get("signed_in"), "account": (s.get("account") or {}).get("email"),
                    "state": s["flow"]["state"], "paused": bool(s["queue"].get("paused")),
                    "queued": s["queue"].get("queued"), "running": s["queue"].get("running")}
            if info != last:
                await LINK._send(info)
                last = info
        except Exception:  # noqa: BLE001 - the popup only shows less
            last = None


SIGNED_OUT_LOOK_S = 20.0


async def _watch_sign_in() -> None:
    """Signed out, the helper's tab sits on Flow's public page. A person who signs in IN that tab is noticed at once
    (Flow says who they are). A person who signs in elsewhere in the same Chrome is noticed here: every 20 s the tab is
    sent to Flow again, but only while nobody is looking at it (the tab has no focus), so a click is never interrupted."""
    from app.bridge.relay import LINK
    from app.engine.state import STATE
    from app.services.accounts import accounts
    from app.services.locks import engine_lock
    from app.services.warmup import warmup
    from tavio.status import _probe, looks_signed_out, page_probe
    while True:
        await asyncio.sleep(SIGNED_OUT_LOOK_S)
        try:
            page = STATE.active_page
            if not LINK.connected or page is None or accounts.confirmed or warmup.state == "running":
                continue
            if not looks_signed_out(await page_probe(0)) or "accounts.google.com" in (page.url or ""):
                continue                               # on Google's own sign-in page the person is busy: never touch it
            if await page.evaluate("() => document.hasFocus()"):
                continue
            async with engine_lock:
                await page.goto(CFG.flowUrl, wait_until="domcontentloaded", timeout=30000)
            _probe["value"] = None
            await asyncio.sleep(4.0)
            if not accounts.confirmed and not looks_signed_out(await page_probe(0)) and warmup.state != "running":
                warmup.trigger("the Flow tab left the sign-in page", rerun_if_running=False)
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001 - looked again in 20 s
            pass


def build_app() -> FastAPI:
    api = FastAPI(title=APP_NAME, version=VERSION, lifespan=lifespan, docs_url=None, redoc_url=None, openapi_url=None)

    @api.exception_handler(RequestValidationError)
    async def _bad(request: Request, exc: RequestValidationError):
        return _fail(422, "BAD_REQUEST", "The request could not be read.", detail=str(exc)[:300])

    @api.exception_handler(Exception)
    async def _boom(request: Request, exc: Exception):
        LOG.error(f"API error on {request.url.path}: {type(exc).__name__}: {exc}")
        return _fail(500, "HELPER_ERROR", "The helper hit an error of its own. Try again; the log has the details.",
                     kind="server", next_action="retry_once", detail=f"{type(exc).__name__}: {str(exc)[:200]}")

    async def _body(request: Request) -> dict:
        raw = await request.body()
        if not raw:
            return {}
        try:
            d = json.loads(raw)
        except Exception:
            raise RequestValidationError([{"msg": "The body is not JSON."}])
        return d if isinstance(d, dict) else {}

    # ------------------------------------------------------------------ status, models
    @api.get("/api/status")
    async def status():
        from tavio.status import status_view
        return await status_view()

    @api.get("/api/models")
    async def models():
        from tavio.models import models_view
        return models_view()

    # ------------------------------------------------------------------ takes
    @api.post("/api/takes")
    async def take_new(request: Request):
        from tavio.takes import BadRequest, takes
        try:
            t, repeat = takes.create(await _body(request))
        except BadRequest as err:
            return JSONResponse(status_code=422, content={"ok": False, "error": err.error})
        return {"ok": True, "id": t["id"], "state": t["state"], "repeat": repeat}

    @api.get("/api/takes")
    async def take_list(which: str = "active"):
        from tavio.takes import takes
        if which not in ("active", "recent", "all"):
            return _fail(422, "BAD_REQUEST", "which must be active, recent or all.")
        return {"ok": True, "takes": [takes.view(t) for t in takes.listing(which)]}

    @api.get("/api/takes/{take_id}")
    async def take_get(take_id: str):
        from tavio.takes import takes
        t = takes.get(take_id)
        if not t:
            return _fail(404, "NO_SUCH_TAKE", "The helper has no take with this id.", next_action="give_up")
        return {"ok": True, **takes.view(t)}

    @api.post("/api/takes/{take_id}/cancel")
    async def take_cancel(take_id: str):
        from tavio.takes import takes
        t = takes.get(take_id)
        if not t:
            return _fail(404, "NO_SUCH_TAKE", "The helper has no take with this id.", next_action="give_up")
        r = takes.cancel(t)
        return JSONResponse(status_code=200 if r["ok"] else 409, content=r)

    @api.post("/api/takes/{take_id}/bigger")
    async def take_bigger(take_id: str, request: Request):
        """A finished take in a bigger size (a picture in 2k / 4k, a video in 1080p / 4k): answers at once; how it is
        doing and where the file is come with GET /api/takes/{id} as `bigger`."""
        from tavio.bigger import bigger
        from tavio.takes import takes
        body = await _body(request)
        t = takes.get(take_id) or takes.restore(take_id, body)
        if not t:
            return _fail(404, "NO_SUCH_TAKE", "The helper has no take with this id. Send flow_project, media_id and kind "
                                              "with the request to get it by Google Flow's own ids.", next_action="give_up")
        status, payload = bigger.start(takes, t, body)
        return JSONResponse(status_code=status, content=payload)

    # ------------------------------------------------------------------ the queue: what a person does on a pause
    @api.post("/api/queue/resume")
    async def queue_resume(request: Request):
        from app.mcp.dispatcher import SAFETY_REASONS, dispatcher
        from tavio.status import queue_view
        body = await _body(request)
        reason = dispatcher.pause_reason
        did = "The queue was not paused."
        if body.get("retry_models"):
            lifted = dispatcher.clear_model_blocks()
            if lifted:
                did = f"Trying {', '.join(lifted)} again."
        if reason in SAFETY_REASONS or reason == "human":
            r = dispatcher.safety_action("resume")
            did = r.get("did") or "The queue goes on."
        elif reason:
            dispatcher.start_recovery("resume" if reason in ("quota", "ui_changed", "browser") else "auto", None, False)
            did = "The helper checks Google Flow and goes on."
        return {"ok": True, "did": did, "queue": queue_view()}

    @api.post("/api/queue/pause")
    async def queue_pause(request: Request):
        from app.mcp.dispatcher import dispatcher
        from tavio.status import queue_view
        body = await _body(request)
        r = dispatcher.safety_action("pause", body.get("minutes"))
        if not r.get("ok"):
            return _fail(422, "BAD_REQUEST", r.get("error") or "minutes must be a whole number from 1 to 1440.")
        return {"ok": True, "did": f"The queue is paused for {body.get('minutes')} minutes, then goes on by itself.", "queue": queue_view()}

    @api.post("/api/queue/wait")
    async def queue_wait():
        from app.mcp.dispatcher import dispatcher
        from tavio.status import queue_view
        r = dispatcher.safety_action("wait")
        if not r.get("ok"):
            return _fail(409, "NOT_POSSIBLE", "The queue is stopped for another reason; see the status.", next_action="give_up")
        return {"ok": True, "did": "The queue waits until you press Resume.", "queue": queue_view()}

    # ------------------------------------------------------------------ the person's rules (pacing, Flow's warnings)
    @api.get("/api/settings")
    async def settings_get():
        from app.mcp import safety
        from app.mcp.ledger import ledger
        return {"ok": True, "settings": safety.load(ledger.root), "limits": {"max_in_flight": safety.flow_limit(),
                "minutes": safety.MAX_MINUTES, "actions": list(safety.ACTIONS)}}

    @api.put("/api/settings")
    async def settings_put(request: Request):
        from app.mcp import safety
        from app.mcp.ledger import ledger
        try:
            s = safety.save(await _body(request), ledger.root)
        except ValueError as err:
            return _fail(422, "BAD_SETTING", str(err))
        return {"ok": True, "settings": s}

    # ------------------------------------------------------------------ the Flow window
    @api.post("/api/flow/show")
    async def flow_show():
        """Bring the helper's Flow window forward (only when a person asks: to sign in, or to look at a warning)."""
        from app.bridge.relay import LINK, RELAY, BridgeError
        from app.engine.state import STATE
        if not LINK.connected:
            return _fail(409, "NO_CHROME", T.WAIT["NO_CHROME"], kind="browser", next_action="recover_browser")
        page = STATE.active_page
        tab = next((t for t in RELAY.tabs.values() if page is not None and page.url and t.url == page.url), None) \
            or next(iter(RELAY.tabs.values()), None)
        if tab is None:
            return _fail(409, "STARTING", T.WAIT["STARTING"], kind="browser", next_action="wait_retry")
        try:
            await LINK.job("focusTab", tabId=tab.tab_id)
        except BridgeError as err:
            return _fail(502, "NO_CHROME", "Chrome did not show the Flow window.", kind="browser", next_action="recover_browser", detail=str(err)[:200])
        return {"ok": True}

    @api.post("/api/flow/check")
    async def flow_check():
        """Look again: connect to Chrome when it is there, and read who is signed in."""
        from app.engine.browser import launch_browser
        from app.services.warmup import warmup
        from tavio.status import _probe, status_view
        _probe["value"] = None
        try:
            await launch_browser(CFG, LOG)
        except Exception as err:  # noqa: BLE001
            LOG.warn(f"flow/check: {err}")
        warmup.trigger("asked by the app", rerun_if_running=False)
        return await status_view()

    @api.get("/api/flow/page")
    async def flow_page():
        """What the helper's Flow tab shows right now (for support)."""
        from tavio.status import looks_signed_out, page_probe
        p = await page_probe(0)
        return {"ok": True, "page": p, "looks_signed_out": looks_signed_out(p)}

    # ------------------------------------------------------------------ support
    @api.get("/api/log")
    async def log_tail(lines: int = 200):
        from app.ws import manager
        return {"ok": True, "lines": list(manager.log_history)[-max(1, min(int(lines), 500)):]}

    @api.post("/api/shutdown")
    async def shutdown():
        """Stop cleanly: lets go of Chrome (its tabs stay open), saves the queue. The app calls this before it exits."""
        srv = SERVER.get("uvicorn")
        if srv is not None:
            srv.should_exit = True
        else:
            asyncio.get_running_loop().call_later(0.3, os._exit, 0)
        return {"ok": True}

    # ------------------------------------------------------------------ for the builder (only with TAVIO_FLOW_DEBUG=1)
    if os.environ.get("TAVIO_FLOW_DEBUG") == "1":
        @api.post("/api/debug/flow-warning")
        async def debug_warning(request: Request):
            """Act as if Google Flow had answered our own Generate click with code 49 or 50 (FlowPilot's simulator):
            the queue does what the settings say. Nothing is sent to Flow; a 49 reloads the helper's Flow tab once."""
            from app.mcp.dispatcher import dispatcher
            from tavio.status import queue_view
            body = await _body(request)
            code = int(body.get("code") or 49)
            if code not in (49, 50):
                return _fail(422, "BAD_REQUEST", "code must be 49 or 50.")
            dispatcher.simulate_flow_code(code)
            return {"ok": True, "queue": queue_view()}

        @api.get("/api/debug/extension")
        async def debug_extension():
            """What the extension itself says: its connection, its own tabs, and what the helper last told it."""
            from app.bridge.relay import LINK, RELAY, BridgeError
            try:
                return {"ok": True, "extension": await LINK.job("status", timeout_s=10), "link": LINK.public(),
                        "tabs": RELAY.public()["tabs"]}
            except BridgeError as err:
                return _fail(409, "NO_CHROME", T.WAIT["NO_CHROME"], kind="browser", next_action="recover_browser", detail=str(err)[:200])

    # ------------------------------------------------------------------ the bridge (WebSockets only)
    from app.bridge.routes import router as bridge_router
    api.include_router(bridge_router)

    @api.api_route("/{path:path}", methods=["GET", "POST", "PUT", "DELETE", "PATCH"])
    async def nothing(path: str):
        return _fail(404, "NO_SUCH_ROUTE", f"The Tavio Flow helper has no route /{path}.", next_action="give_up")

    return api


def asgi(token: str | None = None):
    return Guard(build_app(), token or os.environ.get(ENV_TOKEN) or "")
