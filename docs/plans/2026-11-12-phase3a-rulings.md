# Phase 3a rulings

Decisions the build controller made while building phase 3a (plan: `2026-11-12-phase3a-team-server.md`). C-lines came from the pre-flight conflict scan, Q-lines from the build and its reviews. Each line: what was decided and why; the tag says which task it bound.

## Rulings

- C1 [T3,T19,T21] ModelView derives Deserialize as well as Serialize — the client parses it from /v1/models and sync_state.models.
- C2 [T19] adding Change.resync updates the struct literals in crates/app-core/src/sim.rs and tests/sim.rs with resync: false.
- C3 [T5,T19] in the Gate's sign-in and invite calls, a 401 with an error body becomes Api (shows the server sentence, e.g. wrong password); only HttpRemote maps 401 to Unauthorized ("Sign in again.").
- C4 [T19,T26] the keychain entry is keyed <origin>|<user id>, not the origin alone; add a test with two accounts in two data folders — otherwise a second editor overwrites the first one's token and one account's rows could land in the other's database.
- C5 [T4,T14,T22] T4's test harness adds stop_server / start_server that restart the server on the same database (and port).
- C6 [T13,T14] add queue::later that reschedules without spending an attempt (throttle waits, still-queued polls); retry_later keeps spending one.
- C7 [T13] save_task sets run_after = now() + poll_every; the fairness test uses a 60 s poll interval.
- C8 [T14,T15] T15 updates poll_worker.rs tests to wait for state 2 where T14 waited for 7.
- C9 [T13,T14] T14 adds provider_detail (the saved result URLs) to Claimed.
- C10 [T18,T20] drain_once remembers the reference hashes it confirmed earlier in the same round, so a second request does not claim the same image again.
- C11 [T19,T20,T22] Host::open gains start_sync: bool (false in e2e tests).
- C12 [T17,T26] stack.mjs takes --database <name>; devDatabaseUrl takes the database name.
- C13 [T21,T23] T21 adds a store-resolving variant of serve_loopback (store chosen per signed-in account) with a test; T23 uses it; crates/media/src/loopback.rs joins T21's file list.
- C14 [T17] deployment sets TAKES_LISTEN=0.0.0.0:8787 in .env.example and compose so Caddy reaches the server; local default stays 127.0.0.1.
- C15 [T13,T14,T15] a worker renews its lease every lease/3 while a step runs, and every state write checks the row is still leased to that worker — downloads and ffmpeg outlast the 2 min lease.
- C16 [T13] for a provider without idempotency (Kie), a network or unknown error on submit fails the job as submit_unknown instead of retrying — a retry can charge twice; Revana-shape (idempotent) keeps retrying.
- C17 [T5] failed sign-ins are counted for unknown emails too, plus a per-address limit, so the 429 lock does not reveal which emails exist.
- C18 [T7,T15] every ffmpeg/ffprobe call passes -protocol_whitelist file (and the demuxer is forced from the extension for references), so an uploaded file cannot make ffmpeg read other server files.
- C19 [T2,T20,T24] failText shows the stored error_reason sentence when error_code is rejected (the server's own rule sentence) instead of the generic sentence.
- C20 [T25] B8 uses the existing verdict(m, id) -> boolean helper and the existing measured shape (no new verdict API).
- C21 [T7] T7 adds Store::adopt_ref in crates/media (move a finished temp file into the store under its hash) with a test.
- C22 [T8,T9] the stand-in's output.urls holds <api>/v1/generations/<id>/content.
- C23 [T24,T26] the no-token-on-disk check scans only settings.json and accounts/**; WebView2 profiles live outside the data folder.
- Q1 [all] a test written as an empty stub in the plan is written with real assertions; the plan's intent decides what they assert.
- Q2 [T8,T9,T14,T22] one shared test helper starts the stand-in and makes the tiny mp4 (in the stand-in crate, exported for tests); one clean_name sentence set and one ThumbHash function, reused — no copies.
- Q3 [T1,T17] the Postgres admin password is generated, stored in a git-ignored file under dev-data, never printed and never put on a command line (use PGPASSFILE or env).
- Q4 [T10] routing refuses to switch a model/provider pair on until it has a price row (spec section 5); 3a adds the minimal price_table (USD per second by resolution, video-input rate) that 3b's ledger reads.
- Q5 [T19,T24,T26] Sign out deletes the account's Credential Manager entry; the walk-through removes every entry it created at the end.
- Q6 [T4,T9,T10] provider_accounts gets an options JSONB column (upload host, credit rate and other per-provider settings) passed to the adapter.
- Q7 [T4,T14,T15] outputs allows several rows per generation and a last_frame kind, so Kie's returned last frame needs no schema change.
- Q8 [T4,T10] model_policy holds an ordered list of accounts per model (priority column); 3a uses the first enabled one, 3b adds fallback.
- Q9 [all] code and tests read the development database URL from dev-data/pg/url.txt (through the helper Task 1 provides), never from printed output — follows Q3 — cheap.
- Q10 [T4] Task 4 also (a) tightens `pg.mjs clean` to drop only names matching ^takes_t_[0-9a-f]{16}$ (the LIKE pattern's _ matches any character and the drop uses FORCE), and (b) adds `readAdminUrl(root)` to tools/pg/lib.mjs plus the Rust equivalent in the server test harness that reads dev-data/pg/url.txt (Q9's helper) — a destructive command must match the real shape — cheap.
- Q11 [all] rusqlite stays at 0.39 in client-db (sqlx 0.9 needs it; one workspace builds server and app-core together in Task 22); phase 1-2 tests pass on it — if wrong, a version pin.
- Q12 [all] with sqlx 0.9, any SQL string that is not 'static is wrapped in sqlx::AssertSqlSafe(...) and must still be built only from constant fragments, never from user input — injection safety — cheap.
- Q13 [T7] the reference upload route raises the router's 1 MB body limit for itself only (to the 200 MB reference limit, streamed to a temp file) — cheap.
- Q14 [T5] Task 5 also (a) adds CHECK (state BETWEEN 0 AND 7) to generations.state in 0001_init.sql (nothing shipped yet, so editing it is safe), and (b) makes testutil test_db_at drop the new takes_t_ database if any step after CREATE DATABASE fails — cheap hardening from the Task 4 review.
- Q15 [T13] [T14] [T15] a worker transaction touches one generations row only, or takes pg_advisory_xact_lock(7461001) first, so the seq trigger lock and row locks are always taken in the same order (no deadlock) — cheap.
- Q16 [T22] a direct testutil::test_db() caller must call drop_db itself (only TestApp drops on its own).
- Q17 [T6] Task 6 also adds CREATE INDEX ON login_failures (last_failed_at) in 0001_init.sql (the sweep runs on every sign-in try) and makes serve .expect() the warm_dummy join instead of ignoring a panic — cheap.
- Q18 [T8] Task 7 puts tiny_mp4/png in the server test harness first; Task 8 moves them into the stand-in crate's exported test helper (per Q2) and the server harness re-exports them — one copy only.
- Q19 [T15] Task 15 caps concurrent ffmpeg/ffprobe runs (a semaphore around mediaproc's run_tool) and names provider outputs with an extension mediaproc's demuxer_for knows (.mp4 / .webp), or extends that table with a test.
- Q20 [T9] Task 9 also (a) makes takes_standin::serve refuse a non-loopback address, and (b) raises the body limit on the stand-in's Kie upload route to 256 MB (axum's default 2 MB would refuse real-sized references) — cheap, from the Task 8 review.
- Q21 [T10] Task 10 also fixes two adapter points from the Task 9 review in crates/providers/src/revana.rs: (a) the reference upload PUT gets its own time limit (connect + headers 30 s, whole upload up to 10 min), not the 30 s send() limit that would fail a 200 MB reference on a slow line; (b) word() maps '-' and spaces to '_' instead of dropping them, with a test — cheap.
- Q22 [T18] [T20] generation_views re-reads rows outside the changes snapshot, so a returned row's seq may exceed the page cursor: the client saves only the response's cursor (never a row's seq) and keeps a row only when its seq >= the stored one (newer wins) — cheap.
- Q23 [all] the idempotency key sent to a provider is the generation id (server-made UUID, stable across retries and crash resubmits), never client_key; client_key only dedupes an editor's own requests on the server — overrides the brief's "client_key end to end" for the provider hop.
- Q24 [T13] the submit step writes state 5 just before provider.submit (after reference uploads), so a crash during uploads never fails a non-idempotent row as submit_unknown when nothing was sent — cheap.
- Q25 [T14] Task 14 also makes worker.rs neutral_words tolerant: lowercase and '-'/' ' -> '_' before the [a-z0-9_]{1,40} check, and when the code is content_policy but the reason is odd keep content_policy with reason "refused" (so the client still shows Refused) — cheap.
- Q26 [T15] Task 15 also (a) makes a failed move into original/ (keep_files / fresh) use queue::retry_later with backoff and fail provider_error/error at max_attempts instead of retrying every poll forever; (b) makes startup sweep_tmp also remove subfolders of media_dir/tmp (it runs before workers start); (c) takes elapsed-since-submit from the database (clock_timestamp() - submitted_at in the claim RETURNING) instead of mixing clocks — cheap, from the Task 14 review.
- Q27 [T15] the proxy adds scale=trunc(iw/2)*2:trunc(ih/2)*2 (a no-op for even sizes) so an odd-sized provider original never fails; and serve checks once at startup that ffmpeg and ffprobe run, refusing to start otherwise — overrides "arguments exactly per brief" for that one filter.
- Q28 [T21] the server sends RefView.thumb as 32 hex like poster/preview/proxy (it is a file hash used in /v1/media/poster/<hex>), not base64; the client keeps accepting both for safety — consistency fix from the Task 18 report.
- Q29 [T20] Task 20 also hardens two client-db paths from the Task 18 review: (a) mark_sent returns an error (and leaves the outbox unsent) when the view's server_id is already held by another local row, instead of silently marking it sent; (b) bind_project keeps the editor's name when the surviving row is the "Project" placeholder — cheap.
- Q30 [T20] the sync loop calls Host::expire only when the failing remote is still the current account's (a stale 401 from an old session must not sign out a newer account).
- Q31 [T21] Remote::media bounds the body it reads into memory (posters are small: cap e.g. 20 MB, else an error); larger files go through the streamed .part path.
- Q32 [all] wire times (every created_at in takes_core::wire) are epoch milliseconds; the laptop's SQLite and UI keep unix seconds; the conversion happens only in app-core's sync/remote boundary, never in client-db or the server — Task 22 asserts a round trip.
- Q33 [T21] Task 21 also (a) makes the models() fetch in a sync round best effort (an error there never stops pull and drain); (b) a mark_sent failure in drain bumps tries and logs one line instead of being swallowed; (c) adds a test for the "A reference file of this request is no longer on this computer." rejection — cheap, from the Task 20 review.
- Q34 [T22] Task 22 also closes Task 21 test gaps: (a) media_fetcher_with(remote, store, max_bytes, every) with media_fetcher calling it, plus a test that eviction runs on the Nth fetch; (b) the poster-order test asserts claim order (or runs one thread) so it cannot flake; (c) a >600 KB file through put_file_verified; (d) an oversized poster counts as a failure (not Offline forever) — cheap.
- Q35 [T25] the B8 bench run also re-runs B1-B7 twice (files already touched on the second run) and reports scheme hover p95 against 23.4 ms (phase 2) and 31.5 ms (Task 21).
- Q36 [T24] the UI applies the AuthState returned by sign_in/accept_invite/sign_out/presignin_answer itself, keeps a session-changed listener for expiry and online flips, refetches projects after sign-in (no projects-changed is emitted then), and adds `mode` to AppInfo in app/src/lib/ipc.ts.
- Q37 [T26] the walk-through recreates dev-data/walk each run (or counts failed rows by id) so the refused-prompt line cannot fail on grown data, never overwrites docs/phase2-screens/*.png, and the results doc states the bench needs one warm-up run (cold B3 is unmeasured, as in phases 1-2); the cold FAIL record bench/results/2026-11-12_12-14-38.json is explained there.

## Carried to phase 3b

- (not in the wave): provider-returned URL host limits + download size cap (gate before the first real-provider call); sign-in lock per IP with trusted proxy; models() only on connect/idle; ops faults read as Offline; claim existence oracle (inherent to dedup)
- (gate before the first real provider call): reset attempt in queue::save_task and queue::succeeded so each phase has its own retry budget; provider URL host limits + download size cap; download Auth treated as permanent; outbox try spacing; sign-in lock per IP; models() on connect/idle only; ops faults read as Offline

Phase 3a was reviewed task by task (26 tasks), then as a whole branch (final review: ready with fixes; one fix wave of 10 commits; re-review: ready to merge).
