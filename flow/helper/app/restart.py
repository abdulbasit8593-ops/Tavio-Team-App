"""What is left of FlowPilot's app/restart.py in the Tavio Flow helper.

CHANGED from FlowPilot: FlowPilot could ask its supervisor (supervise.py) for a restart. The helper is started and
restarted by the Tavio Generator app, so only the two functions the copied engine still calls are kept:
`restarted_because` (always None: nobody asks for a restart) and `on_flow_error` (a note in the log, never an action).
"""
from __future__ import annotations

import time

from app.logger import LOG


def restarted_because() -> dict | None:
    return None


def on_flow_error(code) -> None:
    """Every Flow error in the network log passes here (flow_rpc NET.add / call_rpc). Nothing automatic: most of that
    traffic is Flow's own page requests, and a code 50 on our own submission reaches the dispatcher through the
    submission's error (a pause, not a restart)."""
    try:
        if int(code) == 50 and time.time() - _seen50[0] > 60:      # a note at most once a minute
            _seen50[0] = time.time()
            LOG.info("Flow answered a request with code 50 (too much traffic); counted only when it answers our own submission.")
    except (TypeError, ValueError):
        pass


_seen50 = [0.0]
