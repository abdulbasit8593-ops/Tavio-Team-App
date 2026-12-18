"""Engine runtime state: the Playwright context, the generation tab, the scan
tab, uploads in progress, the ClipPilot clip list and the download-capture counter.
"""
from dataclasses import dataclass, field
from typing import Any


@dataclass
class EngineState:
    playwright: Any = None            # async_playwright().start() handle
    context: Any = None               # BrowserContext (persistent)
    browser: Any = None               # Browser - engine "extension": the user's Chrome through the FlowPilot extension
    active_page: Any = None           # Page — the GENERATION tab
    scan_page: Any = None             # Page — the dedicated SCAN tab (lazy)
    # project id -> its own Flow tab (2026-10-24 rebuild: one tab per project, submitting side by side); the first
    # project of a run keeps the generation tab, every other project gets a lane tab of its own
    project_pages: dict = field(default_factory=dict)
    active_manifest_clips: list[dict] = field(default_factory=list)
    # >0 while an engine function is capturing a browser download itself; the
    # default download handler (app/engine/browser.py) then leaves it alone.
    capturing_downloads: int = 0
    last_scanned_state: dict = field(
        default_factory=lambda: {
            "mode": "video",
            "subMode": "frames",
            "activeModel": "Veo 3.1 - Lite",
            "aspectRatio": "16:9",
            "quantity": "1x",
            "seconds": "8s",
        }
    )


STATE = EngineState()


def set_active_manifest_clips(clips: list[dict]) -> None:
    STATE.active_manifest_clips = clips


def get_active_manifest_clips() -> list[dict]:
    return STATE.active_manifest_clips
