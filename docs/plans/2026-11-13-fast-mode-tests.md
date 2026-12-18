# Tests for the parts built in fast mode (2026-11-13)

On 2026-11-13 the owner asked to finish the app quickly without tests ("skip all the test at the moment"). Phases 3b, 4,
5 and 7 were built that way. The existing suite and both walk-throughs pass on main (49a746b), but the new parts have no
tests of their own. The owner then said "Yes, write them". This plan splits the work into five areas that run at the
same time, each in its own git worktree. A sixth step, the phase 3b walk-through, runs after the merge.

| Area | Worktree | Branch | What |
|---|---|---|---|
| A1 | `<PROJECT_DIR>-t-queue` | `tests-queue` | provider account commands, waits through key/credit trouble, fallback, whole jobs on the Kie shape (3b Tasks 10-13) |
| A2 | `<PROJECT_DIR>-t-people` | `tests-people` | the overview, switching a person off, Cancel, the hourly balance check, end to end (3b Tasks 14, 15, 23) |
| B | `<PROJECT_DIR>-t-drive` | `tests-drive` | the Google Drive archive (phase 4) |
| C | `<PROJECT_DIR>-t-cli` | `tests-cli` | the `takes` command line, batches, agent tokens, cost (phase 5) |
| D | `<PROJECT_DIR>-t-release` | `tests-release` | updates and the release tool (phase 7) |
| W | main, after the merge | `tests-walk3b` | the phase 3b walk-through (3b Task 24) |

Notes from the fast build (what was built, decisions, what differs from the plans) live outside the repository, in
`<PROJECT_DIR>\.superpowers\sdd\2026-11-12-phase3b-providers-ledger\`: `fast-A-notes.md` (3b server),
`fast-B-notes.md` (3b app side), `fast-C-drive-notes.md`, `fast-D-cli-notes.md`, `fast-E-release-notes.md`. The rulings
that bind the code are in `docs/plans/2026-11-12-phase3a-rulings.md`, `docs/plans/2026-11-12-phase3b-rulings.md` and
the ledger `<PROJECT_DIR>\.superpowers\sdd\2026-11-12-phase3b-providers-ledger\progress.md`. The design is
`docs/2026-11-11-takes-design.md`.

## Rules for every area

**What a test is for.** Test the behaviour the design, the plan and the rulings ask for, not what the code happens to do.
When a test fails, decide which it is:
- a product bug (the code breaks the design or a ruling): fix the product with the smallest change; the failing test
  proves the bug, and it now passes;
- a plan sketch that a later ruling or a fast-mode decision changed on purpose (the notes and rulings say so): follow the
  ruling and write the test to it; say so in your notes;
- a mistake in the test: fix the test.

Never loosen, skip, `#[ignore]` or delete a test to make it pass, and never weaken an existing test.

**Prove the important tests can fail.** In each new test file, choose the 2 or 3 assertions that matter most, such as
"never pays twice", "never sends twice", "never shows a cost to an editor" or "never deletes". Break the guarded line in
the product for a moment (or flip the condition), watch the test fail, then put the line back. List these checks in your
notes.

**Timing.** The machine is busy: five areas build and test at once. Wait for a condition with a deadline of 10 to 20 s,
using the existing helpers such as `TestApp::wait_state`, instead of a fixed sleep. Use the short test intervals from
`Config` (for example `ops_wait`, `ops_retry`, `stream_keep_alive` and `balance_every`). A test that passes only on an
idle machine is not done.

**Seams in the product.** Change product code only to fix a bug a test proved, or to add a small seam a test needs:
- a `Config` field for an interval or a size that is a constant today;
- a function made `pub` (or `pub(crate)` and reachable from `testutil`) so it can be called once instead of waiting an
  hour;
- an exported pure function in a script.

Behaviour stays the same. List every product change in your notes, each with the test that needs it.

**Hard rules (binding):**
- Never call a real provider or a real Google API. Provider traffic goes to `FakeProvider` or the stand-in (`takes-standin`).
  Google traffic goes to a fake on 127.0.0.1.
- Keys, tokens, passwords and the master key never go into commits, logs, error text, `Debug` output or your replies.
  Test keys are made up, like `standin-key` or `wrong-key-123`. The Postgres admin URL contains a password: never print it.
- Editors never see a cost, a price, a provider or other people's work. Where your area touches an editor's answer,
  assert that.
- No hard deletes of user data. Nothing in Drive is ever deleted.
- Never kill a process by name (never `taskkill /IM`, never `Stop-Process -Name`). Stop only PIDs you started.
- Local commits on your own branch only. Never push, never merge, never switch the branch of another worktree, and never
  run a git command that moves HEAD in a worktree that is not yours.
- Quote paths: they contain spaces.
- Never write to the real Windows Credential Manager, except with a service name used only by the test that the test
  removes again (and asserts it is gone). Prefer `TAKES_SERVER` + `TAKES_TOKEN` for the CLI.
- Add no new crate or npm package unless there is no other way. C: has about 2 GB free and the cargo registry lives there.
  If a dev-dependency is unavoidable, use one already in `Cargo.lock`.

**Postgres.** One shared portable Postgres (17.9) already runs on 127.0.0.1:54329. Never start it, stop it, restart it
or change its settings, and never drop a database you did not create. Test databases are named `takes_t_<16 hex>` by
`testutil` and drop themselves. In a worktree, the tests find the server through `TAKES_TEST_PG` (below).

**Shell setup (Git Bash), before any cargo or npm command:**

```bash
export TMP="<TMP_DIR>"; export TEMP="<TMP_DIR>"; mkdir -p "$TMP"
export CARGO_BUILD_JOBS=3
export TAKES_TEST_PG="$(cat "<PROJECT_DIR>/dev-data/pg/url.txt")"   # never echo it
```

**Running tests.** While you work, run only your own test files, for example
`cargo test -p takes-server --test accounts -- --test-threads=4`. When your area is done, run the whole suite of each
crate you touched once:
- `cargo test -p takes-server -- --test-threads=4`, and `-p takes-app-core`, `-p takes-client-db`, `-p takes-e2e` or
  `-p takes-cli` if you touched them;
- `npm test` in `app/` if you touched `app/src`;
- `node --test <files>` if you touched `tools/`.

Every suite must pass, the old tests as well as yours. `cargo check --workspace --exclude takes-app --tests` must stay
clean, with no new warnings. `app/node_modules` in each worktree is a link to main's folder: never delete or reinstall it.

**Commits.** Commit after each test file that passes, and after each fix. Use the message prefixes `test(...)`, or
`fix(...)` for a product fix.
Never commit `dev-data/`, `dev-tools/`, `.env` files, keys or `target/`.

**Notes and reply.** Write your notes file at
`<PROJECT_DIR>\.superpowers\sdd\2026-11-13-fast-mode-tests\<area>-notes.md` (outside the repository; do not
commit it). It holds:
- each test file with its tests, one line each;
- each product bug found, with the test that proved it and the fix commit;
- each product seam added;
- the "can fail" checks you made;
- what you did not cover, and why.

Reply in at most 15 lines: the branch, the last commit, the number of tests added per file, each product fix in one
line, and what is not covered.

## Area A1: provider accounts, waits, fallback, the Kie shape (3b Tasks 10-13)

Read: `docs/plans/2026-11-12-phase3b-providers-ledger.md` Tasks 10, 11, 12 and 13. Step 1 of each sketches its tests.
Also read its Global Constraints (the lock order) and Provider facts; the 3b rulings (C1-C26, Q1-Q7) and `fast-A-notes.md`.
The notes say where the build differs from the sketches:
- the known options include `drift_tolerance_usd`;
- `Claimed.since_created` counts from `received_at` (C5);
- fallback is tried only when the create call answers busy, not when an upload does;
- `Route.enabled` and `fault` were added.

Code: `crates/server/src/{routing.rs, admin.rs, cli.rs, worker.rs, queue.rs, fallback.rs, config.rs, testutil.rs}`, and
the stand-in's Kie mode in `crates/standin`.

Write:
- `crates/server/tests/accounts.rs`: the five tests of Task 10. Add the `takes-server` commands built for it:
  - `provider add --option` (a Kie account without `usd_per_credit` is refused);
  - `set`, `rotate-key`, `disable` / `enable`, `list` (last 4 characters of the key only) and `balance`;
  - `TAKES_PROVIDER_KEY` is read only by `add` and `rotate-key`.
  Test through the functions behind the CLI (`admin.rs`, the CLI's argument parsing) where you can.
- `crates/server/tests/ops_wait.rs`: the four tests of Task 11, plus: `last_fault` is set and then cleared after a call
  that succeeds; a queued row on a switched-off account waits without using up an attempt.
- `crates/server/tests/fallback.rs`: the seven tests of Task 12, with the `two_accounts` helper. Include the audit row
  `rerouted`, the ledger rows (old hold released with why `rerouted`, new hold placed), and "never sent twice" for a
  time-out, a request that may have been sent, a refusal and an invalid input.
- `crates/server/tests/kie_worker.rs`: the four tests of Task 13 (`TestApp::with_standin_kie` exists).
- `testutil.rs`: the helpers `fast-A-notes.md` lists as missing (C13): `FakeProvider` capabilities and reference
  limits, `route_to_as`, plus whatever the sketches need. **Only A1 edits `FakeProvider`.**

## Area A2: the overview, switching a person off, Cancel, the balance check, end to end (3b Tasks 14, 15, 23)

Read: the 3b plan's Tasks 14, 15 and 23 (Step 1 sketches the tests); the 3b rulings; `fast-A-notes.md` (T14, T15, (a)
cancel, (b) the balance check); `fast-B-notes.md` (Cancel in the app: `Remote::cancel`, `Core::cancel`, the Tauri
command `cancel_generation`, the Cancel button on the queued preview stage).

Code: `crates/server/src/{http/overview.rs, admin.rs, cli.rs, queue.rs, http/stream.rs, http/generations.rs, balance.rs}`;
`crates/app-core` (cancel); the app's preview panel (`app/src/preview`); `crates/e2e`.

Write:
- `crates/server/tests/overview.rs`: the two tests of Task 14. Add `disabled` and the account health: `in_flight`,
  `last_fault`, and the drift warning once the balance check has set one.
- `crates/server/tests/user_switch.rs`: the four tests of Task 15, plus C7: the worker cancels a queued row of a
  switched-off person before any upload.
- `crates/server/tests/cancel.rs` for `POST /v1/generations/{id}/cancel`:
  - it cancels only the owner's own request (another editor's request answers 404);
  - only in state 0; states 1, 5, 6, 2 and 3 answer 409 `not_cancellable`, and so does cancelling twice;
  - state 4 and the hold release happen in one transaction (check the ledger rows);
  - it writes the audit row `generation_cancelled`;
  - the race: a worker that already claimed the row cannot write state 5 after the cancel, and the provider gets no
    create (`submits() == 0`).
- `crates/server/tests/balance.rs`, for the hourly check, called through `balance::check_all`. Write the provider whose
  balance the test sets as a small `Provider` in this test file (do not edit `FakeProvider`). Cases:
  - the balance fell by the settled spend: no drift;
  - a gap above `drift_tolerance_usd` (default 1.00, or the account's own option): the audit row `provider_drift`, the
    columns `drift_usd` / `drift_at`, and a warning in the overview and in `provider list`;
  - the balance rose (a top-up): skipped;
  - Revana's change in open holds is counted;
  - a switched-off account is skipped;
  - `run` waits `balance_every` before its first check.
- `crates/app-core`, tests for `Core::cancel`:
  - a request still in the local outbox is cancelled with no server call;
  - a sent request calls the server;
  - the server's 409 sentence comes back unchanged;
  - with no server connection the answer is a clear sentence.
  Extend the existing `FakeRemote` in the app-core tests.
- The app (Vitest), for the Cancel button in the preview panel:
  - it shows only while the request is queued;
  - a click calls `cancel_generation`;
  - a refusal shows its sentence in the toast.
- `crates/e2e/tests/providers.rs`: the four tests of Task 23, with a helper in `crates/e2e/tests/common/mod.rs` that adds
  the Kie-shape account as the fallback.

## Area B: the Google Drive archive (phase 4)

Read: design section 9 (the Drive layout) and the Drive lines of section 12a; `fast-C-drive-notes.md`. It lists every
behaviour and decision; treat each bullet of its "What was built" and "Decisions" as something to test.

Code: `crates/server/src/drive/{mod.rs, google.rs, archive.rs}`, `config.rs` (the `TAKES_GOOGLE_*` and `TAKES_DRIVE_*`
settings), the original route (`GET /v1/generations/{id}/original`), the server migration `0010_drive_archive.sql`,
client-db `0006_drive.sql`, and the app's record panel.

First build a **fake Google** for the tests: an axum server on 127.0.0.1 port 0, in `crates/server/tests/common/google.rs`
(add `pub mod google;` to `tests/common/mod.rs`). It answers exactly the calls `drive/google.rs` makes (read that file for
the list):
- the OAuth device code, the device and refresh token grants, and revoke;
- Drive v3 file create, list (the `q` search it uses), get (metadata and `alt=media`) and update;
- resumable upload sessions: 308 with `Range`, and a last piece answered with `md5Checksum`;
- shortcuts;
- Sheets: create and `values:append`.

It keeps files in memory (name, parents, mimeType, md5, trashed, bytes) and records every call. It can inject faults:
a 5xx; a 403 with the reasons `rateLimitExceeded`, `dailyLimitExceeded` and `uploadLimitExceeded`; a 404 for a file
deleted in Drive; a wrong md5; a connection cut in the middle of a piece. Point the server at it with the
`TAKES_GOOGLE_OAUTH_URL` / `_API_URL` / `_SHEETS_URL` config fields (http is allowed only with dev on). In every test,
assert the fake received no delete call.

Write (split into `drive_connect.rs`, `drive_archive.rs` and `drive_sweep.rs`, or as you see fit):
- **connect / status / disconnect**:
  - the device flow stores the refresh token sealed: the database bytes are not the token, and it is never in the audit
    row, the logs or `Debug`;
  - the audit row `drive_connected`;
  - `status` prints one line;
  - connecting again replaces the account;
  - disconnect empties the sealed token and asks Google to revoke it.
- **off without a client**: with no client id and secret, no archive worker runs and nothing else changes. Only one of
  the two is refused. https is required unless dev is on.
- **one finished video is archived**:
  - the mp4 goes up with the prompt as its description;
  - Drive's MD5 is checked before `outputs.drive_id/archived_at` and `generations.archived_at` are set, in one
    transaction;
  - the app gets `archived` through the changes feed, and never a Drive link or id;
  - the folders are root / project / month / day in `TAKES_BUDGET_TZ`;
  - `_prompt.txt` is written;
  - the `.json` has no cost, price or provider key;
  - each reference is copied once per project as `_references/<hash12>_<name>`, with shortcuts in `references/`;
  - one `_index` row (Link, Prompt, Model, Editor, Created) is written RAW, so a prompt that starts with `=` stays text.
- **resumable upload in pieces**: add a `Config` seam for the piece size if it is a constant, so a small file takes
  several pieces. An upload cut in the middle of a piece resumes from the server's `Range`.
- **a cut-off try leaves no second copy**: the worker finds the file with the same name and MD5 and uses it.
- **an MD5 mismatch** leaves the video unarchived, and the job retries.
- **two workers on one project at once** make one project folder, one copy of each reference and one sheet.
- **project folder names**:
  - cleaned and Windows-safe;
  - a name already taken gets " (2)";
  - renaming the project in the app does not rename the Drive folder.
- **the daily byte counter**:
  - at the warning size, exactly one audit row `drive_daily_warning` per UTC day (add a seam if the size can only be set
    in whole GB);
  - after the warning, a rate refusal pauses uploads until 00:05 UTC with the audit row `drive_daily_limit`;
  - so do the reasons `dailyLimitExceeded` and `uploadLimitExceeded`.
- **give up or retry**:
  - a job gives up (state 2) only when the server no longer has the original, the generation is gone or not finished,
    or the account changed during the job;
  - every other failure retries, with waits from 30 s doubling up to 1 h;
  - a 404 for a file deleted in Drive drops the folder and project caches, and the job tries again.
- **the daily sweep**:
  - it removes the server's original (ord 0 only) once its verified copy is `TAKES_ARCHIVE_KEEP_DAYS` old, after checking
    Drive's copy again;
  - a copy that is gone, in the trash or changed is archived again instead;
  - posters, previews and proxies stay;
  - nothing in Drive is deleted.
- **the original from Drive**: `GET /v1/generations/{id}/original` streams from Drive when the server's file is gone,
  with the same owner check (another editor gets 404) and the same headers. When Drive cannot be reached it answers 503
  `archive_unavailable`.
- **client-db and the app**:
  - `Row.archived` is carried through client-db (a client-db test);
  - the record panel says "Archived to Drive", or "Not in Drive yet" (Vitest).

## Area C: the `takes` command line, batches, agent tokens, cost (phase 5)

Read: design section 10 (the CLI commands and their replies) and the agent lines of section 11; `fast-D-cli-notes.md`
(its last owner step lists what to test); `skills/takes/SKILL.md`.

Code: `crates/server/src/http/{batches.rs, agent_tokens.rs, generations.rs, projects.rs, status.rs}`, `auth.rs`, the
server migration `0015_cli_batches_agents.sql`, and `crates/cli/src/*` (a binary-only crate).

Server tests:
- `crates/server/tests/agent_tokens.rs`:
  - `new`, `ls` and `revoke`;
  - only the SHA-256 is stored: no database cell holds the token text;
  - an agent token signs in with the person's role at each call, so a role change applies at once;
  - it is refused once revoked, or once the person is switched off;
  - an agent token cannot make tokens;
  - signing out with one revokes it;
  - audit lines are marked agent.
- `crates/server/tests/batches.rs`:
  - create writes rows with `actor = agent`, `batch_id` and `row_key`;
  - `dry_run` writes nothing and checks the limits per 200 rows;
  - at most 500 rows per call, and a body of at most 32 MB;
  - **the same manifest sent twice never spends twice**: the same request keys, one hold per row;
  - the same name in two projects makes two batches;
  - get returns the counts by state;
  - cancel cancels queued rows only, and a row a worker has already claimed stays (race test with `claim_row`);
  - retrying the failed rows makes the child batch `<b> retry[ <set hash>]`; doing it twice gives the same child and
    no new spend;
  - holds, settles and releases carry `actor = agent`.
- `crates/server/tests/listing.rs`:
  - `GET /v1/generations` is compact and paged, with `total` and `next`;
  - `GET /v1/generations/{id}` takes the short id or the uuid;
  - an editor sees only their own videos;
  - `est_usd`, `spent_usd` and `held_usd` appear only for managers, and an editor's answer has none of the cost or
    provider keys;
  - projects have short ids (`p10`, ...);
  - the status route.
- `crates/server/tests/cost.rs`:
  - `GET /v1/admin/cost` is for managers only (an editor gets 403, no token gets 401);
  - it groups by user, project, model, provider or actor;
  - it takes `since` as 7d, 24h, 4w, today, month or a date, read in `TAKES_BUDGET_TZ`;
  - the sums equal the settle rows.

CLI tests (`crates/cli`; add `takes-server` with `test-util`, and tokio, as dev-dependencies, both already in the lock
file):
- unit tests for the manifest reader:
  - each accepted format;
  - errors name the line;
  - rejected rows go to `<manifest>.rejected.tsv`;
- unit tests for the output: `--json`, `--fields`, and the exit codes (0, 1, and 2 when a wait times out);
- integration tests that run the `takes` binary (`env!("CARGO_BIN_EXE_takes")`) against a `TestApp` server, with
  `TAKES_SERVER` + `TAKES_TOKEN`, in a temp working folder:
  - `ls` and `show`;
  - send a manifest and wait (exit 2 on a time-out);
  - `retry` and `cancel`;
  - `pull` skips what it has, never overwrites another video, and writes `takes-pull.tsv`;
  - the sheets: ffmpeg is on PATH; 12 videos x 3 frames per sheet, named `takes-sheets/<b>-NN.jpg`;
  - `cost` works for a manager and is refused for an editor;
  - every error is one line that says the fix.

## Area D: updates and the release tool (phase 7)

Read: `docs/release.md`; `fast-E-release-notes.md`.

Code: `crates/server/src/http/updates.rs` (`TAKES_RELEASES_DIR`), `app/src-tauri/src/updates.rs`,
`app/src/shell/UpdateNotice.tsx`, `app/src/lib/updates.ts`, `tools/release/release.mjs`,
`tools/release/release.config.json`, `app/src-tauri/tauri.conf.json`, `app/src-tauri/capabilities/`.

Write:
- `crates/server/tests/updates.rs`, for the update check:
  - it answers 204 when `TAKES_RELEASES_DIR` is not set, when there is no `latest.json`, when nothing is newer (the same
    version or an older one; semver, so 0.1.10 is newer than 0.1.9), when the installer was not copied yet, and for an
    unknown target or arch;
  - a newer version answers `{version, notes, pub_date, url, signature}` from `platforms["windows-x86_64"]`;
  - a bare file name becomes `<TAKES_PUBLIC_URL>/v1/app/files/<name>`, and a full URL is kept;
  - a broken `latest.json` gets the answer the code intends, with no path in it;
  - no sign-in is needed.

  And for `GET /v1/app/files/{name}`:
  - it streams the right bytes with the right length;
  - it refuses `..`, `/` and `\`, percent-encoded tricks, Windows device names (CON, NUL, COM1, LPT1, with or without
    an extension), extensions outside the release list, a folder and a missing file, with no path in the answer.
- `tools/release/release.test.mjs` (`node --test`). First export the pure parts of `release.mjs` (no change in
  behaviour) and run `main()` only when the file is run directly. Then test:
  - `publish` writes `latest.json` (version, notes, pub_date, and `platforms["windows-x86_64"]` with the `.sig` text and
    the bare installer name), copies the installer and the `.sig`, and refuses to overwrite without `--force`;
  - version checks;
  - `keygen` refuses to overwrite a key and never prints the private key;
  - `build` passes `createUpdaterArtifacts` only through `--config`, so a plain `tauri build` needs no key (test the
    arguments it puts together).

  Never run `tauri build` or real signing in a test. Use temp folders.
- `app/src/shell/UpdateNotice.test.tsx` (Vitest):
  - nothing shows until `update-ready`;
  - then "A new version is ready." and Restart;
  - Restart calls `update_install`;
  - nothing happens without `__TAURI_INTERNALS__`.
- Hardening guards (a node or Vitest test that reads the files):
  - `tauri.conf.json` keeps `requireSignedVersion: true`, `windows.installMode: "passive"`, `nsis.installMode:
    "currentUser"` and `allowDowngrades: false`;
  - the capability grants `process:allow-restart` and nothing more for the process and updater plugins;
  - the `devtools` feature is absent from `app/src-tauri/Cargo.toml`.
- If the when-to-check logic in `app/src-tauri/src/updates.rs` is pure, a unit test for it, run with
  `cargo test -p takes-app updates`. That is outside the standard suite, so say so in your notes. If it is not pure,
  skip it and say so.

## Step W: the phase 3b walk-through (after the merge)

The 3b plan's Task 24 as written (`tools/walk3b`, 14 steps, `ledgerOf` with its unit test, `docs/phase3b-results.md`),
run on the merged main. Two changes:
- add a Cancel step: A queues a video behind a `#slow` prompt and presses Cancel in the preview; the tile says
  Cancelled and the hold is released;
- leave out the Drive archive; area B covers it against the fake Google.

It runs alone on the machine: it builds the release app and uses the app window, so no other area may be testing at the
same time.

## Merging

Areas are merged into main one after another: A1, A2, B, C, D. After each merge, `cargo check --workspace --exclude
takes-app --tests` must pass. Then everything runs once more: all Rust tests, `npm test`, the tool tests, both earlier
walk-throughs and the speed proofs. Expected conflicts are small: `tests/common/mod.rs` module lines, `config.rs` fields
and `testutil.rs`. Only A1 edits `FakeProvider`.
