"""Configuration of the Tavio Flow helper.

CHANGED from FlowPilot (app/config.py): there is no config.json and no user path in here. Everything comes from the
start line of the helper (tavio_flow_helper.py sets these environment variables before the engine is imported):

    TAVIO_FLOW_DATA    the one folder the helper may write (queue, ledger, downloads, logs)   REQUIRED
    TAVIO_FLOW_PORT    the port on 127.0.0.1 (DEFAULT_PORT when missing)

Optional settings live in <data>/config.json (same camelCase keys as below); a missing file means the safe defaults.
The field names are FlowPilot's, so the copied engine reads them unchanged.
"""
import json
import os
from pathlib import Path

from pydantic import BaseModel

from tavio import DEFAULT_PORT, FORBIDDEN_PORTS   # the one port constant lives in tavio/__init__.py

ENV_DATA = "TAVIO_FLOW_DATA"
ENV_PORT = "TAVIO_FLOW_PORT"
ENV_TOKEN = "TAVIO_FLOW_TOKEN"

BASE_DIR = Path(__file__).resolve().parent.parent


def _data_dir() -> str:
    d = os.environ.get(ENV_DATA)
    if not d:
        raise RuntimeError("The Tavio Flow helper needs its data folder: start it with --data <folder> "
                           f"(or set {ENV_DATA}). It never guesses a folder.")
    return str(Path(d).resolve())


class Config(BaseModel):
    port: int = DEFAULT_PORT
    flowUrl: str = "https://flow.google.com"
    dataDir: str
    # the engine is always the user's own Chrome through the extension; nothing else is carried over
    engine: str = "extension"
    extensionTabUrl: str | None = None     # None -> flowUrl: what a new helper tab opens
    autoLaunchBrowser: bool = True         # connect to Chrome as soon as the extension is there
    # ---- queue rules (app/mcp/dispatcher.py, app/mcp/safety.py) ----
    freeModels: list[str] | None = None    # None -> app.engine.settings.FREE_MODELS
    # None -> app.engine.settings.ROUTINE_MODELS: "Veo 3.1 - Lite [Lower Priority]" runs without allow_credits, as in
    # FlowPilot (the owner, 2026-11-25). It still uses a few of the account's credits per video. Every other model
    # that costs credits needs allow_credits.
    routineModels: list[str] | None = None
    mcpPacingSeconds: float = 8.0          # minimum gap between two Generate clicks (the default of the setting)
    flowMaxConcurrent: int = 25            # submissions Google Flow may run at once
    mcpMaxParallel: int = 25
    imageAnswerWaitSeconds: float = 8.0
    videoAnswerWaitSeconds: float = 8.0
    mcpAutoRetry: bool = True
    autoDownloadFinished: bool = True      # save every finished output by its signed URL at once

    @property
    def mcp_dir(self) -> Path:
        """Queue + ledger (FlowPilot's name for the folder; kept so the copied files read the same paths)."""
        return Path(self.dataDir) / "mcp"

    @property
    def uploads_dir(self) -> Path:
        return Path(self.dataDir) / "uploads"

    @property
    def downloads_dir(self) -> Path:
        return Path(self.dataDir) / "downloads"

    @property
    def logs_dir(self) -> Path:
        return Path(self.dataDir) / "logs"

    @property
    def projects_archive_dir(self) -> Path:
        return Path(self.dataDir) / "projects"

    def project_dir(self, project_id: str) -> Path:
        return self.projects_archive_dir / project_id

    def project_media_dir(self, project_id: str) -> Path:
        return self.project_dir(project_id) / "media"

    def project_thumbs_dir(self, project_id: str) -> Path:
        return self.project_dir(project_id) / "thumbs"

    def project_manifest_path(self, project_id: str) -> Path:
        return self.project_dir(project_id) / "manifest.json"

    @property
    def debug_screenshots_path(self) -> Path:
        return Path(self.dataDir) / "logs" / "screenshots"

    def ensure_dirs(self) -> None:
        for d in (Path(self.dataDir), self.uploads_dir, self.downloads_dir, self.projects_archive_dir, self.mcp_dir,
                  self.logs_dir, self.debug_screenshots_path):
            d.mkdir(parents=True, exist_ok=True)


def load_config() -> Config:
    data = _data_dir()
    raw: dict = {}
    f = Path(data) / "config.json"
    if f.exists():
        try:
            raw = json.loads(f.read_text(encoding="utf-8"))
        except Exception:
            raw = {}
    raw = {k: v for k, v in raw.items() if k in Config.model_fields and k not in ("dataDir", "port", "engine")}
    port = int(os.environ.get(ENV_PORT) or DEFAULT_PORT)
    if port in FORBIDDEN_PORTS:
        raise RuntimeError(f"Port {port} belongs to FlowPilot; the Tavio Flow helper never uses it.")
    return Config(dataDir=data, port=port, **raw)


CFG = load_config()
