# Phase 3b rulings

Decisions the build controller made while building phase 3b (plan: `2026-11-12-phase3b-providers-ledger.md`). C-lines came from the pre-flight conflict scan, Q-lines from the build and its reviews. Each line: what was decided and why; the tag says which task it bound. The phase 3a rulings (`2026-11-12-phase3a-rulings.md`) still bind all code (Q2).

## Rulings

- C1 [T7,T8,T10,T12,T14,T23] Route gains provider_name (from provider_accounts.provider); price lookup, generations.provider, HoldFor.provider, ledger rows and the overview all use it; the adapter id() is for logs only — else every FakeProvider submit gets no_route.
- C2 [T6,T8,T12,T15] only submit and reroute call ledger::lock (6000004, taken before any 7461001); release, settle and hold never take it; sweep uses one transaction per row — lock order, no deadlocks.
- C3 [T11,T12] a NoCredit answer to create calls fallback::try_next at once; if it Stays, Task 11's ops wait follows; Busy keeps the fallback_after count — else requests sit 24 h on an empty account.
- C4 [T12,T23] reroute releases the row's old hold inside the same transaction before would_pass(new) (or checks new - old) — the old hold must not count against the limit.
- C5 [T11] server migration 0004 adds generations.received_at timestamptz NOT NULL DEFAULT now(); ops waits count clock_timestamp() - received_at, never the laptop's created_at (Q26c).
- C6 [T4] Kie poll: code 422 ("recordInfo is null") -> ProviderError::Http { status: 422 }; on create/upload 422 stays Invalid.
- C7 [T15] worker submit on a state-0 row checks users.disabled first and cancels the row (state 4, hold released) before any upload — a switched-off person never spends.
- C8 [T18,T19] build Task 19 before Task 18 (Task 18's app-core STUCK test needs Task 19's Server rule).
- C9 [T24] walk step 9 keeps B's request queued by `provider set --label standin --max-in-flight 1` while A's #slow job runs, restored afterwards — never loosen the step.
- C10 [T7] the Karachi budget test uses Karachi's midnight today + 30 min (counts) and Karachi's yesterday 23:30 (does not) — no time-of-day dependence.
- C11 [T8,T12] long-retry tests use fakes answering Busy { retry_after: Some(10 ms) } (server_trouble honours it) or lower max_attempts; never loosen assertions.
- C12 [T10,T12] under test-util, adapters put in with set_adapter are pinned and never rebuilt by a rev bump.
- C13 [T8,T12] the claim RETURNING gains user_id, project_id (and what HoldFor needs); worker::Stop becomes pub(crate); testutil gains FakeProvider::{caps, ref_limits, auto_seconds, jobs} and route_to_as(provider, options, prices), each added by the first task that needs it.
- C14 [T11] Auth and NoCredit poll errors use queue::later until job_timeout + ops_wait (never spend attempts into a timeout while the provider may still charge).
- C15 [T17] Task 17 refetches models after Offline; Task 19 adds the Server variant later.
- C16 [T2] the test asserts no <id>.last*.jpg exists (the video's original stays under original/).
- C17 [T23,T24] add an e2e helper generating {duration: 5, resolution: "480p"}; the walk picks 5 s in the UI (manifest default 10 s would hold 0.90 > a 0.50 limit).
- C18 [T9,T13] the state-5 restart tests set state 5, provider_task_id NULL and clear the lease by SQL after the create, then restart.
- C19 [T12] follow the design: when any provider-only option is set, never fall back (Stay `option`), even if the next adapter has the option.
- C20 [T4,T9] in on_error the 409 check runs first (409 -> submit_unknown on every provider), before the non-idempotent 4xx rule.
- C21 [T1,T3,T4,T9,T20] new required trait methods get harmless default impls (FakeProvider keeps compiling); Task 4 updates cli.rs for add_provider's new signature; Task 9 adds an RFC 3339 parser dependency for expires_at; Task 20's Remote::last_frame gets a default impl; Task 1 adds local_ok to Providers::new's config.
- C22 [T6,T7] RefLimits and the ref_too_large sentence use decimal MB (n x 1,000,000); the hold margin enters estimate_usd once, never multiplied again after rounding.
- C23 [T1,T4] provider upload addresses (Revana upload_url, Kie upload_base/downloadUrl) also go through check_url and the plain client, not only a format check.
- C24 [T21] takes-live reads its key file from <out>/.env (default dev-data/live/.env).
- C25 [T20] the last frame (up to 50 MiB) downloads through the streamed .part path, not Remote::media's 20 MB in-memory cap.
- C26 [T5,T6] the "migrated from 0003" test uses a helper running a migrator holding only the first three migrations; sweep uses one transaction per row.
- Q1 [all] a test written as a stub in the plan gets real assertions; the plan's intent decides what.
- Q2 [all] phase 3a rulings (docs/plans/2026-11-12-phase3a-rulings.md) bind all code (Q15 lock order, Q22 cursor, Q23 idempotency key, Q32 units, C16, C18 ...).
- Q3 [T3] Task 3 also (a) adds the IPv6 prefixes NAT64 local-use 64:ff9b:1::/48, Teredo 2001::/32, discard 100::/64 and IPv4-translated ::ffff:0:a.b.c.d to net.rs's non-public set (with tests); (b) Revana::new (and Task 4's Kie::new) refuse a non-https base URL unless local_ok — the key must never travel over plain http — cheap.
- Q4 [all] speed-up (owner asked to finish fast): tasks are built in pairs with one review per pair; the ledger chain (T5-T8) is built in the worktree `<PROJECT_DIR>-ledger` on branch p3b-ledger (from 5e33ee4) in parallel with T3-T4 on phase3b-providers-ledger, merged back before T9. The controller keeps Postgres running: implementers never start or stop it (it is already up on 127.0.0.1:54329).
- Q5 [T8] settle before failing a row (unreadable output of a paid video): never release first — settle after release is a no-op by design. Also wrap the 0004 price_table carry-over jsonb_object_agg in COALESCE(..., '{}') (unshipped migration, safe to edit).
- Q6 [T11] Task 11 also maps a real HTTP 401/402/429 from Kie's body_of to Auth/NoCredit/Busy (same words as kie_code) so gateway answers wait instead of failing, and reads creditsConsumed given as a numeric string — cheap, from the Task 3+4 review.
- Q7 [T9] Task 9 also adds CREATE INDEX generations_open_holds ON generations (user_id) WHERE held_usd IS NOT NULL to 0004_ledger.sql (unshipped), and set_price refuses rates of 0 or less (a 0 hold would send max_cost_usd = 0, which Revana refuses) — cheap, from the Task 7+8 review.

## Deferred (minor, from the reviews)

- [T2] an orphan `.lastN.jpg` stays when processing fails; a stale one from an earlier attempt could be picked up.
- [T3,T4] a last frame that fails to download for a passing reason is skipped for good; the word "face" in a failure text is matched as a substring.
- [T5,T6] a database error in the start-up sweep stops the server's start (kept on purpose: fail safe for money); `billed_seconds` sums the input clips' milliseconds before rounding, so a hold can be up to 1 s short per extra clip.

## Fast mode

On 2026-11-13 the owner asked to skip all tests and finish the application as soon as possible. From then on:

- The last tested point is 9240c14: Tasks 1 to 8, built test-first and reviewed task by task, 470 Rust tests passing. Tasks 16 and 17 came with their own tests, written before the switch, but were not reviewed.
- Everything after that was built compile-only (no new tests, no test suite run, no review, Postgres never started), in parallel worktrees, and merged into `phase3b-providers-ledger` (ca28dfc): Tasks 9 to 15 and 18 to 22, the editor's cancel and the hourly balance (drift) check, and phases 4 (Drive archive), 5 (`takes` command line and skill) and 7 (installer and updates). Every merge passed `cargo check --workspace --tests` and `npm run build`.
- Not built: Task 23 (both providers, the ledger and the limits in one end-to-end test), Task 24 (the 3b walk-through and `docs/phase3b-results.md`) and C13's test helpers (`FakeProvider` caps and limits, `route_to_as`).
- Existing tests were kept compiling (call sites fixed, none deleted). Where a shape changed, the assertion was changed with it: the 3a upload test now expects one upload (uploads are reused, Task 9), two overview assertions follow the new overview (Task 14), and the client database's level is 5 (migrations `0004_outbox_spacing` and `0005_drive`).
- Migration numbers were split per branch so parallel work could not clash: server `0005` (3b), `0010` (Drive) and `0015` (command line); the gaps are on purpose.
- The rulings that shape tests (Q1, C9, C10, C11, C16, C17, C18, C26) still apply when the tests are written. To run them: `node tools/pg/pg.mjs start`, `cargo test --workspace --exclude takes-app`, then `npm test` in `app/`. Expect fixes, above all in timing-heavy tests.
