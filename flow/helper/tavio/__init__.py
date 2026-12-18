"""The Tavio Flow helper: FlowPilot's engine (the `app` package beside this one, copied and trimmed) behind a small
local API for the Tavio Generator app.

    tavio_flow_helper.py   the start line: --port, --data, --token
    tavio/server.py        the HTTP app: token, routes, the engine's background tasks
    tavio/takes.py         one request = one take: kept on disk, fed to FlowPilot's queue, followed to its files
    tavio/status.py        is Chrome connected, is someone signed in, is the queue paused (plain words)
    tavio/models.py        what Flow can make, read from the engine's own tables
    tavio/texts.py         the plain sentences a person reads

This module must stay free of engine imports: app/config.py reads DEFAULT_PORT from here.
"""
VERSION = "1.1.0"
APP_NAME = "Tavio Flow helper"
DEFAULT_PORT = 8612                 # the ONE port constant (the extension's copy is in flow/extension/background.js)
FORBIDDEN_PORTS = (8001, 8002)      # FlowPilot's own ports: never bound, never called
TOKEN_HEADER = "X-Flow-Token"
