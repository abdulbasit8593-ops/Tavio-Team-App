# Phase 3b results: real providers, spend ledger and routing

Checked on 2026-11-13 on the development computer (Windows 10 Pro, 16 threads, 15.2 GB, app window 1616x939 with its frame, Edge web view). Everything ran on this computer: Postgres 17.9 from `tools/pg`, `takes-server` on `127.0.0.1:8787` and the provider stand-in on `127.0.0.1:8788`, which answers in both provider shapes (Revana and Kie). No real provider was called, and nothing was sent to Google.

## What was built

- **Two provider adapters** behind the `Provider` trait (`crates/providers`):
  - Revana, pinned to its OpenAPI names: `POST /v1/generations` with the hold as `max_cost_usd` and the generation id as `Idempotency-Key`, the quote and balance routes, uploads as a ticket and a `PUT`, results through the redirecting content route.
  - Kie: HTTP 200 with the body's `code`, no idempotency key, a one-call multipart upload, credits turned into USD with the account's `usd_per_credit`, and the last frame when it is asked for.
  - Safe addresses: a provider may only send the server to `https` on public hosts, checked after DNS and after each redirect; `download_hosts` narrows this to named hosts. Downloads stop at 1 GiB for a video and 50 MiB for a last frame, after at most 3 redirects. Loopback over `http` is allowed only with `TAKES_DEV=1` (the stand-in).
- **The spend ledger** (`usage_ledger`, append-only, written in the same transaction as the state change it belongs to):
  - a `hold` at submit: the list price per resolution x billed seconds x the account's `hold_margin`;
  - then `release` + `settle` at the provider's real charge (Revana's `cost_usd`; Kie's `creditsConsumed` x `usd_per_credit`; the hold, marked estimated, when a provider reports none);
  - or a `release` alone on a failure, a cancel or a move to another provider.
  - Prices are per resolution, with input-video rates (`price set`).
- **Limits** per person and for the team, per day and per month in `TAKES_BUDGET_TZ`, checked in the submit transaction under one ledger lock (`budget set | clear | list`). A refusal is HTTP 402 with one sentence and no figure.
- **Routing and fallback** (`route set | add | disable | list`): a request moves to the next account only after busy answers (`TAKES_FALLBACK_AFTER`, default 3) or a provider-reported busy failure, within 2x the first hold and every limit. It never moves after a time-out, a network error or a create that may have reached the provider, and never with a provider-only option set.
- **Provider accounts** (`provider add --option | set | rotate-key | disable | enable | list | balance`):
  - Keys are sealed with the master key; only their last four characters are shown. A rotated key is used without a restart.
  - A refused key, no credit or a switched-off account makes a job wait (tried again every 60 s, up to `TAKES_OPS_WAIT_HOURS`) and writes the account's `last_fault`.
  - References are reused per provider account until shortly before they expire. A create answered 409 is never sent again under a new key.
- **The manager's overview** gains spend per person and for the team, the limits, who is switched off, and each account's health (`in_flight`, `last_fault`, and the hourly balance check's drift).
- **Switching a person off and on** (`user disable | enable`): their sessions and agent tokens end, their requests that were never sent are cancelled with the holds released, and their open streams end. Nothing is deleted.
- **The sign-in limit per network address**: 30 wrong tries in 15 minutes lock the address for 15 minutes. `X-Forwarded-For` counts only when it comes from `TAKES_TRUSTED_PROXIES`.
- **Two items moved in from phase 6:** the editor's Cancel (`POST /v1/generations/{id}/cancel` and a Cancel button on a queued video's preview), and the hourly check of each account's balance against the ledger.
- **The app:**
  - The model list is fetched on connect, after Offline or Server trouble, after a `no_route` refusal and every 10 minutes.
  - Outbox tries are spaced out.
  - The top bar says `Server trouble` when the server answers but fails, and `Offline` only when it does not answer.
  - Download writes `<name>_last.jpg` beside the video when the request asked for the last frame.
  - "Save the last frame" shows under More only when the first routed provider has it.
- **`takes-live`**: the gated first calls to the real providers. It needs `--yes` and the owner's key file, and it was never run here.
- **The stand-in** (`crates/standin`) answers in both shapes on one address and is steered by tags in the prompt: `#busy`, `#down-revana`, `#down-kie`, `#nocredit`, `#late-busy`, `#timeout`, `#slow` and the phase 3a tags. In the Kie shape it also reports credits and returns a last frame.

Phase 3b was built in fast mode (compile-only, no tests) on 2026-11-13. The tests of its parts were written afterwards in five areas and merged into main before this walk-through (`docs/plans/2026-11-13-fast-mode-tests.md`). The Drive archive (phase 4) is left out of this walk-through: its tests run against a fake Google.

## Walk-through

`node tools/walk3b/walk.mjs` was run from the repository root on the release build (`npm run tauri build -- --no-bundle`, rebuilt after the fixes below). It printed `ALL PASS`: all 15 lines passed. They are the plan's 14 steps (Task 24) plus the Cancel step of the fast-mode plan (Step W), numbered 10 here, so the plan's steps 10 to 14 are 11 to 15.

That run (`run 3`) is the source of every number in this section. Passwords and the wrong provider key were generated inside the run. They were never printed and never put on a command line. They reached `takes-server` through `TAKES_ADMIN_PASSWORD` and `TAKES_PROVIDER_KEY` in the child's environment.

The walk's server ran with two settings. Both were passed to `stack.mjs up` and to the restart in step 8:
- `TAKES_JOB_TIMEOUT_SECS=20`: the plan's "job time-out set to 20 s for the walk". The setting is new; see the fixes below.
- `TAKES_FALLBACK_AFTER=2`: see step 5.

1. **PASS: the stack with two providers.**
   - The database `takes_walk3b` was dropped and made again, and `dev-data/walk3b` was removed and made again. Then `stack.mjs up --job-ms 4000 --database takes_walk3b` ran.
   - The stack added both stand-in accounts with `takes-server provider add`, `price set`, `route set` and `route add`. `takes-server route list --model seedance-2.5` printed `1 standin revana on` then `2 standin-kie kie on`.
   - With the Revana shape first, `GET /v1/models` offers `seedance-2.5` with caps `[]`.
   - An admin was made with `takes-server admin create` and signed in over HTTP. Two invite links were made with `takes-server invite`.
2. **PASS: a video and its money.**
   - App A (its own data folder under `dev-data/walk3b`, port 9223) joined with A's link and made the project "Walk 3b". The walk set Duration to 5s with its cell (ruling C17); Quality was 480p.
   - Generate: done 7.4 s after the press, selected, and playing (`readyState` 4, `currentTime` 0.02 to 1.47 s) (`01-done.png`).
   - Server: state 2 on the account `standin` (provider `revana`), asked for 5 s at 480p.
   - Ledger: hold 0.45 (revana), release 0.45 (`settled`), settle 0.45.
3. **PASS: the person limit.**
   - App B (port 9224) joined with B's link and was put in "Walk 3b" with `takes-server project add-member`.
   - `budget set --scope user --email <A> --period day --usd 1.00` printed "limit per day for <A> set".
   - A's next video was done. The overview then said A had spent 0.90 today and held 0.00, with a day limit of 1.00.
   - A's next request failed. Its tile was selected and the preview said "You have reached your limit for today. Ask your manager." (`02-over-limit.png`). The local row is failed with `error_code` `rejected`, that sentence, and no server id. The server has no row for it, and the ledger had 6 rows before and after it.
   - B could still generate: done, with hold 0.45, release, settle 0.45.
   - `budget clear` printed "limit per day for <A> cleared".
4. **PASS: the team limit.**
   - The team had spent 1.35 today. `budget set --scope team --period day --usd 1.85` (spent + 0.50) printed "team limit per day set".
   - B's next video was done: the team had then spent 1.80 against the limit of 1.85.
   - A's next request was refused. The preview said "Your team has reached its limit for today. Ask your manager.", and the local row carries that sentence. No server row and no ledger row exist for it.
   - `budget clear` printed "team limit per day cleared".
5. **PASS: fallback, and a time-out that is never sent elsewhere.**
   - `#busy`: done 8.8 s after the press. The row's provider is `kie` (account `standin-kie`).
   - Its ledger: hold revana 0.45, release revana 0.45 (`rerouted`), hold kie 0.70, release kie 0.70 (`settled`), settle kie 0.45. The settle is 90 credits x 0.005, not the hold. The audit log has one `rerouted` row for it.
   - `#timeout`: it failed "Timed out" 22.0 s after the press. The tile's title is "The video took too long and was stopped. Try again.". On the server it is state 3 `timeout` on `standin` (revana).
   - The timed-out request's ledger has only hold revana 0.45 and release (`failed`), and no `rerouted` row.
   - The stand-in's Kie shape had made one task (`task_000001` to `task_000308` were read): the `#busy` video's `task_000007`, and none with the `#timeout` prompt.
6. **PASS: the Kie shape first, and the last frame.**
   - `route set --model seedance-2.5 --account standin-kie` printed "seedance-2.5 now goes to standin-kie". The server's caps became `[return_last_frame, web_search]`.
   - App A was closed (it ended in 0.3 s) and started again. That is one model-list fetch, and no sign-in was asked. "Save the last frame" was under More, and the walk switched it on.
   - The video was done 7.4 s after the press, on `kie`. The server keeps its last frame (`outputs` kind `last_frame`).
   - Download wrote `Takes/Walk 3b/2026-11-13_1226_7.mp4` (1,963,329 bytes, byte for byte the server original) and `2026-11-13_1226_7_last.jpg` (36,227 bytes, a JPEG) (`03-last-frame.png`).
   - The switch was turned off again. `route set ... --account standin` put the Revana shape first again.
7. **PASS: a key goes bad and is fixed.**
   - `provider rotate-key --label standin` was run with a generated wrong key. A's next video stayed queued: state 0 on the server, "Queued" on the tile.
   - The overview's account showed `last_fault: "key refused"` 0.5 s after the press.
   - `rotate-key` with the right key: the video was done 64.7 s later, with no restart (the same server PID). The retry comes after 60 s.
   - `last_fault` became null, and the key shows as `…-key`. Ledger: hold, release, settle 0.45.
8. **PASS: server trouble is not Offline.**
   - `pg.mjs stop` with the server up: `Server trouble` (with its title) showed 38.2 s later (`04-server-trouble.png`).
   - `Offline` never showed while Postgres was stopped, before the label or in the 5 s watched after it. The server process stayed up, and its health route answered.
   - `pg.mjs start`: the label went 0.2 s later.
   - The server was stopped by its recorded PID: `Offline` (with its title) showed at once. It was started again with the same environment, and `Offline` went 1.0 s later.
9. **PASS: a person is switched off.**
   - `provider set --label standin --max-in-flight 1` was set (it was 50; ruling C9), and A's `#slow` video was running. B's request stayed queued on the server with a hold of 0.45.
   - `user disable --email <B>` printed "<B> switched off: 1 sessions ended, 1 requests cancelled".
   - B's app showed the sign-in screen 0.2 s later (`05-switched-off.png`).
   - B's request: state 4 `cancelled`, no hold left. Ledger: hold 0.45, release 0.45 (`cancelled`).
   - `user enable` printed "<B> switched on". B signed in again in the app and sees 3 tiles, the server's 3 videos of B: 2 done and the cancelled one "Cancelled".
10. **PASS: Cancel (fast-mode plan, Step W).**
    - Once the account's one place was free, a new `#slow` video of A was running. A's next request then stayed queued on the server with a hold of 0.45. It was selected, and the preview said "Queued" with a Cancel button.
    - Cancel was pressed: 0.1 s later the tile said "Cancelled", with the title "This video was cancelled.".
    - Server: state 4, no hold left. Ledger: hold 0.45, release 0.45 (`cancelled`). The audit log has one `generation_cancelled` row for it (`06-cancelled.png`).
    - The account's `--max-in-flight` was set back to 50.
11. **PASS: the overview.**
    - Nothing was queued or being made.
    - With the admin's token: A has spent 2.25 today, equal to A's 5 settle rows of 0.45 each. B has spent 0.90, equal to B's 2 rows. The team's 3.15 is A + B. No hold was open.
    - A third editor joined over HTTP (`POST /v1/invites/accept`); the overview answered 403 `forbidden` to that token, and 401 without a token.
12. **PASS: no cost, price or provider word.**
    - The words checked were `$`, `revana`, `kie`, `standin`, `cost` and `price`, with phase 3a's lists and its strict rule for `cost` and `price`.
    - None appears in the text of either window, or in the 315 text cells of the 24 tables (`sqlite_master` included) of both local databases. No match appeared even inside a longer word.
13. **PASS: the sign-in limit.**
    - 31 wrong sign-ins over HTTP from 127.0.0.1, with 31 different emails, answered 401 for tries 1 to 29 and 429 for tries 30 and 31.
    - The address's row had 30 failures and was locked for 15 more minutes. A right sign-in from it answered 429 too.
    - The walk removed the row with SQL. A right sign-in then answered 200.
14. **PASS: `npm run bench`, twice.** The first run is the warm-up and the second is judged. The judged run passed all eight budgets on both transports. The numbers are below.
15. **PASS: tests and shutdown.**
    - The stack's server and stand-in were stopped by their recorded PIDs. After that no `takes-server.exe`, `takes-standin.exe` or `takes-app.exe` was running. Postgres stayed up for the tests and afterwards.
    - `cargo test --workspace --exclude takes-app`: 661 passed, 0 failed, 1 ignored (the existing `index_of_50_000_under_150_ms`), no warnings.
    - `npm test`: 295 passed.
    - `node --test tools/pg/*.test.mjs tools/dev/*.test.mjs tools/walk/*.test.mjs tools/walk3a/*.test.mjs tools/walk3b/*.test.mjs tools/sample-media/*.test.mjs tools/release/*.test.mjs`: 68 passed, 0 failed. 8 of them are `tools/walk3b/lib.test.mjs`, including `ledgerOf`'s test.
    - `takes_walk3b` was dropped. At the end Postgres was running on `127.0.0.1:54329`, and no other process of this project was running.

After step 13 the run cleaned up:
- Each app signed out, which removes its Credential Manager entry (ruling Q5), and was closed by its own handle.
- `cmdkey /list` then showed no entry for `http://127.0.0.1:8787`, and step 15 checked that again at the end.
- `dev-data/walk3b` was removed.

`takes_dev` was never touched.

## Speed proofs (bench)

These are step 14 of the walk.

- The warm-up was `bench/results/2026-11-13_12-31-29.json`, with picked transport `loopback`. B3 failed cold (index 507.9 ms); every other budget passed.
- The judged run was `bench/results/2026-11-13_12-33-55.json`, with picked transport `scheme`. All eight budgets passed on both transports.
- The data was the development database: 50,000 videos in "Speed proof".

| Budget | What it checks | Phase 3b (judged run) | Limit | Result | Phase 3a (`2026-11-12_13-45-05.json`) |
|---|---|---|---|---|---|
| B1 | Scrolling fast: frame time | p95 6.2 ms, 0.00 % over 50 ms (1650 frames) | p95 20 ms, under 1 % | PASS | p95 6.1 ms, 0.00 % |
| B2 | Jumping far: tiles without a picture, poster time | 0 tiles, posters p95 21.1 ms (40 jumps) | 0 tiles, p95 300 ms | PASS | 0 tiles, 20.7 ms |
| B3 | Opening the project: index and layout | index 90.6 ms, layout 7.8 ms | 150 ms, 50 ms | PASS | 85.8 ms, 7.4 ms |
| B4 | Opening a video, scheme / loopback | p95 36.4 / 28.7 ms (36 opens) | 200 ms | PASS | 42.1 / 30.0 ms |
| B5 | Seeking, scheme / loopback | p95 72.9 / 72.5 ms (120 seeks) | 150 ms | PASS | 60.9 / 72.7 ms |
| B6 | Hover preview, scheme / loopback | p95 17.8 / 23.6 ms (60 hovers), at most 2 videos | p95 250 ms, at most 4 | PASS | 17.7 / 23.7 ms |
| B7 | Fifty running videos moving on ten times a second | frame p95 6.2 ms, 0.00 % over 50 ms (986 frames), 50 tiles per tick, no remount, no scroll | p95 20 ms, under 1 % | PASS | 6.2 ms, 0.00 % |
| B8 | A new video arriving among 50,000 | arrival p95 18.2 ms (20 arrivals), anchor did not move | p95 100 ms, no move | PASS | 16.5 ms |

Warm-up run, loopback: B1 6.2 ms, B2 20.9 ms, B3 507.9 / 7.5 ms (FAIL, cold), B4 30.3 ms, B5 72.7 ms, B6 23.6 ms, B7 6.2 ms, B8 16.6 ms.

**The bench needs one warm-up run** (ruling Q37). The first run after a build reads the history cold. Its B3, a single first-index sample, is not a fair measure and is not counted, as in phases 1 to 3a. The phase 3a walk-through's bench on this build's first version (below) shows the same: warm-up `2026-11-13_11-41-30.json` failed B3 cold (468.7 ms), and the judged `2026-11-13_11-43-56.json` passed all eight (B3 77.3 ms).

## Screenshots

All six are of the app window only, made with PrintWindow (`tools/walk/shot.ps1`). None needed the page-capture fallback, and none is black. The screen was never copied. They show only the test names ("Editor A", "Editor B", "Walk 3b") and the local server address, no secret and no personal data. The video is a synthetic colour-bar clip.

| File | What it shows |
|---|---|
| `docs/phase3b-screens/01-done.png` | Step 2: the first 5 s 480p video selected and playing |
| `docs/phase3b-screens/02-over-limit.png` | Step 3: the request over A's day limit, failed and selected; the preview says "You have reached your limit for today. Ask your manager." |
| `docs/phase3b-screens/03-last-frame.png` | Step 6: the video made on the Kie shape with "Save the last frame", downloaded |
| `docs/phase3b-screens/04-server-trouble.png` | Step 8: Postgres stopped, `Server trouble` in the top bar |
| `docs/phase3b-screens/05-switched-off.png` | Step 9: editor B switched off: B's app is back at the sign-in screen |
| `docs/phase3b-screens/06-cancelled.png` | Step 10: the cancelled request selected, "Cancelled" on its tile and in the preview, a `#slow` video still being made |

## Fixes made during the walk-through

| File | Cause | Proving test |
|---|---|---|
| `crates/server/src/db.rs` (`DB_WAIT`) | **Step 8 found this.** With Postgres stopped, every request waited for a database connection for sqlx's default 30 s. The server log shows `pool timed out while waiting for an open connection`, 30 s apart. That is as long as the app waits for an answer (`ANSWER_TIMEOUT`), so the app gave up first: in run 1 it showed `Offline` and never `Server trouble` within 120 s. A request now waits at most 10 s for a connection, so its 5xx arrives well inside the app's wait. | `crates/server/tests/db_outage.rs::a_database_that_stops_answering_gets_a_5xx_well_before_the_app_gives_up` puts a TCP relay between the server and Postgres and cuts it. It failed first (the 5xx came after 30.0 s) and now passes (about 10 s per request). Step 8 then passed: `Server trouble` showed 38.2 s after the stop. |
| `crates/app-core/src/remote.rs` (`HttpGate::new`) | **Step 9 found this** in run 2, once step 8 got as far as restarting the server. On Windows, a server process killed with `taskkill /F` resets (RST) the connections it kept open; a Node check on this computer saw `ECONNRESET`. ureq 2.12 probes a kept connection with `peek` before reusing it. It drops the connection only when the peer closed it cleanly, and a reset comes back as a failed request. The sign-in client still held the connection from B's join, so B's first sign-in after the restart said "Could not reach the server. Try again." while the server was up. The sign-in client now keeps no connection between calls; sign-ins are rare. | `crates/app-core/tests/remote.rs::a_sign_in_after_the_server_restarted_reaches_the_new_server` resets the kept connection (SO_LINGER 0) and starts a new server on the same address. It failed first (`os error 10054`) and now passes. The reset needs `socket2`, added as a dev-dependency; it was already in `Cargo.lock`. |
| `crates/server/src/config.rs` (`TAKES_JOB_TIMEOUT_SECS`) | A seam, not a bug: the job time-out was a fixed 30 minutes, and step 5's `#timeout` prompt needs 20 s. The default is unchanged. | `crates/server/tests/schema.rs::the_job_time_out_can_be_set_in_seconds` failed first (1800 s instead of 20 s). |

The walk-through itself was written in this task. Choices made in the script (none loosens a check of the plan):
- **Step 5 uses `#busy` with `TAKES_FALLBACK_AFTER=2` instead of `#down-revana`.** Step 12 reads every cell of both local databases for the word "revana", and `#down-revana` would put it in the editor's prompt and in the search index. Area A2's end-to-end test made the same choice. The stand-in answers the first two creates of a `#busy` prompt busy (429). That is the same busy answer `#down-revana` gives (503). After two busy answers the request moves to the Kie shape, as the plan's step 5 describes, and every check of that step is the plan's.
- **Step 15 stops the stack's two processes by their recorded PIDs** (what `stack.mjs down` does for them) instead of running `stack.mjs down`. `down` also stops Postgres, and the owner asked for Postgres to stay running: only step 8 stops it, and it starts it again.
- **"The Kie stand-in got no create"** (step 5): the stand-in is one process for both shapes and shows no counters over HTTP. The walk reads every job of the Kie shape through the stand-in's own `recordInfo` route, from `task_000001` to the highest task number the server knows + 300. It finds the `#busy` video's task among them as a control, and no task with the `#timeout` prompt.
- **The `#slow` videos time out.** A `#slow` video runs 40 s at the stand-in (10 x 4000 ms). With the walk's 20 s job time-out, it ends as "Timed out", so it has no settle row. In steps 9 and 10 it only holds the account's single place.

Earlier runs of the walk, all on 2026-11-13:
- Run 1: steps 1 to 7 and 9 to 13 passed. Step 8 failed (the first fix).
- Run 2: after the first fix, step 8 passed and step 9 failed (the second fix).
- Both runs used `--skip-slow`, which skips steps 14 and 15 and still takes the stack down.

## The earlier walk-throughs on this build

Both earlier walk-throughs were run twice:
- first on this task's first release build, before the fixes;
- then on the final build, after the three changes above. The release app was rebuilt, and `stack.mjs up` rebuilt the stack's server.

**`node tools/walk/walk.mjs` (phase 2, 10 lines): `ALL PASS` both times.**
- Each run seeded a fresh `dev-data/walk` (597 videos) and wrote its pictures to `dev-data/walk/screens/`.
- "Three generations run and finish" took 9.6 s, then 10.1 s.
- "Close while a request is running": the process ended in 0.4 s, then 0.3 s. Each time 603 rows were left, 54 of them still queued or running, none half-written, and integrity was ok.

**`node tools/walk3a/walk.mjs` (phase 3a, 13 lines): `ALL PASS` both times.**

| | Before the fixes | After the fixes |
|---|---|---|
| Step 4: done after the press | 7.6 s | 7.5 s |
| Step 7: Offline after the server stop; done after the restart | 0.1 s; 9.0 s | 0.1 s; 8.8 s |
| Step 11 (S1): 50,000 rows; first poster (limit 120 s) | 8.6 s; 8.9 s | 8.1 s; 8.4 s |
| Step 12: bench warm-up (B3 failed cold) | `2026-11-13_11-41-30.json` (468.7 ms) | `2026-11-13_12-47-29.json` (541.1 ms) |
| Step 12: bench judged run | `2026-11-13_11-43-56.json`: B1 to B8 pass (B3 77.3 ms) | `2026-11-13_12-49-57.json`: B1 to B8 pass (B3 78.1 ms) |
| Step 13: `cargo test --workspace --exclude takes-app` | 658 passed, 0 failed, 1 ignored, no warnings | 661 passed (with this task's 3 new tests), 0 failed, 1 ignored, no warnings |
| Step 13: `npm test`; `node --test` on its five tool folders | 295; 31 | 295; 31 |

Notes on running the phase 3a walk:
- It writes its pictures over `docs/phase3a-screens/`. Those files were put back from git after each run, so the committed phase 3a pictures are unchanged.
- It stops Postgres at the end (`stack.mjs down`, then its step 13). Postgres was started again with `pg.mjs start` after each run.

## What failed or could not be checked

- **Real providers:** no real provider was called. Every video came from the stand-in, which returns the synthetic sample clips. The assumptions A1 to A9 of the plan's "Provider facts" are unconfirmed; the first real run (below) checks them.
- **Deployment files:** the files in `deploy/` were not run. Docker is not installed on the development computer.
- **Drive:** the Drive archive was left out, as Step W says. Area B tests it against a fake Google.
- **The 30th wrong sign-in already answers 429.** The try that sets the lock answers `locked`. The plan asks for the 31st, which answers 429 too.
- **The tooltip of a refused tile:** a request refused by a limit shows "Failed" on its tile, and the tile's tooltip says "This video could not be made. Try again.". The tile index carries a reason byte, not the text. The rule's sentence is shown in the preview, the record and the list view's tag. The plan's decision 6 chose no app change for this.
- **More options after a routing change:** the composer reads the model list once per project page. So after the first provider changes on the server, new options under More show after the next model-list fetch and a newly opened project page. The walk restarted the app, as the plan says. After step 6 routed back to the Revana shape, "Save the last frame" stayed under More in the open app; the server leaves out an option the routed provider lacks.
- **The same ureq behaviour in the signed-in client** (`HttpRemote`): it is not fixed there, because kept connections matter for posters and media over the internet. After a server restart, the first request on a reset connection fails as Offline. The sync loop's next round, 1 s later, works: in step 8, Offline went 1.0 s after the restart. A button pressed in that second (Cancel, Download) could say "Could not reach the server" once. (Fixed later on 2026-11-13: a signed-in call whose kept connection was reset is sent once more, on a new connection. See `docs/build-status.md`.)
- **Graceful stop:** the server was stopped with `taskkill /F` on its PID, in step 8 and at the end. A graceful Ctrl+C was not exercised.
- **Keychain entry:** the Credential Manager entries were checked by their presence (`cmdkey /list`) and removed at the end. Their protection by Windows was not examined.
- **Spend totals:** the walk ran within one UTC day, so the month figures in the overview were not checked apart from the day figures.
- **Throughput:** one server and two laptops were used. Team size was not load-tested.
- **Bench machine:** the bench ran in local mode on the development computer, not on an editor's laptop.

## Owner steps for the first real run

1. Put `REVANA_API_KEY`, `KIE_API_KEY` and `KIE_USD_PER_CREDIT` in `dev-data/live/.env` (the worker never opens this file).
2. `cargo run -p takes-devtools --bin takes-live` prints the plan and `Expected: $0.92 at list prices` (text only), or with `--refs <folder of 1 to 3 avatar pictures>` $2.76, $4.60 or $6.44. This is the phase 0 face test as well.
3. Only after the owner says to spend it: the same command with `--yes`. Then read `dev-data/live/report.md`.
4. From the report: add the printed hosts as `download_hosts` on each account; correct any assumption that turned out wrong (a fix task each, with the scrubbed answers under `dev-data/live/fixtures` copied into `crates/providers/tests/fixtures/`); decide the route order from the face verdicts.
5. Add the real accounts on the server with `provider add`, set prices, routes and a team limit (the commands are in `deploy/README.md`).
