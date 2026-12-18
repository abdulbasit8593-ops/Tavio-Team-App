# Manager side results: the Manage page, invites by name, keys, right-click Download and the name Tavio Generator

Checked on 2026-11-14 on the development computer (Windows 10 Pro, app window 1616x939 with its frame, Edge web view), on the branch `verify-mgr` made from main 401d6f7, which holds the merge of the three areas of `docs/plans/2026-11-14-manager-side.md` (server, app and editor side). Everything ran on this computer: Postgres 17.9 from `tools/pg`, `takes-server` on `127.0.0.1:8787` and the provider stand-in on `127.0.0.1:8788`, which answers in both provider shapes. No real provider was called, nothing was sent to Google, and the installer was built but not installed. Another agent ran the end-to-end tests in its own worktree at the same time, so the computer was busy at times.

## What was run, in order

1. `npm run tauri build -- --no-bundle` in `app/`: the release app (`target/release/takes-app.exe`), built in 2 min 34 s.
2. `node tools/walk/walk.mjs` (phase 2, 10 lines). The first run failed 3 lines. The cause was a product bug (fix 1 below). After the fix and a rebuild of the release app (2 min 13 s): `ALL PASS`. Every later walk ran on a build of that code (the bench inside the phase 3b and 3a walks builds the release app again, from the same code).
3. `node tools/walk3b/walk.mjs` (phase 3b, 15 lines, with the bench twice and every test suite): `ALL PASS` at the first run.
4. `node tools/walk4/walk.mjs`, the new manager walk-through (10 lines, a to j): `ALL PASS` at the second run (the first run found a wait missing in the new script, see below).
5. `node tools/walk3a/walk.mjs` (phase 3a, 13 lines, with the bench twice and the test suites) last: `ALL PASS` at the first run. It stops Postgres at its very end; `node tools/pg/pg.mjs start` ran right after it in the same command (Postgres was down from 06:33:49 to 06:33:50).
6. The release builds (sizes at the end).

## The manager walk-through (`tools/walk4`)

`node tools/walk4/walk.mjs` was run from the repository root on the release build with fix 1. It printed `ALL PASS`: all ten lines passed. That run (run 2) is the source of every number in this section.

How it is set up:
- The database `takes_walk4` and the folder `dev-data/walk4` are dropped and made again on every run. The stack is brought up with `stack.mjs up --job-ms 4000 --database takes_walk4`, which adds the two stand-in accounts `standin` (Revana shape, the team default) and `standin-kie` (Kie shape) and their route.
- The server gets four settings through its environment: `TAKES_REVANA_URL`, `TAKES_KIE_URL` and `TAKES_KIE_UPLOAD_URL` point at the stand-in, so a key a manager adds in the app is made at the stand-in and never at a real provider; `TAKES_RELEASES_DIR` points at `dev-data/walk4/releases`, which holds a `latest.json` naming a dummy `Tavio_Generator_0.1.0_x64-setup.exe` (65,576 bytes of test data, not a program).
- Window A (port 9223) and window B (port 9224) are two copies of the release app, each with its own data folder, web view profile and downloads folder (`--downloads` under `dev-data/walk4`), so nothing is written into the real Downloads folder.
- Passwords were generated in the run and never printed or put on a command line; the admin's reached `takes-server admin create` through `TAKES_ADMIN_PASSWORD` in the child's environment, and both passwords were typed into the windows through the page. The key added in step e is the stand-in's own test key from `tools/dev/lib.mjs`. The invite token is never printed: report lines show `/invite/<token>`, and the two pictures that show the link show the token as dots (the walk replaces it in the page's text just for the picture, checks it is not on the page while the picture is taken, and puts the text back).

The lines:

- **a. PASS: stack and admin.** `takes_walk4` dropped and made; the releases folder written; the stack up with the stand-in addresses; the route of `seedance-2.5` was `standin, standin-kie`. An admin was made with `takes-server admin create` and signed in in window A: the projects page and the **Manage** button showed (no Manage button before the sign-in). The window's title is "Tavio Generator" (the native title bar and `document.title`).
- **b. PASS: Invite person.** Manage opened on People. Invite person with the name "Sara Khan (walk)", a test email and role Editor (the dialog's default). The dialog showed the message for Slack in four lines: "Hello Sara Khan (walk), you are invited to Tavio Generator." / "Download and install it: http://127.0.0.1:8787/download" / "Then open Tavio Generator and paste this link: http://127.0.0.1:8787/invite/<token>" / "The link works for 7 days.", a Copy button, and both links. The server keeps the invite with that name and role editor, not used and not taken back. After Done, the open invites list "Sara Khan (walk)" with the email and Editor (`01-invite.png`).
- **c. PASS: the invite page and `/download` over plain HTTP.**
  - `GET /invite/<token>`: HTTP 200, `<h1>Hello Sara Khan (walk), you are invited to Tavio Generator.</h1>`, a "Download Tavio Generator" button to `http://127.0.0.1:8787/download`, "Then open Tavio Generator and paste this page's address."; the token is not in the page and the word "Takes" is not either; `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`.
  - A made-up token: HTTP 404, "This invite link does not work any more. Ask your manager for a new one."
  - `GET /download`: HTTP 200, `Content-Disposition: attachment; filename="Tavio_Generator_0.1.0_x64-setup.exe"`, 65,576 bytes, byte for byte the releases folder's file.
  - With `latest.json` moved away for a moment (the server reads it on each request, so no second server was needed): HTTP 404 and the HTML page "No installer has been published yet." With `latest.json` back: HTTP 200 again.
- **d. PASS: window B joins.** B showed the sign-in screen; Join with an invite link showed the form with its name field; once the link was pasted, the join screen greeted "Welcome, Sara Khan (walk)" / "You join 127.0.0.1:8787 as <the email>.", with no name field and the two password fields "Choose a password" and "Type it again" (`02-join.png`). The password typed twice, Join: the projects page with "Sara Khan (walk)" in the top bar and no Manage button (checked again 1 s later). B's settings say role editor and that name; the server's account has the invite's name and role editor, and the invite is used. B's window title is "Tavio Generator".
- **e. PASS: Add key and Change key.**
  - Keys > Add key: Revana chosen (the default), the label "Revana walk", the key typed into a password field. The toast said "Key added." and the dialog closed.
  - The row "Revana walk": Revana, `••••-key`, status On, balance "$100.00 just now", 0 people, not the default (`03-keys.png`).
  - The server made the account at the stand-in's address (`http://127.0.0.1:8788`, read back from `provider_accounts.base_url`), kept the key's last four, read a balance of $100.00 (its newest balance row) and put the key last in the route: `standin, standin-kie, Revana walk`.
  - People > More for Sara > Change key: the list offered "Team default" (ticked) and the three keys. "Revana walk" chosen: the row's key says "Revana walk", and the server has her on that key (`users.provider_account_id`).
- **f. PASS: a video on her key, and the spend.**
  - B made the project "Walk 4", set Duration to 5s with its cell (Quality was 480p) and pressed Generate: done 8.0 s after the press, selected and playing (`readyState` 4, `currentTime` 0.00 to 1.45 s).
  - The server: state 2 on the account "Revana walk" (provider revana), asked for 5 s at 480p. Her key goes first for her videos, although `standin` is the team default.
  - The ledger: hold 0.45, release 0.45 (`settled`), settle 0.45, every row on "Revana walk".
  - Today's settle rows: the person 0.45, the key 0.45, the team 0.45. `GET /v1/admin/people` and `GET /v1/admin/keys` (the admin's token) say the same, and the key has 1 person.
  - Window A, refreshed (each tab reads its list again when shown): Keys shows "Revana walk" Today $0.45; People shows Sara Today $0.45 and the team strip Today $0.45 (`04-people.png`).
- **g. PASS: right-click Download.**
  - A right-click on B's finished tile (a `contextmenu` event at the tile's middle, sent in the page: no real mouse was moved) opened the menu with Download (enabled, no "Only finished videos ..." line) and Reuse. The selection did not change (`05-tile-menu.png`).
  - Download: the menu closed and the toast said "Saved to <downloads>\Tavio Generator\Walk 4" with a **Show in folder** button. It was not pressed: it opens Explorer.
  - The file is `<downloads>\Tavio Generator\Walk 4\2026-11-14_0608_g100.mp4`: `g100` is the server's short id of the video (the local row holds the same), and 06:08 is the video's creation time in this computer's zone. 1,963,329 bytes, byte for byte the server's original. The local row is marked downloaded with that path.
- **h. PASS: switched off.** People > More for Sara > Switch off showed "Switch off Sara Khan (walk)? They cannot sign in until you switch them on."; Switch off: her row says "Switched off". Window B showed the sign-in screen 12.6 s after the press. The server: switched off, no live session left. (Why 12.6 s and not phase 3b's 0.1 s: see "What failed or could not be checked".)
- **i. PASS: no money, key or provider word for the editor.**
  - The words checked were `$`, `revana`, `kie`, `standin`, `cost`, `price` (phase 3a's list and its strict rule for `cost` and `price`), and `stand-in`, `key` and `provider`.
  - None appears in six texts of window B: the projects page after joining, the project page with the finished video selected, the right-click menu, the toast after the download, the sign-in screen after the switch, and the window at the end; nor in the 115 text cells of the 12 tables (`sqlite_master` included) of B's local database.
  - 15 matches did not count, all of the word `key` in that database's own schema: 10 are SQL's `PRIMARY KEY` in table definitions, and 5 are inside the column and index name `client_key` / `generations_client_key`. (The run's line put all 14 matches of the `sql` column under `PRIMARY KEY`; the summary was made exact after the run, see "The walk-through itself", and the split above was counted on the same schema built from the client migrations.)
  - Window A's Manage page shows 12 dollar figures, $0.45 among them.
- **j. PASS: clean up.** Each window signed out (which removes its Credential Manager entry) and was closed through its own window (both ended in 0.3 s). `cmdkey /list` then had no entry for `http://127.0.0.1:8787`, and none had to be removed by the walk. The stack's server and stand-in were stopped by the PIDs the stack recorded; no process the run started was left; `takes_walk4` was dropped and `dev-data/walk4` removed; Postgres was left running.

The walk-through itself, written in this task (`tools/walk4/walk.mjs`, `lib.mjs`, `lib.test.mjs` with 13 tests):
- Run 1 failed line e: after Add key, the walk read the People tab before the app had read its list again, so the new person was not in it yet (lines f to i were then not run; j cleaned up). The walk now waits for the person's row (the tab is shown again until the row is there). Run 2 passed everything.
- After run 2 the summary of line i was made exact (each match that does not count now says why: SQL syntax or inside a longer word, with the word); no check changed, and the run was not repeated because the phase 3a walk had to run last.
- `takes-server route list` prints a label with spaces (`3 Revana walk revana on`), so the walk reads it with its own `routeEntries` instead of phase 3b's `routeLines`.

## The earlier walk-throughs on the merged build

**`node tools/walk/walk.mjs` (phase 2, 10 lines).**
- Run 1 (the build before fix 1): 3 lines failed.
  - "open Joint drops UGC": the button was not there. The walk's first click on the brand landed while the app was still opening its first screen, and a moment later the app opened its most recent project ("Speed proof") over the projects page; the picture of line 1 shows "Speed proof". This is fix 1.
  - "three generations run and finish": a result of the first, as the walk was in "Speed proof", whose two seeded running videos the simulator never moves.
  - "close while a request is running": the app did not end within 8 s of its window closing. This was not seen again: three targeted tries (the "Speed proof" page open, Generate twice, the window closed) ended in 0.3 s each, and so did both later full runs.
- Run 2, the same build: `ALL PASS`.
- Run 3, after fix 1 and a rebuild: `ALL PASS`. "Three generations run and finish" took 9.7 s; "close while a request is running": the process ended in 0.3 s, 603 rows were left, 54 of them still queued or running, none half-written, integrity ok. The download line found its file under `dev-data/walk/downloads/Tavio Generator`. The pictures went to `dev-data/walk/screens/`; the first shows the projects page.

**`node tools/walk3b/walk.mjs` (phase 3b, 15 lines): `ALL PASS`.**
1. The stack on `takes_walk3b` with both shapes (`TAKES_JOB_TIMEOUT_SECS=20`, `TAKES_FALLBACK_AFTER=2`); route list `1 standin revana on` then `2 standin-kie kie on`; caps `[]`.
2. A's 5 s 480p video done 7.7 s after the press and playing; state 2 on `standin`; ledger hold, release, settle 0.45.
3. The person limit: A at 0.90 of 1.00, the next request refused with "You have reached your limit for today. Ask your manager.", no server row and no ledger row (6 before and after); B still made one.
4. The team limit at 1.85 (spent 1.35 + 0.50): B's next done (1.80), A's next refused with the team sentence.
5. `#busy`: done 8.7 s after the press on `standin-kie`; ledger hold revana 0.45, release (`rerouted`), hold kie 0.70, release, settle kie 0.45; one `rerouted` audit row. `#timeout`: failed "Timed out" 22.1 s after the press, state 3 on `standin`, never sent to the Kie shape (its one task was the `#busy` video's `task_000007`).
6. The Kie shape first: caps `[return_last_frame, web_search]`; A closed (0.2 s) and started again without a sign-in; "Save the last frame" under More; done 7.5 s after the press. Download wrote `Tavio Generator\Walk 3b\2026-11-14_0547_g108.mp4` (1,963,329 bytes, byte for byte the original; `g108` is the short id) and `2026-11-14_0547_g108_last.jpg` (36,227 bytes).
7. A wrong key: the video stayed queued and `last_fault` "key refused" showed 1.0 s after the press; the right key: done 64.2 s later, the same server PID, `last_fault` null.
8. Postgres stopped: "Server trouble" 39.5 s later, never Offline; Postgres back: the label went 0.3 s later; the server stopped: Offline 2.1 s later; started again: Offline gone 0.6 s later.
9. B switched off with one queued request (`--max-in-flight 1` behind a `#slow` video): "1 sessions ended, 1 requests cancelled"; B's sign-in screen 0.1 s later; the request cancelled with its hold released; switched on: B signed in again and sees its 3 videos.
10. Cancel in the preview: "Cancelled" 0.1 s after the press; hold released; one `generation_cancelled` audit row.
11. The overview: A 2.25 = 5 settle rows, B 0.90 = 2, team 3.15; no hold open; an editor's token 403, none 401.
12. No cost, price or provider word in either window or the 335 text cells of 24 tables of both local databases.
13. The sign-in limit: tries 1-29 answered 401, 30-31 429; the row locked 15 minutes; removed with SQL, a right sign-in 200.
14. The bench twice: the warm-up `bench/results/2026-11-14_05-53-37.json` failed B3 cold (index 512.7 ms), the judged `bench/results/2026-11-14_05-57-25.json` passed all eight (below).
15. The stack stopped by its PIDs; `cargo test --workspace --exclude takes-app`: 740 passed, 0 failed, 1 ignored (the existing `index_of_50_000_under_150_ms`), no warnings; `npm test`: 344 passed; `node --test` on the pg, dev, walk, walk3a, walk3b, sample-media and release tests: 73 passed; `takes_walk3b` dropped; Postgres left running; no Credential Manager entry left.

The walk writes its pictures over `docs/phase3b-screens/`. They show the new name in the title bar; they were put back from git, so the committed phase 3b pictures stay those of `docs/phase3b-results.md`.

**`node tools/walk3a/walk.mjs` (phase 3a, 13 lines): `ALL PASS`, run last.**
1. The stack on `takes_walk3a` (`--job-ms 4000`) with the stand-in account, its price and route; an admin and two invite links made with `takes-server`.
2. App A on its own data folder: the sign-in screen, the server address filled in.
3. A joined: "Editor A" and "No projects yet."; `cmdkey /list` has the app's entry under the name "Tavio Generator"; the 43-character token is in none of the 4 files of the data folder.
4. Generate: a queued tile 59 ms after the press, running at 1 %, done 7.9 s after the press, selected and playing.
5. A `#fail` prompt failed after 3.7 s: "Refused", with the real-person sentence as its title.
6. Download: `a\downloads\Tavio Generator\Walk 3a\2026-11-14_0610_g100.mp4` (1,963,329 bytes), byte for byte the server original.
7. The server stopped by its PID: the request stayed queued, Offline 2.1 s later; started again: done 8.9 s later and Offline gone.
8. The app closed while a video ran: it ended in 0.3 s; the server finished the video; the app came back without a sign-in and the video plays.
9. Editor B on its own data folder joined; "Walk 3a" appeared for B with 0 videos 0.2 s after `project add-member`; B made 1; A's wall still holds exactly A's 4; the overview counts each.
10. No cost or provider word in either window or the 255 text cells of 24 tables of both local databases.
11. S1: 50,000 rows in the fresh local database 10.3 s after pressing Sign in (limit 120 s); the first poster 10.6 s after it.
12. The bench twice: the warm-up `bench/results/2026-11-14_06-15-54.json` failed B3 cold (534 ms); the judged `bench/results/2026-11-14_06-19-56.json` passed all eight (below).
13. `stack.mjs down` (server, stand-in and Postgres), then nothing of this project ran; `cargo test --workspace --exclude takes-app`: 740 passed, 0 failed, 1 ignored, no warnings; `npm test`: 344 passed; `node --test` on the pg, dev, walk3a, walk and sample-media tests: 34 passed; `takes_walk3a` dropped; Postgres stopped at the end, and started again at once.

The walk writes its pictures over `docs/phase3a-screens/`; they were put back from git.

## Speed proofs (bench)

The judged run is phase 3b's step 14: `bench/results/2026-11-14_05-57-25.json`, transport picked `scheme`. All eight budgets passed on both transports. The warm-up before it, `bench/results/2026-11-14_05-53-37.json`, failed only B3 cold (index 512.7 ms), as every first run after a build does (ruling Q37). The data was the development database: 50,000 videos in "Speed proof".

| Budget | What it checks | This run (judged) | Limit | Result | Phase 3b (`2026-11-13_12-33-55.json`) |
|---|---|---|---|---|---|
| B1 | Scrolling fast: frame time | p95 6.2 ms, 0.00 % over 50 ms (1647 frames) | p95 20 ms, under 1 % | PASS | p95 6.2 ms, 0.00 % |
| B2 | Jumping far: tiles without a picture, poster time | 0 tiles, posters p95 20.8 ms (40 jumps) | 0 tiles, p95 300 ms | PASS | 0 tiles, 21.1 ms |
| B3 | Opening the project: index and layout | index 80.5 ms, layout 8.3 ms | 150 ms, 50 ms | PASS | 90.6 ms, 7.8 ms |
| B4 | Opening a video, scheme / loopback | p95 36.4 / 54.3 ms (36 opens) | 200 ms | PASS | 36.4 / 28.7 ms |
| B5 | Seeking, scheme / loopback | p95 72.9 / 72.6 ms (120 seeks) | 150 ms | PASS | 72.9 / 72.5 ms |
| B6 | Hover preview, scheme / loopback | p95 18.3 / 23.8 ms (60 hovers), at most 2 videos | p95 250 ms, at most 4 | PASS | 17.8 / 23.6 ms |
| B7 | Fifty running videos moving on ten times a second | frame p95 6.2 ms, 0.00 % over 50 ms (986 frames), 50 tiles per tick, no remount, no scroll | p95 20 ms, under 1 % | PASS | 6.2 ms, 0.00 % |
| B8 | A new video arriving among 50,000 | arrival p95 16.8 ms (20 arrivals), anchor did not move | p95 100 ms, no move | PASS | 18.2 ms |

The phase 3a walk ran the bench twice as well, on the same build: the warm-up `bench/results/2026-11-14_06-15-54.json` failed only B3 cold (index 534 ms); the judged `bench/results/2026-11-14_06-19-56.json` passed all eight: B1 6.2 ms (0.00 %), B2 0 tiles and 27.6 ms, B3 index 81 ms and layout 7.7 ms, B4 42.6 / 58.6 ms, B5 72.9 / 78.7 ms, B6 24.1 / 20.2 ms (scheme / loopback), B7 6.2 ms (0.00 %), B8 19.8 ms.

## Screenshots

All five are of the app window only, made with PrintWindow (`tools/walk/shot.ps1`) by the passing run of `tools/walk4`. None needed the page-capture fallback, and none is black. The screen was never copied. They show only test names ("Walk Admin", "Sara Khan (walk)", "Walk 4"), test emails on `walk4.test`, the stand-in's account labels and the local server address. The invite token is shown as dots; the key column shows only the last four characters of the stand-in's test key. The video is a synthetic colour-bar clip.

| File | What it shows |
|---|---|
| `docs/manager-screens/01-invite.png` | Step b: Manage > People with the Invite person dialog showing the message for Slack, the invite link and the download link; behind it the new open invite |
| `docs/manager-screens/02-join.png` | Step d: window B's join screen after the link was pasted: "Welcome, Sara Khan (walk)", no name field, "Choose a password" and "Type it again" |
| `docs/manager-screens/03-keys.png` | Step e: Manage > Keys after Add key: "Revana walk" with `••••-key`, On, $100.00 read just now, beside the stand-in's two accounts (`standin` the default); the toast "Key added." |
| `docs/manager-screens/04-people.png` | Step f: Manage > People after Sara's video: the team strip and Sara at $0.45 today, on the key "Revana walk"; no open invites left |
| `docs/manager-screens/05-tile-menu.png` | Step g: window B's right-click menu on the finished tile: Download and Reuse |

## Product fixes

| File | Cause | Proving test |
|---|---|---|
| `app/src/state/nav.ts` (`start`) | **The phase 2 walk found it** (run 1). The app's first screen is the most recently opened project: `start()` reads the projects, then opens the latest one. A page the person chose while that ran (the brand, which shows the projects, or the new Manage button) was overwritten a moment later by the latest project. The walk's first click on the brand landed in that moment. `start()` now leaves a page chosen meanwhile alone, after reading the list and after opening the project. | `app/src/state/nav.test.ts`: "a page chosen while the projects are still being read is kept: start does not open the latest project over it" and "a page chosen while the latest project is being opened is kept too". Both failed first (the project was opened, the page was `project`) and pass now. `npm test`: 344 passed. |

No test or walk script still expected the old name "Takes": the walks find their windows by process id, the phase 2 walk looks for its download under `downloads/Tavio Generator` (area E changed it), and the phase 3a and 3b walks read the name from `productName`.

## What failed or could not be checked

- **Real providers and Google:** none was called. "Add key" went to the stand-in because the walk starts the server with `TAKES_REVANA_URL`, `TAKES_KIE_URL` and `TAKES_KIE_UPLOAD_URL` at the stand-in (and refuses to run when `TAKES_GOOGLE_CLIENT_ID` or `_SECRET` is set); afterwards it checks that the account was made at the stand-in's address. Higgsfield is not built (decision 4).
- **Show in folder** was not pressed: it opens a real Explorer window. The walk checks that the toast offers it after the download; the Explorer command line is tested in app-core (`show_in_folder_finds_the_downloaded_file_and_has_explorer_select_it`).
- **The right-click** is a `contextmenu` event sent in the page at the tile's middle, as the other walks click in the page; no real mouse button was pressed. The menu's keyboard moves and the list view's menu are covered by `TileMenu.test.tsx`.
- **Copy** in the invite dialog was not pressed: it would overwrite the clipboard of the person using this computer. The walk reads the message from the dialog instead; the Copy path is covered by `InviteDialog.test.tsx`.
- **Not walked, covered by the areas' tests:** a Kie key with dollars per credit, Replace key, Make default, switching a key off, Rename, Cancel invite, switching a person on again, a manager (not admin) signing in, and an invite made by a manager.
- **Spend periods:** the walk ran within one day and one week, so its four figures were equal ($0.45 each); the week and month boundaries in `TAKES_BUDGET_TZ` are tested by the server (`people.rs`, a UTC+14 zone).
- **Switching off takes up to one keep-alive interval to reach the app:** window B showed the sign-in screen 12.6 s after Switch off. The server ends the person's sessions at once, and an open change stream reads its session again every 15 s (`stream_keep_alive`, phase 3b Task 15: "a stream ends within one interval"). In phase 3b's step 9 the switch also cancelled a queued request, whose change event made the app ask at once (0.1 s); Sara had nothing queued. This is the designed behaviour, so it was not changed.
- **The first phase 2 run's "close while a request is running"** (the app did not end within 8 s) was not seen again in 3 targeted tries and 2 full runs; its cause is unknown.
- **Postgres stops:** Postgres's log shows three stops today, all by the walks as they are written: 05:48:19 to 05:49:05 (phase 3b's step 8, 46 s), 06:20:04 to 06:20:05 (phase 3a's `stack.mjs down` before its tests) and 06:33:49 to 06:33:50 (the end of the phase 3a walk, then `pg.mjs start`). The other agent's tests in `<PROJECT_DIR>-e2e` may have met those moments; the log shows a few connections refused at 06:33:49 while it shut down.
- **The installer** was built and not installed or run (as asked). The `/download` check used a dummy installer in a test releases folder, not the built one.
- **Deployment files:** not run (Docker is not installed).

## Release files

Built after the walks passed, on the branch's code (fix 1 included): `cargo build --release -p takes-server -p takes-cli -p takes-standin` (2 min 18 s), then `npm run tauri build` in `app/` (3 min 6 s; the release app again and the NSIS installer). The installer was not installed or run. Each binary answered `--help`.

| File | Bytes | Note |
|---|---|---|
| `target/release/bundle/nsis/Tavio Generator_0.1.0_x64-setup.exe` | 5,529,231 (5.27 MiB) | the NSIS installer; its file properties say "Tavio Generator" (product and description), version 0.1.0, with an empty company field; the publisher "Tavio" that Windows shows under Apps & features comes from the installer's registry entries and was not seen, as nothing was installed |
| `target/release/takes-app.exe` | 20,768,768 | the app, built by `npm run tauri build` |
| `target/release/takes-server.exe` | 16,823,296 | the team server |
| `target/release/takes.exe` | 3,959,808 | the `takes` command line |
| `target/release/takes-standin.exe` | 2,336,256 | the provider stand-in; cargo found it up to date (nothing it is built from changed since 2026-11-13 13:13) |

**The installer's name has a space.** The plan asked for `target/release/bundle/nsis/Tavio_Generator_0.1.0_x64-setup.exe`. Tauri names the NSIS installer after `productName` ("Tavio Generator"), and it wrote `Tavio Generator_0.1.0_x64-setup.exe`; there is no file `Tavio_Generator_0.1.0_x64-setup.exe` in that folder. The underscore name is the one `node tools/release/release.mjs build` gives the installer when it copies it to `dist-release/<version>/` (its `safeName`), which is also what `latest.json` names and what `/download` serves; README says the same ("`Tavio Generator_<version>_x64-setup.exe`, published as `Tavio_Generator_<version>_x64-setup.exe`"). Nothing was renamed: Tauri has no setting for the installer's file name, and a different `productName` would change the Start menu entry, the install folder, the Downloads folder and the Credential Manager name as well. The old `Takes_0.1.0_x64-setup.exe` of 2026-11-13 is still in the same folder; `release.mjs` never takes it (area E's `findInstaller`).
