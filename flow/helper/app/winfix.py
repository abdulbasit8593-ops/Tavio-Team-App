"""Windows-only hardening of the FlowPilot process (2026-10-22, both seen on this PC the same day).

1. QuickEdit off. A click in the console window starts a text selection ("Select" in the window title) and Windows
   then pauses every write to the console. The log `print` (app/logger.py) blocks the asyncio thread, so the page,
   the MCP tools and the generation queue all freeze until someone presses Esc in that window.
2. Keep accepting connections. When a client gives up before its connection is accepted (WinError 64 "The specified
   network name is no longer available", e.g. browser tabs and MCP calls that timed out during such a freeze),
   asyncio's proactor loop reports "Accept failed on a socket" and closes the listening socket for good: port 8001
   stops answering while the queue keeps running. The patched accept loop logs it and keeps accepting.
"""
from __future__ import annotations

import sys

# ERROR_NETNAME_DELETED, ERROR_CONNECTION_ABORTED, WSAECONNABORTED, WSAECONNRESET: the client left, the listener is fine
_CLIENT_GONE = {64, 1236, 10053, 10054}


def disable_quick_edit() -> bool:
    """Turn QuickEdit off for this process's console (no-op without a console or off Windows)."""
    if sys.platform != "win32":
        return False
    try:
        import ctypes
        k32 = ctypes.windll.kernel32
        handle = k32.GetStdHandle(-10)                       # STD_INPUT_HANDLE
        mode = ctypes.c_uint32()
        if not k32.GetConsoleMode(handle, ctypes.byref(mode)):
            return False
        new = (mode.value | 0x0080) & ~0x0040                # ENABLE_EXTENDED_FLAGS on, ENABLE_QUICK_EDIT_MODE off
        return bool(k32.SetConsoleMode(handle, new))
    except Exception:
        return False


def _client_gone(exc: OSError) -> bool:
    return getattr(exc, "winerror", None) in _CLIENT_GONE or isinstance(exc, (ConnectionResetError, ConnectionAbortedError))


def keep_accepting() -> None:
    """Replace BaseProactorEventLoop._start_serving (CPython 3.12) with a copy that survives a client leaving early."""
    if sys.platform != "win32":
        return
    from asyncio import exceptions, proactor_events, trsock
    from asyncio.log import logger

    def _start_serving(self, protocol_factory, sock, sslcontext=None, server=None, backlog=100,
                       ssl_handshake_timeout=None, ssl_shutdown_timeout=None):

        def loop(f=None):
            try:
                if f is not None:
                    try:
                        conn, addr = f.result()
                    except OSError as exc:
                        if not _client_gone(exc):
                            raise
                        logger.warning("A client left before its connection was accepted (%s); still accepting.", exc)
                        conn = addr = None
                    if conn is not None:
                        protocol = protocol_factory()
                        if sslcontext is not None:
                            self._make_ssl_transport(
                                conn, protocol, sslcontext, server_side=True,
                                extra={'peername': addr}, server=server,
                                ssl_handshake_timeout=ssl_handshake_timeout,
                                ssl_shutdown_timeout=ssl_shutdown_timeout)
                        else:
                            self._make_socket_transport(conn, protocol, extra={'peername': addr}, server=server)
                if self.is_closed():
                    return
                f = self._proactor.accept(sock)
            except OSError as exc:
                if sock.fileno() != -1:
                    self.call_exception_handler({
                        'message': 'Accept failed on a socket',
                        'exception': exc,
                        'socket': trsock.TransportSocket(sock),
                    })
                    sock.close()
                elif self._debug:
                    logger.debug("Accept failed on socket %r", sock, exc_info=True)
            except exceptions.CancelledError:
                sock.close()
            else:
                self._accept_futures[sock.fileno()] = f
                f.add_done_callback(loop)

        self.call_soon(loop)

    proactor_events.BaseProactorEventLoop._start_serving = _start_serving
