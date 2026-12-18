"""Where the automation currently is on the Google Flow UI.

Used by the live status broadcast and the /api/flow-location route so the
dashboard can always show 'at the projects home' vs 'inside project <id>'.
"""
from __future__ import annotations

import re

FLOW_HOME = "https://flow.google.com"
_PROJECT_RE = re.compile(r"/project/([a-zA-Z0-9-]+)")


def classify_location(url: str | None) -> dict:
    if not url:
        return {"area": "offline", "label": "Browser closed", "projectId": None, "url": None}
    m = _PROJECT_RE.search(url)
    if m:
        return {
            "area": "project",
            "label": "Inside a project",
            "projectId": m.group(1),
            "url": url,
        }
    # Flow moved to its own domain in the 2026-09 rewrite; the old
    # labs.google/fx/tools/flow paths still redirect there.
    if re.search(r"^https?://flow\.google\.com/?(\?.*)?$", url) or url.rstrip("/").endswith("/fx/tools/flow"):
        return {"area": "home", "label": "Projects home", "projectId": None, "url": url}
    return {"area": "other", "label": "Elsewhere on Flow", "projectId": None, "url": url}
