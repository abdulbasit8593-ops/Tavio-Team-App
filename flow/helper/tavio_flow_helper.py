"""The start line of the Tavio Flow helper.

    tavio-flow-helper --port 8612 --data <folder> --token <secret>

    --port   the port on 127.0.0.1 (default 8612; 8001 and 8002 are FlowPilot's and are refused)
    --data   the ONE folder the helper writes: queue, ledger, downloads, logs. Required.
    --token  the secret every HTTP call must carry in the X-Flow-Token header (at least 16 characters).
             It may also come from the environment variable TAVIO_FLOW_TOKEN, which other programs cannot read
             from the process list.

Exit codes: 0 stopped normally; 2 a bad start line; 3 the port is in use; 4 another helper already uses the data folder.
The reason is the last line of <data>/logs/helper.log (and of stderr when there is one).

No window, ever: the packaged helper is a windowless program, and every program it starts (Playwright's driver is the
only one) is started without a console window.
"""
from __future__ import annotations

import argparse
import asyncio
import logging
import os
import socket
import subprocess
import sys
from pathlib import Path


def _no_console_windows() -> None:
    """Every child process starts without a console window (Windows). Playwright already hides its driver's window;
    this makes it a rule for anything else too."""
    if sys.platform != "win32":
        return
    flag = subprocess.CREATE_NO_WINDOW
    real_init = subprocess.Popen.__init__

    def init(self, *args, **kwargs):
        kwargs["creationflags"] = int(kwargs.get("creationflags") or 0) | flag
        real_init(self, *args, **kwargs)

    subprocess.Popen.__init__ = init


def _fail(code: int, text: str, log_dir: Path | None = None) -> None:
    try:
        if sys.stderr is not None:
            print(text, file=sys.stderr)
    except Exception:
        pass
    if log_dir is not None:
        try:
            log_dir.mkdir(parents=True, exist_ok=True)
            with (log_dir / "helper.log").open("a", encoding="utf-8") as fh:
                fh.write(f"START FAILED (exit {code}): {text}\n")
        except Exception:
            pass
    raise SystemExit(code)


def _lock_data_folder(data: Path):
    """One helper per data folder: an OS lock on <data>/helper.lock, freed when the process ends (also on a crash)."""
    f = open(data / "helper.lock", "a+")
    try:
        if sys.platform == "win32":
            import msvcrt
            f.seek(0)
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        f.close()
        return None
    return f


def _listen(port: int) -> socket.socket:
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    if sys.platform == "win32":
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
    sock.bind(("127.0.0.1", port))          # this computer only
    sock.listen(2048)
    sock.set_inheritable(False)
    return sock


def main() -> None:
    from tavio import DEFAULT_PORT, FORBIDDEN_PORTS, VERSION

    ap = argparse.ArgumentParser(prog="tavio-flow-helper", add_help=True)
    ap.add_argument("--port", type=int, default=DEFAULT_PORT)
    ap.add_argument("--data")
    ap.add_argument("--token")
    ap.add_argument("--version", action="store_true")
    try:
        args = ap.parse_args()
    except SystemExit:
        raise SystemExit(2)
    if args.version:
        if sys.stdout is not None:
            print(VERSION)
        raise SystemExit(0)
    token = args.token or os.environ.get("TAVIO_FLOW_TOKEN") or ""
    if not args.data:
        _fail(2, "--data <folder> is required: the helper never guesses where to write.")
    data = Path(args.data).expanduser().resolve()
    logs = data / "logs"
    if len(token) < 16:
        _fail(2, "--token <secret> is required (at least 16 characters), or the environment variable TAVIO_FLOW_TOKEN.", logs)
    if args.port in FORBIDDEN_PORTS or not 1024 <= args.port <= 65535:
        _fail(2, f"Port {args.port} cannot be used (8001 and 8002 belong to FlowPilot).", logs)
    try:
        data.mkdir(parents=True, exist_ok=True)
        logs.mkdir(parents=True, exist_ok=True)
    except OSError as err:
        _fail(2, f"The data folder cannot be made: {err}")
    lock = _lock_data_folder(data)
    if lock is None:
        _fail(4, f"Another Tavio Flow helper already uses the data folder {data}.", logs)
    try:
        sock = _listen(args.port)
    except OSError as err:
        _fail(3, f"Port {args.port} is in use on this computer ({err}). Is the helper already running?", logs)

    os.environ["TAVIO_FLOW_DATA"] = str(data)
    os.environ["TAVIO_FLOW_PORT"] = str(args.port)
    os.environ["TAVIO_FLOW_TOKEN"] = token
    os.environ.setdefault("PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD", "1")     # the browser is the person's own Chrome
    _no_console_windows()

    # a windowless program has no stdout / stderr: everything goes to the log file
    from app.logger import LOG, file_logger
    flog = file_logger()
    for name in ("uvicorn", "uvicorn.error", "asyncio", "fastapi"):
        lg = logging.getLogger(name)
        lg.handlers = list(flog.handlers)
        lg.setLevel(logging.INFO if name != "asyncio" else logging.WARNING)
        lg.propagate = False
    logging.getLogger("uvicorn.access").disabled = True

    class _NoSecrets(logging.Filter):
        """uvicorn logs a WebSocket's address: the relay's per-process secret is cut out of it."""

        def filter(self, record: logging.LogRecord) -> bool:
            try:
                msg = record.getMessage()
                if "token=" in msg:
                    import re
                    record.msg = re.sub(r"token=[^\s\"&]+", "token=(hidden)", msg)
                    record.args = None
            except Exception:
                pass
            return True

    for h in flog.handlers:
        h.addFilter(_NoSecrets())
    if sys.stdout is None or sys.stderr is None:
        sink = open(logs / "helper.out.log", "a", encoding="utf-8", buffering=1)
        sys.stdout = sys.stdout or sink
        sys.stderr = sys.stderr or sink

    import uvicorn

    from tavio import server

    if sys.platform == "win32":
        from app.winfix import keep_accepting
        keep_accepting()                 # a client leaving early no longer closes the port
        asyncio.set_event_loop_policy(asyncio.WindowsProactorEventLoopPolicy())    # Playwright's driver needs it

    async def serve() -> None:
        config = uvicorn.Config(server.asgi(token), host="127.0.0.1", port=args.port, log_config=None, access_log=False,
                                ws="websockets", ws_max_size=512 * 1024 * 1024, ws_ping_interval=None,
                                server_header=False)
        srv = uvicorn.Server(config)
        server.SERVER["uvicorn"] = srv
        await srv.serve(sockets=[sock])

    try:
        asyncio.run(serve())
    except KeyboardInterrupt:
        pass
    except Exception as err:  # noqa: BLE001
        LOG.error(f"The helper stopped on an error: {type(err).__name__}: {err}")
        raise SystemExit(1)
    finally:
        try:
            lock.close()
        except Exception:
            pass


if __name__ == "__main__":
    main()
