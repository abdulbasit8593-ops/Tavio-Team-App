"""The queue rules of FlowPilot. They lived behind its MCP tool server, hence the folder name; it is kept so a later
fix in FlowPilot can be carried over file by file. The MCP tool server itself (server.py), kits, analysis and the media
tools are NOT here, and the `mcp` package from PyPI is not used.

    errors.py      one error object for everything (meaning, next action)
    ledger.py      durable memory under <data>/mcp (tags, attempts, outcomes, refusals)
    safety.py      the person's rules for Flow's warnings (49 / 50), pacing, generations at once
    backend.py     the engine/service calls, locks taken at this boundary
    refs.py        reference resolution (a file on this computer becomes an upload, once)
    dispatcher.py  the single background worker: queue -> submit -> track -> retry
"""
