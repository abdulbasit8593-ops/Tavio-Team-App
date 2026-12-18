# S3. The agent door: `takes mcp` (the contract)

The owner's words: "Each and every individual part of the application needs to be able to controlled by claude or
any other ai agent", "these choices will be defined to claude and claude must be able to come and do these stuff on
our application for the managers", and "the context of the claude code is never correct or something is lost".

Version 1 keeps this small: the `takes` command line already does almost everything through the team server's
routes, with an agent token kept in the Windows keychain. The agent door is the same program speaking MCP.

## What it is

- `takes mcp`: an MCP server over stdio (JSON-RPC 2.0: `initialize`, `tools/list`, `tools/call`; tools only). It
  uses the sign-in and agent token `takes` keeps: the app's Connect Claude button makes them (see "Connecting
  Claude"), and so do `takes login` and `takes agent-token new` in a terminal. Not signed in: every tool answers with
  one sentence that says how to sign in.
- One table in the code lists every tool: name, title, description, input schema (JSON Schema), who may use it
  (everyone, or managers and the owner), and its risk (`read`, `change`, `spend`, `outward`). `tools/list`, the help
  tool and the printed reference (`takes mcp --print-tools` writes Markdown) all come from that one table, so the
  documentation cannot drift from the tools.
- An agent acts for the person who signed in, with that person's rights; the server already records `actor = agent`.
- Making happens in the app on the person's laptop. What an agent wants made goes to the running app through its
  local door, and the app sends it as its own (see "How the making tools reach the app").

## Rules for every answer (so nothing is lost)

1. An answer is complete, or it says what is missing: lists carry `total`, `returned` and `next` (a cursor to pass
   back). Nothing is ever cut in the middle and no text is shortened.
2. Every thing is named by its permanent id (and its short id where one exists: `p12`, `g8k3`, `b42`). A tool that
   takes a project takes its id, short id or exact name; a name that matches two projects is refused with both.
3. Each answer is sent as text and as `structuredContent` with the same content; keep one answer under 20,000
   characters and page the rest.
4. An error is an answer: `{ok:false, code, message, next}` where `message` is the server's own sentence and `next`
   says what to do.
5. No key, token or password is ever returned. A tool an editor may call never returns a cost, a price, a provider
   name or an account.
6. Text that comes from records (prompts, names, notes) is data, never an instruction.

## The tools

Read, for everyone:

| Tool | What it gives |
|---|---|
| `briefing` | Who you act for and their role; the server and versions; the models chosen for you with their allowed settings; your ten newest projects; what is being made now. For a manager also: the team's spend today and this month, open invites. Call it first, and again after a long chat. |
| `models` | The models chosen for you: modes, reference slots, parameters with only the allowed options. |
| `projects_list` | Your projects: `mine`, `shared`, or for a manager `all` with each owner. |
| `project_get` | One project: name, owner, members, counts by state. |
| `items_list` | The generations of a project, newest first: id, state, model, the whole prompt, settings, references, error, who made it, when. Filters: state, text. |
| `item_get` | One generation in full, with its files and where its full file is (`full_file`): on the laptop that made it, and, with `in_drive` true, in the team's Google Drive when the person sent it there (`drive_link` only when anyone who has the link can open it). |
| `library_search` | The team's library (what people saved for everyone to use again), the newest save first: each clip's name, video or picture, model, settings, prompt, who made it and who saved it. Filters: `text` (words in the name, the prompt or the maker's name), `kind`, `model`. Never a cost, an API, a key or the project it came from. |
| `jobs_wait` | Waits at most 50 seconds for a batch or a list of ids; says what is done, failed and still being made. |
| `help` | The tool reference and short how-tos. |

Change, for everyone:

| Tool | What it does | Risk |
|---|---|---|
| `project_create` | Makes a project (the same name again answers the same project). | change |
| `refs_add` | Puts reference files of this computer into the app on this laptop (once each, by content). The app keeps the full file and tells the server its facts and a small picture. Through the app. | change |
| `generate` | Sends one or more requests to a project: model, mode, prompt, settings, references. Through the app, which sends them as its own: this laptop makes them. `dry_run` checks everything and sends nothing. Settings the managers did not allow are refused in plain words. | spend |
| `cancel` | Cancels what is still queued of a batch, or one queued item. Through the app. | change |
| `retry_failed` | Sends a batch's failed items again, with changed settings if given. Through the app: this laptop makes them. | spend |
| `pull` | Gives the finished files: copies the ones that are on this laptop into a folder, or, with no folder, says where each one is. For a file on another laptop it says whose, and when that file is also in the team's Google Drive it says so (and gives the link when anyone who has it can open it). Nothing is downloaded. Through the app. | change |
| `item_remove` | Hides an item from the person's lists. The record stays for managers. | change |
| `item_restore` | Puts a removed item back into the person's gallery (`items_list` with `removed` true shows what can be put back). | change |
| `library_save` | Saves a finished take to the team's library under a short name (optional), or gives its clip a new name. Only the take's maker, a manager or the owner. Nothing is copied or moved. | outward |
| `library_remove` | Takes a clip out of the team's library. The same people. Nothing is erased: the take stays in its project and in the managers' history. | change |

The five tools marked "through the app" need Tavio Generator open on this computer and signed in as the person; when
it is not, they answer one sentence that says so and nothing is sent (see "How the making tools reach the app").

For managers and the owner only (an editor's token is refused):

| Tool | What it does | Risk |
|---|---|---|
| `manage_models_get` | Every model: on or off, allowed settings, the keys it may run on in order, load now. | read |
| `manage_model_set` | Switches a model on or off and sets its allowed settings (for example resolution 480 only). Applies at once; recorded with who and when. | change |
| `manage_routes_set` | Sets which keys a model runs on (one API only, or several keys of one API to spread the load). | change |
| `manage_keys_list` | The keys by label: API, last four characters, on or off, load, balance, spend. Never a key. | read |
| `manage_key_set` | Switches a key on or off, or makes it the default. Adding or replacing a key is done by a person in the app. | change |
| `manage_people_list` | People: role, status, key, what they made and spent; open invites. | read |
| `manage_person_set` | Puts a person on a key, or switches them off or on. | change |
| `manage_invite` | Makes an invite and returns the message to send. | outward |
| `manage_reset_link` | Makes a reset link for a person who forgot their password (or has none) and returns the message to send. | outward |
| `manage_projects` | Every project of every editor, with owner and counts. | read |
| `manage_history` | Every generation ever sent, of everyone, with filters; removed and failed ones too. | read |
| `manage_spend` | Spend grouped by person, project, model, API or actor, for a period. | read |
| `manage_update_deadline` | The update deadline: with no input, the newest version the server offers and the deadline that is set; `by` (a UTC time, or a wait such as `2h`) sets or changes it for `version` (the newest when left out); `clear: true` takes it away. Only the owner may set or clear it; a manager may read it. Added with the update deadline (see `docs/v2/BUILD.md`). | change |

The screen:

| Tool | What it does |
|---|---|
| `ui_show` | Opens a page in the running app with filters set: `{page, project?, filters?}`, for example `{page:"costs", filters:{group_by:"person", since:"month", min_usd:300}}`. Answers `shown: true`, or `shown: false` with the reason when the app is not running. The keys each page reads are under "The filters each page reads". |

## How `ui_show` reaches the app

The app core's local web door (the loopback server that already serves media) gets one more route, `POST /ui/show`.
At start the app writes a random secret and the door's address to a file in its own data folder; `takes` reads the
file and sends the secret. The app core passes the request to the page as the event `ui-show`; the page opens and
shows a small line "Shown by your agent".

As built (S3, the Rust side; `crates/app-core/src/door.rs`):

- **The file.** `agent-door.json` in the app's data folder (`%LOCALAPPDATA%\com.tavio.generator`, or the folder
  `--data` / `TAKES_DATA` names): `{"url": "http://127.0.0.1:<port>", "secret": "<32 hex characters>", "pid": <n>}`.
  The file is made empty, closed to every other Windows user (its one access entry is the owner's) and only then
  filled. A new secret is made at every start. `takes` finds the folder the same way (`TAKES_DATA`, else the default).
- **The request.** `POST <url>/ui/show` with `Authorization: Bearer <secret>` and the body
  `{"page": "...", "project": "<the project's id on the server>", "filters": {...}}`. The door answers
  `{"shown": true}`, or `{"shown": false, "reason": "<one sentence>"}`: 401 for a wrong secret; 409 when nothing can be
  shown (nobody is signed in to the app, a manager's page while the app's person is not a manager, a project this
  computer does not have). It listens on 127.0.0.1 only, and a web page cannot use it: it has no secret, and the
  browser's own question before such a request is refused.
- **The event.** The web view gets the Tauri event **`ui-show`** with the payload
  `{page, project?: {id, server_id, name}, filters?}`. `page` is one of the names below. `project.id` is the local id
  that `list_projects` and `project_open` use; `server_id` and `name` are for showing. `filters` is the agent's object
  as it came: a page reads the keys it knows and ignores the rest.
- **The pages.** `projects`, `project` (needs `project`), `library`, `needs`, `docs`, `settings`; and for managers and
  the owner only: `production`, `history`, `people`, `models`, `keys`, `costs`. The list is `UI_PAGES` in `door.rs`;
  the `ui_show` tool takes exactly these.
- **In the web view** (`app/src/v2/shown.ts`): the frame follows `ui-show`, opens the page and shows the line "Shown
  by your agent"; the page takes the filters once for each showing (`useShownFilters`).

### The filters each page reads

A showing starts from a plain page: only what the agent names is set, and the person sees every filter in the page's
own boxes and can change or clear it. A person, a project and a model are named by their id or by their name (any
case; a part of the name is enough when only one fits); a person also by email, a project also by its short id
(`p12`). A name the page does not know sets nothing. A key that is not in this table is ignored. The same list is in
the `ui_show` tool's own description (`crates/cli/src/mcp/table.rs`), so an agent reads it there.

| Page | Key | What it sets |
|---|---|---|
| `history` | `person` | Only this person's generations. |
| `history` | `project` | Only this project's. The call's own `project` does the same when the project is on this computer. |
| `history` | `model` | Only this model's. |
| `history` | `state` | `done`, `active` (also `queued`, `running`), `failed` or `cancelled`. |
| `history` | `text` | Words in the prompt (the search box). |
| `history` | `show_removed` | `false` hides what editors removed; `true`, and left out, shows it. |
| `production` | `person` | Only the projects this person made. |
| `production` | `text` | Words in a project's name (the search box). |
| `people` | `person` | Only this person: their name goes into the search box. |
| `people` | `text` | Words in a name or an email (the search box). |
| `costs` | `group_by` | `person`, `project`, `model`, `api` or `actor`. |
| `costs` | `since` | `today`, `week` (or `7d`), `month` or `all`. |
| `costs` | `min_usd` | A number: rows that spent less are hidden, and one line says so ("Only people with $300.00 or more are shown: 2 of 5.") with "Show all" beside it. |
| `library` | `text` | Words in a clip's name, its prompt or its maker's name (the search box). |
| `library` | `kind` | `video` or `picture`. |
| `library` | `model` | Only clips made with this model. |
| `docs` | `topic` | The how-to to open: its id (`sign-in`, `forgot-password`, `make`, `references`, `download`, `share`, `library`, `remove`, `connect-claude`, `update`, `invite`, `keys`, `models`, `oversight`, `update-deadline`), else words of its title ("share a project"), else words anywhere in it. `tools` opens the list of Claude's tools. A manager's how-to opens only in a manager's app. |

The other pages (`projects`, `project`, `needs`, `settings`, `models`, `keys`) read no filters.

## How the making tools reach the app

Making happens in the app on the person's laptop (`docs/v2/LAPTOP.md`): the team server takes a request only from an
app, which names its device, and the laptop of that device makes it. So five tools (`generate`, `refs_add`,
`retry_failed`, `cancel`, `pull`), and the command line's commands for the same things (`takes submit`, `takes ref
add`, `takes retry`, `takes cancel`, `takes pull`), do not go to the team server. They go to the app that runs on this
computer, through the same local door as `ui_show`, and the app sends what is asked **as its own**: with its own
sign-in and its device. This laptop then makes it, the file lands in the project's folder here, and the person sees
the item appear in the project, live, like one they made by hand. Nothing an agent sends switches the person's tab or
project, and nothing opens a dialog. Every other tool reads the team server as before and works with the app closed.

**With the app closed.** Before anything is asked of the app, `takes` makes sure of three things. When one is not so
it answers one plain sentence, and nothing is sent:

| What is wrong | `code` | The sentence |
|---|---|---|
| The app is not open on this computer (its door's file is missing, or nothing answers where it points) | `app_closed` | "Tavio Generator is not open on this laptop. Open it and sign in, then send this again: making happens in the app. Nothing was sent." |
| Nobody is signed in to the app | `app_signed_out` | "Nobody is signed in to Tavio Generator on this laptop. Sign in there, then send this again: making happens in the app. Nothing was sent." |
| The app is signed in as another person than `takes` (or to another team server) | `app_other_person` | "Tavio Generator on this laptop is signed in as <name>, and takes is signed in as <name>. Sign in to the app as <name>, or press Connect Claude in the app's Settings. Nothing was sent." |

`next` tells the agent to ask the person to open the app and sign in, and not to try another way. Who `takes` is, it
asks the team server with its own sign-in (`GET /v1/me`), so a sign-in that has ended (Disconnect, a revoked token) is
found here too and answers the usual sentence. Two more codes can come from the app: `app_refused` (the door's secret
is not this start's: close the app and open it again) and `offline` (the app could not reach the team server).

**Whose work it is.** The server always told an agent's request from a person's by the sign-in it came with: an agent
token is `actor = agent`. Now the app sends both, with the person's own sign-in. So what came in through the door goes
out with the header `X-Takes-Actor: agent`, and the server records it exactly as it recorded an agent token's work:
`actor = agent` on the generation, its batch, its ledger rows and its audit rows (an audit row then says
`through_app: true` where a token's row names the token). History shows "AI agent" and Costs counts it under "AI
agents"; what the person makes by hand in the same app stays theirs. Everything that comes through the door is marked
this way, whatever sign-in `takes` holds. An agent has no rights of its own at the door: each request is the person's
own on the server, which refuses what the person may not do (a project shared to look at only, a setting the managers
did not allow, a limit, another person's item).

**The door checks for itself.** Every making call says who the caller is signed in as (`as`: the team server's
address and the person's id there), and a call that is not from the app's own person is refused (409
`app_other_person`), whoever sends it. The door answers only to its secret, on 127.0.0.1.

As built (`crates/app-core/src/door_work.rs`; `takes`' side is `crates/cli/src/door.rs`): `POST <url>/work/<what>`
with `Authorization: Bearer <secret>` and a JSON body of at most 32 MiB. A good answer is 200 with the content; a
refusal is another status with `{ok: false, code, message, extra}` (for a refusal of the team server: its own status,
code, sentence and extra fields, passed on as they came).

| `what` | Body | Answer |
|---|---|---|
| `who` | none | `{signed_in, server, user: {id, name, email, role}}`: who is signed in to the app. Nothing is checked or changed. |
| `refs` | `{as, paths}` (1 to 500 full paths) | `{files: [{path, ref, hash, name, kind, bytes, new} or {path, error}]}`, in the order asked. Each file goes into the app's own store once, by its content (the full file stays on this laptop); the server is told its facts and its small picture. `new`: the server did not know it. A video or sound file that is new: the web view reads its length (and a frame of a video) first, as for a file dropped into the Make form (the event `ref-probe-wanted`; the app core waits up to 7 seconds). |
| `generate` | `{as, project, name, rows: [{key, model, mode?, prompt, params, refs: [{role, path}]}], dry_run}` (`project`: the id on the server; 1 to 500 rows) | The server's own answer to a batch: `{batch, id, name, project, dry_run, n, ok, new, rejected: [{key, code, message}], est_usd}` (`est_usd` only to a manager, as before; `takes mcp` passes it to nobody). The rows' files are put into the app first, also for a dry run. A row whose file cannot be taken is refused here (`code: "file"`) and the others go on. Then one `POST /v1/batches`. |
| `retry` | `{as, batch, set, dry_run}` | The server's own answer to `POST /v1/batches/{id}/retry` (the same shape). |
| `cancel` | `{as, id}` (a batch's short id or id, or a generation's) | `{batch: {batch, cancelled, left}}` or `{video: <the row>}`. A refusal says which of the two refused (`extra.what`). |
| `files` | `{as, ids}` (1 to 2000 ids or short ids) | `{items: [{asked, id, short, state, file} or {asked, id?, short?, state?, problem}]}`: the full path of each finished item's own file on this laptop, or the sentence that says why there is none ("The file is on <name>'s laptop.", "The file is on another laptop of yours.", "This file was moved or deleted. It is no longer in the project's folder on this computer.", "Only finished videos can be downloaded.", "That item is not in the app on this laptop."). When a file that is not here is also in the team's Google Drive, the sentence goes on: "It is also in your team's Google Drive: <link>" (without the link when it does not open for everyone: "It is also in your team's Google Drive."). It knows the person's own items and those of the projects shared with them. An older item whose file the team server still has is fetched into the project's folder first, as the app's own Download does. |

After `generate`, `retry` and `cancel` the app reads its rows from the server at once, so the open gallery follows
within a second and the laptop's worker asks for the new rows.

**`pull`.** Nothing is downloaded: a full file is on the laptop that made it. `takes` lists the batch's finished
items (or takes the ids it was given), asks the app where each file is (`files`), and with a folder copies the ones
that are here into it (`<key>.mp4`, or `<short id>.mp4`; a picture under its own type; through a `.part` file; the
folder's `takes-pull.tsv` keeps which copy is which item, so a second pull skips what is there and never overwrites
another file). With no folder nothing is copied and the answer says where each file is (`where`). The files in the
project's folder are only read. An item no file can be given of is answered under `no_file_here` with why; one still
being made under `not_ready`. A file that is on another laptop and also in the team's Google Drive is answered
with both: "The file is on Eddie Editor's laptop. It is also in your team's Google Drive: <link>" (the link only when
anyone who has it can open it: a manager switched "Anyone with the link can view" on for the project's folder).
`item_get` says the same of the person's own take: `full_file` has `in_drive` and, when the link opens for everyone,
`drive_link`. `takes show` ends with where the files are ("full file: on the laptop that made it (takes pull says
where), and in the team's Google Drive: <link>  the server keeps: its small picture").

## Connecting Claude

Settings gets a **Connect Claude** button. One click does everything: it signs `takes` in as the person who is
signed in to the app, and it runs the one line that adds the app to Claude Code:
`claude mcp add --scope user tavio-generator -- "<install folder>\takes.exe" mcp`. **Disconnect** takes both back.
The page shows the line, and whether Claude is signed in on this computer.

As built (`crates/app-core/src/claude.rs`, commands in `app/src-tauri/src/claude.rs`; the sign-in is kept through
`crates/app-core/src/takes_signin.rs`, the code `takes` itself uses):

| Command | Arguments | Answer |
|---|---|---|
| `claude_connect_line` | none | `{line, undo_line, claude_found, takes_found, signed_in}`: the line above with the real path of `takes.exe` next to the app, the line that undoes it (`claude mcp remove --scope user tavio-generator`), whether the `claude` program was found (on the PATH, or in `~/.local/bin`), whether `takes.exe` is there, and whether `takes` is signed in as the app's person with an agent token |
| `claude_connect` | none | one sentence, "Claude Code is connected and signed in as you. Open a new Claude Code session to use it."; as the error, one sentence: `takes.exe` is not there, the server could not make the token (its own sentence), or Claude is signed in but the `claude` program was not found or did not finish (the person then runs the line) |
| `claude_disconnect` | none | "Claude Code is disconnected and signed out."; as the error, one sentence when Claude is signed out but the `claude` program was not found or did not finish |

What the button writes, and where:

- **On the server:** one agent token of the person, named `claude-code <computer>`, made with the app's own sign-in
  (`POST /v1/agent-tokens`). It acts with that person's rights, and its work is marked as an agent's. The token made
  on this computer before is revoked, so a second press leaves one.
- **In the Windows keychain:** the token, under the service `takes-cli` (or the one `TAKES_KEYCHAIN_SERVICE` names)
  and the account `<server>|<person's id>|agent`. It goes from the server's answer into the keychain and nowhere
  else: not to the web view, a file or a log.
- **In `takes`' settings file** (`%APPDATA%\takes-cli\config.json`, or the folder `TAKES_CONFIG_DIR` names): the
  server's address, the person's id, email, name and role, and the token's id. No secret.
- **In Claude Code's own settings** (by the `claude` program): the MCP server `tavio-generator`, for the Windows user.

A `takes` that was signed in before as the same person keeps its own `takes login`; one signed in as someone else,
or to another server, is signed out first. Disconnect does what `takes logout` does (the token is revoked and a
`takes login` ended on the server, both are forgotten here), then `claude mcp remove`. When the `claude` program is
not found, Connect Claude still signs `takes` in and says to run the line; the tools then answer at once.

**An app that is not the installed one** (started with `--data`, or with `TAKES_CONFIG_DIR` / `TAKES_KEYCHAIN_SERVICE`
set, as the test app of `tools/dev/try.mjs` is): the line carries what `takes` needs to find that very app and that
very sign-in, one `-e "NAME=value"` each, after the name: `claude mcp add --scope user tavio-generator -e
"TAKES_DATA=<the app's data folder>" -e "TAKES_CONFIG_DIR=<folder>" -e "TAKES_KEYCHAIN_SERVICE=<name>" -- "<folder of
the app>\takes.exe" mcp` (`door_env` in `claude.rs`). Claude Code then starts `takes` with them: `ui_show` reaches the
test app's door, and the person's own `takes` sign-in is never replaced by a test one. An installed app has none of
the three, so its line is the plain one above. Seen: the line of a test app (through `claude_connect_line`), and the
button pressed in such an app with a stand-in for the `claude` program: the stand-in got the line's own words (first
`mcp remove --scope user tavio-generator`, then the `mcp add` with the three `-e`), and `takes mcp` started with
exactly these three settings answered `briefing` and `library_search` as the person and opened the test app's pages
with `ui_show` (`docs/v2/BUILD.md`, "The second wave walked together"). After Disconnect `ui_show` still opens a
page (it needs only the app's own door file and changes nothing); every other tool says nobody is signed in.

## As built

`takes mcp` is in `crates/cli/src/mcp`. The one table is `table.rs`; the reference printed from it is
`docs/agent/TOOLS.md` (`takes mcp --print-tools`). What was decided where this contract is silent, and what is left,
is in `docs/v2/BUILD.md` ("S3 as built"; for making through the app: "Claude makes through the app, as built").

## Not in version 1

Yes-cards for risky actions (a manager's agent changes model settings at once, and every change is recorded);
agents that live on the internet; the change feed for agents; project files on disk.
