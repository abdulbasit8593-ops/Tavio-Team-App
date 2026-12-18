"""The dashboard socket, cut out.

CHANGED from FlowPilot (app/ws.py): FlowPilot pushed every change to its dashboard over a WebSocket. The Tavio Flow
helper has no dashboard, so this is a stand-in with the same names: the copied engine files keep their
`manager.send_all(...)` / `fire_status()` calls unchanged and nothing is sent anywhere. The app reads the helper's
state through the local API (tavio/api.py) instead.
"""
from collections import deque


class WsManager:
    def __init__(self) -> None:
        self.log_history: deque[dict] = deque(maxlen=500)     # the last log lines (GET /api/log)
        self.last_browser_status: dict = {"browserRunning": False, "activeUrl": None, "flowState": None}

    async def send_all(self, payload: dict) -> None:
        return None

    async def broadcast_status(self, socket=None) -> None:
        return None


manager = WsManager()


def fire_status() -> None:
    return None
