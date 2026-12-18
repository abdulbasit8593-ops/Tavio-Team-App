# Phase 3a: Team Server Implementation Plan

**Goal:** An editor signs in, presses Generate, and the team server queues the request, sends it to a provider adapter (a stand-in provider in this phase), polls, downloads the result, makes poster, preview, proxy and ThumbHash with ffmpeg, and the desktop app syncs the new state and media back and plays it, with every editor seeing only their own work and no provider key or cost on the laptop.

**Architecture:** One Rust process (`takes-server`: axum API plus worker tasks) owns a Postgres database that is the truth, the queue and the audit log; the `generations` table is the queue (`FOR UPDATE SKIP LOCKED`), and every synced row carries a `seq` from one sequence taken under an advisory lock, so `changes?after=<cursor>` never skips a row. Providers sit behind one trait in `takes-providers`; 3a ships one adapter (the Revana shape) pointed at `takes-standin`, a local HTTP server that imitates Revana and Kie. The desktop app keeps reading only its local SQLite (one file per signed-in account): a sync thread pulls changes, listens on one SSE stream, drains the outbox with `client_key` as the idempotency key, and fetches media by content hash into the existing store; the web view never talks to the network.

**Tech Stack:** Rust 1.96: axum 0.8, tokio 1, sqlx 0.8 (Postgres, runtime queries only, embedded migrations), reqwest 0.12 (server to provider), argon2 0.5, chacha20poly1305, clap 4, async-trait, thumbhash, image 0.25; client: ureq 3 (blocking), keyring 3 (`windows-native`); PostgreSQL 17.9 (portable EnterpriseDB binaries); ffmpeg and ffprobe on the PATH; existing Tauri 2 / React 19 / Zustand / Vitest front end. Use the newest release of each crate inside the named major (`cargo add`); if an API named here has moved, adapt and say so in the task report.

**Spec:** `docs/2026-11-11-takes-design.md` (sections 0, 3, 4, 5, 6, 8, 11, 12, 12a). Also read: `docs/plans/ROADMAP.md`, `docs/phase1-results.md` ("Requirements for later phases"), `docs/phase2-results.md`, `docs/plans/2026-11-12-phase2-rulings.md` (P21, P22, P24, P33, P39, P44), and the provider facts in `docs/plans/2026-11-11-phase0-face-test.md` (Global Constraints: endpoints, bodies, the redirect rule).

## Global Constraints

From the spec, verbatim:
- "An editor sees only their own work." "Editors never see prices, estimates or spend anywhere in the app". "Editors do not choose the provider".
- "provider keys never on laptops"; "provider keys and the Drive token encrypted on the server and never returned"; "tokens in the OS keychain; roles checked on every server endpoint"; "append-only audit log".
- "The UI never waits on the network. It reads a local SQLite copy of the history and small local poster files."
- "laptops pull `changes?after=<cursor>` and hold one live stream."
- "States: queued → submitting → running → downloading → processing → archiving → done | failed | cancelled. The provider task id is saved the moment it is known; after a crash, running jobs resume polling and are never re-sent."
- "Queue: Postgres table (`FOR UPDATE SKIP LOCKED`), per-provider throttles".
- "ffmpeg on the server: poster WebP, 360p H.264 hover preview, H.264 proxy, ThumbHash"; "All MP4s are written with the index first (`+faststart`)."
- "Kie returns HTTP 200 on errors (read `code`) ... allows about 20 new tasks per 10 s; has no idempotency key". "Revana has real status codes, an `Idempotency-Key` ... no webhook on the main API (poll) ... machine-readable refusals (`content_policy` + reason)."
- "the server keeps its own copy of every reference and re-uploads per run; downloads every result at once".
- "Content refusals and input errors are never resent; the editor decides." "Nothing is hard-deleted in v1."
- "A failed one says why in plain words, for example \"a reference looks like a real person\"."
- Phase 1 requirement: "The server's ffmpeg step must keep a keyframe at least every second (`-g 30` at 30 fps)." "An unknown state must not empty the wall".

Project rules:
- Windows first. The repository path may contain a space (e.g. `D:\My Work\Takes`): quote it in every command and test every script with it.
- `app/src-tauri` stays thin and has no tests (its test binary cannot start on Windows). Testable Rust lives in `crates/*`. Rust tests: `cargo test --workspace --exclude takes-app`; front end: `npm test` in `app/`; Node tools: `node --test <folder>/*.test.mjs`.
- `takes-core` does no IO and has no Tauri types. `takes-providers` has no Tauri and no Postgres types.
- No Postgres and no Docker are installed. Tests that need Postgres use the portable one from Task 1 (`node tools/pg/pg.mjs up` first) and create a throwaway database per test. A test that cannot reach Postgres fails with the sentence "Postgres is not running. Start it with: node tools/pg/pg.mjs up"; it never skips.
- Nothing is installed outside the project folder: no Windows service, no installer. `dev-tools/` and `dev-data/` are git-ignored.
- Stop only processes you started, by PID (`pg_ctl stop` for Postgres). Never kill by name, except `takes-app.exe`, `takes-server.exe` and `takes-standin.exe`. Never `msedgewebview2.exe`.
- Screenshots are of the app window only (PrintWindow, `tools/walk/shot.ps1`); the screen is never copied.
- Nothing secret is committed. Commits are local, never pushed.
- "Takes" as a product name appears only in `app/src-tauri/tauri.conf.json` and `app/src/lib/appName.ts`; Rust gets it from `package_info().name`.
- No real provider is called in this phase. No provider name, key, task id, price or cost may appear in any JSON the app receives, in the local SQLite or in the UI.
- Every awaited command in the UI catches its error and says one plain sentence in the toast (P33). A test stub with no assertions is a defect (P22). Shared test helpers live in one `tests/common/mod.rs` per crate (P24).
- The speed budgets B1 to B7 (`app/src/bench/budgets.ts`) must still pass at the end, unchanged; Task 25 adds B8.

Fixed values (every task uses these):

| Thing | Value |
|---|---|
| Postgres binaries | `https://get.enterprisedb.com/postgresql/postgresql-17.9-1-windows-x64-binaries.zip` (334,313,473 bytes; checked 2026-11-12) unpacked to `dev-tools/pgsql` |
| Postgres data, port, user | `dev-data/pg/data`, `127.0.0.1:54329`, superuser `takes`, password in `dev-data/pg/password.txt`, admin URL in `dev-data/pg/url.txt` |
| Databases | development `takes_dev`; tests `takes_t_<16 hex>` |
| Server | `127.0.0.1:8787`; media under `dev-data/server/media`; master key in `dev-data/server/master.key` |
| Stand-in provider | API `127.0.0.1:8788`, file host `127.0.0.1:8789`, key `standin-key` |
| State bytes | 0 queued, 1 running, 2 done, 3 failed, 4 cancelled, 5 submitting, 6 downloading, 7 processing (8 is kept for archiving, phase 4). Active = 0, 1, 5, 6, 7 |
| Reason bytes (tile byte 19) | 0 none, 1 refused, 2 timed out, 3 other, 4 real person, 5 cancelled |
| Error codes on a generation (`error_code` / `error_reason`) | `content_policy` / `real_person` or the provider's reason word; `timeout` / `timeout`; `provider_busy` / `busy`; `provider_error` / `error`; `bad_output` / `unreadable`; `invalid_input` / `invalid`; `submit_unknown` / `unknown`; client only: `rejected` / the server's sentence |
| Limits | password at least 10 characters; reference file at most 200 MB; session lives 30 days after last use; invite lives 7 days; `changes` page 500 (max 2000); at most 500 active videos per editor |
| Worker settings (defaults) | 8 workers; poll every 3 s; job timeout 30 min; lease 2 min; submit backoff `min(60, 2^attempt * 2)` s, 8 attempts; 2 ffmpeg jobs at once |

Decisions this plan makes (the owner can overrule each):
1. **Server location:** runs on this computer for development (`127.0.0.1`); Docker Compose and Caddy files for a VPS are written in Task 17 but cannot be run here (Docker is not installed), so they are untested.
2. **Team size:** designed for up to 30 editors and about 2,000 generations a day: one server process, 8 workers, one Postgres.
3. **Shared projects:** a project can have several members; each editor sees only their own videos in it. Members are added by the admin command (no screen). Rename: the project's maker or a manager. Archive is per member (it hides the project for that person only).
4. **Sign-in:** invite link plus password; roles editor, manager, admin. No manager screens: one manager-only endpoint (`GET /v1/admin/overview`) proves the role check. The first admin, invites, members, the provider account and the routing are made with `takes-server` subcommands.
5. **Live stream:** SSE (`GET /v1/stream`). An event only says "something changed"; the app then pulls `changes`. The app also pulls every 30 s as a safety net.
6. **Media access:** the app's Rust core fetches media with its session token (`Authorization: Bearer`) and checks the content hash; the spec's "short-lived signed media URLs" are not needed because no server URL ever reaches the web view. To revisit if media moves to an object store.
7. **`seq`:** only synced tables carry it (`projects`, `project_members`, `generations`); a generation's outputs and references travel inside its row. The spec's "every table has a rising seq" is narrowed to what laptops pull.
8. **Local database per account:** `<data>/accounts/<host>_<user id>/takes.db` and `.../media`. `--db` and `--media` still work (development); a database is bound to the first account that opens it and refuses any other.
9. **Outbox rule (P44):** only requests still queued are sent, with `client_key` as the idempotency key end to end. A request made before this database's first sign-in is never sent on its own: the editor is asked once, "Send N requests made before you signed in?"; "Keep them here" marks them cancelled locally.
10. **Projects need the connection:** New project, Rename and Archive go to the server first and are applied locally at once from its answer. Generate never waits: it writes locally and the outbox sends it.
11. **Posters:** a video's poster hash is written to the local row only when the file is in the local store (until then the tile shows its ThumbHash), fetched in the background, open project first, newest first. Previews, proxies and reference files are fetched on first use by the media store itself; previews and proxies live in a 20 GB cache, least recently used removed first.
12. **Originals** stay on the server (Drive is phase 4). Download fetches the original through the server.
13. **Not in 3a (3b or later):** real Revana and Kie adapters, the spend ledger, budgets and caps, price tables, fallback to a second provider, balance checks, cancel, the CLI, Drive. 3a records the provider's reported cost on the generation row and leaves the three ledger points marked in code (`// 3b: hold`, `// 3b: settle`, `// 3b: release`).
14. **Stand-in endpoints that the spec does not document** (`POST /v1/quotes`, `GET /v1/balance`, Kie's upload answer field `data.downloadUrl`, Kie states `waiting|queuing|generating|success|fail`) are assumptions; 3b pins them against the live documentation.
15. **Simulator** stays for offline development: `--simulate`, `--bench` or `--local` run without a server on local files; otherwise the app runs against a server and shows the sign-in screen until someone is signed in.
16. **Sign out** is a text button beside the editor's name on the projects page (the spec has no account menu).

Copy (exact):

| Where | Sentence |
|---|---|
| reason 4 short / long | `Refused` / `A reference looks like a real person. Use a different picture and try again.` |
| reason 5 short / long | `Cancelled` / `This request was cancelled and was not sent.` |
| `bad_credentials` (401) | The email or the password is not right. |
| `locked` (429) | Too many tries. Wait 15 minutes and try again. |
| `invite_invalid` (410) | This invite link is not valid any more. Ask for a new one. |
| `weak_password` (422) | Choose a password with at least 10 characters. |
| `name_empty` (422) | Enter your name. |
| `unauthorized` (401) | Sign in again. |
| `forbidden` (403) | You are not allowed to do that. |
| `not_member` (403) | You are not a member of that project. |
| `not_owner` (403) | Only the person who made this project can rename it. |
| `name_taken` (409, with `id`) | You already have a project with that name. |
| `no_route` (422) | This model is not available. |
| `refs_missing` (409, with `hashes`) | Some files are not on the server yet. |
| `hash_mismatch` (422) | That file did not arrive whole. Try again. |
| `too_large` (413) | That file is too large. The limit is 200 MB. |
| `bad_file` (422) | That file cannot be used here. |
| `too_many_active` (429) | You have too many videos in the making. Wait for some to finish. |
| `not_ready` (409) | This video is not finished yet. |
| `not_found` (404) | That does not exist. |
| app, no session | Sign in first. |
| app, network | Could not reach the server. Try again. |
| app, plain http to a non-local host | The server address must start with https:// |
| app, bad invite link | That is not an invite link. |
| app, wrong database | This database belongs to another account. |
| app, project change offline | You are offline. Projects can be changed when the connection is back. |
| top bar label / its title | `Offline` / `No connection to the server. Your requests are kept and sent when it is back.` |
| pre-sign-in dialog | title `Send {n} requests made before you signed in?` (`Send 1 request made before you signed in?`); body `They were made on this computer before you signed in. Sending them makes {n} videos.`; buttons `Send`, `Keep them here` |
| sign-in screen | title `Sign in`; fields `Server address`, `Email`, `Password`; button `Sign in`; link `Join with an invite link` |
| join screen | title `Join your team`; fields `Invite link`, `Your name`, `Choose a password`; button `Join`; link `I already have an account` |

Server API (JSON; errors are `{"error":{"code","message", ...}}` with real status codes; every route except `health`, `sessions` (POST) and `invites/accept` needs `Authorization: Bearer <token>`; the minimum role is editor unless said):

| Route | Body → answer | Task |
|---|---|---|
| `GET /v1/health` | → `{"ok":true,"version"}` | 4 |
| `POST /v1/sessions` | `SignInBody` → `SessionView` | 5 |
| `POST /v1/invites/accept` | `AcceptInviteBody` → `SessionView` | 5 |
| `DELETE /v1/sessions/current` | → 204 | 5 |
| `GET /v1/me` | → `UserView` | 5 |
| `GET /v1/admin/overview` (manager) | → `{"users":[{"email","queued","active","done","failed"}]}` | 5 |
| `POST /v1/projects` | `NewProjectBody` → 201 `ProjectView` | 6 |
| `PATCH /v1/projects/{id}` | `PatchProjectBody` → `ProjectView` | 6 |
| `POST /v1/refs/{hash}/claim` | → 204, or 404 when the server lacks the file | 7 |
| `PUT /v1/refs/{hash}?ext=<ext>` | raw bytes → 201 | 7 |
| `GET /v1/refs/{hash}` | → the file | 7 |
| `GET /v1/models` | → `ModelView[]` | 10 |
| `POST /v1/generations` | `NewGenerationBody` → 201 `GenerationView` (200 when the `client_key` was seen before) | 11 |
| `GET /v1/changes?after=<seq>&limit=<n>` | → `Changes` | 12 |
| `GET /v1/stream` | SSE: `event: change` | 12 |
| `GET /v1/media/{kind}/{hex}` (`poster`, `preview`, `proxy`) | → the file | 16 |
| `GET /v1/generations/{id}/original` | → the MP4 | 16 |

## Review Focus

1. **The laptop closes or loses the network in the middle** (after the server took a request but before the app wrote that down, or while a video is being made): on return the app catches up, nothing is sent twice and nothing is lost. Tests: Task 20 (`a_crash_after_the_post_resends_and_gets_the_same_video`), Task 22 (`offline_generate_is_sent_once_when_the_server_returns`).
2. **The server restarts in the middle of a job:** a running job resumes polling by its saved task id; a job caught while submitting is re-sent only with the same idempotency key (and failed as `submit_unknown` on a provider without one). Test: Task 14 (`a_restart_resumes_polling_and_never_submits_twice`), Task 13 (`a_stale_submitting_job_on_a_non_idempotent_provider_fails`).
3. **A slow transaction and the cursor:** a change that commits late must not get a `seq` below one a laptop has already pulled. Tests: Task 4 (`a_second_writer_waits_for_the_first`), Task 12 (`a_reader_never_skips_a_late_commit`).
4. **Two people on one Windows account, or a database of another account:** signing out and in as someone else never shows the first person's rows, and a database bound to one account refuses another. Tests: Task 18 (`a_bound_database_refuses_another_account`), Task 19 (`a_second_person_gets_their_own_files`).
5. **Broken media:** a provider result that is not a video (an error page, zero bytes) fails the job as `bad_output`; a media file that arrives on the laptop with the wrong hash is thrown away and asked again, never shown. Tests: Task 15 (`a_result_that_is_not_a_video_fails_as_bad_output`), Task 21 (`a_file_with_the_wrong_hash_is_refused`).

## File Map

```
tools/pg/                      pg.mjs (install, init, start, stop, status, url, up, clean), lib.mjs, lib.test.mjs, pg.lock.json
tools/dev/                     stack.mjs (Postgres + stand-in + server for development), lib.mjs, lib.test.mjs
tools/walk3a/                  walk.mjs (the end-to-end walk-through), lib.test.mjs
deploy/                        Dockerfile, docker-compose.yml, Caddyfile, .env.example, README.md   (written, not run)
crates/core/src/               types.rs (states), tile.rs (reasons), wire.rs (new: API types), manifest.rs (stored_params, placeholder_size)
crates/providers/              lib.rs (Provider trait, Job, Poll, ProviderError, build), revana.rs
crates/standin/                lib.rs (serve, Options, Standin, Stats), revana.rs, kie.rs, jobs.rs, bin/takes-standin.rs
crates/server/                 migrations/0001_init.sql; src: lib.rs, main.rs, cli.rs, config.rs, db.rs, error.rs, auth.rs, admin.rs,
                               crypto.rs, routing.rs, hub.rs, queue.rs, worker.rs, mediaproc.rs,
                               http/{mod,sessions,projects,refs,models,generations,changes,stream,media,overview}.rs;
                               tests/common/mod.rs + one test file per task
crates/client-db/              migrations/0003_sync.sql; src/sync.rs (new), requests.rs, tiles.rs, projects.rs
crates/media/src/              store.rs (fetcher on a miss, cache cap), respond.rs
crates/app-core/src/           config.rs (modes), host.rs, keychain.rs, remote.rs (Remote, HttpRemote, Gate), sync.rs, drain.rs, fetch.rs,
                               generate.rs, download.rs, core.rs, sim.rs
crates/e2e/                    tests/loop.rs (server + stand-in + app-core in one process)
app/src-tauri/src/lib.rs       Host in the state, sign-in commands, events
app/src/                       auth/SignIn.tsx, auth/PreSignIn.tsx, state/session.ts, lib/ipc.ts, lib/events.ts, lib/tileIndex.ts, lib/record.ts,
                               project/TopBar.tsx, projects/ProjectsPage.tsx, App.tsx, bench/*
docs/phase3a-results.md, docs/phase3a-screens/
```

---

### Task 1: Portable PostgreSQL for development and tests

**Files:**
- Create: `tools/pg/pg.mjs`, `tools/pg/lib.mjs`, `tools/pg/lib.test.mjs`, `tools/pg/pg.lock.json`
- Modify: `.gitignore` (add `dev-tools/`), `README.md` (the commands)

**Interfaces:**
- Produces: `node tools/pg/pg.mjs <install|init|start|stop|status|url|up|clean>` (run from the repository root). `up` = install, init, start, and is safe to repeat. `url` prints the admin URL `postgres://takes:<password>@127.0.0.1:54329/postgres`, which `init` also writes to `dev-data/pg/url.txt`. `clean` drops every database named `takes_t_%`. Exit 0 on success; one-line errors.
- Produces (`lib.mjs`): `PG = { version: '17.9-1', url, bytes: 334313473, port: 54329, user: 'takes' }`, `paths(root) -> { zip, bin, data, log, password, urlFile }`, `adminUrl(password) -> string`, `initdbArgs(p) -> string[]`, `startArgs(p) -> string[]`, `stopArgs(p) -> string[]`.

- [ ] **Step 1: Write the failing test** (`tools/pg/lib.test.mjs`)

```js
test('paths keep the space in the root and stay inside the project', () => {
  const p = paths('D:\\My Work\\Takes');
  assert.equal(p.bin, 'D:\\My Work\\Takes\\dev-tools\\pgsql\\bin');
  assert.equal(p.data, 'D:\\My Work\\Takes\\dev-data\\pg\\data');
  assert.equal(p.zip, 'D:\\My Work\\Takes\\dev-tools\\postgresql-17.9-1-windows-x64-binaries.zip');
});
test('initdb: one superuser, password file, scram, UTF8', () => {
  assert.deepEqual(initdbArgs(paths('C:\\r')), ['-D', 'C:\\r\\dev-data\\pg\\data', '-U', 'takes', '--pwfile', 'C:\\r\\dev-data\\pg\\password.txt',
    '--auth=scram-sha-256', '-E', 'UTF8', '--locale=C']);
});
test('start listens on 127.0.0.1:54329 only and logs to a file', () => {
  const a = startArgs(paths('C:\\r'));
  assert.deepEqual(a.slice(0, 5), ['start', '-D', 'C:\\r\\dev-data\\pg\\data', '-l', 'C:\\r\\dev-data\\pg\\pg.log']);
  assert.ok(a.includes('-w') && a.at(-1) === '-p 54329 -c listen_addresses=127.0.0.1');
});
test('stop is a fast pg_ctl stop, never a kill', () => assert.deepEqual(stopArgs(paths('C:\\r')), ['stop', '-D', 'C:\\r\\dev-data\\pg\\data', '-m', 'fast', '-w']));
test('the admin URL', () => assert.equal(adminUrl('s3cret'), 'postgres://takes:s3cret@127.0.0.1:54329/postgres'));
```

- [ ] **Step 2: Run it and see it fail** — `node --test tools/pg/*.test.mjs` → FAIL (module not found).
- [ ] **Step 3: Write `lib.mjs`** to the signatures above (`startArgs` ends with `'-o', '-p 54329 -c listen_addresses=127.0.0.1'`).
- [ ] **Step 4: Write `pg.mjs`.** `install`: skip when `dev-tools/pgsql/bin/postgres.exe` exists; else download `PG.url` to `paths.zip` (streamed, no shell), refuse a size other than `PG.bytes`, compute SHA-256; when `pg.lock.json` has no `sha256`, write it (first download), otherwise refuse a different one; unpack with `C:\Windows\System32\tar.exe -xf <zip> -C dev-tools` (the zip's top folder is `pgsql`). `init`: skip when `data/PG_VERSION` exists; else write 32 random hex characters to `password.txt`, run `initdb.exe` with `initdbArgs`, write `url.txt`. `start`: when `pg_ctl status` says it is not running, run `pg_ctl.exe` with `startArgs`. `stop`: `pg_ctl.exe` with `stopArgs`. `clean`: `psql.exe` with the admin URL, `SELECT datname FROM pg_database WHERE datname LIKE 'takes_t_%'`, then `DROP DATABASE ... WITH (FORCE)` for each. Every child is started with an argument array (`spawnSync(exe, args)`), never a command string, so the space in the path needs no quoting.
- [ ] **Step 5: Run for real** — `node tools/pg/pg.mjs up`, then `node tools/pg/pg.mjs status` → prints `running on 127.0.0.1:54329`; `"dev-tools/pgsql/bin/psql.exe" "<the URL from url.txt>" -c "select version()"` → a row starting `PostgreSQL 17.9`; `node tools/pg/pg.mjs stop` → `status` prints `stopped`; `up` again works. `netstat -ano | findstr 54329` shows only `127.0.0.1:54329`.
- [ ] **Step 6: Commit** — `git add tools/pg .gitignore README.md` ; `git commit -m "feat(tools): portable PostgreSQL for development and tests"`

### Task 2: States and failure reasons on the client

**Files:**
- Modify: `crates/core/src/types.rs`, `crates/core/src/tile.rs`, `crates/client-db/src/tiles.rs`, `crates/client-db/src/requests.rs` (`running_count`), `crates/client-db/src/projects.rs` (`CARD_SELECT` running count), `app/src/lib/tileIndex.ts`, `app/src/lib/record.ts`
- Test: `crates/core/src/types.rs` (unit), `crates/client-db/tests/tiles.rs`, `crates/client-db/tests/projects.rs`, `app/src/lib/tileIndex.test.ts`, `app/src/lib/record.test.ts`

**Interfaces:**
- Produces (Rust): `Status::{Queued=0, Running=1, Done=2, Failed=3, Cancelled=4, Submitting=5, Downloading=6, Processing=7}` with `TryFrom<u8>`; `pub const ACTIVE_STATES: [u8; 5] = [0, 1, 5, 6, 7]`; `pub fn is_active(state: u8) -> bool`; `tile::REASON_REAL_PERSON: u8 = 4`, `tile::REASON_CANCELLED: u8 = 5`.
- Produces (TS): `STATUS` gains `cancelled: 4, submitting: 5, downloading: 6, processing: 7`; `statusKind(b)`: 1, 5, 6, 7 → `'running'`; 2 → `'done'`; 3, 4 → `'failed'`; every other byte → `'queued'`. `failReason(row: Pick<Row,'status'|'error_code'|'error_reason'>): number`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/client-db/tests/tiles.rs
#[test]
fn reasons_real_person_and_cancelled() {
    // rows: failed content_policy/real_person, failed content_policy/copyright, failed timeout/timeout, cancelled, failed provider_error/error
    assert_eq!(reasons, vec![4, 1, 2, 5, 3]);
}
#[test]
fn hide_failed_also_hides_cancelled() { /* filter.hide_failed = true -> neither state 3 nor 4 is listed */ }
// crates/client-db/tests/projects.rs
#[test]
fn running_counts_every_active_state() {
    // one row in each state 0..=7 -> running_count() == 5 and the card's `running` == 5
}
```
```ts
// app/src/lib/tileIndex.test.ts
expect([0, 1, 2, 3, 4, 5, 6, 7, 8, 200].map(statusKind)).toEqual(
  ['queued', 'running', 'done', 'failed', 'failed', 'running', 'running', 'running', 'queued', 'queued']);
// app/src/lib/record.test.ts
expect(failReason({ status: 3, error_code: 'content_policy', error_reason: 'real_person' })).toBe(4);
expect(failReason({ status: 4, error_code: null, error_reason: null })).toBe(5);
expect(failLong(4)).toBe('A reference looks like a real person. Use a different picture and try again.');
expect(failShort(5)).toBe('Cancelled');
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-core -p takes-client-db` and `npm test` in `app/`.
- [ ] **Step 3: Implement.** `reason_of(state, error_code, error_reason)` in `tiles.rs` stays the one place that maps codes to bytes (state 4 → 5; `content_policy` + `real_person` → 4). `hide_failed` becomes `state NOT IN (3, 4)`. Every "queued or running" count uses `ACTIVE_STATES`. An unknown state byte still never fails a query or the parser (F8).
- [ ] **Step 4: Run** — both commands pass; also `cargo test --workspace --exclude takes-app`.
- [ ] **Step 5: Commit** — `git commit -m "feat(core): the server's states and the real-person and cancelled reasons"`

### Task 3: API types and shared request helpers

**Files:**
- Create: `crates/core/src/wire.rs`
- Modify: `crates/core/src/lib.rs`, `crates/core/src/manifest.rs`, `crates/app-core/src/generate.rs` (use the moved helpers; keep `pub use` of `placeholder_size`)
- Test: `crates/core/tests/wire.rs`, `crates/core/tests/manifest.rs`

**Interfaces:**
- Produces (`takes_core::wire`, all `Serialize + Deserialize + Clone + Debug`, field names as written, ids are strings):
  - `UserView { id, email, name, role }`; `SessionView { token, user: UserView }`; `SignInBody { email, password, device }`; `AcceptInviteBody { token, name, password, device }`
  - `ProjectView { id, name, archived: bool, created_at: i64, seq: i64 }`; `NewProjectBody { name }`; `PatchProjectBody { name: Option<String>, archived: Option<bool> }`
  - `RefView { role, ord: u32, hash, ext, kind, name, bytes: i64, width: u32, height: u32, duration_ms: u32, thumb: Option<String> }`
  - `GenerationView { id, short_id, client_key, project_id, created_at: i64, state: u8, progress: u8, model, mode, prompt, params: Map<String, Value>, width: u32, height: u32, duration_ms: u32, resolution: u8, has_audio: bool, error_code: Option<String>, error_reason: Option<String>, poster: Option<String>, preview: Option<String>, proxy: Option<String>, thumbhash: Option<String> /* base64 */, refs: Vec<RefView>, seq: i64 }`
  - `NewGenRef { role, hash, name }`; `NewGenerationBody { client_key, project_id, created_at: i64, model, mode, prompt, params: Map<String, Value>, refs: Vec<NewGenRef> }`
  - `Changes { cursor: i64, more: bool, projects: Vec<ProjectView>, generations: Vec<GenerationView> }`
  - `ErrorBody { error: ErrorView }`, `ErrorView { code, message, #[serde(flatten)] extra: Map<String, Value> }`
  - `pub const FORBIDDEN_KEYS: [&str; 6] = ["provider", "cost", "price", "task_id", "api_key", "balance"]` (no key of any type above may contain one of these words; the server tests reuse the list) and `pub fn all_keys(v: &Value) -> Vec<String>` (every object key at any depth).
- Produces (`takes_core::manifest`): `pub fn stored_params(model: &str, n: &Normalized) -> Map<String, Value>` (the normalized params plus `"v": 1`, `"model"`, `"mode"`), `pub fn request_params(stored: &Map<String, Value>) -> Map<String, Value>` (drops `v`, `model`, `mode`), `pub fn placeholder_size(aspect_ratio: &str, resolution: &str, fallback: Option<(u32, u32)>) -> (u32, u32)` (moved unchanged from `app-core`), `pub fn row_fields(n: &Normalized) -> (u32 /*duration_ms*/, u8 /*resolution byte*/, bool /*has_audio*/)`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/core/tests/wire.rs
#[test]
fn a_generation_round_trips_and_names_nothing_secret() {
    let g = sample_generation(); // every Option filled, one ref
    let json = serde_json::to_value(&g).unwrap();
    assert_eq!(serde_json::from_value::<GenerationView>(json.clone()).unwrap().client_key, g.client_key);
    for key in all_keys(&json) { for bad in FORBIDDEN_KEYS { assert!(!key.contains(bad), "{key}"); } }
}
#[test]
fn an_error_keeps_its_extra_fields() {
    let e: ErrorBody = serde_json::from_str(r#"{"error":{"code":"name_taken","message":"m","id":"p1"}}"#).unwrap();
    assert_eq!(e.error.extra["id"], "p1");
}
// crates/core/tests/manifest.rs
#[test]
fn stored_and_request_params_are_inverse() {
    let n = normalize(&m, &[], &text_request()).unwrap();
    let stored = stored_params("seedance-2.5", &n);
    assert_eq!((stored["v"].clone(), stored["model"].clone(), stored["mode"].clone()), (json!(1), json!("seedance-2.5"), json!("text")));
    assert_eq!(request_params(&stored), n.params);
    assert_eq!(row_fields(&n), (10_000, 0, true)); // defaults: 10 s, 480p, sound on
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-core`.
- [ ] **Step 3: Implement** the types and helpers; `Core::generate` builds `params_json`, the size and the row fields through them (its tests must pass unchanged).
- [ ] **Step 4: Run** — `cargo test --workspace --exclude takes-app` passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(core): API types and shared request helpers"`

### Task 4: Server crate, schema, `seq` and the test harness

**Files:**
- Create: `crates/server/Cargo.toml` (package `takes-server`, lib + bin `takes-server`, feature `test-util`), `crates/server/migrations/0001_init.sql`, `crates/server/src/{lib,main,config,db,error,testutil}.rs`, `crates/server/src/http/mod.rs`, `crates/server/tests/common/mod.rs`, `crates/server/tests/schema.rs`

**Interfaces:**
- Produces:
  - `pub struct Config { database_url: String, listen: SocketAddr, public_url: String, media_dir: PathBuf, master_key: [u8; 32], ffmpeg: String, ffprobe: String, workers: usize, poll_every: Duration, idle_every: Duration, job_timeout: Duration, lease: Duration, max_attempts: u32, max_active_per_user: i64, session_days: i64, dev: bool }`; `Config::from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Config, String>` reads `TAKES_DATABASE_URL` (required), `TAKES_LISTEN` (`127.0.0.1:8787`), `TAKES_PUBLIC_URL` (`http://127.0.0.1:8787`), `TAKES_MEDIA_DIR` (required), `TAKES_MASTER_KEY` (required, base64 of 32 bytes), `TAKES_FFMPEG` (`ffmpeg`), `TAKES_FFPROBE` (`ffprobe`), `TAKES_WORKERS` (8), `TAKES_DEV` (`1` = true); the rest take the defaults of Global Constraints. `Config::for_tests(database_url: String, media_dir: PathBuf) -> Config` (poll 50 ms, idle 50 ms, lease 2 s, job timeout 5 s, 2 workers).
  - `pub async fn connect(database_url: &str) -> Result<PgPool, String>` (pool of 10, runs the embedded migrations).
  - `pub struct ApiError { pub status: StatusCode, pub code: &'static str, pub message: String, pub extra: serde_json::Map<String, Value> }` with `ApiError::new(status, code, message)`, `.with(key, value)`, `IntoResponse` (the `ErrorBody` JSON), `From<sqlx::Error>` (500 `internal`, "Something went wrong on the server.", the cause only in the log).
  - `#[derive(Clone)] pub struct AppState { pub db: PgPool, pub cfg: Arc<Config>, pub store: Arc<takes_media::Store> }` (later tasks add fields), `pub fn router(state: AppState) -> axum::Router`, `pub async fn start(cfg: Config, with_workers: bool) -> Result<Running, String>`, `pub struct Running { pub base: String, pub state: AppState }` with `pub async fn stop(self)`. The server binds `cfg.listen` (port 0 in tests). JSON bodies are limited to 1 MB.
  - Test harness: `crates/server/src/testutil.rs`, compiled only with the feature `test-util` (so Task 22's crate can use it too); `tests/common/mod.rs` is one line, `pub use takes_server::testutil::*;`, and the crate lists itself under `[dev-dependencies]` as `takes-server = { path = ".", features = ["test-util"] }` so a plain `cargo test -p takes-server` switches it on (if cargo refuses that, run the server's tests with `--features test-util` and say so). Later tasks that say "Harness" add to `testutil.rs`. It holds: `pub async fn test_db() -> (PgPool, String /* url */)` (admin URL from `TAKES_TEST_PG`, else `<repo>/dev-data/pg/url.txt`; creates `takes_t_<16 hex>`; panics with the "Postgres is not running" sentence), `pub async fn app() -> TestApp` and `app_with(f: impl FnOnce(&mut Config)) -> TestApp` (workers off unless the closure sets them on through `TestApp::start_workers`), `TestApp { pub base: String, pub db: PgPool, pub state: AppState, pub http: reqwest::Client, pub media: tempfile::TempDir }`, `TestApp::get/post/patch/put(&self, token: Option<&str>, path, body) -> (StatusCode, Value)`, `TestApp::call(&self, method: &str, path: &str, token: Option<&str>) -> (StatusCode, Value)`.
  - `pub const ROUTES: &[(&str /* method */, &str /* path */, Option<Role>)]` in `http/mod.rs` (`None` = no token needed; `Role` arrives with Task 5, until then the third field is a `bool`): the one table `router()` is built from. Every later task adds its routes to it.
- Schema (`0001_init.sql`), exact tables and columns:

```sql
CREATE SEQUENCE change_seq;
CREATE SEQUENCE gen_short_seq START 1296;            -- 'g' || base36 -> g100, g101, ...
CREATE FUNCTION bump_seq() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN PERFORM pg_advisory_xact_lock(7461001); NEW.seq := nextval('change_seq'); RETURN NEW; END $$;

users(id uuid PK DEFAULT gen_random_uuid(), email text NOT NULL, name text NOT NULL,
  role text NOT NULL CHECK (role IN ('editor','manager','admin')), password_hash text, disabled boolean NOT NULL DEFAULT false,
  failed_logins int NOT NULL DEFAULT 0, locked_until timestamptz, created_at timestamptz NOT NULL DEFAULT now());
  UNIQUE INDEX users_email ON users (lower(email))
invites(id uuid PK, token_hash bytea NOT NULL UNIQUE, email text NOT NULL, role text NOT NULL, created_by uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL, used_at timestamptz)
sessions(id uuid PK, user_id uuid NOT NULL REFERENCES users, token_hash bytea NOT NULL UNIQUE, device text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT now(), last_seen_at timestamptz NOT NULL DEFAULT now(), revoked_at timestamptz)
projects(id uuid PK DEFAULT gen_random_uuid(), name text NOT NULL, created_by uuid NOT NULL REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(), seq bigint NOT NULL)
project_members(project_id uuid REFERENCES projects, user_id uuid REFERENCES users, archived boolean NOT NULL DEFAULT false,
  added_at timestamptz NOT NULL DEFAULT now(), seq bigint NOT NULL, PRIMARY KEY (project_id, user_id))
ref_files(id uuid PK DEFAULT gen_random_uuid(), hash bytea NOT NULL UNIQUE, kind text NOT NULL, ext text NOT NULL, bytes bigint NOT NULL,
  width int NOT NULL DEFAULT 0, height int NOT NULL DEFAULT 0, duration_ms int NOT NULL DEFAULT 0, thumb_hash bytea,
  created_by uuid REFERENCES users, created_at timestamptz NOT NULL DEFAULT now())
ref_uploads(ref_id uuid REFERENCES ref_files, user_id uuid REFERENCES users, created_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY (ref_id, user_id))
provider_accounts(id uuid PK DEFAULT gen_random_uuid(), provider text NOT NULL, label text NOT NULL UNIQUE, base_url text NOT NULL,
  key_enc bytea NOT NULL, key_last4 text NOT NULL, enabled boolean NOT NULL DEFAULT true,
  max_submits_per_10s int NOT NULL DEFAULT 20, max_in_flight int NOT NULL DEFAULT 50, created_at timestamptz NOT NULL DEFAULT now())
model_policy(model text PK, provider_account_id uuid NOT NULL REFERENCES provider_accounts, enabled boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now())
generations(id uuid PK DEFAULT gen_random_uuid(), short_id text NOT NULL UNIQUE, client_key text NOT NULL,
  user_id uuid NOT NULL REFERENCES users, project_id uuid NOT NULL REFERENCES projects,
  actor text NOT NULL DEFAULT 'human' CHECK (actor IN ('human','agent')),
  provider_account_id uuid REFERENCES provider_accounts, provider text, model text NOT NULL, mode text NOT NULL,
  prompt text NOT NULL, params jsonb NOT NULL, state smallint NOT NULL DEFAULT 0, progress smallint NOT NULL DEFAULT 0,
  width int NOT NULL, height int NOT NULL, duration_ms int NOT NULL, resolution smallint NOT NULL, has_audio boolean NOT NULL,
  provider_task_id text, provider_cost_usd numeric(12,6), provider_detail text, error_code text, error_reason text,
  attempt int NOT NULL DEFAULT 0, run_after timestamptz NOT NULL DEFAULT now(), lease_until timestamptz,
  created_at timestamptz NOT NULL, submitted_at timestamptz, finished_at timestamptz, updated_at timestamptz NOT NULL DEFAULT now(),
  seq bigint NOT NULL, UNIQUE (user_id, client_key));
  INDEX generations_feed ON generations (user_id, seq); INDEX generations_queue ON generations (state, run_after) WHERE state IN (0,1,5,6,7)
generation_refs(generation_id uuid REFERENCES generations, role text NOT NULL, ord int NOT NULL, ref_id uuid NOT NULL REFERENCES ref_files,
  name text NOT NULL, PRIMARY KEY (generation_id, role, ord))
outputs(generation_id uuid REFERENCES generations, kind text NOT NULL CHECK (kind IN ('original','proxy','preview','poster')),
  hash bytea NOT NULL, path text NOT NULL, bytes bigint NOT NULL, width int NOT NULL DEFAULT 0, height int NOT NULL DEFAULT 0,
  duration_ms int NOT NULL DEFAULT 0, thumbhash bytea, drive_id text, archived_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY (generation_id, kind)); INDEX outputs_hash ON outputs (hash)
audit_log(id bigserial PK, at timestamptz NOT NULL DEFAULT now(), user_id uuid, actor text NOT NULL DEFAULT 'human',
  action text NOT NULL, subject text NOT NULL DEFAULT '', detail jsonb NOT NULL DEFAULT '{}')

Triggers: bump_seq BEFORE INSERT on projects, project_members, generations, and BEFORE UPDATE only WHEN a column a laptop sees changed:
            generations: state, progress, error_code, error_reason, width, height, duration_ms, has_audio, project_id;
            projects: name;  project_members: archived.   (A lease, run_after or attempt update keeps its seq and tells nobody.)
          AFTER the same events: generations -> pg_notify('takes_changes', NEW.user_id::text); projects, project_members -> pg_notify('takes_changes', '*').
          BEFORE UPDATE OR DELETE ON audit_log: RAISE EXCEPTION 'audit_log is append-only'.
```
  Later phases add tables by new migrations (`usage_ledger`, `budgets`, `price_table`, `provider_balance_snapshots`, `batches`, `agent_tokens`); none of them exists in 3a.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/schema.rs`)

```rust
#[tokio::test]
async fn health_answers_without_a_token() {
    let t = app().await;
    assert_eq!(t.get(None, "/v1/health").await, (StatusCode::OK, json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})));
}
#[tokio::test]
async fn every_write_to_a_synced_table_gets_a_higher_seq() {
    // insert a user and a project (seq a), update the project's name (seq b), insert a member (seq c)
    assert!(a < b && b < c);
}
#[tokio::test]
async fn a_second_writer_waits_for_the_first() {
    // tx1: BEGIN; insert project P1 (takes the lock, seq s1); do not commit.
    // tx2 (other connection): insert project P2 -> must still be pending after 300 ms.
    // commit tx1 -> tx2 finishes; its seq s2 > s1.
}
#[tokio::test]
async fn a_lease_update_keeps_the_seq() { /* UPDATE generations SET lease_until = now(), run_after = now(), attempt = 3 -> seq unchanged; SET progress = 5 -> seq higher */ }
#[tokio::test]
async fn the_audit_log_cannot_be_changed() {
    // INSERT ok; UPDATE and DELETE both return an error containing "append-only"
}
#[test]
fn config_needs_the_database_the_media_folder_and_the_master_key() {
    assert!(Config::from_env(&|_| None).unwrap_err().contains("TAKES_DATABASE_URL"));
    // with all three set: listen == 127.0.0.1:8787, workers == 8, poll_every == 3 s, job_timeout == 30 min
}
```

- [ ] **Step 2: Run and see them fail** — `node tools/pg/pg.mjs up`, then `cargo test -p takes-server`.
- [ ] **Step 3: Implement** the crate. Queries are runtime `sqlx::query` / `query_as` (no `query!` macros, so a build needs no database). `main.rs` only parses arguments and calls the library.
- [ ] **Step 4: Run** — `cargo test -p takes-server` passes; `node tools/pg/pg.mjs clean` leaves no `takes_t_` database.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): crate, schema with seq, health and the test harness"`

### Task 5: Sign-in, invites, roles and the admin commands

**Files:**
- Create: `crates/server/src/auth.rs`, `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/src/http/sessions.rs`, `crates/server/src/http/overview.rs`, `crates/server/tests/auth.rs`
- Modify: `crates/server/src/http/mod.rs`, `crates/server/src/main.rs`, `crates/server/tests/common/mod.rs`

**Interfaces:**
- Produces:
  - `#[derive(PartialOrd, Ord, ...)] pub enum Role { Editor, Manager, Admin }` (`Role::parse(&str)`, `as_str`).
  - `pub struct Auth { pub user_id: Uuid, pub role: Role, pub session_id: Uuid }`: an axum extractor; missing, unknown, revoked or expired token (last use older than `session_days`), or a disabled user → 401 `unauthorized`. It sets `last_seen_at` at most once a minute. `Auth::require(&self, min: Role) -> Result<(), ApiError>` (403 `forbidden`).
  - `pub fn hash_password(pw: &str) -> Result<String, ApiError>` (argon2id, m = 19456 KiB, t = 2, p = 1; fewer than 10 characters → `weak_password`), `pub fn verify_password(hash: &str, pw: &str) -> bool`, `pub fn new_token() -> (String, [u8; 32])` (32 random bytes as base64url, and their SHA-256; only the hash is stored), `pub async fn audit(db: &PgPool, user: Option<Uuid>, action: &str, subject: &str, detail: Value)`.
  - `admin::create_user(db, email, name, role: Role, password) -> Result<Uuid, ApiError>`, `admin::create_invite(db, cfg, email, role, by: Option<Uuid>) -> Result<String, ApiError>` (the link `<public_url>/invite/<token>`), `admin::session_for(db, user: Uuid, device: &str) -> Result<String, ApiError>` (a token; used by sign-in and by tests).
  - CLI (clap): `takes-server serve`, `migrate`, `admin create --email <e> --name <n>` (password from `TAKES_ADMIN_PASSWORD`, else one line of stdin), `invite --email <e> --role <editor|manager|admin>` (prints the link). Each prints one line.
  - Harness: `TestApp::user(&self, name: &str, role: Role) -> TestUser { id: Uuid, email: String, token: String }` (email `<name>@test.local`), `TestApp::editor(name)`.
- Behaviour: sign-in compares in constant time and hashes a dummy password for an unknown email; 10 wrong passwords in a row lock the account for 15 minutes (`locked`); an invite is single-use and expires after 7 days; accepting one creates the user with the invite's email and role. Audit actions: `sign_in`, `sign_in_failed`, `invite_created`, `invite_accepted`, `sign_out`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/auth.rs`)

```rust
#[tokio::test]
async fn an_invite_makes_an_account_once() {
    let link = admin::create_invite(&t.db, &t.state.cfg, "sara@x.co", Role::Editor, None).await.unwrap();
    let token = link.rsplit('/').next().unwrap();
    let (s, body) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "Sara", "password": "long enough pw", "device": "pc"})).await;
    assert_eq!(s, 200); assert_eq!(body["user"]["role"], "editor"); assert_eq!(body["user"]["email"], "sara@x.co");
    assert_eq!(t.get(Some(body["token"].as_str().unwrap()), "/v1/me").await.1["name"], "Sara");
    assert_eq!(t.post(None, "/v1/invites/accept", json!({"token": token, "name": "X", "password": "long enough pw", "device": ""})).await.0, 410);
}
#[tokio::test]
async fn sign_in_wrong_password_weak_password_and_lock() {
    // right password -> 200 SessionView; wrong -> 401 bad_credentials with the exact sentence; unknown email -> the same 401;
    // accept with "short" -> 422 weak_password; 10 wrong in a row -> 429 locked, and the right password is refused until locked_until passes
}
#[tokio::test]
async fn tokens_are_stored_hashed_and_end_on_sign_out() {
    // sessions.token_hash != token bytes; DELETE /v1/sessions/current -> 204; the token then gets 401 unauthorized
}
#[tokio::test]
async fn every_route_needs_a_token_and_the_overview_needs_a_manager() {
    for (method, path, _) in ROUTES.iter().filter(|r| r.2.is_some()) { // every route that needs a token (path parameters filled with a random uuid or 32 zeros)
        assert_eq!(t.call(method, &filled(path), None).await.0, 401, "{method} {path}");
    }
    assert_eq!(t.get(Some(&editor.token), "/v1/admin/overview").await.0, 403);
    assert_eq!(t.get(Some(&manager.token), "/v1/admin/overview").await.0, 200);
}
#[tokio::test]
async fn a_session_unused_for_31_days_is_refused() { /* set last_seen_at back 31 days -> 401 */ }
```
  Later tasks add their routes to `ROUTES`, so this test covers them without change.

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test auth`.
- [ ] **Step 3: Implement.** The overview query counts each user's generations by state group (queued = 0; active = 1, 5, 6, 7; done = 2; failed = 3, 4).
- [ ] **Step 4: Run** — passes. By hand: `cargo run -p takes-server -- admin create --email a@x.co --name A` with `TAKES_ADMIN_PASSWORD` set and the three required variables prints `admin a@x.co created`.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): invites, sign-in, roles and the admin commands"`

### Task 6: Projects and members

**Files:**
- Create: `crates/server/src/http/projects.rs`, `crates/server/tests/projects.rs`
- Modify: `crates/server/src/http/mod.rs`, `crates/server/src/admin.rs`, `crates/server/src/cli.rs`

**Interfaces:**
- Consumes: `Auth`, `ApiError`, `audit`, `ProjectView`, `NewProjectBody`, `PatchProjectBody`.
- Produces: `POST /v1/projects`, `PATCH /v1/projects/{id}`; `admin::add_member(db, project: Uuid, email: &str) -> Result<(), ApiError>`; CLI `takes-server project add-member --project <uuid> --email <e>`; `pub async fn project_view(db, project: Uuid, user: Uuid) -> Result<ProjectView, ApiError>` (`archived` is the member's own flag, `seq` is `GREATEST(projects.seq, project_members.seq)`; 403 `not_member`); `pub async fn require_member(db, project, user) -> Result<(), ApiError>`.
- Rules: the name is trimmed, 1 to 60 characters (the sentences of `clean_name` in `crates/client-db/src/projects.rs`, as 422 `bad_name`); on create it must differ, without regard to case, from every project the maker is a member of (409 `name_taken` with the existing project's `id`); the maker becomes its first member. Rename: the maker or a manager (`not_owner`). `archived` changes only the caller's `project_members.archived`. Audit: `project_created`, `project_renamed`, `project_archived`, `member_added`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/projects.rs`)

```rust
#[tokio::test]
async fn create_then_the_same_name_is_taken_and_names_the_project() {
    let (s, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "  Joint drops "})).await;
    assert_eq!((s, p["name"].as_str()), (201, Some("Joint drops")));
    let (s, e) = t.post(Some(&a.token), "/v1/projects", json!({"name": "joint DROPS"})).await;
    assert_eq!((s, &e["error"]["code"], &e["error"]["id"]), (409, &json!("name_taken"), &p["id"]));
    assert_eq!(t.post(Some(&b.token), "/v1/projects", json!({"name": "Joint drops"})).await.0, 201); // another editor may reuse the name
}
#[tokio::test]
async fn archive_is_per_member_and_rename_is_for_the_maker() {
    // add_member(b) -> b PATCH {"archived": true} -> b's view archived, a's view not; b PATCH {"name": "X"} -> 403 not_owner; a renames -> 200
    // a non-member PATCH -> 403 not_member; an unknown id -> 404 not_found
}
#[tokio::test]
async fn adding_a_member_raises_the_seq_that_member_sees() { /* project_view(b).seq > the seq a saw at creation */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test projects`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes, and `--test auth` still passes (the two routes are in `ROUTES`).
- [ ] **Step 5: Commit** — `git commit -m "feat(server): projects with members"`

### Task 7: Reference files on the server

**Files:**
- Create: `crates/server/src/http/refs.rs`, `crates/server/src/mediaproc.rs` (the probe and the thumbnail; Task 15 adds the rest), `crates/server/tests/refs.rs`
- Modify: `crates/server/src/http/mod.rs`, `crates/server/tests/common/mod.rs`

**Interfaces:**
- Consumes: `takes_media::Store` (`put_ref_bytes`, `ref_path`, `put_bytes`), `takes_core::types::{ref_ext, Hash128, MediaKind}`.
- Produces:
  - `POST /v1/refs/{hash}/claim` → 204 and a `ref_uploads` row for the caller when the server has the file, else 404 `not_found`.
  - `PUT /v1/refs/{hash}?ext=<ext>`: the body is streamed to a temporary file under `media_dir/tmp` while it is hashed; more than 200 MB → 413 `too_large`; an extension outside `ref_ext` → 422 `bad_file`; a hash other than the path's → 422 `hash_mismatch`; then the file goes into the store, it is probed, an image or a video gets a WebP thumbnail (long side 384 px) stored as a `poster`, and `ref_files` + `ref_uploads` rows are written → 201. Uploading a file the server has is the same as a claim (201).
  - `GET /v1/refs/{hash}` → the file with its content type, only for a user with a `ref_uploads` row for it or a generation of their own that uses it; otherwise 404.
  - `mediaproc::Probe { width: u32, height: u32, duration_ms: u32, has_audio: bool, has_video: bool }`, `pub async fn probe(cfg: &Config, path: &Path) -> Result<Probe, String>` (`ffprobe -v error -print_format json -show_format -show_streams <path>`), `pub async fn ref_thumb(cfg: &Config, path: &Path, out: &Path) -> Result<(), String>` (`ffmpeg -v error -i <path> -frames:v 1 -vf scale=384:384:force_original_aspect_ratio=decrease -c:v libwebp -quality 78 -y <out>`). A file ffprobe cannot read keeps width, height and duration 0 and gets no thumbnail (it is still accepted; an audio file has none either).
  - Harness: `pub fn png(w: u32, h: u32) -> Vec<u8>`, `pub async fn tiny_mp4(dir: &Path, seconds: u32, w: u32, h: u32, audio: bool) -> PathBuf` (ffmpeg `testsrc2`, `-g 30`, `+faststart`), `TestApp::upload_ref(&self, token, bytes: &[u8], ext) -> String /* hash hex */`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/refs.rs`)

```rust
#[tokio::test]
async fn upload_probe_thumb_and_claim() {
    let hash = t.upload_ref(&a.token, &png(720, 1280), "png").await;
    let row = /* ref_files by hash */; assert_eq!((row.kind, row.width, row.height), ("image".into(), 720, 1280)); assert!(row.thumb_hash.is_some());
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, 204);
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{}/claim", "0".repeat(32)), json!({})).await.0, 404);
}
#[tokio::test]
async fn a_video_gets_its_length_from_the_server() { /* tiny_mp4 5 s -> duration_ms within 4900..=5100, has a thumbnail */ }
#[tokio::test]
async fn wrong_hash_wrong_type_and_too_large_are_refused() {
    // PUT under another hash -> 422 hash_mismatch and no file under media_dir; ext=gif -> 422 bad_file;
    // a body one byte over a limit lowered to 1 KiB for the test (Config field ref_max_bytes) -> 413 too_large
}
#[tokio::test]
async fn only_someone_who_has_the_file_may_download_it() {
    // a uploads; a GET -> 200 with the same bytes; c (never claimed) GET -> 404
}
```
  (Add `pub ref_max_bytes: u64` to `Config`, default 200 MB.)

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test refs`.
- [ ] **Step 3: Implement.** ffmpeg and ffprobe run through `tokio::process::Command` with argument arrays and a 60 s time limit.
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): reference files, probed and thumbnailed"`

### Task 8: The stand-in provider

**Files:**
- Create: `crates/standin/Cargo.toml` (package `takes-standin`, lib + bin `takes-standin`), `crates/standin/src/{lib,jobs,revana,kie}.rs`, `crates/standin/src/bin/takes-standin.rs`, `crates/standin/tests/revana.rs`, `crates/standin/tests/kie.rs`

**Interfaces:**
- Produces:
  - `pub struct Options { pub api: SocketAddr, pub files: SocketAddr, pub samples: Vec<PathBuf>, pub job_ms: u64, pub key: String }`; `pub async fn serve(o: Options) -> Result<Standin, String>`; `pub struct Standin { pub api: String, pub files: String, pub stats: Arc<Stats> }` with `pub async fn stop(self)`; `pub struct Stats { pub creates: AtomicU64, pub jobs: AtomicU64, pub uploads: AtomicU64, pub polls: AtomicU64, pub key_on_file_host: AtomicU64 }` (`creates` counts create calls, `jobs` counts distinct jobs made).
  - Binary: `takes-standin --samples <samples.json> [--api 127.0.0.1:8788] [--files 127.0.0.1:8789] [--job-ms 6000] [--key standin-key]` (reads the `proxy` file names of `dev-data/samples/samples.json`, relative to that file).
- Behaviour, both shapes. A job lives in memory. Its result is the sample whose width / height is nearest to the asked ratio (`adaptive` or missing: 9:16). Its cost is seconds × 0.09 (480p) or 0.21 (720p), with a video input 0.06 or 0.15; a missing duration counts as 5 s. Hashtags in the prompt steer it:

| In the prompt | What happens |
|---|---|
| (none) | queued for `job_ms / 6`, then running with `progress` rising to 100, done after `job_ms` |
| `#fail` | fails at 40 %: Revana `error {code: "content_policy", reason: "real_person"}`; Kie `failCode "501"`, `failMsg "The input image may contain a real person"` |
| `#refuse` | fails at 40 %: Revana `content_policy` / `copyright`; Kie `failMsg "Content policy violation"` |
| `#error` | fails at 60 %: Revana `internal_error` / `internal`; Kie `failCode "500"`, `failMsg "internal error"` |
| `#timeout` | stays running for ever |
| `#busy` | the first two create calls with that prompt are refused as busy (Revana 429 with `Retry-After: 1`; Kie body `code 429`) |
| `#slow` | takes `10 × job_ms` |
| `#garbage` | succeeds, but the content is the text `<html>error</html>` |

- Revana shape (real status codes; every call needs `Authorization: Bearer <key>`, else 401 `{"error":{"code":"unauthorized"}}`):
  - `POST /v1/uploads` `{content_type, bytes, filename}` → `{upload_url, upload_headers: {"x-upload-token": "..."}, url}`; `PUT <upload_url>` (file host, needs the header) stores the bytes; `url` is `http://<files>/f/<id>/<filename>`.
  - `POST /v1/generations` with `Idempotency-Key` and `{model: "seedance-2.5", input: {...}, max_cost_usd?}` → 201 `{id, status: "queued"}`; the same key again → 200 with the same `id` and no new job; an input URL the stand-in did not issue → 422 `{"error":{"code":"invalid_input","message":"unknown url"}}`.
  - `GET /v1/generations/{id}` → `{id, status: "queued"|"running"|"succeeded"|"failed", progress, output: {urls: [...]}, cost_usd, error: {code, reason}}` (`output` and `cost_usd` only when succeeded, `error` only when failed).
  - `GET /v1/generations/{id}/content` → 302 with `Location: http://<files>/r/<id>.mp4`. The file host answers 400 and counts `key_on_file_host` when a request carries an `Authorization` header.
  - `POST /v1/quotes` (same body as create) → `{cost_usd}`; `GET /v1/balance` → `{balance_usd: 100.0}` (assumed routes, decision 14).
- Kie shape (always HTTP 200; the body's `code` tells; a wrong key is `{"code":401,"msg":"Unauthorized"}`):
  - `POST /api/file-stream-upload` (multipart `file`, `uploadPath`, `fileName`) → `{code: 200, data: {downloadUrl}}`.
  - `POST /api/v1/jobs/createTask` `{model: "bytedance/seedance-2-5", input: {...}}` → `{code: 200, msg: "success", data: {taskId}}`; a second identical call makes a second task (no idempotency).
  - `GET /api/v1/jobs/recordInfo?taskId=` → `{code: 200, data: {taskId, state: "waiting"|"queuing"|"generating"|"success"|"fail", resultJson: "{\"resultUrls\":[...]}", failCode, failMsg, creditsConsumed}}` (`creditsConsumed` = cost / 0.005).

- [ ] **Step 1: Write the failing tests**

```rust
// crates/standin/tests/revana.rs   (helper: start(job_ms) -> Standin with one tiny mp4 made by ffmpeg in a temp folder)
#[tokio::test]
async fn a_job_runs_to_succeeded_and_the_same_key_makes_one_job() {
    // create twice (text, 5 s, 480p) with Idempotency-Key "k1" -> 201 then 200, same id; stats.creates == 2, stats.jobs == 1
    // poll until succeeded (within 3 s at job_ms 300): saw "queued" or "running" first, cost_usd == 0.45 for 5 s at 480p, output.urls has 1
}
#[tokio::test]
async fn the_content_redirects_and_the_file_host_refuses_the_key() {
    // GET /content without following -> 302 + Location on the files address; GET Location without Authorization -> 200, bytes == the sample
    // GET Location with Authorization -> 400 and stats.key_on_file_host == 1
}
#[tokio::test]
async fn hashtags_steer_the_job() {
    // "#fail" -> failed, error == {code: content_policy, reason: real_person}; "#refuse" -> reason copyright; "#error" -> code internal_error
    // "#busy" -> 429 with Retry-After twice, then 201; "#timeout" -> still running after 5 x job_ms; "#garbage" -> content is "<html>error</html>"
}
#[tokio::test]
async fn uploads_and_the_key() {
    // POST /v1/uploads -> PUT upload_url with upload_headers -> GET url returns the bytes; a create that names that url is accepted,
    // one that names http://elsewhere/x.png is 422 invalid_input; any call without the key is 401
}
// crates/standin/tests/kie.rs
#[tokio::test]
async fn kie_answers_200_and_tells_in_the_body() {
    // wrong key -> HTTP 200 with code 401; createTask -> code 200 + taskId; two identical creates -> two task ids
    // recordInfo walks waiting|queuing -> generating -> success; resultJson parses to {"resultUrls":[one url]}; creditsConsumed == 90 for 5 s at 480p
    // "#fail" -> state fail, failCode "501", failMsg contains "real person"; "#busy" -> HTTP 200 with code 429
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-standin`.
- [ ] **Step 3: Implement** with axum (two listeners: API and file host). No Postgres. It is a development and test tool: it is never part of the installer or the server image.
- [ ] **Step 4: Run** — passes. By hand: `cargo run -p takes-standin -- --samples dev-data/samples/samples.json` prints `stand-in provider on http://127.0.0.1:8788 (files http://127.0.0.1:8789), 14 samples`.
- [ ] **Step 5: Commit** — `git commit -m "feat(standin): a local provider that imitates Revana and Kie"`

### Task 9: The provider trait and the Revana-shape adapter

**Files:**
- Create: `crates/providers/Cargo.toml` (package `takes-providers`), `crates/providers/src/lib.rs`, `crates/providers/src/revana.rs`, `crates/providers/tests/revana.rs`

**Interfaces:**
- Consumes: `takes_standin::serve` (dev-dependency), the neutral parameter ids of `crates/core/manifests/seedance-2.5.json`.
- Produces (`takes_providers`):

```rust
pub struct JobRef { pub role: String, pub url: String }          // role: image | video | audio | start | end | source; url: from upload_reference
pub struct Job { pub model: String, pub mode: String, pub prompt: String, pub params: Map<String, Value> /* normalized, neutral */,
                 pub refs: Vec<JobRef>, pub max_cost_usd: Option<f64> }
pub struct RefUpload<'a> { pub path: &'a Path, pub filename: &'a str, pub content_type: &'a str, pub bytes: u64 }
pub struct Failure { pub code: String, pub reason: String, pub detail: String }   // code and reason: the neutral words of Global Constraints
pub enum Poll { Queued, Running { progress: Option<u8> }, Succeeded { urls: Vec<String>, cost_usd: Option<f64> }, Failed(Failure) }
pub enum ProviderError { Busy { retry_after: Option<Duration> }, Refused(Failure), Invalid(String), Auth, Network(String), Other(String) }
#[async_trait] pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;                      // "revana"
    fn caps(&self) -> &'static [&'static str];         // provider-only options: "return_last_frame", "web_search"
    fn idempotent_submit(&self) -> bool;
    async fn upload_reference(&self, file: &RefUpload<'_>) -> Result<String, ProviderError>;
    async fn estimate(&self, job: &Job) -> Result<f64, ProviderError>;
    async fn submit(&self, job: &Job, idempotency_key: &str) -> Result<String /* task id */, ProviderError>;
    async fn poll(&self, task_id: &str) -> Result<Poll, ProviderError>;
    async fn fetch_outputs(&self, task_id: &str, urls: &[String], dest_dir: &Path) -> Result<Vec<PathBuf>, ProviderError>;
    async fn balance(&self) -> Result<f64, ProviderError>;
}
pub fn build(provider: &str, base_url: &str, key: &str) -> Result<Arc<dyn Provider>, String>   // knows "revana"; anything else: Err("unknown provider <name>")
pub fn revana_body(job: &Job) -> Value                 // pure; the create body
```
- Revana mapping (`revana_body`): `{"model": "seedance-2.5", "input": {...}}` plus `"max_cost_usd"` when set. `input`: `prompt`; `image_url` (role `start`); `end_image_url` (`end`); `image_urls` (`image`, in order); `video_urls` (`video`); `audio_urls` (`audio`); `video_url` (`source`); `resolution`; `aspect_ratio` (`auto` → `adaptive`); `duration` (a number; left out for `auto` and in mode `edit`); `audio` (the neutral `sound`, always sent). Empty arrays and absent inputs are left out. `caps()` is empty (the two More options are Kie's). `idempotent_submit()` is true.
- Errors: 429, 502, 503, 504 and `error.code` `model_busy` or `rate_limited` → `Busy` (with `Retry-After` seconds when given); 401, 403 → `Auth`; 400, 422 → `Invalid(message)`; a network failure → `Network`; anything else → `Other`. Poll: `queued` → `Queued`; `running` → `Running`; `succeeded` → `Succeeded`; `failed` with `content_policy` → `Failed { code: "content_policy", reason: <the provider's reason> }`, any other code → `Failed { code: "provider_error", reason: "error" }`; `detail` always holds the raw `code: reason` for the server's own log.
- `fetch_outputs`: for each URL (the generation's `/content`), request with redirects off, then fetch the `Location` with a client that sends no `Authorization` header, streaming to `dest_dir/<n>.mp4`. Every request has a 30 s connect-and-headers limit; downloads have 10 minutes.

- [ ] **Step 1: Write the failing tests** (`crates/providers/tests/revana.rs`)

```rust
#[test]
fn bodies_by_mode() {
    assert_eq!(revana_body(&job("text", json!({"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[])),
        json!({"model": "seedance-2.5", "input": {"prompt": "p", "resolution": "480p", "aspect_ratio": "9:16", "duration": 6, "audio": false}}));
    // frames: start + end, aspect auto -> {"image_url": U1, "end_image_url": U2, "aspect_ratio": "adaptive", ...}
    // refs: 2 images, 1 video, 1 audio -> image_urls [U1, U2], video_urls [U3], audio_urls [U4]
    // edit: source + 1 image, duration 8 -> "video_url": U1, "image_urls": [U2], and no "duration" key
    // duration "auto" -> no "duration" key; max_cost_usd Some(0.6) -> top-level "max_cost_usd": 0.6
}
#[tokio::test]
async fn a_job_through_the_stand_in() {
    // upload_reference(png) -> url; submit(job with that url, 5 s, 480p, "k1") -> id; submit again with "k1" -> the same id (stats.jobs == 1)
    // poll until Succeeded { urls.len() == 1, cost_usd == Some(0.45) }; fetch_outputs -> one file equal to the sample; stats.key_on_file_host == 0
}
#[tokio::test]
async fn refusals_busy_and_auth() {
    // "#fail" -> Poll::Failed { code: "content_policy", reason: "real_person" }; "#error" -> Failed { code: "provider_error", reason: "error" }
    // "#busy" -> submit is Err(Busy { retry_after: Some(1 s) }); a wrong key -> Err(Auth); a body the stand-in refuses -> Err(Invalid(_))
    // estimate -> 0.45; balance -> 100.0
}
#[test]
fn build_knows_revana_only() { assert!(build("revana", "http://x", "k").is_ok()); assert_eq!(build("kie", "http://x", "k").err().unwrap(), "unknown provider kie"); }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-providers`.
- [ ] **Step 3: Implement** with reqwest. The key lives only in the adapter's client; it is never written to a log line or an error text.
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(providers): the provider trait and the Revana-shape adapter"`

### Task 10: Provider accounts, routing and the models endpoint

**Files:**
- Create: `crates/server/src/crypto.rs`, `crates/server/src/routing.rs`, `crates/server/src/http/models.rs`, `crates/server/tests/routing.rs`
- Modify: `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/src/http/mod.rs`, `crates/server/src/lib.rs` (`AppState.providers`), `crates/server/tests/common/mod.rs`

**Interfaces:**
- Consumes: `takes_providers::{build, Provider}`, `takes_core::manifest::{builtin_models, ModelView}`.
- Produces:
  - `crypto::seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8>` (XChaCha20-Poly1305, a random 24-byte nonce in front), `crypto::open(key, sealed) -> Result<Vec<u8>, String>`.
  - `pub struct Route { pub account_id: Uuid, pub provider: Arc<dyn Provider>, pub max_submits_per_10s: u32, pub max_in_flight: i64 }`; `pub struct Providers` (in `AppState`): `pub async fn route(&self, db: &PgPool, model: &str) -> Result<Route, ApiError>` (422 `no_route` when the model has no enabled policy or its account is disabled) and `pub async fn by_account(&self, db, account_id: Uuid) -> Result<Route, ApiError>`; adapters are built once per account and cached, the key decrypted only there.
  - `admin::add_provider(db, cfg, provider: &str, label: &str, base_url: &str, key: &str) -> Result<Uuid, ApiError>` (stores `key_enc` and `key_last4`), `admin::set_route(db, model: &str, label: &str) -> Result<(), ApiError>`; CLI `takes-server provider add --provider revana --label <l> --base-url <u>` (key from `TAKES_PROVIDER_KEY`, else stdin) and `takes-server route set --model <m> --account <label>`. Audit: `provider_added`, `route_set` (never the key).
  - `GET /v1/models` → one `ModelView { manifest, caps }` per built-in manifest that has a route, `caps` = the routed adapter's `caps()`.
  - Harness: `TestApp::with_standin(&mut self, job_ms: u64) -> &Standin` (starts a stand-in on port 0 with one `tiny_mp4` per shape 720x1280 and 1280x720, adds the account `standin` and routes `seedance-2.5` to it).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/routing.rs`)

```rust
#[test]
fn seal_and_open() {
    let s = crypto::seal(&[7; 32], b"secret-key-1234");
    assert_ne!(&s[24..], b"secret-key-1234"); assert_eq!(crypto::open(&[7; 32], &s).unwrap(), b"secret-key-1234");
    assert!(crypto::open(&[8; 32], &s).is_err());
}
#[tokio::test]
async fn the_key_is_stored_sealed_and_never_returned() {
    // add_provider(.., "sk-live-abcd1234") -> key_last4 == "1234"; key_enc does not contain the key bytes;
    // the audit row's detail does not contain "sk-live"; GET /v1/models as an editor has no key of FORBIDDEN_KEYS anywhere
}
#[tokio::test]
async fn models_follow_the_routing() {
    // no route -> GET /v1/models == []; after with_standin -> one model, id "seedance-2.5", caps == []
    // route() for "nope" -> 422 no_route; a disabled account -> 422 no_route
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test routing`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): sealed provider keys, routing and the models endpoint"`

### Task 11: Taking a request (`POST /v1/generations`)

**Files:**
- Create: `crates/server/src/http/generations.rs`, `crates/server/tests/submit.rs`
- Modify: `crates/server/src/http/mod.rs`

**Interfaces:**
- Consumes: `Auth`, `require_member`, `Providers::route`, `takes_core::manifest::{builtin_models, normalize, Request, RefMeta, stored_params, placeholder_size, row_fields}`, `NewGenerationBody`, `GenerationView`.
- Produces:
  - `POST /v1/generations`, in one transaction: (1) the caller is a member of the project (403 `not_member`); (2) a row with this `(user_id, client_key)` exists → 200 with its view, nothing else happens; (3) the model has a route (422 `no_route`); (4) every `refs[].hash` is a `ref_files` row the caller has a `ref_uploads` row for, else 409 `refs_missing` with `hashes`; (5) `normalize` with the routed adapter's caps and the server's own probed kinds and lengths; a refusal is 422 with the problem's `code` and `message`; (6) more than `max_active_per_user` rows of the caller in an active state → 429 `too_many_active`; (7) insert the generation (state 0, `provider_account_id` and `provider` from the route, `short_id` = `'g' ||` base 36 of `nextval('gen_short_seq')`, `params` = `stored_params`, size from `placeholder_size` with the start or source file's size as fallback, `created_at` = the body's when it is within one day of the server's clock, else the server's), its `generation_refs` (with the names the editor gave) and an audit row `generation_submitted`; `// 3b: hold` marks where the ledger hold and the cap check go. → 201.
  - `pub async fn generation_view(db: &PgPool, id: Uuid) -> Result<GenerationView, ApiError>` and `pub async fn generation_views(db, ids: &[Uuid]) -> Result<Vec<GenerationView>, ApiError>` (outputs and refs joined; `poster`, `preview`, `proxy` are the output hashes as hex; `thumbhash` is the poster output's, base64).
  - Harness: `TestApp::project(&self, user: &TestUser, name) -> String`, `TestApp::submit(&self, user, project, prompt: &str) -> (StatusCode, Value)` (text mode, 5 s, 480p, 9:16, sound on, a fresh `client_key`), `TestApp::submit_body(&self, user, body: Value)`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/submit.rs`)

```rust
#[tokio::test]
async fn a_request_is_stored_once_per_client_key() {
    let body = json!({"client_key": "k".repeat(32), "project_id": p, "created_at": now, "model": "seedance-2.5", "mode": "text",
                      "prompt": "a cat", "params": {"duration": 6, "aspect_ratio": "9:16", "resolution": "720p", "sound": true}, "refs": []});
    let (s1, g1) = t.submit_body(&a, body.clone()).await; let (s2, g2) = t.submit_body(&a, body).await;
    assert_eq!((s1, s2), (201, 200)); assert_eq!(g1["id"], g2["id"]);
    assert_eq!((g1["state"].as_u64(), g1["width"].as_u64(), g1["height"].as_u64(), g1["duration_ms"].as_u64(), g1["resolution"].as_u64()),
               (Some(0), Some(720), Some(1280), Some(6000), Some(1)));
    assert_eq!(count(&t.db, "generations").await, 1);
    for key in all_keys(&g1) { for bad in FORBIDDEN_KEYS { assert!(!key.contains(bad)); } }
    // the row itself has provider == "revana" and a provider_account_id
}
#[tokio::test]
async fn the_server_checks_again() {
    // empty prompt -> 422 prompt_empty "Write a prompt first."; not a member -> 403 not_member; no route -> 422 no_route;
    // a ref hash the server lacks -> 409 refs_missing with hashes == [that hash]; a ref uploaded by someone else and not claimed -> 409 too;
    // two 20 s reference videos (the server's probe, whatever the client believed) -> 422 refs_too_long
}
#[tokio::test]
async fn the_active_limit() { /* max_active_per_user = 2 -> the third queued request is 429 too_many_active; none was stored */ }
#[tokio::test]
async fn a_far_off_client_clock_is_replaced() { /* created_at 10 days ahead -> the stored created_at is within 5 s of now */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test submit`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes; `--test auth` still passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): take a generation request, once per client key"`

### Task 12: The changes feed and the live stream

**Files:**
- Create: `crates/server/src/http/changes.rs`, `crates/server/src/http/stream.rs`, `crates/server/src/hub.rs`, `crates/server/tests/changes.rs`
- Modify: `crates/server/src/http/mod.rs`, `crates/server/src/lib.rs` (`AppState.hub`, the listener task in `start`)

**Interfaces:**
- Consumes: `generation_views`, `project_view`, `Changes`.
- Produces:
  - `GET /v1/changes?after=<seq>&limit=<n>` (`after` default 0; `limit` default 500, clamped to 1..=2000), only the caller's rows: projects they are a member of (seq = `GREATEST(projects.seq, project_members.seq)`) and generations with `user_id` = the caller. Algorithm:

```
gens  = caller's generations with seq > after, ORDER BY seq, LIMIT limit + 1
projs = caller's projects    with seq > after, ORDER BY seq, LIMIT limit + 1
if either list has limit + 1 rows:  more = true;  cursor = the smallest "seq of row number `limit`" among the lists that overflowed;
                                    drop every row with seq > cursor from both lists
else:                               more = false; cursor = max(after, every seq returned)
```
  - `pub struct Hub` (cloneable): `pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<Option<Uuid>>`; one task holds a `sqlx::postgres::PgListener` on channel `takes_changes` and forwards each payload (`Some(user)` or `None` for `*`), reconnecting after an error with a 1 s pause.
  - `GET /v1/stream` → SSE. It sends `event: change` with data `{}` at once on connect, then one per notification that is the caller's or `*` (several within 100 ms become one), and a comment line every 15 s to keep the connection alive.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/changes.rs`)

```rust
#[tokio::test]
async fn an_editor_gets_only_their_own_rows() {
    // a and b are both members of P; each submits one request. a's changes: 1 project, 1 generation (a's); b's: 1 project, 1 generation (b's).
    // c (no membership): projects == [] and generations == [].
}
#[tokio::test]
async fn pages_never_drop_or_repeat_a_row() {
    // a has 3 projects and 7 generations, written in a mixed order. Pull with limit=2 until more == false:
    // every row comes exactly once, in rising seq order across pages; the final cursor == the largest seq; a pull after it is empty with the same cursor
}
#[tokio::test]
async fn a_reader_never_skips_a_late_commit() {
    // tx1 opens and updates generation G1 (not committed). A second task submits G2 through the API: it must not finish while tx1 is open.
    // Pull -> neither is visible. Commit tx1 -> both land; pull -> seq(G1) < seq(G2), and both are returned.
}
#[tokio::test]
async fn the_stream_tells_the_right_person() {
    // a and b hold streams (each got the first event). b submits -> b's stream gets an event within 2 s; a's gets none within 500 ms.
    // admin::add_member(P2, a) -> a's stream gets an event; a's next pull contains P2.
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test changes`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): the changes feed and the live stream"`

### Task 13: The queue and the submit step

**Files:**
- Create: `crates/server/src/queue.rs`, `crates/server/src/worker.rs`, `crates/server/tests/submit_worker.rs`
- Modify: `crates/server/src/lib.rs` (`start(cfg, true)` spawns `cfg.workers` worker tasks; `Running::stop` ends them), `crates/server/tests/common/mod.rs`

**Interfaces:**
- Consumes: `Providers::by_account`, `Provider`, `Job`, `JobRef`, `RefUpload`, `ProviderError`, `request_params`.
- Produces:
  - `pub struct Claimed { pub id: Uuid, pub state: u8, pub attempt: i32, pub provider_account_id: Uuid, pub provider_task_id: Option<String>, pub client_key: String, pub model, pub mode, pub prompt: String, pub params: Value, pub has_audio: bool, pub submitted_at: Option<DateTime<Utc>> }`
  - `queue::claim(db, cfg) -> Result<Option<Claimed>, sqlx::Error>`: one statement, `FOR UPDATE SKIP LOCKED`, that sets `lease_until = now() + cfg.lease` on one row with `run_after <= now()` and (`lease_until IS NULL OR lease_until < now()`), in an active state. Order: states 7, 6, 1, 5 before 0 (finish what is started); among queued rows, the editor with the fewest rows in states 5, 1, 6, 7 first, then the oldest `created_at`. A queued row is not claimed while its provider account has `max_in_flight` rows in states 5 or 1.
  - `queue::set_state(db, id, state: u8, progress: u8)`, `queue::retry_later(db, id, delay: Duration)` (`attempt + 1`, `run_after`, lease cleared), `queue::fail(db, id, code: &str, reason: &str, detail: &str)` (state 3, `finished_at`, lease cleared; `// 3b: release`), `queue::save_task(db, id, task_id: &str)` (state 1, `provider_task_id`, `submitted_at = now()`, progress 1, lease cleared, `run_after = now()`).
  - `pub struct Throttle` (in memory, per account): `pub fn take(&self, account: Uuid, per_10s: u32) -> bool` (a sliding 10 s window).
  - `worker::step(state: &AppState, c: Claimed) -> Result<(), String>` dispatches on `c.state`; this task implements states 0 and 5 (`submit`); `worker::run(state, stop)` loops `claim` → `step`, sleeping `cfg.idle_every` when nothing was claimed.
  - Submit step: a queued row whose account's throttle is used up goes back with `retry_later(1 s)` without spending an attempt; otherwise state 5, then for each reference in order `upload_reference` from the server's store (`Store::ref_path`), then `submit(job, client_key)` and `save_task` at once. A claimed row already in state 5 (a lease that ran out: a crash) is submitted again when `idempotent_submit()` is true, and failed as `submit_unknown` / `unknown` when it is false. Errors: `Busy` → `retry_later(retry_after or the backoff)` and, after `max_attempts`, `fail("provider_busy", "busy")`; `Refused(f)` → `fail(f.code, f.reason)`; `Invalid` → `fail("invalid_input", "invalid")`; `Auth`, `Network`, `Other` → `retry_later(backoff)` and after `max_attempts` `fail("provider_error", "error")`. The raw text goes to `provider_detail` only.
  - Harness: `TestApp::start_workers(&mut self)`, `TestApp::wait_state(&self, id: &str, state: u8, within: Duration) -> Value` (the row as JSON), `FakeProvider` (a `Provider` whose `idempotent_submit` is false and that counts submits) with `TestApp::route_to(&self, p: Arc<dyn Provider>)`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/submit_worker.rs`)

```rust
#[tokio::test]
async fn a_queued_request_reaches_the_provider_and_keeps_its_task_id() {
    // with_standin(60_000) + workers: submit -> wait_state(1): provider_task_id is set, submitted_at is set, stand-in stats.jobs == 1
}
#[tokio::test]
async fn references_are_uploaded_for_every_run() { /* a frames request with a start image -> stats.uploads == 1; a second request with the same image -> 2 */ }
#[tokio::test]
async fn busy_is_retried_and_refusals_are_not() {
    // "#busy" -> ends in state 1 with attempt == 2 and stats.creates == 3
    // FakeProvider returning Refused(content_policy/real_person) -> state 3, error_code content_policy, error_reason real_person, submits == 1
    // FakeProvider always Busy with max_attempts = 3 -> state 3, provider_busy / busy, submits == 3
}
#[tokio::test]
async fn a_stale_submitting_job_on_a_non_idempotent_provider_fails() {
    // a row in state 5 with lease_until in the past, routed to FakeProvider -> state 3, submit_unknown / unknown, FakeProvider.submits == 0
    // the same with the stand-in (idempotent) -> state 1, stats.jobs == 1
}
#[tokio::test]
async fn one_editor_cannot_starve_another() {
    // workers off, stand-in job 60 s. a queues 6, then b queues 1. Run claim + step by hand three times and note each claimed row's owner:
    assert_eq!(owners_of_first_three, vec![a.id, b.id, a.id]);   // fewest in flight first, then oldest
    // with max_in_flight = 2 on the account, a fourth claim returns None while two are in flight
}
#[tokio::test]
async fn the_throttle_spreads_submits() { /* max_submits_per_10s = 2, 5 queued, 1 s of workers -> stats.creates == 2 */ }
```
  (The fairness test fixes the order: with nothing in flight the oldest wins (a); then a has one in flight and b none, so b is next; then a again.)

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test submit_worker`.
- [ ] **Step 3: Implement.** A worker never holds a database transaction across a provider call.
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): the queue and the submit step"`

### Task 14: Polling, time-outs, the download and resuming after a restart

**Files:**
- Modify: `crates/server/src/worker.rs`, `crates/server/src/queue.rs`
- Test: `crates/server/tests/poll_worker.rs`

**Interfaces:**
- Consumes: `Claimed`, `queue::*`, `Provider::{poll, fetch_outputs}`.
- Produces:
  - Poll step (state 1): `poll(task_id)`. `Queued` → `retry_later` without spending an attempt, `run_after = now() + poll_every`; `Running { progress }` → progress = the provider's value clamped to 1..=95, or, when it gives none, `min(95, 1 + seconds since submitted_at * 94 / 90)`; written only when it changed; `run_after = now() + poll_every`. `Succeeded { urls, cost_usd }` → `queue::succeeded(db, id, urls: &[String], cost_usd: Option<f64>)`: state 6, progress 96, `provider_cost_usd`, the URLs kept in `provider_detail` as JSON (`// 3b: settle`). `Failed(f)` → `fail(f.code, f.reason, f.detail)`. A job older than `cfg.job_timeout` since `submitted_at` → `fail("timeout", "timeout", "")`. A poll error (`Network`, `Busy`, `Other`) → try again after `poll_every`, never a failure by itself; `Auth` the same (the key may be fixed).
  - Download step (state 6): `fetch_outputs` into `media_dir/tmp/<id>/`, then the first file is moved to `pub fn original_path(media_dir: &Path, id: Uuid) -> PathBuf` = `media_dir/original/<first 2 hex of id>/<id>.mp4`; state 7, progress 98. A file of 0 bytes, or an error after 3 tries, → `fail("bad_output", "unreadable", detail)`.
  - `step` on state 7 is Task 15's; until then it leaves the row (lease cleared).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/poll_worker.rs`)

```rust
#[tokio::test]
async fn progress_rises_and_the_result_is_downloaded() {
    // with_standin(600) + workers: submit -> see at least two different progress values in 1..=95 while state 1 ->
    // wait_state(7): progress == 98, provider_cost_usd == 0.45, original_path exists and equals the stand-in's sample bytes
}
#[tokio::test]
async fn a_refusal_carries_the_real_person_reason() {
    // "#fail" -> state 3, error_code "content_policy", error_reason "real_person"; provider_detail holds the raw text;
    // the GenerationView has error_reason "real_person" and no key or value containing "revana" or the stand-in's address
}
#[tokio::test]
async fn a_job_that_never_ends_times_out() { /* "#timeout" with job_timeout = 1 s -> state 3, timeout / timeout within 4 s */ }
#[tokio::test]
async fn a_restart_resumes_polling_and_never_submits_twice() {
    // start workers, wait_state(1); stop the server (Running::stop) while the stand-in keeps the job; start a new server on the same database
    // -> the row reaches state 7; stand-in stats.jobs == 1 and stats.creates == 1; provider_task_id unchanged
}
#[tokio::test]
async fn a_provider_error_code_is_not_shown_to_the_editor() { /* "#error" -> provider_error / error */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test poll_worker`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes, with `--test submit_worker`.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): polling, time-outs, downloads and resuming"`

### Task 15: Poster, preview, proxy and ThumbHash

**Files:**
- Modify: `crates/server/src/mediaproc.rs`, `crates/server/src/worker.rs`, `crates/server/src/queue.rs`
- Test: `crates/server/tests/mediaproc.rs`

**Interfaces:**
- Consumes: `probe`, `original_path`, `takes_media::Store::put_file`, `takes_core::types::{Hash128, MediaKind}`.
- Produces:
  - `pub struct Processed { pub probe: Probe, pub proxy: PathBuf, pub preview: PathBuf, pub poster: PathBuf, pub poster_size: (u32, u32), pub thumbhash: Vec<u8> }`; `pub async fn process(cfg: &Config, original: &Path, work: &Path, want_audio: bool) -> Result<Processed, String>`; `pub fn preview_size(w: u32, h: u32) -> (u32, u32)` (short side 360, the other scaled and rounded to an even number), `pub fn poster_size(w, h)` (long side 480, even); `pub fn faststart(bytes: &[u8]) -> bool` (the `moov` box before `mdat`, as `tools/sample-media/lib.mjs`).
  - ffmpeg arguments (argument arrays, `-v error`, at most 2 jobs at once through a semaphore, 5 minutes each):
    - proxy: `-i <original> -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p -r 30 -g 30` then `-c:a aac -b:a 128k` (when the original has sound and the request asked for it) or `-an`, then `-movflags +faststart -y proxy.mp4`
    - preview: `-i proxy.mp4 -an -vf scale=<pw>:<ph> -c:v libx264 -preset veryfast -crf 28 -pix_fmt yuv420p -g 15 -movflags +faststart -y preview.mp4`
    - poster: `-ss <min(1.0, duration / 2)> -i proxy.mp4 -frames:v 1 -vf scale=<qw>:<qh> -c:v libwebp -quality 78 -y poster.webp`
    - ThumbHash: the poster decoded with `image`, resized to fit 100 × 100, `thumbhash::rgba_to_thumb_hash`; at most 28 bytes.
  - Process step (state 7): a probe without a video stream → `fail("bad_output", "unreadable", ..)`. Otherwise the three files go into the store (`MediaKind::Proxy`, `Preview`, `Poster`), and one transaction writes four `outputs` rows (`original` with its own hash and path; the poster row carries the ThumbHash and the poster's size) and sets the generation to state 2, progress 100, `width`, `height`, `duration_ms` from the proxy, `has_audio` = the proxy has sound, `finished_at`. Originals are kept (decision 12). The work folder is removed.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/mediaproc.rs`)

```rust
#[tokio::test]
async fn the_three_files_have_the_promised_shape() {
    let p = process(&cfg, &tiny_mp4(dir, 5, 720, 1280, true).await, work, true).await.unwrap();
    assert!(faststart(&read(&p.proxy)) && faststart(&read(&p.preview)));
    assert_eq!(size_of(&p.preview).await, (360, 640)); assert_eq!(p.poster_size, (270, 480));
    assert!(probe(&cfg, &p.proxy).await.unwrap().has_audio && !probe(&cfg, &p.preview).await.unwrap().has_audio);
    assert!(max_keyframe_gap_s(&p.proxy).await <= 1.01);            // ffprobe -select_streams v -skip_frame nokey -show_frames
    assert!(!p.thumbhash.is_empty() && p.thumbhash.len() <= 28);
    assert_eq!(preview_size(1680, 720), (840, 360)); assert_eq!(poster_size(1280, 720), (480, 270));
}
#[tokio::test]
async fn sound_off_gives_a_silent_proxy() { /* want_audio = false on a clip with sound -> the proxy has no audio stream */ }
#[tokio::test]
async fn a_finished_job_has_four_outputs_and_matching_hashes() {
    // full run through the stand-in -> wait_state(2): progress 100; outputs kinds == [original, poster, preview, proxy];
    // GenerationView.poster / preview / proxy are 32 hex each and blake3-128 of the stored files; thumbhash decodes from base64; width x height == 720 x 1280
}
#[tokio::test]
async fn a_result_that_is_not_a_video_fails_as_bad_output() {
    // "#garbage" -> state 3, bad_output / unreadable; no outputs rows; nothing left under media_dir/tmp
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test mediaproc`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — `cargo test -p takes-server` passes as a whole.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): poster, preview, proxy and ThumbHash for every result"`

### Task 16: Serving media to its owner

**Files:**
- Create: `crates/server/src/http/media.rs`, `crates/server/tests/media.rs`
- Modify: `crates/server/src/http/mod.rs`

**Interfaces:**
- Produces:
  - `GET /v1/media/{kind}/{hex}` (`kind` one of `poster`, `preview`, `proxy`; `hex` 32 lower-case hex characters, else 404): the file, with `Content-Type` (`image/webp` or `video/mp4`), `Content-Length` and `Cache-Control: private, max-age=31536000, immutable`, when the caller owns a generation with an output of that kind and hash, or (for `poster`) has a reference whose `thumb_hash` it is (by `ref_uploads` or by a generation of their own). Anyone else gets 404 `not_found` (never 403, so a hash's existence is not told).
  - `GET /v1/generations/{id}/original`: the MP4 (`Content-Disposition: attachment; filename="<short_id>.mp4"`) for the generation's owner when it is done; not done → 409 `not_ready`; not the owner or unknown → 404.
  - Files are streamed (`tokio_util::io::ReaderStream`), never read whole into memory.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/media.rs`)

```rust
#[tokio::test]
async fn the_owner_gets_the_bytes_and_nobody_else_learns_anything() {
    // a's finished generation: GET poster / preview / proxy as a -> 200, blake3-128(body) == the hex asked, immutable cache header
    // the same three as b -> 404; without a token -> 401; kind "original" or hex "../x" -> 404
    // GET /v1/generations/{id}/original as a -> 200, bytes == the provider's file; as b -> 404
}
#[tokio::test]
async fn an_unfinished_video_has_no_original() { /* "#timeout" request -> 409 not_ready */ }
#[tokio::test]
async fn a_reference_thumbnail_is_served_to_whoever_has_the_reference() {
    // a uploads a png; GET /v1/media/poster/<thumb hex> as a -> 200; as c -> 404
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test media`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes; `--test auth` still passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): media for its owner only"`

### Task 17: Running it: `serve`, the development stack and the deployment files

**Files:**
- Create: `tools/dev/stack.mjs`, `tools/dev/lib.mjs`, `tools/dev/lib.test.mjs`, `deploy/Dockerfile`, `deploy/docker-compose.yml`, `deploy/Caddyfile`, `deploy/.env.example`, `deploy/README.md`
- Modify: `crates/server/src/cli.rs`, `crates/server/src/main.rs`, `crates/server/src/admin.rs`, `README.md`

**Interfaces:**
- Produces:
  - `takes-server serve`: `Config::from_env`, `start(cfg, true)`, prints `takes-server on http://127.0.0.1:8787, 8 workers`, and on Ctrl+C stops taking work, waits up to 10 s for the workers and exits 0. It refuses to start (exit 1, one line) without the master key, when ffmpeg or ffprobe do not answer `-version`, or when the database cannot be reached.
  - `takes-server dev seed-history --email <e> --project <name> --items <n>` (only when `TAKES_DEV=1`): makes the project if needed and inserts `n` done generations for that editor in one SQL statement (`generate_series`), each pointing at the outputs of one finished generation of that editor (the newest), spread over the last 400 days. Used by Task 26 to time a first sync.
  - `node tools/dev/stack.mjs <up|down|status>` (from the repository root). `up`: `node tools/pg/pg.mjs up`; creates the database `takes_dev` when missing; writes `dev-data/server/master.key` (32 random bytes, base64) when missing; builds and starts `takes-standin` (`--samples dev-data/samples/samples.json`) and `takes-server serve` with `TAKES_DATABASE_URL`, `TAKES_MEDIA_DIR=dev-data/server/media`, `TAKES_MASTER_KEY`, `TAKES_DEV=1`; waits for `GET /v1/health`; when no provider account exists, adds `standin` (`revana`, `http://127.0.0.1:8788`, key `standin-key`) and routes `seedance-2.5` to it; records the two PIDs in `dev-data/stack/pids.json`; logs to `dev-data/stack/*.log`. `down`: stops exactly those two PIDs, then `pg.mjs stop`. `--job-ms <n>` is passed to the stand-in.
  - `lib.mjs`: `serverEnv(root, pgUrl, masterKey) -> Record<string, string>`, `devDatabaseUrl(adminUrl) -> string` (the same URL with database `takes_dev`).
  - `deploy/`: a multi-stage `Dockerfile` (build `takes-server` in release; runtime image `debian:bookworm-slim` with `ffmpeg` and `ca-certificates`, a non-root user, `ENTRYPOINT ["takes-server", "serve"]`); `docker-compose.yml` with three services: `db` (`postgres:17`, a named volume, no published port), `server` (the image, `TAKES_*` from `.env`, a `media` volume, depends on `db`), `caddy` (`caddy:2`, ports 80 and 443, the `Caddyfile`); `Caddyfile`: `{$TAKES_DOMAIN} { reverse_proxy server:8787 { flush_interval -1 } }` (the flush setting keeps the SSE stream live); `.env.example` with every variable and no real value; `README.md`: the steps for a VPS, and the sentence "These files were written without Docker on the development computer and have not been run."

- [ ] **Step 1: Write the failing test** (`tools/dev/lib.test.mjs`)

```js
test('the dev database URL swaps only the database name', () =>
  assert.equal(devDatabaseUrl('postgres://takes:pw@127.0.0.1:54329/postgres'), 'postgres://takes:pw@127.0.0.1:54329/takes_dev'));
test('the server environment keeps the space in its paths and binds the loopback only', () => {
  const e = serverEnv('D:\\My Work\\Takes', 'postgres://takes:pw@127.0.0.1:54329/takes_dev', 'a2V5');
  assert.equal(e.TAKES_MEDIA_DIR, 'D:\\My Work\\Takes\\dev-data\\server\\media');
  assert.deepEqual([e.TAKES_LISTEN, e.TAKES_PUBLIC_URL, e.TAKES_DEV], ['127.0.0.1:8787', 'http://127.0.0.1:8787', '1']);
});
```

- [ ] **Step 2: Run and see it fail** — `node --test tools/dev/*.test.mjs`.
- [ ] **Step 3: Implement** the command, the scripts and the deployment files.
- [ ] **Step 4: Run for real** — `node tools/dev/stack.mjs up --job-ms 3000` prints the three addresses; then, in PowerShell, make an admin (`takes-server admin create`), sign in with `Invoke-RestMethod` (`POST /v1/sessions`), create a project, submit a text request and poll `GET /v1/changes?after=0` until the generation's `state` is 2; fetch its poster with the token. `node tools/dev/stack.mjs down` leaves no `takes-server.exe`, `takes-standin.exe` or `postgres.exe` of this project running. Record the commands and their answers in the task report.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): serve, the development stack and deployment files"`

### Task 18: The local database learns to sync

**Files:**
- Create: `crates/client-db/migrations/0003_sync.sql`, `crates/client-db/src/sync.rs`, `crates/client-db/tests/sync.rs`
- Modify: `crates/client-db/src/schema.rs` (`MIGRATIONS`), `crates/client-db/src/lib.rs`, `crates/client-db/src/requests.rs`, `crates/client-db/tests/schema.rs` (user_version 3), `crates/client-db/Cargo.toml` (`serde_json`, `base64`)

**Interfaces:**
- Consumes: `takes_core::wire::{Changes, GenerationView, ProjectView}`, `Status`, `Hash128`.
- Produces: migration

```sql
ALTER TABLE generations ADD COLUMN remote_poster BLOB;            -- the server's poster hash while the file is not in the local store
ALTER TABLE generations ADD COLUMN seq INTEGER NOT NULL DEFAULT 0; -- the server seq last applied
ALTER TABLE outbox ADD COLUMN tries INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ref_files ADD COLUMN uploaded INTEGER NOT NULL DEFAULT 0;
DROP INDEX generations_active;
CREATE INDEX generations_active ON generations(project_id) WHERE state IN (0, 1, 5, 6, 7);
CREATE INDEX generations_poster_wanted ON generations(project_id, created_at DESC) WHERE remote_poster IS NOT NULL AND poster_hash IS NULL;
```
  `sync_state` keys: `account` (`<server origin>|<user id>`), `cursor`, `first_sign_in_at` (unix seconds), `presignin` (`send` or `keep`), `models` (JSON).
- Produces (`impl Db`, all in `sync.rs`):
  - `bind_account(&mut self, account: &str, now: i64) -> Result<(), DbError>`: the first call stores `account` and `first_sign_in_at = now`; the same account again is fine; another one is `DbError::Invalid("This database belongs to another account.")`.
  - `cursor(&self) -> Result<i64, DbError>`; `state_get(&self, k: &str) -> Result<Option<String>, DbError>`; `state_set(&self, k: &str, v: &str) -> Result<(), DbError>`.
  - `apply_changes(&mut self, c: &Changes) -> Result<Applied, DbError>`: one transaction: projects, then generations, then `cursor = c.cursor`. `pub struct Applied { pub gens: Vec<(i64 /* local project id */, Vec<i64> /* local ids, ascending */)>, pub projects_changed: bool }`.
  - `apply_generation(&mut self, g: &GenerationView) -> Result<(i64, i64), DbError>` (local project id, local id) and `upsert_project(&mut self, p: &ProjectView) -> Result<i64, DbError>`.
  - `outbox_ready(&self) -> Result<Vec<OutboxJob>, DbError>`: outbox rows with `sent_at IS NULL` whose generation is still in state 0 and that are either made at or after `first_sign_in_at` or released by `presignin = 'send'`; oldest first; nothing before `bind_account`. `pub struct OutboxJob { pub generation_id: i64, pub client_key: String, pub created_at: i64, pub project_id: i64, pub project_server_id: Option<String>, pub project_name: String, pub model: String, pub mode: String, pub prompt: String, pub params_json: String, pub refs: Vec<OutboxRef> }`, `pub struct OutboxRef { pub ref_id: i64, pub role: String, pub hash: String, pub ext: String, pub name: String, pub uploaded: bool }`.
  - `presignin_count(&self) -> Result<i64, DbError>` (unsent, state 0, made before `first_sign_in_at`, while `presignin` is unset; else 0); `presignin_answer(&mut self, send: bool) -> Result<Vec<(i64, i64)>, DbError>` (stores the answer; `false` sets those generations to state 4; returns their `(project id, id)`).
  - `mark_sent(&mut self, generation_id: i64, g: &GenerationView, at: i64)`, `reject_request(&mut self, generation_id: i64, message: &str, at: i64)` (state 3, `error_code = 'rejected'`, `error_reason = message`, outbox sent), `bump_tries(&self, generation_id: i64)`, `set_ref_uploaded(&self, hash: &str, uploaded: bool)`.
  - `bind_project(&mut self, local_id: i64, server_id: &str) -> Result<i64, DbError>`: sets the project's `server_id`; when another local project already has it, this one's generations move to that project and the empty duplicate row is removed; returns the surviving local id.
  - `posters_wanted(&self, first_project: Option<i64>, limit: usize) -> Result<Vec<(i64, i64, Hash128)>, DbError>` (project id, id, hash; rows of `first_project` first, then newest first), `poster_arrived(&self, hash: Hash128) -> Result<Vec<(i64, i64)>, DbError>` (every row wanting it: `poster_hash = hash`, `remote_poster = NULL`).
- Rules of `apply_generation`: the local row is found by `server_id`, else by `client_key` (which then gets the `server_id` and has its outbox entry marked sent), else it is inserted. A view whose `seq` is not above the row's is ignored. A project the laptop does not know yet is inserted as a placeholder named `Project` with that `server_id`. Written from the view: state, progress, error code and reason, size, length, resolution, sound, `created_at`, prompt, mode, model, `params` (as a JSON string), `preview_hash`, `proxy_hash`, `thumbhash`, `seq`; `remote_poster` = the view's poster unless `poster_hash` already equals it. Never touched: `downloaded`, `download_path`, the local id. References: each `RefView` upserts `ref_files` by hash (`uploaded = 1`, the thumbnail hash from `thumb`) and the row's `generation_refs` are replaced when they differ. `upsert_project` finds by `server_id`, sets name and `archived`, and gives a new row `opened_at = created_at`.

- [ ] **Step 1: Write the failing tests** (`crates/client-db/tests/sync.rs`)

```rust
#[test]
fn a_bound_database_refuses_another_account() {
    db.bind_account("https://t.example|u1", 100).unwrap(); db.bind_account("https://t.example|u1", 200).unwrap();
    assert_eq!(db.state_get("first_sign_in_at").unwrap().as_deref(), Some("100"));
    assert_eq!(db.bind_account("https://t.example|u2", 300).unwrap_err().to_string(), "This database belongs to another account.");
}
#[test]
fn a_change_updates_my_own_queued_row_in_place() {
    // insert_request (client_key K) -> apply a view with client_key K, state 1, progress 30, seq 5:
    // the same local id, server_id set, status 1, progress 30, outbox_pending() empty; a second apply with seq 4 changes nothing
}
#[test]
fn a_finished_video_from_another_laptop_arrives_whole() {
    // apply_changes { project P (server id), generation done with poster/preview/proxy/thumbhash and one image ref, cursor 9 }
    // -> Applied.gens == [(p_local, [id])], projects_changed; rows(): status 2, preview and proxy hex set, poster None (remote_poster holds it),
    //    one ref with its name and kind; tile flags: FLAG_PREVIEW | FLAG_PROXY set, FLAG_POSTER not set; cursor() == 9
    // poster_arrived(hash) -> the tile now has FLAG_POSTER and the poster hex
}
#[test]
fn an_unknown_state_or_project_never_fails_the_page() {
    // a view with state 8 and a project id never seen -> applied; the tile index still decodes; a project named "Project" exists
}
#[test]
fn only_queued_requests_made_after_sign_in_are_ready() {
    // before bind: two queued requests (created_at 10, 20) and one the simulator started (state 1, sent). bind_account(.., 50).
    // a new request at 60. -> outbox_ready() has only the one from 60; presignin_count() == 2.
    // presignin_answer(true) -> outbox_ready() has 3, oldest first; presignin_count() == 0.
    // (fresh copy) presignin_answer(false) -> the two are state 4 with reason byte 5 in the tile index; outbox_ready() has 1.
}
#[test]
fn posters_are_wanted_open_project_first_then_newest() { /* posters_wanted(Some(p2), 10) lists p2's rows before p1's, each newest first */ }
#[test]
fn binding_a_local_project_to_one_already_synced_merges_them() { /* bind_project(local, "S1") while another row has S1 -> generations moved, one project left */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-client-db --test sync`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — `cargo test --workspace --exclude takes-app` passes (the seed and tile tests included).
- [ ] **Step 5: Commit** — `git commit -m "feat(client-db): apply server changes, account binding and the outbox rule"`

### Task 19: Modes, the session and one database per account

**Files:**
- Create: `crates/app-core/src/host.rs`, `crates/app-core/src/keychain.rs`, `crates/app-core/src/remote.rs`, `crates/app-core/tests/host.rs`, `crates/app-core/tests/remote.rs`
- Modify: `crates/app-core/src/config.rs`, `crates/app-core/src/core.rs`, `crates/app-core/src/lib.rs`, `crates/app-core/Cargo.toml` (`ureq`, `keyring` with `windows-native`, `url`), `crates/app-core/tests/common/mod.rs`

**Interfaces:**
- Consumes: `takes_core::wire::*`, `Db::bind_account`.
- Produces:
  - `Config` gains `pub server: Option<String>` (`--server <url>`, `TAKES_SERVER`), `pub data: Option<PathBuf>` (`--data <dir>`, `TAKES_DATA`: replaces the app's local data folder as `data_dir`), `pub local: bool` (`--local`, `TAKES_LOCAL=1`), `pub explicit_paths: bool` (true when `--db`, `--media`, `TAKES_DB` or `TAKES_MEDIA` was given); `pub enum Mode { Local, Server }`; `Config::mode(&self) -> Mode` (Local when `bench`, `simulate` or `local`).
  - `pub trait Keychain: Send + Sync { fn get(&self, account: &str) -> Result<Option<String>, String>; fn set(&self, account: &str, secret: &str) -> Result<(), String>; fn delete(&self, account: &str) -> Result<(), String>; }`; `OsKeychain::new(service: &str)` (keyring: `Entry::new(service, account)`, `set_password`, `get_password`, `delete_credential`; "no entry" is `Ok(None)`); `MemoryKeychain::default()` for tests.
  - `pub enum RemoteError { Offline(String), Unauthorized, Api { status: u16, code: String, message: String, extra: Map<String, Value> } }` with `pub fn sentence(&self) -> String` (`Offline` → "Could not reach the server. Try again."; `Unauthorized` → "Sign in again."; `Api` → its `message`).
  - `pub trait Remote: Send + Sync` with `fn models(&self) -> Result<Vec<ModelView>, RemoteError>`, `fn changes(&self, after: i64, limit: u32) -> Result<Changes, RemoteError>`, `fn create_project(&self, name: &str) -> Result<ProjectView, RemoteError>`, `fn patch_project(&self, id: &str, body: &PatchProjectBody) -> Result<ProjectView, RemoteError>`, `fn claim_ref(&self, hash: &str) -> Result<bool, RemoteError>` (404 is `Ok(false)`), `fn put_ref(&self, hash: &str, ext: &str, file: &Path) -> Result<(), RemoteError>`, `fn create_generation(&self, body: &NewGenerationBody) -> Result<GenerationView, RemoteError>`, `fn media(&self, kind: MediaKind, hex: &str) -> Result<Vec<u8>, RemoteError>`, `fn ref_file(&self, hash: &str, dest: &Path) -> Result<(), RemoteError>`, `fn original(&self, generation_id: &str, dest: &Path) -> Result<(), RemoteError>`, `fn listen(&self, on_event: &mut dyn FnMut(), stop: &AtomicBool) -> Result<(), RemoteError>` (blocks; returns when the stream ends or `stop` is set, checked at every line), `fn sign_out(&self) -> Result<(), RemoteError>`.
  - `pub trait Gate: Send + Sync { fn sign_in(&self, server: &str, body: &SignInBody) -> Result<SessionView, RemoteError>; fn accept_invite(&self, server: &str, body: &AcceptInviteBody) -> Result<SessionView, RemoteError>; fn connect(&self, server: &str, token: &str) -> Arc<dyn Remote>; }`; `HttpGate` and `HttpRemote` (ureq: 5 s to connect, 30 s per answer, 10 minutes for file bodies; 401 → `Unauthorized`; a transport error or a 5xx → `Offline`; other statuses → `Api` from the `ErrorBody`).
  - `pub fn check_server_url(raw: &str) -> Result<String, String>` (the origin; `https` always, `http` only for `127.0.0.1`, `localhost`, `[::1]`; else "The server address must start with https://"), `pub fn parse_invite_link(link: &str) -> Result<(String, String), String>` (`<origin>/invite/<token>` → origin and token; else "That is not an invite link."), `pub fn account_dir(data: &Path, origin: &str, user_id: &str) -> PathBuf` (`<data>/accounts/<host and port with every character outside a-z, 0-9 turned into _>_<user id>`).
  - `#[derive(Clone, Serialize)] pub struct AuthState { pub mode: String /* "local" | "server" */, pub signed_in: bool, pub server: Option<String>, pub user: Option<UserView>, pub online: bool, pub presignin: i64 }`; `pub enum Event { Gens(Change), Projects, Session(AuthState) }`; `Change` (in `sim.rs`) gains `#[serde(default)] pub resync: bool`.
  - `pub struct Host`; `Host::open(config: Config, data_dir: PathBuf, default_downloads: PathBuf, app_name: &str, keychain: Arc<dyn Keychain>, gate: Arc<dyn Gate>, emit: Arc<dyn Fn(Event) + Send + Sync>) -> Result<Host, String>`; `core(&self) -> Result<Arc<Core>, String>` ("Sign in first." when nobody is signed in); `auth_state(&self) -> AuthState`; `sign_in(&self, server: &str, email: &str, password: &str) -> Result<AuthState, String>`; `accept_invite(&self, link: &str, name: &str, password: &str) -> Result<AuthState, String>`; `sign_out(&self) -> Result<AuthState, String>`; `expire(&self)` (the server said 401: like sign-out without the server call); `resume(&self) -> AuthState` (called by `open` in Server mode: the token from the keychain and the user from `settings.json` open the account without the network).
  - `Core` gains `pub remote: Option<Arc<dyn Remote>>` (None in Local mode) and `pub open_project: AtomicI64` (set by `project_open`, 0 = none).
- Rules: Local mode opens the `Core` at once on `config.db` / `config.media`, exactly as today. Server mode keeps `<data_dir>/settings.json` = `{"server": "<origin>", "user": {id, email, name, role}}` (never the token); the token lives in the keychain under the account name `<origin>`; the account's files are `account_dir/takes.db` and `account_dir/media` unless `explicit_paths` is set (then `config.db` and `config.media`); opening calls `bind_account("<origin>|<user id>", now)`. Sign-out removes the keychain entry and the `user` of `settings.json`, keeps the files, and leaves `core()` failing. The device name sent at sign-in is the computer name (`COMPUTERNAME`, else `"desktop"`).

- [ ] **Step 1: Write the failing tests**

```rust
// crates/app-core/tests/remote.rs
#[test]
fn server_addresses_and_invite_links() {
    assert_eq!(check_server_url(" https://takes.example.com/ ").unwrap(), "https://takes.example.com");
    assert_eq!(check_server_url("http://127.0.0.1:8787").unwrap(), "http://127.0.0.1:8787");
    assert_eq!(check_server_url("http://takes.example.com").unwrap_err(), "The server address must start with https://");
    assert_eq!(parse_invite_link("http://127.0.0.1:8787/invite/abc_-1").unwrap(), ("http://127.0.0.1:8787".into(), "abc_-1".into()));
    assert_eq!(parse_invite_link("https://x.co/abc").unwrap_err(), "That is not an invite link.");
    assert_eq!(account_dir(Path::new("C:/d"), "http://127.0.0.1:8787", "u1"), Path::new("C:/d/accounts/127_0_0_1_8787_u1"));
}
// crates/app-core/tests/host.rs   (common: FakeGate with users and passwords, MemoryKeychain, events collected in a Vec)
#[test]
fn local_mode_opens_at_once() { /* --simulate: core() is Ok, auth_state().mode == "local", nothing in the keychain */ }
#[test]
fn nothing_works_before_sign_in_and_the_token_goes_to_the_keychain_only() {
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    let s = host.sign_in("http://127.0.0.1:8787", "a@x.co", "long enough pw").unwrap();
    assert!(s.signed_in && s.user.unwrap().email == "a@x.co");
    assert_eq!(keychain.get("http://127.0.0.1:8787").unwrap().as_deref(), Some(gate.token_of("a@x.co")));
    // no file under data_dir contains the token text; settings.json has "server" and "user" and no "token"
    // a wrong password -> Err("The email or the password is not right."); core() still fails
}
#[test]
fn a_restart_resumes_without_the_network() { /* sign in, drop the host, gate.offline(true), open again -> signed_in, core() Ok, same projects */ }
#[test]
fn a_second_person_gets_their_own_files() {
    // a signs in, creates a local row (insert_project through the Db); sign_out -> core() fails, the keychain entry is gone;
    // b signs in -> list_projects(false) is empty; the two database paths differ; a signs in again -> a's project is back
}
#[test]
fn explicit_paths_bind_to_the_first_account() { /* --db X: a signs in fine; sign out; b signs in -> Err("This database belongs to another account.") */ }
#[test]
fn an_expired_session_signs_out_and_says_so() { /* host.expire() -> one Event::Session with signed_in == false; the files stay */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-app-core --test host --test remote`.
- [ ] **Step 3: Implement.** `HttpRemote` gets no unit test here; Task 22 runs it against the real server.
- [ ] **Step 4: Run** — `cargo test -p takes-app-core` passes (the existing tests build their `Core` as before).
- [ ] **Step 5: Commit** — `git commit -m "feat(app-core): modes, sessions in the keychain and one database per account"`

### Task 20: The sync loop and the outbox

**Files:**
- Create: `crates/app-core/src/sync.rs`, `crates/app-core/src/drain.rs`, `crates/app-core/tests/sync.rs`
- Modify: `crates/app-core/src/host.rs` (starts and stops the threads; `kick`), `crates/app-core/src/lib.rs`, `crates/app-core/tests/common/mod.rs` (`FakeRemote`)

**Interfaces:**
- Consumes: `Remote`, `RemoteError`, `Event`, `Change`, the `Db` functions of Task 18, `request_params`, `Store::ref_path`.
- Produces:
  - `pub struct SyncEngine`; `SyncEngine::new(core: Arc<Core>, emit: Arc<dyn Fn(Event) + Send + Sync>) -> SyncEngine`; `pub fn pull_once(&self) -> Result<bool, RemoteError>` (pages of 500 until `more` is false; true when anything changed); `pub fn drain_once(&self, now: i64) -> Result<DrainReport, RemoteError>`; `pub struct DrainReport { pub sent: usize, pub rejected: usize, pub left: usize }`; `pub fn run(self: Arc<Self>, stop: Arc<AtomicBool>, wake: mpsc::Receiver<()>, on_expired: Box<dyn Fn() + Send>)`.
  - `Host::kick(&self)` (wakes the loop; called after Generate and after the pre-sign-in answer), `Host::presignin_answer(&self, send: bool) -> Result<AuthState, String>`; `AuthState.online` and `.presignin` are now live.
  - Test double (`tests/common`): `FakeRemote` — an in-memory server for one user: `set_offline(bool)`, `lose_next_answer()` (the next `create_generation` is stored but answers `Offline`), `refuse_next(code, message)`, `expire()`, `push(GenerationView)` / `push_project(ProjectView)` (assigns the next `seq`), `finish(client_key, poster, preview, proxy)`, and counters `created()`, `puts()`, `claims()`.
- Rules:
  - `pull_once` emits, per project, `Event::Gens(Change { project_id, ids, resync: false })`, or `ids: []` with `resync: true` when one page touched more than 200 videos of it; `Event::Projects` when a project changed.
  - `drain_once`, for each `outbox_ready()` job in order: (1) a project without a `server_id` is created on the server; `name_taken` binds it to the `id` in the error (`bind_project`); (2) each reference not yet uploaded: `claim_ref`, and `put_ref` from the local store when the server lacks it, then `set_ref_uploaded(true)`; (3) `create_generation` with `client_key`, `created_at`, `params = request_params(stored)` → `mark_sent`. Answers: `Api` 409 `refs_missing` → those hashes `set_ref_uploaded(false)`, `bump_tries`, next round; `Api` 429 → stop this round; any other `Api` → `reject_request(message)`; `Offline` or `Unauthorized` → return the error, the job stays. Every changed row is emitted.
  - `run`: a listener thread calls `remote.listen` in a loop (1, 2, 4 ... 30 s between tries) and wakes the worker on every event. The worker repeats: `models()` into `sync_state.models`, `pull_once`, `drain_once`, then waits for a wake or 30 s (after an `Offline`: 1, 2, 4 ... 30 s). `online` flips with the outcome and each flip emits `Event::Session`. `Unauthorized` calls `on_expired` and ends the loop. Threads are never joined at exit: every local write is one SQLite transaction, so stopping the process leaves no half-applied page.

- [ ] **Step 1: Write the failing tests** (`crates/app-core/tests/sync.rs`)

```rust
#[test]
fn pull_applies_every_page_and_says_what_changed() {
    // FakeRemote holds 1 project and 1,200 generations -> pull_once() == true; local count 1,200; cursor == the last seq;
    // events: Projects once; Gens for that project with resync == true (pages of 500 touch more than 200); a second pull_once() == false, no events
}
#[test]
fn a_small_change_names_its_videos() { /* push one update -> Gens { ids: [local id], resync: false } */ }
#[test]
fn drain_uploads_a_missing_reference_once_and_sends_each_request_once() {
    // two requests using the same image: puts() == 1, claims() == 1 (the second finds uploaded = 1), created() == 2; DrainReport { sent: 2, rejected: 0, left: 0 }
    // a second drain_once sends nothing
}
#[test]
fn a_crash_after_the_post_resends_and_gets_the_same_video() {
    // lose_next_answer(): drain_once is Err(Offline), the outbox still lists the request; drain_once again -> sent == 1;
    // the fake server holds exactly one generation for that client_key and the local row has its server id
}
#[test]
fn requests_made_before_sign_in_wait_for_the_answer() {
    // a database with 2 queued requests from before the bind and 1 made after: drain -> created() == 1; auth presignin == 2
    // presignin_answer(true) + drain -> created() == 3, and their local project now has a server id
    // (fresh copy) presignin_answer(false) -> created() stays 1; both rows are state 4; presignin == 0
}
#[test]
fn a_refused_request_fails_with_the_servers_sentence() {
    // refuse_next("refs_too_long", "Reference videos can be 30 seconds in total.") -> local state 3, error_code "rejected", error_reason == the sentence
}
#[test]
fn offline_changes_nothing_and_an_expired_session_ends_the_loop() {
    // set_offline(true): pull_once and drain_once are Err(Offline), the outbox is untouched
    // run() with expire(): on_expired is called once and the thread ends within 2 s
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-app-core --test sync`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — `cargo test -p takes-app-core` passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(app-core): the sync loop and the outbox drain"`

### Task 21: Media, Download, projects and models through the server

**Files:**
- Create: `crates/app-core/src/fetch.rs`, `crates/app-core/tests/fetch.rs`, `crates/media/tests/fetcher.rs`
- Modify: `crates/media/src/store.rs`, `crates/media/src/respond.rs`, `crates/media/src/lib.rs`, `crates/app-core/src/sync.rs`, `crates/app-core/src/host.rs`, `crates/app-core/src/download.rs`, `crates/app-core/src/generate.rs`, `crates/app-core/tests/download.rs`, `crates/app-core/tests/generate.rs`

**Interfaces:**
- Consumes: `Remote`, `Db::{posters_wanted, poster_arrived, upsert_project, state_get}`, `Core.open_project`.
- Produces (`takes_media`):
  - `pub enum Miss { Media(MediaKind, Hash128), Ref(Hash128, String /* ext */) }`; `Store::set_fetcher(&self, f: Arc<dyn Fn(&Miss) -> io::Result<()> + Send + Sync>)`; `respond` asks the store to fill a missing file before it answers 404: `Store::fill(&self, miss: &Miss) -> bool` runs the fetcher once per file however many requests wait for it, and is false without a fetcher or when the file is still missing afterwards.
  - `Store::put_verified(&self, kind: MediaKind, expected: Hash128, bytes: &[u8]) -> io::Result<()>` (`InvalidData` and nothing written when the content's hash differs), `Store::put_ref_verified(&self, expected: Hash128, ext: &str, src: &Path) -> io::Result<()>`.
  - `Store::evict(&self, kinds: &[MediaKind], max_bytes: u64) -> io::Result<u64>` (removes the files with the oldest modification time until the kinds together fit; returns the bytes removed). `respond` sets a served file's modification time to now when it is older than one hour.
- Produces (`takes_app_core`):
  - `pub const MEDIA_CACHE_BYTES: u64 = 20 * 1024 * 1024 * 1024;` `pub fn media_fetcher(remote: Arc<dyn Remote>, store: Arc<Store>) -> Arc<dyn Fn(&Miss) -> io::Result<()> + Send + Sync>` (media through `put_verified`, references through a temporary file and `put_ref_verified`; after every 50th preview or proxy it calls `evict(&[Preview, Proxy], MEDIA_CACHE_BYTES)`). The `Host` installs it on the account's store, and runs `evict` once at sign-in. Local mode installs none.
  - `SyncEngine::fetch_posters_once(&self, max: usize) -> Result<usize, RemoteError>`: `posters_wanted(open project, max)`; a file already in the store is adopted at once; the rest are fetched 4 at a time, `put_verified`, `poster_arrived`, and one `Event::Gens` per project. A poster that fails its hash check three times in one run is left until the next start. `run` gets a third thread that calls it with `max = 64` while there is work and the loop is online, then sleeps until the next wake.
  - `Core::download`: a row with a `server_id` and a `remote` fetches `remote.original` into a temporary file beside the destination and renames it; the file name and folder rules stay; a row without them copies the local proxy as before.
  - `Core::project_create`, `project_rename`, `project_set_archived` with a `remote`: the server first (`create_project` / `patch_project`), then `upsert_project` and the card; `Offline` → "You are offline. Projects can be changed when the connection is back."; `Api` → its sentence. Without a `remote`: as before.
  - `Core::models()` and the caps of `Core::generate` with a `remote`: the `models` JSON of `sync_state` (written by the sync loop, and once inside `Host::sign_in` / `accept_invite` before they return); an empty list when there is none.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/media/tests/fetcher.rs
#[test]
fn a_miss_is_filled_once_for_many_askers() {
    // fetcher: sleeps 100 ms, writes the right bytes, counts. 8 threads call respond() for the same missing proxy -> all 206, count == 1
}
#[test]
fn a_file_with_the_wrong_hash_is_refused() {
    // fetcher calls put_verified with other bytes -> respond is 404, the store holds nothing for that hash; asking again calls the fetcher again
}
#[test]
fn without_a_fetcher_a_miss_is_404_as_before() {}
#[test]
fn the_cache_drops_the_least_recently_used() {
    // three 1 MiB proxies with modification times 3 h, 2 h, 1 h ago, and one poster: evict(&[Preview, Proxy], 2 MiB) == 1 MiB;
    // the oldest proxy is gone, the poster stays; serving the 2 h one first makes the 1 h one the next to go
}
// crates/app-core/tests/fetch.rs  (FakeRemote from tests/common)
#[test]
fn posters_arrive_open_project_first_and_light_up_the_tile() {
    // two projects with finished videos pulled; project_open(p2). Before: no tile has FLAG_POSTER.
    // fetch_posters_once(64) -> the fake's first media calls are p2's posters; every tile now has FLAG_POSTER; one Gens event per project
}
#[test]
fn download_fetches_the_original_and_a_local_row_still_copies_its_proxy() {
    // server row: the saved file equals FakeRemote's original bytes, the row is downloaded; offline -> Err("Could not reach the server. Try again.")
}
#[test]
fn projects_go_through_the_server() {
    // create -> the local project has a server id; offline -> the offline sentence and no local row;
    // the fake answers name_taken -> Err("You already have a project with that name."); archive and rename reach the fake
}
#[test]
fn models_come_from_the_server_and_still_work_offline() {
    // after one loop round: models()[0].manifest.id == "seedance-2.5" and caps is empty (More is hidden); offline: the same answer
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-media -p takes-app-core`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — `cargo test --workspace --exclude takes-app` passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(app): media on demand, originals, projects and models through the server"`

### Task 22: The whole loop in one test process

**Files:**
- Create: `crates/e2e/Cargo.toml` (package `takes-e2e`, `publish = false`, no library code: `src/lib.rs` is empty), `crates/e2e/tests/loop.rs`, `crates/e2e/tests/common/mod.rs`

**Interfaces:**
- Consumes: `takes_server::testutil` (`app_with`, `TestApp`, `with_standin`, `start_workers`), `takes_server::admin::{create_invite, add_member}`, `takes_app_core::{Host, HttpGate, MemoryKeychain, SyncEngine, GenerateRequest}`, `takes_media::respond`.
- Produces (`tests/common`): `fn laptop(server: &str, dir: &Path) -> Laptop` (a `Host` in Server mode with `HttpGate` and a `MemoryKeychain`, its events collected), `Laptop::join(&self, link: &str, name: &str)`, `Laptop::sync_until(&self, what: impl Fn(&Core) -> bool, within: Duration)` (repeats `pull_once`, `drain_once`, `fetch_posters_once(64)` by hand; no background thread, so the test is deterministic), `Laptop::generate_text(&self, project: i64, prompt: &str) -> i64`.
- Each test is a plain `#[test]` that builds one multi-thread tokio runtime for the server and the stand-in and calls the blocking laptop code from the test thread.

- [ ] **Step 1: Write the tests** (`crates/e2e/tests/loop.rs`)

```rust
#[test]
fn sign_in_generate_and_play() {
    // stand-in (job 600 ms) + server with workers; invite a; laptop joins; project_create("Walk"); generate_text
    // sync_until the row is state 2 (within 30 s): the tile has FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY;
    // respond(store, "proxy/<hex>.mp4", Range bytes=0-) is 206 and the store now holds a file whose blake3-128 is <hex> (fetched on the miss);
    // download(id) writes a file equal to the server's original
}
#[test]
fn a_refusal_shows_the_real_person_reason() { /* "#fail" -> local state 3, tile reason byte 4, error_reason "real_person" */ }
#[test]
fn a_second_editor_sees_nothing_of_the_first() {
    // a makes 2 videos in P. add_member(P, b); b's laptop: 1 project, 0 videos; b makes 1 -> b has 1, a still has 2;
    // b asking the server for a's poster hash gets 404
}
#[test]
fn offline_generate_is_sent_once_when_the_server_returns() {
    // stop the server; generate_text -> the tile is queued, drain_once is Err(Offline); start the server again on the same port and database
    // -> sync_until done; the server has exactly one generation with that client_key
}
#[test]
fn closing_the_laptop_does_not_stop_the_video() { /* generate, drain, drop the Host; wait for server state 2; open the Host again (resume) -> pull -> done */ }
#[test]
fn the_laptop_holds_no_provider_word() {
    // after a full run: every text and blob cell of every table of the local database, and settings.json, contain none of
    // "revana", "standin", the stand-in's address, "cost", "price"
}
```

- [ ] **Step 2: Run** — `node tools/pg/pg.mjs up`, then `cargo test -p takes-e2e`. A failure here is a bug in an earlier task: fix it there, with a test in that task's file, and say so in the report.
- [ ] **Step 3: Run everything** — `cargo test --workspace --exclude takes-app` passes.
- [ ] **Step 4: Commit** — `git commit -m "test(e2e): server, stand-in provider and the app core end to end"`

### Task 23: The app shell: sign-in commands, events and the keychain

**Files:**
- Modify: `app/src-tauri/src/lib.rs`, `app/src-tauri/Cargo.toml`, `README.md`

**Interfaces:**
- Consumes: `Host`, `OsKeychain`, `HttpGate`, `Event`, `AuthState`.
- Produces:
  - `AppState { host: Arc<Host>, loopback: Loopback }`; every existing command gets its `Core` from `host.core()` (so each fails with "Sign in first." when nobody is signed in); the `media` scheme and the loopback server answer 404 then. The loopback server serves the store of the account that is signed in.
  - New commands (async, `Result<_, String>`): `auth_state() -> AuthState`, `sign_in(server, email, password) -> AuthState`, `accept_invite(link, name, password) -> AuthState`, `sign_out() -> AuthState`, `presignin_answer(send: bool) -> AuthState`. `generate` calls `host.kick()` after a request was written. `AppInfo` gains `mode: String`.
  - Events to the web view: `gens-changed` (`Change`, now with `resync`), `projects-changed` (no payload), `session-changed` (`AuthState`).
  - The keychain is `OsKeychain::new(&app.package_info().name)`. The simulator thread starts only in Local mode with `--simulate`. `--bench` is Local mode. The CSP and the capabilities are unchanged: the web view makes no network request.
- No test binary exists for this crate; the checks are a build and a run by hand.

- [ ] **Step 1: Implement** the changes above.
- [ ] **Step 2: Build** — in `app/`: `npm run tauri build -- --no-bundle` succeeds; `cargo test --workspace --exclude takes-app` still passes.
- [ ] **Step 3: Check that phase 2 still works** — `node tools/walk/walk.mjs` (the phase 2 walk-through: the app with `--simulate` on local data) prints `PASS` on every line. The server mode is checked by hand in Task 24, once the sign-in screen exists.
- [ ] **Step 4: Commit** — `git commit -m "feat(app): sign-in commands, session events and the OS keychain"`

### Task 24: The sign-in screen and the session in the UI

**Files:**
- Create: `app/src/auth/SignIn.tsx`, `app/src/auth/SignIn.test.tsx`, `app/src/auth/PreSignIn.tsx`, `app/src/auth/PreSignIn.test.tsx`, `app/src/state/session.ts`, `app/src/state/session.test.ts`
- Modify: `app/src/lib/ipc.ts`, `app/src/lib/events.ts`, `app/src/App.tsx`, `app/src/App.test.tsx`, `app/src/project/ProjectPage.tsx`, `app/src/project/ProjectPage.test.tsx`, `app/src/project/TopBar.tsx`, `app/src/project/TopBar.test.tsx`, `app/src/projects/ProjectsPage.tsx`, `app/src/styles/app.css`

**Interfaces:**
- Consumes: the commands and events of Task 23; the Copy table of Global Constraints.
- Produces:
  - `ipc.ts`: `interface AuthState { mode: 'local' | 'server'; signed_in: boolean; server: string | null; user: { id: string; email: string; name: string; role: string } | null; online: boolean; presignin: number }`, `authState()`, `signIn(server, email, password)`, `acceptInvite(link, name, password)`, `signOut()`, `presigninAnswer(send)`; `AppInfo.mode`.
  - `events.ts`: `GensChanged.resync?: boolean`; `onProjectsChanged(cb)`, `onSessionChanged(cb: (a: AuthState) => void)`.
  - `useSession` (Zustand): `{ auth: AuthState | null; load(): Promise<void>; signIn(...): Promise<string | null>; join(...): Promise<string | null>; signOut(): Promise<void>; answer(send: boolean): Promise<void> }` (`signIn` and `join` resolve to the error sentence or null; `load` also starts listening to `session-changed`).
  - `App`: in server mode with nobody signed in it shows `<SignIn />`; otherwise the shell. When the session ends, the nav and history stores are reset and the sign-in screen returns; after a sign-in `useNav.start()` runs again.
  - `SignIn`: two forms switched by the link (Copy table); the server address is pre-filled from `auth.server`; the button is disabled while a call runs; an error is shown under the form in the danger colour and the password field is cleared after every attempt; Enter submits.
  - `PreSignIn`: a Base UI dialog shown on the project and projects pages while `auth.presignin > 0`.
  - `ProjectPage`: a `gens-changed` event with `resync` calls `useHistory.resync()`; others call `refresh(ids)` as before. `ProjectsPage`: reloads on `projects-changed`; in server mode its header shows the editor's name and a `Sign out` text button. `TopBar`: the `Offline` label with its title while `auth.mode === 'server' && !auth.online`.
- Look: one centred panel 360 px wide on the page colour, radius 20 px, fields and buttons with the existing control classes and tokens only (no new colour); 14 px text, 12 px labels, the primary button styled as Generate.

- [ ] **Step 1: Write the failing tests**

```tsx
// SignIn.test.tsx
it('signs in and clears the password', async () => {
  // type the three fields, click "Sign in" -> ipc.signIn called with ('http://127.0.0.1:8787', 'a@x.co', 'long enough pw'); the password field is empty afterwards
});
it('shows the sentence the server gave', async () => {
  ipc.signIn.mockRejectedValue('The email or the password is not right.');
  // -> that sentence is on screen (role="alert"); the button is enabled again
});
it('joins with an invite link', async () => {
  // click "Join with an invite link" -> title "Join your team"; fill the three fields -> ipc.acceptInvite('http://127.0.0.1:8787/invite/t', 'Sara', 'long enough pw')
});
// App.test.tsx
it('shows the sign-in screen in server mode and the shell in local mode', async () => { /* authState signed out + mode server -> "Server address" on screen; mode local -> the shell */ });
it('returns to the sign-in screen when the session ends', async () => { /* fire session-changed { signed_in: false } -> "Sign in" title */ });
// PreSignIn.test.tsx
it('asks once, in the singular and the plural', async () => {
  // presignin 1 -> "Send 1 request made before you signed in?"; 3 -> "Send 3 requests made before you signed in?"
  // "Keep them here" -> ipc.presigninAnswer(false); "Send" -> ipc.presigninAnswer(true); presignin 0 -> no dialog
});
// TopBar.test.tsx
it('says Offline with its explanation', () => { /* auth online false -> text "Offline", title = the Copy table's sentence; online -> absent; local mode -> absent */ });
// ProjectPage.test.tsx
it('reads the list again on a resync event and patches on a small one', async () => { /* { project_id, ids: [], resync: true } -> tileIndex called again; { ids: [5] } -> tilesFor called */ });
// ProjectsPage test
it('reloads on projects-changed and signs out', async () => { /* event -> listProjects called again; click "Sign out" -> ipc.signOut */ });
```

- [ ] **Step 2: Run and see them fail** — `npm test` in `app/`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — `npm test` and `npm run build` pass. By hand with the stack up: join with an invite link, see the empty projects page with the name and `Sign out`; `cmdkey /list` shows one entry for the app; no file under the data folder contains the word `token`; sign out and in again; stop the server → `Offline` appears within 35 s and goes when it is back.
- [ ] **Step 5: Commit** — `git commit -m "feat(ui): sign-in, join, offline label and the pre-sign-in question"`

### Task 25: Budget B8: a new video arriving among 50,000

**Files:**
- Modify: `app/src/bench/budgets.ts`, `app/src/bench/budgets.test.ts`, `app/src/bench/scenarios.ts`, `app/src/bench/Bench.tsx`, `app/src/wall/useWall.ts`, `app/src/wall/useWall.test.ts`, `app/src/lib/tileIndex.ts`, `app/src/lib/tileIndex.test.ts`, `app/src/lib/ipc.ts`, `crates/client-db/src/requests.rs`, `crates/client-db/tests/requests.rs`, `crates/app-core/src/core.rs`, `app/src-tauri/src/lib.rs`, `tools/run-bench.mjs`, `README.md`

**Interfaces:**
- Produces:
  - `Db::bench_arrive(&self, project_id: i64, now: i64) -> Result<i64, DbError>` (a new done row copying the size, length and media hashes of the project's newest done row, `created_at = now`), `Db::bench_remove(&self, ids: &[i64]) -> Result<(), DbError>`; `Core::bench_arrive` / `Core::bench_remove` and the commands `bench_arrive(projectId) -> number`, `bench_remove(ids)` (bench mode only, like `bench_tick`).
  - `BUDGETS.arriveP95Ms = 100`; `Measured` gains `arrive: number[]` (ms from the start of `useHistory.refresh([id])` to the first frame after the store changed) and `arriveAnchorMoved: boolean`; `Verdict.id` gains `'B8'`; `BUDGET_COUNT = 8` (and `BUDGETS = 8` in `tools/run-bench.mjs`).
  - Scenario `arrivals(wall, n = 20)`: with "Speed proof" open and the wall scrolled to a random offset at least two screens below the top, `n` times: note the first tile on screen and its viewport y; `bench_arrive`; `refresh([id])`; two frames; the anchor moved when that tile is no longer on screen or its y changed by more than 1 px. It runs last and ends with `bench_remove` of its rows, so the data stays at 50,000.
  - B8 passes when `arrive` p95 ≤ 100 ms, the anchor never moved and the selection is unchanged. Detail text: `arrival p95 <x> ms (max 100), <n> arrivals, anchor moved: yes|no`.
- Rules: a structural merge keeps the wall's scroll anchor (the first tile on screen keeps its viewport position when rows are added above it). If the measured p95 is above the limit, `mergeTiles` stops sorting objects: the old records are already in order, so new ones are placed by binary search and the bytes are copied in one pass.

- [ ] **Step 1: Write the failing tests**

```ts
// budgets.test.ts
it('B8 passes at 100 ms with a still anchor and fails on either', () => {
  expect(verdict('B8', { arrive: [40, 60, 100], arriveAnchorMoved: false }).pass).toBe(true);
  expect(verdict('B8', { arrive: [40, 60, 101], arriveAnchorMoved: false }).pass).toBe(false);
  expect(verdict('B8', { arrive: [40], arriveAnchorMoved: true }).pass).toBe(false);
  expect(verdict('B8', { arrive: [], arriveAnchorMoved: false }).pass).toBe(false);
  expect(evaluate(measured(), 'scheme')).toHaveLength(8);
});
// useWall.test.ts
it('keeps the first visible tile in place when a video arrives above it', () => {
  // 1,000 tiles, scrollTop so that tile X is first on screen at y0; merge one new tile at the top -> scrollTop grew so that X is still at y0 (within 1 px)
});
it('does not move when the wall is at the very top', () => { /* scrollTop 0 stays 0: the new tile appears */ });
// tileIndex.test.ts
it('a structural merge of one new record among 50,000 keeps the order and the other records byte for byte', () => {});
```
```rust
// crates/client-db/tests/requests.rs
#[test]
fn bench_arrive_copies_the_newest_finished_video_and_bench_remove_takes_it_back() { /* count +1 then back; the new row is done with the same poster hash */ }
```

- [ ] **Step 2: Run and see them fail** — `npm test` in `app/`; `cargo test -p takes-client-db --test requests`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the bench** — re-seed first (P41: delete `dev-data/takes-dev.db*`, run the seed with `--items 50000`), then `npm run bench` in `app/` → eight `PASS` lines (B1 to B8). If B8 fails, apply the single-pass merge above and run again; do not change a limit.
- [ ] **Step 5: Commit** — `git commit -m "feat(bench): budget B8, a new video arriving among 50,000"`

### Task 26: The end-to-end walk-through, screenshots and the results

**Files:**
- Create: `tools/walk3a/walk.mjs`, `tools/walk3a/lib.mjs`, `tools/walk3a/lib.test.mjs`, `docs/phase3a-results.md`, `docs/phase3a-screens/*.png`
- Modify: `README.md`, `docs/plans/ROADMAP.md` (phase 3 row: 3a done, 3b next)

**Interfaces:**
- Consumes: `tools/dev/stack.mjs`, the `takes-server` commands, `tools/walk/lib.mjs` (`cdpCall`, `evalExpr`, `waitUntil`, `waitFor`, `clickExpr`, `clickText`, `typeExpr`), `tools/walk/shot.ps1` (PrintWindow on the app's own window).
- Produces: `node tools/walk3a/walk.mjs` (from the repository root, after `npm run tauri build -- --no-bundle`): one `PASS` or `FAIL` line per step, exit 0 only when all pass. `lib.mjs`: `STEPS` (the list below as data), `inviteToken(link) -> string`, `countBy(rows, key) -> Record<string, number>`.
- The run uses its own folders (`dev-data/walk3a/a`, `dev-data/walk3a/b`, a fresh database `takes_walk3a` dropped and created at the start, fresh web view profiles, debugging ports 9223 and 9224) and stops only the PIDs it started.

Steps (each is one line of output):
1. Stack up with `--job-ms 4000` on `takes_walk3a`; an admin, a stand-in route, and invite links for editor A and editor B are made with `takes-server`.
2. App A starts with `--server http://127.0.0.1:8787 --data <root>/dev-data/walk3a/a --downloads <root>/dev-data/walk3a/a/downloads` (absolute paths): the sign-in screen shows. Screenshot `01-sign-in.png`.
3. A joins with the invite link: the projects page shows A's name and no project. `cmdkey /list` has an entry for the app; `settings.json` has exactly the keys `server` and `user`; no file under `dev-data/walk3a/a` contains the text `"token"`.
4. A makes the project "Walk 3a" and presses Generate on a text prompt: a queued tile at once, a running tile with a percentage, done within 60 s; it is selected and the preview's video element has `readyState >= 2` and its `currentTime` rises. Screenshots `02-generating.png`, `03-done.png`.
5. A prompt with `#fail`: a failed tile whose title is "A reference looks like a real person. Use a different picture and try again." Screenshot `04-refused.png`.
6. Download the finished video: one `.mp4` under `dev-data/walk3a/a/downloads`, byte for byte the file under `dev-data/server/media/original`.
7. Stop the server; press Generate: a queued tile, and `Offline` in the top bar within 35 s (screenshot `05-offline.png`); start the server: the tile runs to done and `Offline` goes.
8. Press Generate and close app A while it runs (the process ends within 3 s, `PRAGMA integrity_check` is `ok`); wait until the server shows it done; start app A again (no sign-in screen: the keychain); the video is done and plays.
9. App B starts on `dev-data/walk3a/b`, joins with B's link: no project. `takes-server project add-member` adds B to "Walk 3a": the project appears with 0 videos (screenshot `06-second-editor.png`). B generates one: B's wall has 1 tile; A's wall still has only A's; `GET /v1/admin/overview` with the admin's token lists both editors with their own counts.
10. No cost and no provider: the text of both app windows (`document.body.innerText` on both pages) and every text cell of both local databases contain none of `$`, `revana`, `kie`, `standin`, `cost`, `price`.
11. First sync at size: `takes-server dev seed-history --email <A> --project "Big" --items 50000`; app A on a fresh data folder signs in; time from sign-in to 50,000 rows in the local database, and to the first poster on screen in "Big". Reported as line S1 (a measurement, limit 120 s for the rows).
12. `npm run bench`: B1 to B8 pass (the numbers go into the results).
13. `cargo test --workspace --exclude takes-app`, `npm test`, `node --test tools/pg/*.test.mjs tools/dev/*.test.mjs tools/walk3a/*.test.mjs tools/walk/*.test.mjs tools/sample-media/*.test.mjs` all pass; `node tools/dev/stack.mjs down` leaves none of this project's processes running.

- [ ] **Step 1: Write the failing test** (`tools/walk3a/lib.test.mjs`)

```js
test('the walk has its thirteen steps in order', () => assert.deepEqual(STEPS.map((s) => s.id), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]));
test('the invite token is the last path part', () => assert.equal(inviteToken('http://127.0.0.1:8787/invite/abc_-9'), 'abc_-9'));
test('countBy', () => assert.deepEqual(countBy([{ s: 2 }, { s: 2 }, { s: 3 }], 's'), { 2: 2, 3: 1 }));
```

- [ ] **Step 2: Run it and see it fail** — `node --test tools/walk3a/*.test.mjs`.
- [ ] **Step 3: Write `lib.mjs` and `walk.mjs`.**
- [ ] **Step 4: Run the walk** — `node tools/walk3a/walk.mjs` until every step passes. A failing step is a bug in an earlier task: fix it there with a test, never by loosening the step. Look at each screenshot: it shows only the app window, and none is black.
- [ ] **Step 5: Write `docs/phase3a-results.md`** in the shape of `docs/phase2-results.md`: what was built; the walk-through lines; the bench table with B1 to B8 beside phase 2's numbers; line S1; the screenshots table; "What failed or could not be checked" (at least: the deployment files were not run; no real provider was called; the keychain entry was checked by its presence only; anything the walk could not do); "Still open" (the items for 3b: real Revana and Kie adapters, ledger, budgets, price tables, routing by config; the owner's open questions with the defaults this plan used; the phase 1 and 2 items still open). Every claim in it comes from a command that was run.
- [ ] **Step 6: Commit** — `git add tools/walk3a docs README.md` ; `git commit -m "docs: phase 3a results, walk-through and screenshots"`
