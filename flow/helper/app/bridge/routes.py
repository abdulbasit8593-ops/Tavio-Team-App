"""Bridge routes: the extension's WebSocket and the engine's DevTools endpoint.

/ext/ws    only a browser extension (Origin chrome-extension://...). A web page can never connect: browsers always
           send their page's Origin on a WebSocket.
/ext/cdp   only this helper's own Playwright: no Origin header and the per-process token. Anything that could reach it
           could run code in the user's signed-in Flow tab, so a web page must never get in.

CHANGED from FlowPilot (app/bridge/routes.py): the HTTP routes (/api/ext/status, whoami, show-flow, test-download) are
gone. The helper's HTTP API is tavio/api.py, behind the token; the extension's popup gets what it shows over /ext/ws.
"""
from __future__ import annotations

import hmac

from fastapi import APIRouter, WebSocket

from app.bridge import engine
from app.bridge.relay import LINK, RELAY

router = APIRouter()


@router.websocket("/ext/ws")
async def extension_ws(ws: WebSocket):
    origin = ws.headers.get("origin") or ""
    if not origin.startswith("chrome-extension://"):
        await ws.close(code=4403)
        return
    await LINK.serve(ws)


@router.websocket("/ext/cdp")
async def devtools_ws(ws: WebSocket):
    token = ws.query_params.get("token") or ""
    if ws.headers.get("origin") or not hmac.compare_digest(token, engine.RELAY_TOKEN):
        await ws.close(code=4403)
        return
    await RELAY.serve(ws)
