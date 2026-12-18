# The `takes` skill for Claude Code

`SKILL.md` teaches Claude Code to make videos on the Takes team server with the `takes` command line
(`crates/cli` in this repository). Nothing is installed by the build; do these steps once per computer.

## 1. Build the command line

From the repository root (Rust toolchain installed):

```
cargo build --release -p takes-cli
```

This makes `target\release\takes.exe`. Copy it to a folder on your PATH (for example `%USERPROFILE%\bin`, added to
PATH), so `takes --help` works in any terminal. Contact sheets (`takes sheet`) also need `ffmpeg` on the PATH (or
`TAKES_FFMPEG` / `TAKES_FFPROBE` set to their paths).

## 2. Install the skill

Copy this folder to your Claude Code skills folder:

```
xcopy /E /I "skills\takes" "%USERPROFILE%\.claude\skills\takes"
```

(on macOS or Linux: `cp -r skills/takes ~/.claude/skills/takes`). Claude Code picks it up in the next session; it is
used when you ask for videos "on Takes".

## 3. Sign in once (you, not Claude)

```
takes login https://takes.example.com user@example.com
takes agent-token new
```

`login` asks for your password on one hidden line (or reads `TAKES_PASSWORD`); the sign-in is kept in the Windows
Credential Manager under the service `takes-cli`, never in a file. `agent-token new` makes a revocable token for
Claude, kept the same way; from then on everything `takes` does is marked `actor=agent` in the history, the spend
ledger and the audit log. `takes agent-token ls` lists your tokens and `takes agent-token revoke t12` ends one at
once; `takes logout` revokes this computer's token, ends the sign-in and forgets both.

An agent token has your role and never more: an editor's token never sees any cost, a manager's sees estimates and
spending. Tokens and passwords are never printed.

## 4. Connect the tools (the agent door)

`takes mcp` is the same program as an MCP server, so Claude Code can call it as tools instead of typing commands. In
the app, Settings > Connect Claude does this for you. By hand, once per computer:

```
claude mcp add --scope user tavio-generator -- "C:\path\to\takes.exe" mcp
```

(`claude mcp remove --scope user tavio-generator` takes it out again.) Open a new Claude Code session: the tools are
named `mcp__tavio-generator__briefing`, `..._generate` and so on. They use the sign-in of step 3; until someone is
signed in, every tool answers with the sentence that says how. Every tool is described in `docs/agent/TOOLS.md`
(printed by `takes mcp --print-tools`), and the skill says when to use the tools and when the command line.

## Settings

| Variable | What |
|---|---|
| `TAKES_PASSWORD` | the password for `takes login` (else one hidden line on stdin) |
| `TAKES_SERVER` + `TAKES_TOKEN` | use this server and token instead of the keychain (a machine without one) |
| `TAKES_FFMPEG`, `TAKES_FFPROBE` | where ffmpeg and ffprobe are, for `takes sheet` |
| `TAKES_CONFIG_DIR` | where the small settings file lives (default `%APPDATA%\takes-cli`; it holds no secret) |
| `TAKES_DATA` | the app's data folder, when the app was started with another one (`ui_show` finds the running app there) |
