# Phase 3a results: team server, sign-in and sync

Checked on 2026-11-12 on the development computer (Windows 10 Pro, 16 threads, 15.2 GB, app window 1600x900, Edge web view). Everything ran on this computer: Postgres 17 from `tools/pg`, `takes-server` on `127.0.0.1:8787` and the provider stand-in on `127.0.0.1:8788`. No real provider was called.

## What was built

- **Team server** (`crates/server`, Rust axum + Postgres):
  - Accounts with invite links and passwords; roles editor, manager and admin, checked on every route. Sessions, an append-only audit log, and one manager-only route, `GET /v1/admin/overview`.
  - Projects with several members. An editor sees only their own videos, also in a shared project.
  - References, kept once per file on the server.
  - The job queue: a Postgres table with `FOR UPDATE SKIP LOCKED`, 8 workers, leases and timeouts. The provider task id is saved as soon as it is known, and running jobs resume after a crash.
  - ffmpeg processing: WebP poster, 360p preview and H.264 proxy, all `+faststart` with a keyframe every second, plus ThumbHash. Originals are kept on the server.
  - `GET /v1/changes` and an SSE stream, `GET /v1/stream`, fed by Postgres `LISTEN takes_changes`.
  - Media fetched with the session token.
  - Provider keys sealed with the master key and never returned.
- **Server commands:** `serve`, `migrate`, `admin create`, `invite`, `project add-member`, `provider add`, `price set` and `route set`, plus `dev seed-history` (development only).
- **Development stack and VPS files:**
  - `tools/dev/stack.mjs up|down|status [--job-ms] [--database]` runs the stack on this computer.
  - `deploy/` holds Docker Compose, Caddy and a Dockerfile for a VPS. These files were written but never run.
- **Provider stand-in** (`crates/standin`): a fake provider API and file host that returns the sample clips. A `#fail` prompt is refused as a real person.
- **The app against the server:**
  - A sign-in screen and a join screen.
  - The session token is kept in Windows Credential Manager, never in a file. Each account gets its own local database and media store under `accounts/<host>_<user id>/`.
  - An outbox sends requests with an idempotency key. A pull loop applies `changes`, and one live stream wakes it.
  - Posters are fetched in the background, open project first. Previews, proxies and references are fetched on first use, into a 20 GB cache.
  - Download fetches the original through the server.
  - An `Offline` label shows in the top bar, and a question appears about requests made before sign-in.
  - The web view makes no network request: all server traffic goes through the app's Rust core.
- **Bench:** budget B8 was added. A new video arriving among 50,000 must show within 100 ms, and the first tile on screen must not move.

## Walk-through

`node tools/walk3a/walk.mjs` was run from the repository root on the release build (`npm run tauri build -- --no-bundle`). It printed `ALL PASS`: all 13 lines passed. That run is the source of every number in this section. Passwords were generated inside the run. They were never printed and never put on a command line. The admin password reached `takes-server` through `TAKES_ADMIN_PASSWORD` in the child's environment.

1. **PASS: stack and accounts.**
   - The database `takes_walk3a` was dropped and made again, then `stack.mjs up --job-ms 4000 --database takes_walk3a` ran.
   - The stack added the stand-in account, its price and the route for `seedance-2.5` with `takes-server provider add`, `price set` and `route set`. `GET /v1/models` offers that model.
   - An admin was made with `takes-server admin create` and signed in. Two invite links were made with `takes-server invite`.
2. **PASS: app A shows the sign-in screen.**
   - Started with `--server http://127.0.0.1:8787 --data dev-data/walk3a/a --downloads dev-data/walk3a/a/downloads` (absolute paths), a fresh web view profile and port 9223.
   - The sign-in screen showed with the server address filled in (`01-sign-in.png`).
3. **PASS: A joins.**
   - A joined with the invite link. The projects page shows "Editor A" and "No projects yet.".
   - `cmdkey /list` has the app's entry (target `<server>|<user id>.Takes`).
   - `settings.json` has exactly the keys `server` and `user`.
   - The token check (ruling C23):
     - The 43-character token was read from Credential Manager into the walk's memory.
     - It is in none of the 4 files of `settings.json` and `accounts/**`, searched as UTF-8 and as UTF-16.
     - The text `"token"` with its quotes is in none of them either.
     - The bare word "token" is only in the account database's `takes.db-wal`, as the FTS5 option `tokenize=` of the schema (`crates/client-db/migrations/0001_init.sql`). That is not a token.
4. **PASS: a video is made and plays.**
   - A made the project "Walk 3a" and pressed Generate on a text prompt.
   - The queued tile showed 61 ms after the press, then running at 1 % (`02-generating.png`). It was done 7.7 s after the press.
   - The finished video is selected. Its preview video has `readyState` 4, and `currentTime` went from 0.02 to 1.47 s in 1.5 s (`03-done.png`).
5. **PASS: a refused prompt.**
   - A `#fail` prompt failed after 3.5 s.
   - The tile says "Refused", and its title is "A reference looks like a real person. Use a different picture and try again." (`04-refused.png`).
6. **PASS: Download.**
   - Exactly one file landed under `dev-data/walk3a/a/downloads`: `Takes/Walk 3a/2026-11-12_1339_1.mp4`, 1,963,329 bytes.
   - It is byte for byte the server's `dev-data/server/media/original/<2 hex>/<server id>.mp4`.
7. **PASS: offline and back.**
   - The server was stopped by its recorded PID, then Generate was pressed. The tile stayed queued.
   - `Offline` showed, with its title, 2.1 s after the stop (`05-offline.png`).
   - The server was started again with the same environment (its PID written to `dev-data/stack/pids.json`). The tile was done 8.8 s later, and `Offline` went away.
8. **PASS: closing the app while a video runs.**
   - Generate was pressed, and the window was closed while the tile was running (locally state 1, already sent).
   - The process ended in 0.3 s (limit 3 s). `PRAGMA integrity_check` on its database is `ok`.
   - The server finished the video with no app open.
   - App A was started again with a fresh web view profile. No sign-in screen showed: the session comes from Credential Manager. The video is done and plays (`currentTime` 0.01 to 1.51 s).
9. **PASS: a second editor.**
   - App B started on `dev-data/walk3a/b` (port 9224) and joined with B's link. B has no project.
   - After `takes-server project add-member`, "Walk 3a" appeared for B 0.1 s later, with "No videos yet" (`06-second-editor.png`). The server pushes this change through `LISTEN`.
   - B made one video:
     - B's wall shows 1 tile.
     - A's wall still shows exactly A's 4 videos, with the same ids as A's local rows. B's video is not in A's database.
   - `GET /v1/admin/overview` with the admin's token gives A done 3, failed 1 and B done 1, failed 0. Without a token it answers 401.
10. **PASS: no cost or provider word.**
    - The words checked were `$`, `revana`, `kie`, `standin`, `cost` and `price`, matched case-insensitively.
    - None appears in `document.body.innerText` of either window.
    - None appears in the 234 text cells of the 24 tables (`sqlite_master` included) of both local databases.
    - No match appeared even as part of a longer word (for example "kie" in "cookie"), so no word-boundary decision was needed.
    - After this run, `cost` and `price` were made strict: any match, even inside a longer word, fails the line (`tools/walk3a/lib.mjs`, `STRICT_WORDS`). The run above had no such match, so it passes under that rule too; the walk was not run again for it.
11. **PASS: first sync at size (line S1, below).**
12. **PASS: `npm run bench`, twice.** The first run is the warm-up and the second is judged; all eight budgets passed in both. The numbers are below.
13. **PASS: tests and shutdown.**
    - `stack.mjs down` stopped the server, the stand-in and Postgres. After it, no `takes-server.exe`, `takes-standin.exe`, `takes-app.exe` or project `postgres.exe` was running.
    - Postgres was then started alone for the tests:
      - `cargo test --workspace --exclude takes-app`: 361 passed, 0 failed, 1 ignored (the existing `index_of_50_000_under_150_ms`), no warnings.
      - `npm test`: 271 passed.
      - `node --test tools/pg/*.test.mjs tools/dev/*.test.mjs tools/walk3a/*.test.mjs tools/walk/*.test.mjs tools/sample-media/*.test.mjs`: 29 passed, 0 failed.
    - `takes_walk3a` was dropped and Postgres stopped. At the end none of this project's processes was running.

After step 11 the run cleaned up:
- Each app signed out, which removes its Credential Manager entry (ruling Q5), and was closed by its own handle.
- `cmdkey /list` then showed no entry for `http://127.0.0.1:8787`.
- `dev-data/walk3a` was removed.

`takes_dev` was never touched.

The phase 2 walk-through (`node tools/walk/walk.mjs`) was also run once after the Q37 change. It seeded a fresh `dev-data/walk` (597 videos) and wrote its screenshots to `dev-data/walk/screens/`. All ten lines passed, including "a refused prompt fails", and `docs/phase2-screens/` was unchanged.

## Line S1: first sync at size

`takes-server dev seed-history --email <A> --project "Big" --items 50000` printed "50000 generations added to Big for <A>". Then app A started on a fresh data folder (`dev-data/walk3a/a-big`) and signed in with the email and password:

| Measure | Time after pressing Sign in | Limit |
|---|---|---|
| 50,000 rows of "Big" in the local database | 8.3 s | 120 s |
| First poster on screen in "Big" | 8.6 s | none (a measurement) |

The local database then held 50,004 rows: 50,003 done and 1 failed.

## Speed proofs (bench)

These are run 12 of the walk.

- The warm-up was `bench/results/2026-11-12_13-42-46.json`. All eight budgets passed on both transports.
- The judged run was `bench/results/2026-11-12_13-45-05.json`, with picked transport `scheme`. All eight budgets passed on both transports.
- The data was the development database: 50,000 videos in "Speed proof".

| Budget | What it checks | Phase 3a (judged run) | Limit | Result | Phase 2 (`2026-11-12_04-41-04.json`) |
|---|---|---|---|---|---|
| B1 | Scrolling fast: frame time | p95 6.1 ms, 0.00 % over 50 ms (1651 frames) | p95 20 ms, under 1 % | PASS | p95 6.2 ms, 0.06 % |
| B2 | Jumping far: tiles without a picture, poster time | 0 tiles, posters p95 20.7 ms (40 jumps) | 0 tiles, p95 300 ms | PASS | 0 tiles, 21.3 ms |
| B3 | Opening the project: index and layout | index 85.8 ms, layout 7.4 ms | 150 ms, 50 ms | PASS | 71.7 ms, 7.8 ms |
| B4 | Opening a video, scheme / loopback | p95 42.1 / 30.0 ms (36 opens) | 200 ms | PASS | 42.3 / 39.4 ms |
| B5 | Seeking, scheme / loopback | p95 60.9 / 72.7 ms (120 seeks) | 150 ms | PASS | 72.3 / 72.7 ms |
| B6 | Hover preview, scheme / loopback | p95 17.7 / 23.7 ms (60 hovers), at most 2 videos | p95 250 ms, at most 4 | PASS | 23.4 / 23.8 ms |
| B7 | Fifty running videos moving on ten times a second | frame p95 6.2 ms, 0.00 % over 50 ms (987 frames), 50 tiles per tick, no remount, no scroll | p95 20 ms, under 1 % | PASS | 6.2 ms, 0.00 % |
| B8 | A new video arriving among 50,000 | arrival p95 16.5 ms (20 arrivals), anchor did not move | p95 100 ms, no move | PASS | new in 3a (Task 25: 16.6 to 20.5 ms) |

Warm-up run, scheme: B1 6.2 ms, B2 21.5 ms, B3 78.8 / 7.5 ms, B4 42.4 ms, B5 78.8 ms, B6 17.7 ms, B7 6.1 ms, B8 16.6 ms.

An earlier run of the same walk also ran the bench twice: `2026-11-12_13-35-51.json` (warm-up) and `2026-11-12_13-38-11.json`. Both passed all eight budgets. That run's step 13 failed for a reason in the walk itself, which is described below.

**The bench needs one warm-up run** (ruling Q37). The first run after a build, a re-seed or a restart reads the history cold. Its B3, a single first-index sample, is not a fair measure and is not counted, as in phases 1 and 2.

`bench/results/2026-11-12_12-14-38.json` records exactly such a cold run, with these results:
- B3 FAIL, index 428.2 ms.
- Every other budget passed.

It was made by Task 23 straight after the release build, the phase 2 walk-through and a re-seed. The next two runs on the same build, `12-16-05` and `12-17-37`, passed B3 at 80.6 and 78.4 ms. The FAIL record is kept as the evidence of a cold first run. It is not a regression.

## Screenshots

All six are of the app window only, made with PrintWindow (`tools/walk/shot.ps1`). None needed the page-capture fallback, and none is black. The screen was never copied. They show only the test names ("Editor A", "Editor B", "Walk 3a") and the local server address, no secret and no personal data. The video is a synthetic colour-bar clip.

| File | What it shows |
|---|---|
| `docs/phase3a-screens/01-sign-in.png` | Sign-in screen, server address filled in |
| `docs/phase3a-screens/02-generating.png` | The first request running at 1 % |
| `docs/phase3a-screens/03-done.png` | The finished video selected and playing |
| `docs/phase3a-screens/04-refused.png` | The refused `#fail` request with its sentence |
| `docs/phase3a-screens/05-offline.png` | Server stopped: `Offline` in the top bar, the new request queued |
| `docs/phase3a-screens/06-second-editor.png` | Editor B's projects page: "Walk 3a" with no videos |

## Fixes made during the walk-through

| File | Cause | Proving test |
|---|---|---|
| `crates/app-core/src/sync.rs` (`rows_events`, Tasks 20/21) | **Step 11 found this.** 50,000 seeded videos share one poster, so its arrival lit 50,000 rows and sent one change event naming all 50,000 ids. The page then called `tiles_for` with 50,000 ids, which is over SQLite's limit of 32,766 variables. The call failed, so the open wall never showed a poster: the database had all 50,000 posters and the store had the file, but the page showed 0 `<img>`. Now a project with more than `RESYNC_OVER` (200) ids in one event gets "read the list again", the same rule a synced page already used. | `crates/app-core/tests/fetch.rs::a_poster_shared_by_many_videos_asks_the_page_to_read_the_list_again`. It failed first: the event named 201 ids with `resync: false`. It now passes: the big project gets a resync, and the small one is still patched by id. The walk's S1 line then passed with the first poster at 8.6 s. |
| `tools/walk/walk.mjs`, `tools/walk/lib.mjs` (phase 2 walk, ruling Q37) | The walk reused a grown `dev-data/walk`, so "a refused prompt fails" could fail on old data. It also overwrote the committed `docs/phase2-screens/*.png`. It now removes and seeds `dev-data/walk` on every run and writes its screenshots to `dev-data/walk/screens/`. | `tools/walk/lib.test.mjs` "Q37: the walk keeps its data and screenshots under dev-data/walk and never writes docs/phase2-screens". It failed first because `walkPaths` did not exist. The phase 2 walk then ran ALL PASS on a fresh seed. |

The walk-through itself was also fixed during this task. In its first full run, step 13 failed while the bench and all app steps passed: `cargo test` could not rebuild `takes-server.exe` because the stack's own copy of it was still running (Windows locks a running file). The step now takes the stack down first, then runs the tests on Postgres alone. Nothing in the step was loosened.

## What failed or could not be checked

- **Deployment files:** the deployment files in `deploy/` (Dockerfile, Compose, Caddy) were not run. Docker is not installed on the development computer.
- **Real providers:** no real provider was called. Every video came from the stand-in, which returns the synthetic sample clips. The real-person refusal is the stand-in's `#fail`, not a provider's answer.
- **Keychain entry:**
  - The keychain entry was checked by its presence (`cmdkey /list`) and by reading its secret into the walk's memory for the token-on-disk check.
  - The entry's protection by Windows was not examined.
  - That Credential Manager is what restores the session was shown only indirectly, by the restart in step 8 (fresh web view profile, no sign-in screen).
- **Data-folder scan:** the no-token-on-disk check covers `settings.json` and `accounts/**`, as ruling C23 says. The web view profiles live outside the data folder and were not scanned.
- **Role check:** the manager role check was exercised with the admin's token and with no token (401). An editor's token was not tried against `GET /v1/admin/overview` in the walk, because the editors' tokens stay in Credential Manager. The server's own tests cover the 403.
- **Graceful stop:** the server was stopped with `taskkill /F` on its recorded PID, both in step 7 and at `stack.mjs down`. A graceful Ctrl+C was not exercised.
- **Throughput:** one server and two laptops were used. Team size (30 editors, about 2,000 videos a day) was not load-tested.
- **Bench machine:** the bench ran in local mode on the development computer, not on an editor's laptop.

## Still open

**For phase 3b:**
- Real Revana and Kie adapters, pinned against their live documentation. That includes the endpoints the stand-in assumes: `POST /v1/quotes`, `GET /v1/balance`, Kie's upload field `data.downloadUrl` and Kie's state words.
- The spend ledger (`// 3b: hold`, `// 3b: settle`, `// 3b: release` are marked in the code).
- Budgets and caps.
- Price tables.
- Routing and fallback by server configuration.
- Balance checks.
- Cancel.

**Owner questions, with the defaults this plan used:**

| Question | Default used in 3a |
|---|---|
| Kie and Revana API keys, and 1 to 3 avatar images for the phase 0 face test | Not given yet. 3a ran on the stand-in, and the face test decides the first provider. |
| Google Drive account type | Not needed in 3a: originals stay on the server (Drive is phase 4). |
| Where the server runs | On this computer (`127.0.0.1`) for development. VPS files are written but untested. |
| Team logins | Invite link plus password; roles editor, manager and admin. Accounts, invites and project members are made with `takes-server` commands (no screens). Designed for up to 30 editors. |

**Phase 1 and 2 items still open:**
- Drop a real file from Explorer onto the composer's references card and onto the End slot, by hand.
- Install the NSIS installer and see "No projects yet.".
- Hover a tile by hand with a real mouse in the installed app.
- Run the bench on an editor's laptop: `takes-app.exe --bench --db dev-data\takes-dev.db --media dev-data\store`, then copy the report back to `bench/results/`.

## After the final review

A review of the whole branch asked for three fixes before the merge, all made with tests in one fix wave (`fix-wave` commits dcbb4bd..84d2233):
- A short network problem while the server downloads a finished video no longer fails it; it is retried with back-off.
- The poster backfill has an index (`generations_remote_poster`): 64 poster updates on a 50,000-row history went from 597 ms to 6 ms.
- After sign-out, an answer still on its way can no longer put the previous editor's rows into the next editor's view.

Eight smaller hardening fixes went in with them (outbox gives up after 8 tries with a sentence, `no_route` keeps the request, invites checked before the password is hashed, one lock order for project changes, plain `http` provider addresses refused outside development, unknown reference types skipped, a sign-in state race, strict cost/price words in the walk). After the wave: 377 Rust tests, 276 front-end tests and 30 tool tests pass; the bench run `bench/results/2026-11-12_14-31-56.json` passes B1 to B8. The walk-through was not run again after the wave.

To do before phase 3b calls a real provider (from the review): give each phase of a job its own retry budget (reset `attempt` when a job is submitted and when it succeeds), limit which hosts provider-returned addresses may point at and cap download size, space out outbox retries, a per-address sign-in limit behind a trusted proxy. The full list is in `docs/plans/2026-11-12-phase3a-rulings.md`.
