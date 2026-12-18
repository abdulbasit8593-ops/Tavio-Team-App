# Manager side, editor downloads and the name "Tavio Generator" (2026-11-14)

The owner asked for this on 2026-11-14 and left the design to us ("you can create the design and implement it as you
like"; "this app is finished as soon as possible"). Built with tests, in three parallel areas (git worktrees), then
merged and checked together. The shared rules are the "Rules for every area" section of
`2026-11-13-fast-mode-tests.md`; they bind every area here too.

## What the owner asked for (their words, shortened)

- "each application will have an account ... we will send them invitation for the application and the link to download
  and install the application. Once the person installs the application he will register with his name and we need to
  make sure that somehow their name is same as the name that is appearing in the slack".
- Everything a person does is kept (generations, spend, projects) for senior editors to review later; the work is in
  Google Drive (the archive, already built). "The history part will come in later."
- "credit spent of each person. We only need to show total credit spent maybe ... in a day or in a week ... nothing too
  complex."
- "Managers will be the one that will come in and select whether they want to use KIE or Revana or even higgsfield ...
  how many people on kie or how many on revana and even how many on a single api key." Now: "keys management credit
  tracking".
- Managers log in to their own accounts; "at the moment we just need to make sure that the manager stuff is accessed by
  manager only".
- "editors can right click on any of the video to download it or maybe there is a download button ... all the downloads
  goes to the users downloads named correctly".
- "The app will be called Tavio Generator." "the editors will be simply installing this application nothing complex".

## Decisions (ours)

1. **One app for everyone.** A manager or admin signs in to the same app and sees a **Manage** button in the top bar;
   editors never see it, and every manager answer from the server is refused to editors (403).
2. **The Slack name comes from the invite.** The manager types the person's name exactly as it shows in Slack when
   inviting; the editor's join screen shows that name and asks only for a password. Managers can correct a name later.
   (No Slack connection, no Google sign-in for now: both can come later without changing this.)
3. **One link per person.** The invite link opens a small web page on the team server with a **Download Tavio
   Generator** button and the next step ("open the app and paste this link"). The app's join screen takes the same link.
4. **Keys are provider accounts.** A manager adds a key (Revana or Kie) with a label, sees its balance and how many
   people use it, makes one key the team default, replaces a key, or switches it off. Each person can be put on one key;
   everyone else uses the team default. When a person's key is busy or out of credit, the existing fallback rules move
   the video to the next key. Higgsfield needs its own adapter and API details: later.
5. **Spend in dollars, four numbers.** Per person and for the team: today, this week (Monday start), this month, all
   time, in the server's budget time zone (`TAKES_BUDGET_TZ`). "Spent" is the providers' real charges (the ledger's
   settle rows). Only managers ever see money.
6. **Downloads** go to `Downloads\Tavio Generator\<Project>\<YYYY-MM-DD>_<HHMM>_<short id>.mp4`: the short id is the
   one the video's Drive archive files carry, so a downloaded file can be matched to its record. A right-click on any
   video (grid, masonry and list) offers **Download** and **Reuse**; after a download a short message offers **Show in
   folder**.
7. **The name** "Tavio Generator" replaces "Takes" wherever a person sees it: window title, installer, Start menu,
   Downloads folder, Drive archive folder ("Tavio Generator Archive"), invite page. The identifier becomes
   `com.tavio.generator` (nothing is installed yet, so this is the moment). Internal names (`takes-server`, the `takes`
   command line, `TAKES_*` settings, crate names) stay.

## The server's answers (the contract between areas S and A)

Times on the wire are Unix milliseconds (ruling Q32). Money is US dollars as JSON numbers rounded to cents. Every
`/v1/admin/...` route requires a manager or admin token (`auth.require(Role::Manager)`), else 403 `forbidden`. Errors use
the existing error body (`{"error": {"code", "message", ...}}`) with one plain sentence in `message`.

A **person** object:
```json
{"id": "uuid", "name": "Sara Khan", "email": "sara@example.com", "role": "editor", "disabled": false,
 "key_id": "uuid or null", "key_label": "Revana main or null",
 "spent_today_usd": 1.35, "spent_week_usd": 4.2, "spent_month_usd": 12.6, "spent_total_usd": 40.05,
 "videos_today": 3, "videos_total": 88, "last_active_at": 1763100000000}
```
`key_id` null means the team default. `last_active_at` is the newest of the person's generations (null when none).

- `GET /v1/admin/people` ->
  `{"team": {"spent_today_usd", "spent_week_usd", "spent_month_usd", "spent_total_usd"}, "people": [person...],
    "invites": [{"id", "name", "email", "role", "created_at", "expires_at"}]}` (open invites only, newest first; people
  sorted by name).
- `PATCH /v1/admin/people/{id}` body, every field optional:
  `{"name": "...", "key_id": "uuid" | null, "disabled": true | false, "role": "editor" | "manager"}` -> the person.
  Managers and admins may change name, key and disabled of editors and managers; only an admin changes a role, and
  nobody changes an admin through this route. Nobody switches themselves off (409 `not_yourself`). `disabled: true` does
  exactly what `takes-server user disable` does (sessions and agent tokens end, unsent requests are cancelled with their
  holds released, open streams end); `false` is `user enable`. An unknown `key_id` -> 404 `no_such_key`.
- `POST /v1/admin/invites` body `{"name": "Sara Khan", "email": "sara@example.com", "role": "editor"}` ->
  `{"id", "invite_url": "<public url>/invite/<token>", "download_url": "<public url>/download", "expires_at",
    "message": "<a short text to paste into Slack: hello, the download link, then 'open Tavio Generator and paste this
    link', the invite link>"}`. Name 1-80 characters after trimming; role `editor` or `manager` (`admin` only by an
  admin). An email that already has an account -> 409 `email_taken`. The invite keeps the name.
- `DELETE /v1/admin/invites/{id}` -> 204 (the link stops working).
- `GET /v1/invites/{token}` (no sign-in) -> `{"name": "Sara Khan or null", "email", "role", "server_name"}`; 404
  `invite_not_found` for an unknown, used or expired token. It never tells anything else about the team.
- `POST /v1/invites/accept` (existing): when the invite has a name, the account gets that name and the body's `name` is
  ignored (older apps keep working).
- `GET /invite/{token}` (no sign-in): a small HTML page in the app's colours: "Hello <name>, you are invited to Tavio
  Generator." a **Download Tavio Generator** button (`/download`), and "Then open Tavio Generator and paste this page's
  address." For a bad token: "This invite link does not work any more. Ask your manager for a new one." HTML-escape
  every value.
- `GET /download` (no sign-in): the newest Windows installer the server offers (from `TAKES_RELEASES_DIR`, the same
  files `/v1/app/files/` serves; the installer `latest.json` names), as a file download with its own file name; a small
  HTML "No installer has been published yet." page (404) when there is none.

A **key** object:
```json
{"id": "uuid", "provider": "revana", "label": "Revana main", "key_last4": "ab12", "enabled": true,
 "is_default": true, "people": 3, "in_flight": 0, "last_fault": "key refused or null",
 "balance_usd": 12.34, "balance_at": 1763100000000,
 "spent_today_usd": 1.35, "spent_week_usd": 4.2, "spent_month_usd": 12.6, "spent_total_usd": 40.05}
```
`people` counts people put on this key (not counting those on the team default). `balance_usd`/`balance_at` are the last
balance the server read (the hourly check or a refresh), null when never read.

- `GET /v1/admin/keys` -> `{"keys": [key...], "providers": ["revana", "kie"]}` (default first, then by label).
- `POST /v1/admin/keys` body `{"provider": "revana" | "kie", "label": "Revana main", "key": "<secret>",
  "usd_per_credit": 0.005}` (`usd_per_credit` required for Kie, ignored for Revana) -> the key, 201. The server makes the
  provider account with the provider's standard address (Revana `https://api.revana.si`; Kie `https://api.kie.ai` with
  `upload_base=https://kieai.redpandaai.co`), seals the key, sets default list prices for `seedance-2.5` for that
  provider when it has none (the phase 3b list prices; `takes-server price set` can change them), and adds the key to the
  `seedance-2.5` route (the first key becomes the default). Then it asks the provider for the balance once; a refused
  key is still saved, with `last_fault` "key refused", so the manager sees it at once. A label already used -> 409
  `label_taken`. The key never comes back in any answer, log or error.
- `POST /v1/admin/keys/{id}/key` body `{"key": "<secret>"}` -> the key (the existing rotate: used at once, no restart).
- `PATCH /v1/admin/keys/{id}` body, optional fields `{"label", "enabled": bool, "default": true}` -> the key.
  `default: true` puts it first in the `seedance-2.5` route.
- `POST /v1/admin/keys/{id}/balance` -> the key, with a balance read now (a provider that fails: 502 with a plain
  sentence, the key row unchanged).

**Routing:** a person's key goes first for their videos when it is enabled and routed for the model; then the model's
route in its order. Every existing fallback rule stays (a create that may have reached a provider never moves; a
provider-only option never moves).

## Areas

| Area | Worktree / branch | What |
|---|---|---|
| S | `<PROJECT_DIR>-m-server` / `mgr-server` | everything under "The server's answers": migrations, routes, routing by person, the invite page and `/download`, the invite's name at accept, `takes-server invite --name`, tests |
| A | `<PROJECT_DIR>-m-app` / `mgr-app` | the Manage screens (People with team totals, Invite, Keys), the join screen with the invite's name, app-core calls + Tauri commands, role gating, tests |
| E | `<PROJECT_DIR>-m-editor` / `mgr-editor` | right-click Download / Reuse, the download name with the short id, Show in folder, the rename to Tavio Generator everywhere a person sees it (app, installer, Drive folder default, invite page wording is S's), tools and docs that name the window, tests |

Area A builds against `FakeRemote` with the JSON above; area S tests the routes with the existing `TestApp`. After the
merge, an end-to-end test drives the real server through the app core's HTTP client (merge step).

## Merge and final checks

Merge S, then A, then E (`--no-ff`). Then: the full Rust, app and tool suites; a new end-to-end test in `crates/e2e`
that invites a person with a name, joins through the app core, assigns them a key and reads people/keys/spend through
`HttpRemote`; the three walk-throughs (window title "Tavio Generator"); `npm run bench` twice; release builds.
