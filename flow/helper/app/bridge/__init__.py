"""The FlowPilot extension bridge (FlowPilot-Extension, 2026-10-28).

The FlowPilot Chrome extension (folder `extension/`) runs in the user's own, signed-in Chrome. Its service worker keeps
a WebSocket to this server (/ext/ws) and runs what the server asks: open/close/arrange FlowPilot's own Flow tabs and
send Chrome DevTools commands to those tabs (chrome.debugger). `relay.py` turns that into an ordinary DevTools endpoint
(/ext/cdp) so the engine's Playwright code connects to the user's Chrome with connect_over_cdp instead of launching a
Chrome of its own - every engine feature (prompts, @ references, frames, settings, uploads, Flow's data feed, the
direct RPC calls) works unchanged. Only FlowPilot's own tabs are ever visible to the server; the user's other tabs are
never attached.
"""
