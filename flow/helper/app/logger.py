"""The engine log: callable AND attribute-styled (`log("info", msg)` and `log.success(msg)`), synchronous so sync
callbacks can log without awaiting.

CHANGED from FlowPilot (app/logger.py): no console colours and no dashboard socket. Every line goes to
<data>/logs/helper.log (rotated at 5 MB, 3 old files kept) and to a small ring buffer (app/ws.py manager.log_history).
The helper has no console window, so nothing is printed.
"""
import logging
import logging.handlers
from datetime import datetime, timezone


def iso_now_z() -> str:
    return (
        datetime.now(timezone.utc)
        .isoformat(timespec="milliseconds")
        .replace("+00:00", "Z")
    )


def plain_error(message) -> str:
    """A Playwright error without its multi-line "Call log:" (retry noise that
    buries the one line that matters)."""
    text = str(message if message is not None else "")
    cut = text.find("Call log:")
    return (text[:cut] if cut > 0 else text).strip()


_file_log: logging.Logger | None = None


def file_logger() -> logging.Logger:
    """The helper's log file (tavio_flow_helper.py also sends uvicorn's and Python's own log lines here)."""
    global _file_log
    if _file_log is None:
        from app.config import CFG
        CFG.logs_dir.mkdir(parents=True, exist_ok=True)
        lg = logging.getLogger("tavio.flow")
        lg.setLevel(logging.INFO)
        lg.propagate = False
        h = logging.handlers.RotatingFileHandler(CFG.logs_dir / "helper.log", maxBytes=5 * 1024 * 1024, backupCount=3,
                                                 encoding="utf-8")
        h.setFormatter(logging.Formatter("%(asctime)s %(levelname)-7s %(message)s"))
        lg.addHandler(h)
        _file_log = lg
    return _file_log


_LEVELS = {"info": logging.INFO, "success": logging.INFO, "warn": logging.WARNING, "error": logging.ERROR}


class Logger:
    def __call__(self, level: str, message: str) -> None:
        from app.ws import manager

        entry = {"timestamp": iso_now_z(), "level": level, "message": plain_error(message)}
        manager.log_history.append(entry)
        try:
            file_logger().log(_LEVELS.get(level, logging.INFO), entry["message"])
        except Exception:
            pass

    def info(self, message: str) -> None:
        self("info", message)

    def success(self, message: str) -> None:
        self("success", message)

    def warn(self, message: str) -> None:
        self("warn", message)

    def error(self, message: str) -> None:
        self("error", message)


class _SilentLogger(Logger):
    """Same interface, no output."""

    def __call__(self, level: str, message: str) -> None:
        pass


LOG = Logger()
SILENT = _SilentLogger()
