# Phase 3b: Real Providers, Spend Ledger and Routing Implementation Plan

**Goal:** The team server can send a request to the real Revana and Kie APIs, holds its estimated spend at submit, settles it at the provider's real charge, refuses a submit over a person's or the team's limit with one plain sentence, moves a request to the next provider when the first has no capacity (never sending it twice), and is safe to point at a real provider: bounded downloads, limited addresses, key rotation, account and user switches.

**Architecture:** Two adapters behind the existing `Provider` trait (`takes-providers`): Revana pinned to its OpenAPI names and a new Kie adapter (HTTP 200 with a body `code`, no idempotency key, multipart upload, credits). All network rules (which addresses a provider may send us to, how large a download may be) live in one module of that crate. The ledger is an append-only Postgres table written in the same transaction as the state change it belongs to (`hold` in `POST /v1/generations`, `release` + `settle` in `queue::succeeded`, `release` in `queue::fail`); caps are read under one advisory lock inside the submit transaction. Fallback is one transaction that releases the old hold, places the new one and re-points the row, and it only ever runs when the first provider has definitely no task. Everything is tested against the stand-in (pinned to the documented shapes) and against doc-derived fixtures; one opt-in tool makes the first real calls.

**Tech Stack:** as phase 3a (Rust 1.96, axum 0.8, tokio 1, sqlx 0.9 with `AssertSqlSafe` for non-static SQL, reqwest 0.13, clap 4, Postgres 17.9 portable, ffmpeg on the PATH, Tauri 2 / React 19 / Vitest). New: reqwest feature `multipart` (Kie upload), crate `ipnet` 2 (trusted proxies). Use the newest release inside the named major; if an API named here has moved, adapt and say so in the task report.

**Spec:** `docs/2026-11-11-takes-design.md` (sections 2, 5, 6, 7 "Managers", 8, 11, 12a). Also read: `docs/plans/ROADMAP.md`, `docs/plans/2026-11-12-phase3a-team-server.md` (Global Constraints, the API and copy tables: all still hold), `docs/plans/2026-11-12-phase3a-rulings.md` (every C- and Q-line binds this phase; "Carried to phase 3b" is mapped below), `docs/phase3a-results.md` ("Still open", "After the final review").

## Global Constraints

Everything in phase 3a's Global Constraints still holds (ports, folders, test commands, the quoted path with a space, no hard deletes, local commits only, PrintWindow screenshots only, stop only processes you started by PID and never kill by name except `takes-app.exe`, `takes-server.exe`, `takes-standin.exe`; never `msedgewebview2.exe`). In addition:

From the spec, verbatim:
- "Spend ledger per person, project, provider and model, recorded on the server from day one and never shown to editors; caps; provider keys never on laptops."
- "A model/provider pair cannot be switched on until it has a price (a missing price would escape budgets)."
- "Ledger rows are never edited: `hold` at submit (estimate), then `release` + `settle` at the provider's real charge, or `release` alone on failure. Caps are checked inside the submit transaction (settled + open holds)."
- "The ledger records the provider's actual charge, not the estimate." "Editors never see prices, estimates or spend anywhere in the app".
- "**Real cost on Kie:** the task record carries `creditsConsumed`; the ledger settles on that (credits × the USD rate of the last top-up). Revana returns `cost_usd`."
- "**Fallback:** \"Auto\" resends to the next provider only on busy/unavailable errors, only within the per-job ceiling, and never when provider-only options were set. Content refusals and input errors are never resent; the editor decides."
- "Options only one provider has appear under More only when the routed provider supports them."
- "Kie returns HTTP 200 on errors (read `code`); deletes uploads after 24 h and results after 14 days; allows about 20 new tasks per 10 s; has no idempotency key".
- "Until manager screens are designed, the model and provider routing, prices, caps and the Drive connection are set on the server (a config file, or the CLI with a manager token)."
- "provider keys and the Drive token encrypted on the server and never returned (managers see the last 4 characters)"; "append-only audit log".

Project rules added in this phase:
- **No real provider is called by any test, by the walk-through or by a default command.** The only code that may call one is `takes-live` (Task 21), and only with `--yes` and a key file the owner made. A worker never creates, opens, prints or copies `dev-data/live/.env`.
- A provider key, a session token, a password or a signed address never appears in a log line, an error text, an audit row, a fixture file, the results doc or a commit. Fixtures are scrubbed (Task 21 says how).
- No JSON the app receives, no local SQLite cell and no UI text carries a provider name, a task id, a price, an amount, a balance or the words of the ledger. `takes_core::wire::FORBIDDEN_KEYS` and the walk's word list still guard this; the over-limit sentence has no figure in it.
- Money is `numeric(12,6)` USD in Postgres and `f64` in Rust; a figure is bound as `$n::float8::numeric` (as `set_price` does) and never built into SQL text.
- Lock order, extended (Q15): per-editor submit lock (6000002) → ledger lock (6000004) → one `generations` row → the `seq` trigger's lock (7461001). The claim lock (6000003) is never held together with the ledger lock. A worker transaction still touches one `generations` row only.
- A request is sent to a second provider only when the first has **definitely no task** for it: the create call answered with a refusal, or the provider reported the task failed. Never after a time-out, a network error or `submit_unknown`.

Fixed values (added to 3a's table):

| Thing | Value |
|---|---|
| Provider ids | `revana`, `kie` |
| Real addresses | Revana `https://api.revana.si`; Kie API `https://api.kie.ai`, Kie upload host `https://kieai.redpandaai.co` |
| Model ids at the provider | Revana `seedance-2.5`; Kie `bytedance/seedance-2-5` |
| List prices, USD per second (design section 6; with video input in brackets) | Revana 480p 0.09 (0.06), 720p 0.21 (0.15); Kie 480p 0.14 (0.085), 720p 0.315 (0.19) |
| Kie credit | 1 credit = 0.005 USD unless the account's `usd_per_credit` says otherwise |
| Account options (`provider_accounts.options`) | `usd_per_credit` (Kie, required), `upload_base` (Kie, default the real upload host), `download_hosts` (array of host endings; empty = any public host), `hold_margin` (default 1.0) |
| Reference size limits | Revana: picture 30 MB, video 50 MB, sound 15 MB. Kie: picture 30 MB, video 200 MB, sound 15 MB |
| Auto duration, seconds held | Revana 5 (its default when `duration` is left out); Kie 30 (the model chooses 4 to 30) |
| Download limits | a result video at most 1 GiB (`TAKES_MAX_OUTPUT_BYTES`); a last frame at most 50 MiB; at most 3 redirects |
| Ops wait | a job whose provider account has a bad key, no credit or is switched off waits, re-tried every 60 s, for at most 24 h (`TAKES_OPS_WAIT_HOURS`); tests: 50 ms and 2 s |
| Fallback | after 3 busy answers on one account (`TAKES_FALLBACK_AFTER`; tests 2); the next account's hold may be at most 2.0 × the first hold (`TAKES_FALLBACK_FACTOR`) |
| Budget periods | `day` and `month`, by the calendar of `TAKES_BUDGET_TZ` (an IANA name, default `UTC`) |
| Sign-in limit per network address | 30 wrong tries in 15 minutes lock the address for 15 minutes; IPv6 is counted per /64; `TAKES_TRUSTED_PROXIES` (comma list of addresses or CIDR ranges, default empty) |
| Outbox retry spacing | after try n (1-based) the next try is `min(300, 5 × 2^n)` s later: 10, 20, 40, 80, 160, 300, 300; still 8 tries |
| Models fetch (app) | on the first round after start or after `Offline` ends, then at most every 10 minutes |
| New lock class | ledger `6_000_004` (`pg_advisory_xact_lock(6000004, 0)`) |
| New error codes on a generation | none: `provider_busy` / `busy` also covers "no credit" and "no route within the ceiling"; `cancelled` / `cancelled` (state 4) for a queued request of a switched-off person |
| Live run key file | `dev-data/live/.env` (`REVANA_API_KEY`, `KIE_API_KEY`, `KIE_USD_PER_CREDIT`); `dev-data/` is already git-ignored |

Copy (exact; added to 3a's table):

| Where | Sentence |
|---|---|
| `over_limit` (402), person, day | You have reached your limit for today. Ask your manager. |
| `over_limit` (402), person, month | You have reached your limit for this month. Ask your manager. |
| `over_limit` (402), team, day | Your team has reached its limit for today. Ask your manager. |
| `over_limit` (402), team, month | Your team has reached its limit for this month. Ask your manager. |
| `ref_too_large` (422) | A reference file is too large. Pictures up to {p} MB, videos up to {v} MB and sound up to {s} MB. |
| top bar label / its title (server answers but fails) | `Server trouble` / `The server has a problem. Your requests are kept and sent when it is fixed.` |
| `takes-live` without `--yes` | Add --yes to send these paid requests. |
| `takes-live` without a key file | No keys found. Put them in dev-data/live/.env first. |

Server API (added or changed):

| Route | Body → answer | Task |
|---|---|---|
| `POST /v1/generations` | as 3a; new refusals `over_limit` (402), `ref_too_large` (422) | 7 |
| `GET /v1/admin/overview` (manager) | → `{"users":[{"email","queued","active","done","failed","disabled","spent_day_usd","spent_month_usd","held_usd","limit_day_usd","limit_month_usd"}],"team":{"spent_day_usd","spent_month_usd","held_usd","limit_day_usd","limit_month_usd"},"accounts":[{"label","provider","enabled","key_last4","in_flight","last_fault","last_fault_at"}]}` (a limit is `null` when none is set) | 14 |
| `GET /v1/generations/{id}/last-frame` | → the JPEG of the owner's own video, 404 `not_found` when it has none | 20 |

Server commands (added or changed; all write an audit row, none prints a key):

| Command | Task |
|---|---|
| `price set --provider <p> --model <m> --per-second 480p=0.09 --per-second 720p=0.21 --video-input 480p=0.06 --video-input 720p=0.15` (`--video-input` is now per resolution) | 5 |
| `budget set --scope team\|user [--email <e>] --period day\|month --usd <n>`; `budget clear` (same selectors); `budget list` | 7 |
| `provider add --provider revana\|kie --label <l> --base-url <u> [--option k=v ...]`; `provider set --label <l> [--option k=v ...] [--max-in-flight n] [--per-10s n]`; `provider rotate-key --label <l>`; `provider disable\|enable --label <l>`; `provider list`; `provider balance --label <l>` | 10 |
| `route set --model <m> --account <l>` (first, as 3a); `route add --model <m> --account <l>` (last: the fallback); `route disable --model <m> --account <l>`; `route list --model <m>` | 12 |
| `user disable --email <e>`; `user enable --email <e>` | 15 |

Decisions this plan makes (the owner can overrule each):
1. **What of phase 6 is in 3b.** All of its build work: the second provider (Kie), routing by server config, fallback, budgets and caps. They share the ledger's transactions and the adapters' error words, and budgets without the real cost path could not be tested. Phase 6 keeps what needs a running team to be worth it: the hourly balance-against-ledger check (`drift` rows) with manager alerts, an editor-side cancel, and Kie's callback as a faster path than polling. `ROADMAP.md` is updated together with this plan.
2. **Both adapters are built; the face test picks the order, not the code.** Phase 0 was never run (no keys yet). `takes-live --refs <dir>` (Task 21) runs phase 0's cases through the real adapters, so the separate Node script of the phase 0 plan is no longer needed. Until the owner runs it, the development route is Revana first, Kie as the fallback (Revana is cheaper).
3. **The hold** is the list price from `price_table` × billed seconds × the account's `hold_margin`. Billed seconds = output seconds + seconds of input video (reference videos and the edit source), at the video-input rate when there is any input video. Auto duration holds the provider's auto seconds; an edit holds the source clip's length as its output. Revana gets the hold as `max_cost_usd`, so it can never charge more; its pricier backup routes are skipped unless the owner raises `hold_margin` (1.45 would allow them).
4. **Settle** is the provider's reported charge. When a provider reports none, the hold's amount is settled and the row says `"estimated": true`. A settle above the hold is recorded as it is and writes an audit row `settle_over_hold`.
5. **A paid video that later cannot be read** (`bad_output`) stays settled: the money was spent.
6. **Budgets** are in USD per person and for the whole team, per day and per month. A person's own row beats the default row for everyone; no row means no limit. Managers and admins are counted like everyone. A refusal fails the tile with the sentence above (HTTP 402, which the app's outbox already treats as a refusal: no client change).
7. **Fallback** follows `model_policy`'s order. It needs: a busy-class answer (busy, rate or concurrency limit, no credit, maintenance, no route within the ceiling) three times on the account, or the provider reporting the task failed for a busy-class reason; a next enabled account with a price; no provider-only option switched on that the next adapter lacks; references that fit the next provider's size limits; the new hold at most 2.0 × the old one and inside every budget. Otherwise the request keeps waiting on its account until `max_attempts`, then fails `provider_busy`.
8. **Uploaded references are reused** per provider account until shortly before they expire (Revana's `expires_at`; Kie 20 h), instead of once per request. The server still keeps its own copy and uploads again when the provider's copy is gone. Reason: Revana answers 409 when a resend with the same idempotency key has a different body, and a re-upload changes the address in the body.
9. **A provider that answers 409 to a create** (key used with another body) fails the request as `submit_unknown`; it is never sent again under a new key.
10. **Provider addresses.** A provider may only send the server to `https` addresses on public hosts (no private, loopback or link-local address, also after DNS and after each redirect); `download_hosts` can narrow that to named hosts once the live run has shown which hosts each provider uses. Loopback over `http` is allowed only with `TAKES_DEV=1` (the stand-in).
11. **Key trouble never fails a job quickly.** A refused key, no credit or a switched-off account makes a job wait (60 s steps, up to 24 h) and writes the account's `last_fault`; a rotated key is picked up without a restart.
12. **Switching a person off** revokes their sessions and cancels their requests that were never sent (state 4, hold released); videos already at a provider are finished and kept. Nothing is deleted.
13. **The last frame** Kie returns is kept on the server (`outputs` kind `last_frame`) and Download writes it beside the video as `<name>_last.jpg`. It is not shown in the app (the design has no place for it).
14. **Spend in the overview only.** The manager-only overview gains spend per person, for the team, and the provider accounts' health. Reports by project, provider and model (`takes cost`) stay in phase 5; the ledger already carries those columns.
15. **The claim "existence oracle"** from the rulings (a person can learn that some file hash is already on the server) is accepted: it is inherent to storing each file once, and a hash is 128 bits of the file's own content.
16. **Not in 3b:** the hourly drift check and alerts, cancel by an editor, Kie callbacks, draft mode, 1080p, MOV, manager screens, the `takes` CLI, Drive.

## Provider facts (read 2026-11-12)

Each line: the fact, then its source. "A" lines are assumptions the stand-in imitates; the live run (Task 21) confirms or corrects them, and a correction is a fix task, not a plan change.

Revana (sources: R1 `https://revana.si/llms.txt`, R2 `https://revana.si/openapi.json`, R3 `https://revana.si/docs.html`, R4 `https://revana.si/data/models.json`, `generated_at` 2026-11-11):
- Base `https://api.revana.si/v1`, `Authorization: Bearer <key>` (R1).
- `POST /v1/generations` body `{model, input, max_cost_usd (>0, at most 100, default 100), max_wait_s?, task?}`; header `Idempotency-Key` (at most 200 characters). Answers: 202 a Generation; 200 an idempotent replay; 400 `invalid_request`; 401 `unauthorized`; 402 `insufficient_credits`; 403 `account_disabled` | `generation_not_enabled` | `card_required`; 409 `idempotency_conflict` (same key, other body); 413 `body_too_large`; 422 `invalid_input` | `max_cost_exceeded` | `model_not_available`; 429 `rate_limited` | `concurrency_limit` with `Retry-After`; 503 `busy` | `model_unavailable` with `Retry-After`; 500 `server_error` (R2).
- Error body `{"error":{"code","message","request_id"}}` (R2).
- Generation: `id`, `object: "generation"`, `model`, `status` (`queued` | `running` | `succeeded` | `failed`), `output` (null until succeeded: `urls`, `duration_s`, `width`, `height`, `has_audio`), `quoted_usd`, `reserved_usd`, `cost_usd` (the charge once succeeded, 0 once failed, else null), `attempts`, `error` (null unless failed: `code`, `message`, `retryable`, and `reason` only with `content_policy`), `created_at`, `completed_at`. **There is no `progress` field** (R2).
- `error.code`: `content_policy`, `invalid_input`, `model_declined`, `reference_changed`, `max_cost_exceeded`, `model_busy`, `model_unavailable`, `timeout`, `all_routes_failed`, `review_required`, `processing_failed`. `error.reason`: `sexual`, `minors`, `copyright`, `real_person`, `other` (R2).
- After a generation has failed, its key keeps answering with the failed generation (R1). Failed generations are not charged (R1, R3).
- `POST /v1/generations/quote` (same body, free) → `{object: "quote", model, currency: "usd", quoted_usd, reserved_usd, estimated_seconds, available_usd?, enough_credit?}` (R2). **3a's stand-in used `/v1/quotes` and `cost_usd`: wrong, fixed in Task 3.**
- `GET /v1/balance` → `{object: "balance", currency: "usd", available_usd, held_usd, balance_usd, available_credits, held_credits, balance_credits, spent_usd?}` (R2). 100 credits = 1 USD (R1).
- `POST /v1/uploads` `{content_type, bytes (≥1), filename? (≤200)}` → 201 `{id: "upl_…", object: "upload", url, expires_at, upload_url, upload_method: "PUT", upload_headers, upload_expires_at, content_type, bytes, filename}`; PUT within an hour with exactly those headers; `url` is valid 14 days; limits picture 30 MB, video 50 MB, sound 15 MB; 413 `too_large`; 503 `uploads_unavailable` (R1, R2).
- `GET /v1/generations/{id}/content` → 302 to a short-lived file address, or 200 the file; 409 `not_ready`; 404 `not_found`; further files at `/content/{n}`, n from 2 (R2).
- Seedance input: `prompt` (1 to 30,000), `resolution` (`480p` | `720p` default | `1080p`), `duration` (4 to 30, default 5, not allowed with `video_url`), `aspect_ratio` (`16:9` default, `9:16`, `1:1`, `4:3`, `3:4`, `21:9`, `adaptive`), `audio` (default false), `image_url`, `end_image_url` (needs `image_url`), `image_urls` (1 to 30), `video_url` (4 to 30 s clip to edit), `video_urls` (1 to 10, 30 s total), `audio_urls` (1 to 10, 30 s total). Unknown fields are refused with 422 (R2).
- Prices per second: 480p 0.09 (0.06 with video input), 720p 0.21 (0.15); backup routes up to 0.128 and 0.286 (R4).
- No numeric rate limits are published; 429 `rate_limited` means too many requests in one second, `concurrency_limit` too many in progress (R3).
- A1: `output.urls` hold addresses that can be fetched as 3a does (with the key on Revana's own origin for the first hop only, then redirects without it). A2: the price of an edit is (source seconds + output seconds) × the video-input rate, as on Kie. A3: `model_declined` and `review_required` are content refusals.

Kie (sources: K1 `https://docs.kie.ai/market/bytedance/seedance-2-5.md`, K2 `https://docs.kie.ai/market/common/get-task-detail.md`, K3 `https://docs.kie.ai/file-upload-api/quickstart.md`, K4 `https://kie.ai/pricing`, K5 `https://docs.kie.ai/common-api/quickstart`):
- `POST https://api.kie.ai/api/v1/jobs/createTask`, `Authorization: Bearer <key>`, body `{model: "bytedance/seedance-2-5", callBackUrl?, input}` → HTTP 200 `{code: 200, msg: "success", data: {taskId}}`. The HTTP status is 200 also on failure; `code`: 401 bad key, 402 not enough credits, 422 and 500 "could not be processed", 429 rate limit, 455 maintenance, also 404, 433, 501, 505 (K1, K2).
- Input: `prompt` (≤ 20,480), `first_frame_url`, `last_frame_url` (needs the first), `reference_image_urls` (≤ 30; jpeg, png, webp; each under 30 MB), `reference_video_urls` (≤ 10; mp4, mov, mkv; each ≤ 200 MB, 2 to 30 s, 30 s together), `reference_audio_urls` (≤ 10; each ≤ 15 MB; 30 s together), `omni_reference_task_type` (`auto` | `reference` | `edit` | `extend`; `edit` needs a 4 to 30 s reference video, `aspect_ratio: "adaptive"` and `duration: -1`), `return_last_frame` (default false), `generate_audio` (default true), `resolution` (`480p` | `720p` default | `1080p`), `aspect_ratio` (… `adaptive` default), `duration` (4 to 30, `-1` = the model chooses, default 5), `output_format`, `web_search`, `draft`, `nsfw_checker`. Frames and references cannot be mixed (K1).
- `GET https://api.kie.ai/api/v1/jobs/recordInfo?taskId=` → `{code, msg, data: {taskId, model, state, param, resultJson, failCode, failMsg, costTime, completeTime, createTime, creditsConsumed}}`; `state`: `waiting` | `queuing` | `generating` | `success` | `fail`; `resultJson` is a JSON **string**: `{"resultUrls":[…]}`, and with `return_last_frame` `{"resultUrls":[…],"lastFrameUrl":[…]}` (a JPEG); an unknown task answers `code` 422 `recordInfo is null`. The example also shows `progress` and `updateTime` (not in the schema). Results are kept 14 days (K1, K2).
- Billing with a reference video: the lower per-second price × (reference video seconds + output seconds); pictures and sound add nothing; with `duration: -1` the generated length is billed (K1).
- Upload: `POST https://kieai.redpandaai.co/api/file-stream-upload`, multipart `file`, `uploadPath`, `fileName` → `{success, code: 200, msg, data: {fileName, filePath, downloadUrl, fileSize, mimeType, uploadedAt}}`; files are deleted after 24 h (K3).
- Price: from 17 credits per second = 0.085 USD (the 480p video-input rate); 1 credit ≈ 0.005 USD (K4). The six-row table is on the model page, not read; the design's figures are used.
- Credits: `GET https://api.kie.ai/api/v1/chat/credit` (K5). A4: it answers `{code: 200, msg, data: <credits as a number>}`.
- A5: "about 20 new tasks per 10 s" (design section 6; not found on the pages read). A6: a refused face arrives as free text in `failMsg`; the words of phase 0 (`real.?person|human|face|portrait|likeness|privacy`) mean `real_person`, and `policy|sensitive|violat|nsfw|copyright|moderat` mean a content refusal. A7: `lastFrameUrl` may be an array or one string. A8: `progress` is 0 to 100 when present. A9: the result and last-frame hosts are unknown until the live run prints them.

## Carried from phase 3a (every line has an owner)

| Carried item | Where |
|---|---|
| Reset `attempt` in `queue::save_task` and `queue::succeeded` (a retry budget per phase) | Task 8 |
| Provider-returned address host limits + download size cap | Task 1 (rule), Task 10 (`download_hosts`), Task 21 prints the real hosts |
| Download `Auth` treated as permanent | Task 11 (it waits instead) |
| Outbox try spacing | Task 18 |
| Sign-in lock per IP with a trusted proxy | Task 16 |
| `models()` only on connect and idle | Task 17 |
| Ops faults read as Offline | Task 19 (app), Tasks 11 and 14 (server: `last_fault`, overview) |
| Claim existence oracle | Decision 15 (accepted) |
| "Still open": real adapters, the assumed endpoints (`/v1/quotes`, `/v1/balance`, `data.downloadUrl`, Kie's states) | Tasks 3, 4 |
| "Still open": ledger at the three markers, budgets and caps, price tables, routing and fallback | Tasks 5 to 8, 12 |
| "Still open": balance checks | Task 10 (`provider balance` + snapshot); the hourly drift check is phase 6 (decision 1) |
| "Still open": cancel | Task 15 (server-side, for a switched-off person); an editor's cancel is phase 6 |

## Review Focus

1. **A provider that reports no charge, a zero charge, or more than was held.** The ledger must still close the hold exactly once and the caps must count what was really spent. Tests: Task 8 (`a_success_without_a_reported_charge_settles_the_hold`, `a_charge_above_the_hold_is_recorded_and_audited`).
2. **The same request arriving twice, or two people at the edge of the team limit at the same moment.** A replayed `client_key` must not hold twice, and two submits that together pass the limit must not both get through. Tests: Task 7 (`a_replayed_request_holds_once`, `two_people_at_the_edge_of_the_team_limit`).
3. **A provider that hands back an address inside the server's own network, a redirect to one, or an endless file.** Nothing is fetched and nothing fills the disk. Tests: Task 1 (`private_and_odd_addresses_are_refused`, `a_redirect_to_a_private_address_is_refused`, `a_download_stops_at_the_limit`).
4. **The first provider is slow or silent, not refusing.** A timed-out or `submit_unknown` request must never be sent to the second provider (two charges). Test: Task 12 (`a_timed_out_or_unknown_request_is_never_sent_elsewhere`).
5. **A key is rotated, or runs out of credit, while videos are in the making.** Running videos finish, waiting ones are sent once the key works, and nothing fails for good within the ops wait. Tests: Task 10 (`a_rotated_key_is_used_without_a_restart`), Task 11 (`a_bad_key_makes_jobs_wait_and_a_good_one_releases_them`, `a_finished_video_is_downloaded_after_the_key_is_fixed`).

## File Map

```
crates/providers/src/          lib.rs (trait: OutFile, FetchMax, RefLimits, new errors), net.rs (new: UrlRule, check_url, clients, download),
                               revana.rs (pinned), kie.rs (new)
crates/providers/tests/        net.rs, revana.rs, kie.rs, fixtures.rs, fixtures/{revana,kie}/*.json
crates/standin/src/            revana.rs, kie.rs, jobs.rs, lib.rs (pinned shapes, new hashtags, last frame, credit)
crates/server/migrations/      0004_ledger.sql
crates/server/src/             ledger.rs (new), budgets.rs (new), fallback.rs (new), netaddr.rs (new: client address behind proxies),
                               queue.rs, worker.rs, routing.rs, admin.rs, cli.rs, config.rs, http/{generations,overview,sessions,media,stream,mod}.rs
crates/server/tests/           ledger.rs, budgets.rs, settle.rs, uploads.rs, accounts.rs, ops_wait.rs, fallback.rs, overview.rs,
                               user_switch.rs, ip_limit.rs, kie_worker.rs (+ changes to routing.rs, submit.rs, poll_worker.rs)
crates/client-db/              migrations/0004_outbox_spacing.sql; src/sync.rs
crates/app-core/src/           remote.rs (RemoteError::Server), sync.rs (models on connect/idle, trouble state), drain.rs, download.rs
crates/devtools/src/           live.rs (new: plan, expected cost, scrub), bin/takes-live.rs (new)
crates/e2e/tests/              providers.rs (new)
app/src/                       project/TopBar.tsx (+ test), state/session.ts, lib/events.ts
tools/dev/stack.mjs, tools/walk3b/{walk.mjs,lib.mjs,lib.test.mjs}, deploy/{.env.example,README.md,Caddyfile}
docs/phase3b-results.md, docs/phase3b-screens/, docs/plans/ROADMAP.md
```

Run before every commit: `cargo test --workspace --exclude takes-app` (Postgres up: `node tools/pg/pg.mjs up`), and `npm test` in `app/` when front-end files changed.

---

### Task 1: Safe addresses and bounded downloads

**Files:**
- Create: `crates/providers/src/net.rs`, `crates/providers/tests/net.rs`
- Modify: `crates/providers/src/lib.rs`, `crates/providers/src/revana.rs`, `crates/providers/Cargo.toml`, `crates/server/src/routing.rs` (`build` call), `crates/server/src/admin.rs` (`build` call), `crates/server/src/worker.rs` (`retry_download`), `crates/server/src/config.rs`, `crates/server/src/testutil.rs` (`FakeProvider`)

**Interfaces:**
- Produces (`takes_providers`):

```rust
pub mod net {
    pub struct UrlRule { pub local_ok: bool, pub hosts: Vec<String> }      // hosts: lower-case host endings; empty = any public host
    impl UrlRule { pub fn from_options(options: &Value, local_ok: bool) -> UrlRule }   // reads options["download_hosts"]
    pub fn check_url(raw: &str, rule: &UrlRule) -> Result<Url, ProviderError>;         // Err(BadUrl(why)); `why` never repeats the address's query
    pub fn is_public(ip: IpAddr) -> bool;
    pub fn plain_client(rule: &UrlRule) -> Result<Client, String>;                     // no credentials, no automatic redirects, the checking resolver
    /// Streams `url` to `dest`. `api`: the keyed client and its origin, used for the first hop only when `url` is on that origin.
    pub async fn download(plain: &Client, api: Option<(&Client, &Url)>, url: &str, dest: &Path, rule: &UrlRule, max_bytes: u64) -> Result<(), ProviderError>;
}
pub struct FetchMax { pub video_bytes: u64, pub image_bytes: u64 }
// ProviderError gains: NoCredit, TooLarge { limit: u64 }, BadUrl(String)
// Provider::fetch_outputs gains a last parameter `max: &FetchMax`
pub fn build(provider: &str, base_url: &str, key: &str, options: &Value, local_ok: bool) -> Result<Arc<dyn Provider>, String>
```
- Rules of `check_url`: scheme `https`; `http` only when `local_ok` and the host is a loopback address or `localhost`; the names `localhost` and `*.localhost` count as loopback (refused without `local_ok`); no user name or password in the address; a host that is an IP literal must be `is_public` (not loopback, private, link-local, unspecified, multicast, broadcast, documentation, 100.64.0.0/10, IPv6 unique-local or link-local; an IPv4-mapped IPv6 address is judged as its IPv4), except loopback with `local_ok`; when `rule.hosts` is not empty the host must equal one entry or end with `.` + the entry (loopback with `local_ok` is exempt).
- `plain_client` installs a `reqwest::dns::Resolve` that drops every resolved address that is not `is_public` (loopback kept when `local_ok`); a name with no address left fails as a network error. `download` checks every hop with `check_url` (at most 3 redirects), refuses at once when `Content-Length` is above `max_bytes`, counts the bytes while streaming and stops with `TooLarge { limit }` when they pass it, and removes the partial file on any error.
- `Config` gains `max_output_bytes: u64` (default 1 GiB, `TAKES_MAX_OUTPUT_BYTES`) and `max_frame_bytes: u64` (50 MiB). The worker passes `FetchMax` from them; `routing::build` and `admin::add_provider` pass `cfg.dev` as `local_ok`.
- Worker: `retry_download` maps `TooLarge` and `BadUrl` to a definite no (`bad_output` / `unreadable`, the words in `provider_detail`), `NoCredit` to "may work later". (`Auth` changes in Task 11.)

- [ ] **Step 1: Write the failing tests** (`crates/providers/tests/net.rs`)

```rust
#[test]
fn private_and_odd_addresses_are_refused() {
    let strict = UrlRule { local_ok: false, hosts: vec![] };
    for bad in ["http://files.example/a.mp4", "ftp://files.example/a", "https://10.1.2.3/a", "https://192.168.0.5/a", "https://127.0.0.1/a",
                "https://169.254.169.254/latest", "https://[::1]/a", "https://[fd00::1]/a", "https://[::ffff:10.0.0.1]/a", "https://0.0.0.0/a",
                "https://100.64.1.1/a", "https://user:pw@files.example/a", "not a url", "https://localhost/a"] {
        assert!(matches!(check_url(bad, &strict), Err(ProviderError::BadUrl(_))), "{bad}");
    }
    assert!(check_url("https://files.example/a.mp4?sig=1", &strict).is_ok());
    // development: loopback over http is fine, other private addresses still are not
    let dev = UrlRule { local_ok: true, hosts: vec![] };
    assert!(check_url("http://127.0.0.1:8789/r/x.mp4", &dev).is_ok());
    assert!(check_url("http://10.1.2.3/r/x.mp4", &dev).is_err());
    // the refusal's words never repeat a signed query
    let Err(ProviderError::BadUrl(why)) = check_url("http://files.example/a.mp4?sig=SECRET", &strict) else { panic!() };
    assert!(!why.contains("SECRET"));
}
#[test]
fn a_host_list_narrows_it() {
    let rule = UrlRule::from_options(&json!({"download_hosts": ["Files.Example", "cdn.example.net"]}), false);
    assert!(check_url("https://files.example/a", &rule).is_ok());
    assert!(check_url("https://eu.cdn.example.net/a", &rule).is_ok());
    assert!(check_url("https://evilfiles.example/a", &rule).is_err());
    assert!(check_url("https://files.example.evil.org/a", &rule).is_err());
}
#[tokio::test]
async fn a_download_stops_at_the_limit() {
    // stand-in result (a tiny mp4 of n bytes): max_bytes n -> Ok and the file equals the sample;
    // max_bytes n - 1 -> Err(TooLarge { limit: n - 1 }) and no file is left at dest
    // a local server that streams without Content-Length past the limit -> Err(TooLarge), no file left
}
#[tokio::test]
async fn a_redirect_to_a_private_address_is_refused() {
    // a local server answering 302 Location: http://10.1.2.3/x  -> Err(BadUrl), and it was asked exactly once
    // four 302 hops in a row -> Err(Other("the provider redirected too many times"))
}
#[tokio::test]
async fn a_name_that_points_inside_is_not_resolved() {
    // plain_client(strict) GET https://localhost:9/ -> a network error (never a connection to 127.0.0.1); is_public table checked directly
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-providers --test net`.
- [ ] **Step 3: Implement** `net.rs`; move `Revana::download` onto `net::download`; thread `local_ok`, `FetchMax` and the new error variants through `build`, `fetch_outputs`, `FakeProvider`, `routing.rs`, `admin.rs`, `worker.rs` (every `match` on `ProviderError` names the new variants; no `_` arm).
- [ ] **Step 4: Run** — `cargo test --workspace --exclude takes-app` passes (the 3a tests still pass: the stand-in is on loopback and tests run with `dev: true`).
- [ ] **Step 5: Commit** — `git commit -m "feat(providers): limit provider addresses and bound downloads"`

### Task 2: Output files with a kind, and the last frame on the server

**Files:**
- Modify: `crates/providers/src/lib.rs`, `crates/providers/src/revana.rs`, `crates/server/src/queue.rs`, `crates/server/src/worker.rs`, `crates/server/src/testutil.rs`, `crates/server/tests/poll_worker.rs`
- Test: `crates/server/tests/poll_worker.rs`, unit tests in `queue.rs` and `worker.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")]
pub enum OutKind { Video, LastFrame }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutFile { pub kind: OutKind, pub url: String }
// Poll::Succeeded { files: Vec<OutFile>, cost_usd: Option<f64> }      (was `urls`)
// fetch_outputs(&self, task_id, files: &[OutFile], dest_dir, max) -> Vec<PathBuf>: `<n>.mp4` for Video (limit max.video_bytes),
//   `<n>.jpg` for LastFrame (limit max.image_bytes), n = the file's place in `files`
queue::succeeded(db, lease, files: &[OutFile], cost_usd: Option<f64>) -> Result<bool, sqlx::Error>   // saves {"files":[{"kind","url"}]} in provider_detail
queue::saved_files(provider_detail: Option<&str>) -> Vec<OutFile>   // also reads 3a's {"urls":[…]} as videos
worker::last_frame_path(media_dir: &Path, id: Uuid, n: usize) -> PathBuf   // <media>/original/<2 hex>/<id>.last<n>.jpg
```
- Worker: the first `Video` goes to `original_path`, further videos to `extra_path` (as 3a); each `LastFrame` to `last_frame_path` and becomes an `outputs` row of kind `last_frame`, `ord` = its number among the last frames from 0, with the width and height read by `image::image_dimensions`. A last frame that is empty or not a picture is not kept (one warning) and never fails the video. A result with no `Video` fails as `bad_output`.

- [ ] **Step 1: Write the failing tests**

```rust
// queue.rs unit
#[test]
fn saved_files_read_back_what_succeeded_wrote_and_the_old_shape() {
    // {"files":[{"kind":"video","url":"https://a/1"},{"kind":"last_frame","url":"https://a/2"}]} -> those two
    // {"urls":["http://a/1","http://a/2"]} -> two Video files; None, "", "{}", {"files":"x"} -> empty
}
// crates/server/tests/poll_worker.rs
#[tokio::test]
async fn a_last_frame_is_kept_as_its_own_output() {
    // FakeProvider answering Succeeded { files: [Video, LastFrame] } and writing a tiny mp4 + a 64x36 jpeg:
    // the row ends done; outputs has original(0), poster, preview, proxy and last_frame(ord 0, width 64, height 36, path ending ".last0.jpg");
    // the file is on disk; the generation's view (GET /v1/changes) has no key naming it
}
#[tokio::test]
async fn a_broken_last_frame_never_fails_the_video() {
    // LastFrame file is the text "<html>": the row ends done, no last_frame row, no file left under original/
}
#[tokio::test]
async fn a_result_without_a_video_is_bad_output() { /* files: [LastFrame] only -> state 3, bad_output / unreadable */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test poll_worker`.
- [ ] **Step 3: Implement.** `FakeProvider::succeeded(files: usize)` keeps its meaning (n videos); add `FakeProvider::succeeded_with(files: Vec<OutFile>)`.
- [ ] **Step 4: Run** — the whole workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): provider output files carry a kind; the last frame is kept"`

### Task 3: The Revana adapter and the stand-in pinned to Revana's real names

**Files:**
- Modify: `crates/standin/src/revana.rs`, `crates/standin/src/jobs.rs`, `crates/standin/tests/revana.rs`, `crates/providers/src/revana.rs`, `crates/providers/src/lib.rs`, `crates/providers/tests/revana.rs`
- Create: `crates/providers/tests/fixtures.rs`, `crates/providers/tests/fixtures/revana/{create_202,queued,running,succeeded,failed_real_person,failed_model_busy,quote,balance,upload,error_402,error_409,error_429}.json`

**Interfaces:**
- Produces: `Provider` gains `fn ref_limits(&self) -> RefLimits` (`pub struct RefLimits { pub image_bytes: u64, pub video_bytes: u64, pub audio_bytes: u64 }`; Revana 30 MB, 50 MB, 15 MB) and `fn auto_seconds(&self) -> u32` (Revana 5). `pub fn revana_poll(v: &Value) -> Result<Poll, ProviderError>` and `pub fn revana_error(status: u16, retry_after: Option<Duration>, body: &Value) -> ProviderError` (pure, used by the adapter and the fixture tests).
- Stand-in, Revana shape, now exactly as "Provider facts" says: create answers 202 (200 on a replay with the same body, 409 `idempotency_conflict` with another body); every error body has `request_id` (`req_` + 20 hex); the generation has `object`, `model`, `quoted_usd`, `reserved_usd`, `attempts`, `created_at`, `completed_at`, `output: null` until succeeded, `error: null` unless failed, `cost_usd` null → the charge → 0 when failed, and **no `progress`**; `POST /v1/generations/quote` → the Quote object (`/v1/quotes` is gone); `GET /v1/balance` → the Balance object with `available_usd: 100.0`; `POST /v1/uploads` answers 201 with every documented field and 413 `too_large` above the limits; a `max_cost_usd` below the job's price answers 422 `max_cost_exceeded`.
- New hashtags (both shapes unless said): `#down-revana` (Revana create always 503 `busy`, `Retry-After: 1`; Kie unaffected), `#down-kie` (Kie create always `code` 455; Revana unaffected), `#nocredit` (create: Revana 402 `insufficient_credits`, Kie `code` 402), `#inside` (succeeds, but the result address is `http://10.1.2.3/r.mp4`), `#late-busy` (accepted, then fails at 40 %: Revana `model_busy`, `retryable: true`; Kie `failCode "500"`, `failMsg "Service busy, please try again later"`).
- Adapter mapping. Create and other calls (`revana_error`): 429 and 503 → `Busy { retry_after }`; 402 → `NoCredit`; 401 and 403 → `Auth`; 422 `max_cost_exceeded` → `Busy { retry_after: None }`; 400, 413 and other 422 → `Invalid(message)`; 409 → `Http { status: 409, .. }`; anything else → `Http`. Poll (`revana_poll`): `queued` → `Queued`; `running` → `Running { progress: None }`; `succeeded` → `Succeeded { files: every output.urls entry as Video, cost_usd }`; `failed` by `error.code`: `content_policy` → `content_policy` / the reason word; `model_declined`, `review_required` → `content_policy` / `refused`; `invalid_input`, `reference_changed` → `invalid_input` / `invalid`; `model_busy`, `model_unavailable`, `all_routes_failed`, `max_cost_exceeded` → `provider_busy` / `busy`; `timeout` → `timeout` / `timeout`; anything else → `provider_error` / `error`; `detail` is always `code: reason-or-message`. `estimate` → `POST v1/generations/quote`, reads `quoted_usd`. `balance` → `available_usd`. `upload_reference` refuses a file above `ref_limits` with `Invalid` before any call.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/providers/tests/fixtures.rs — every fixture file has "_source": "<the doc URL it was written from>" and nothing secret
#[test]
fn revana_fixtures_parse_to_the_neutral_words() {
    // queued.json -> Poll::Queued; running.json -> Running { progress: None }
    // succeeded.json -> Succeeded { files: [Video "https://files.revana.example/out.mp4"], cost_usd: Some(0.36) }
    // failed_real_person.json -> Failed { code: "content_policy", reason: "real_person", .. }
    // failed_model_busy.json -> Failed { code: "provider_busy", reason: "busy", .. }
    // error_402.json (status 402) -> NoCredit; error_409.json (409) -> Http { status: 409, .. }; error_429.json (429, Retry-After 7) -> Busy { Some(7 s) }
    // 422 {"error":{"code":"max_cost_exceeded"}} -> Busy { None }; 403 account_disabled -> Auth; 422 invalid_input -> Invalid(message)
}
#[test]
fn no_fixture_holds_a_secret() { /* no file under tests/fixtures contains "Bearer ", "sk-", "api_key" or a query string after '?' longer than 0 */ }
// crates/providers/tests/revana.rs (through the stand-in) — the 3a tests updated, plus:
#[tokio::test]
async fn the_real_shapes_through_the_stand_in() {
    // submit -> id (the stand-in answered 202); the same key and body -> the same id; the same key, another prompt -> Err(Http { status: 409, .. })
    // poll never yields a progress; Succeeded has one Video file and cost_usd == Some(0.45) for 5 s at 480p
    // estimate == 0.45 (POST /v1/generations/quote); balance == 100.0
    // Job { max_cost_usd: Some(0.10), .. } for a 0.45 job -> Err(Busy { retry_after: None })
    // "#nocredit" -> Err(NoCredit); "#down-revana" -> Err(Busy { Some(1 s) }); "#late-busy" -> Failed { code: "provider_busy", .. }
    // "#inside" -> poll Succeeded, then fetch_outputs -> Err(BadUrl(_)) and nothing was written
}
#[tokio::test]
async fn a_reference_above_the_limit_is_refused_before_any_call() { /* a 31 MB png -> Err(Invalid(_)); stats.uploads == 0 */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-standin -p takes-providers`.
- [ ] **Step 3: Implement.** Write the fixtures by hand from R2's schemas (documented fields only, example values).
- [ ] **Step 4: Run** — the workspace passes (server tests that read the stand-in's cost or progress are updated to the guessed progress and the same costs).
- [ ] **Step 5: Commit** — `git commit -m "feat(providers): Revana adapter and stand-in pinned to the documented API"`

### Task 4: The Kie adapter

**Files:**
- Create: `crates/providers/src/kie.rs`, `crates/providers/tests/kie.rs`, `crates/providers/tests/fixtures/kie/{create_ok,create_402,create_429,waiting,generating,success,success_last_frame,fail_face,fail_other,unknown_task,upload,credit}.json`
- Modify: `crates/providers/src/lib.rs` (`build` knows `kie`), `crates/providers/Cargo.toml` (reqwest `multipart`), `crates/providers/tests/fixtures.rs`, `crates/standin/src/kie.rs`, `crates/standin/src/lib.rs`, `crates/standin/tests/kie.rs`, `crates/server/src/admin.rs` (`add_provider` takes `options`)

**Interfaces:**
- Consumes: `net::{UrlRule, plain_client, download}`, `OutFile`, `RefLimits`.
- Produces: `pub fn kie_body(job: &Job) -> Value`, `pub fn kie_poll(body: &Value, usd_per_credit: f64) -> Result<Poll, ProviderError>`, `pub fn kie_code(code: i64, msg: &str) -> ProviderError`; `build("kie", base_url, key, options, local_ok)`; `admin::add_provider(db, cfg, provider, label, base_url, key, options: &Value)`.
- Options: `usd_per_credit` (a number above 0; `build` answers `Err("a Kie account needs usd_per_credit")` without it), `upload_base` (default `https://kieai.redpandaai.co`; checked with `check_url`), `download_hosts`.
- `kie_body`: `{"model": "bytedance/seedance-2-5", "input": {...}}`, no `callBackUrl`. `input`: `prompt`; `first_frame_url` (role `start`); `last_frame_url` (`end`); `reference_image_urls` (`image`, in order); `reference_video_urls` (`video`); `reference_audio_urls` (`audio`); `resolution`; `aspect_ratio` (`auto` → `adaptive`); `duration` (the number; `auto` → `-1`); `generate_audio` (the neutral `sound`, always sent); `return_last_frame: true` and `web_search: true` only when the neutral parameter is true. Mode `edit`: the `source` goes first in `reference_video_urls`, `omni_reference_task_type: "edit"`, `aspect_ratio: "adaptive"`, `duration: -1`. Empty arrays are left out.
- Adapter: `id()` `"kie"`; `caps()` `["return_last_frame", "web_search"]`; `idempotent_submit()` false; `ref_limits()` 30 MB, 200 MB, 15 MB; `auto_seconds()` 30. Every answer is read as JSON and judged by the body's `code` (a non-JSON or non-200 HTTP answer → `Http { status }`). `kie_code`: 401 → `Auth`; 402 → `NoCredit`; 429, 455 → `Busy { None }`; 422 → `Invalid(msg)`; other → `Http { status: code, .. }`. Upload: multipart `file`, `uploadPath` = `takes`, `fileName` → `data.downloadUrl` (checked with `check_url`). Poll (`kie_poll`): `waiting`, `queuing` → `Queued`; `generating` → `Running { progress: data.progress when it is a number 0..=100 }`; `success` → parse the `resultJson` string: every `resultUrls` entry a `Video`, every `lastFrameUrl` entry (an array, or one string) a `LastFrame`, `cost_usd` = `creditsConsumed × usd_per_credit` when `creditsConsumed` > 0, else `None`; no `resultUrls` → `Other`; `fail` → by `failMsg` (assumption A6): the face words → `content_policy` / `real_person`; the policy words → `content_policy` / `refused`; `busy|overload|capacity|try again` → `provider_busy` / `busy`; else `provider_error` / `error`; `detail` = `failCode: failMsg`. `fetch_outputs`: plain client only (the key never leaves `api.kie.ai` and the upload host). `estimate`: computed locally is not possible here: answers `Err(Other("Kie has no quote"))` (the server never calls it). `balance`: `GET api/v1/chat/credit` → `data × usd_per_credit`.
- Stand-in, Kie shape: the upload answer has every documented field; `recordInfo` adds `model`, `param`, `costTime`, `createTime`, `completeTime`, `progress`; with `input.return_last_frame` true the `resultJson` has `lastFrameUrl: ["<files>/r/<id>.jpg"]` (a JPEG the stand-in makes from the sample's first frame at start); an unknown task answers `code` 422 `recordInfo is null`; `GET /api/v1/chat/credit` → `{code: 200, msg: "success", data: 20000}`.
- Worker rule changed here (ruling C16 kept): on a submit to a provider without idempotency, `Network`, `Other` and `Http` with a status of 500 or more fail as `submit_unknown`; `Http` with a 4xx status is a definite refusal and fails as `provider_error` / `error`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/providers/tests/kie.rs
#[test]
fn bodies_by_mode() {
    assert_eq!(kie_body(&job("text", json!({"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[])),
        json!({"model": "bytedance/seedance-2-5", "input": {"prompt": "p", "resolution": "480p", "aspect_ratio": "9:16", "duration": 6, "generate_audio": false}}));
    // frames: start + end, aspect auto -> first_frame_url U1, last_frame_url U2, aspect_ratio "adaptive"
    // refs: 2 images, 1 video, 1 audio -> reference_image_urls [U1, U2], reference_video_urls [U3], reference_audio_urls [U4]
    // edit: source + 1 image, duration 8 -> reference_video_urls [U1], reference_image_urls [U2], omni_reference_task_type "edit",
    //       aspect_ratio "adaptive", duration -1
    // duration "auto" -> duration -1; return_last_frame true -> "return_last_frame": true; false or absent -> no such key; same for web_search
}
#[tokio::test]
async fn a_job_through_the_stand_in() {
    // upload_reference(png) -> a url on the stand-in's file host; submit twice -> two different task ids (no idempotency; stats.jobs == 2)
    // poll walks Queued -> Running -> Succeeded { files: [Video], cost_usd: Some(0.45) } for 5 s at 480p with usd_per_credit 0.005
    // with return_last_frame true -> files == [Video, LastFrame]; fetch_outputs -> 0.mp4 equal to the sample and 1.jpg that image_dimensions reads
    // balance == 100.0 (20000 credits x 0.005); stats.key_on_file_host == 0
}
#[tokio::test]
async fn refusals_busy_credit_and_auth() {
    // "#fail" -> Failed { code: "content_policy", reason: "real_person" }; "#refuse" -> content_policy / refused; "#error" -> provider_error / error
    // "#late-busy" -> provider_busy / busy; "#busy" -> Err(Busy { None }); "#down-kie" -> Err(Busy { None }); "#nocredit" -> Err(NoCredit)
    // a wrong key -> Err(Auth) on submit, poll, upload and balance; poll of "nope" -> Err(Http { status: 422, .. })
}
#[test]
fn build_knows_both_and_kie_needs_its_rate() {
    assert!(build("kie", "https://api.kie.ai", "k", &json!({"usd_per_credit": 0.005}), false).is_ok());
    assert_eq!(build("kie", "https://api.kie.ai", "k", &json!({}), false).err().unwrap(), "a Kie account needs usd_per_credit");
    assert_eq!(build("nope", "https://x.example", "k", &json!({}), false).err().unwrap(), "unknown provider nope");
}
// crates/providers/tests/fixtures.rs
#[test]
fn kie_fixtures_parse_to_the_neutral_words() {
    // success.json (resultJson a string, creditsConsumed 112) -> Succeeded { files: [Video], cost_usd: Some(0.56) }
    // success_last_frame.json -> [Video, LastFrame]; also when lastFrameUrl is one string
    // waiting.json -> Queued; generating.json (progress 40) -> Running { Some(40) }; without progress -> Running { None }
    // fail_face.json -> content_policy / real_person; fail_other.json -> provider_error / error; unknown_task.json -> Http { status: 422, .. }
    // create_402.json -> NoCredit; create_429.json -> Busy { None }
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-providers -p takes-standin`.
- [ ] **Step 3: Implement.** The key lives only in the adapter's `api` client (also used for the upload host); it is in no error text.
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(providers): the Kie adapter"`

### Task 5: The ledger schema and prices per resolution

**Files:**
- Create: `crates/server/migrations/0004_ledger.sql`, `crates/server/tests/ledger.rs`
- Modify: `crates/server/src/admin.rs` (`set_price`), `crates/server/src/cli.rs` (`price set`), `crates/server/src/testutil.rs` (`route_to`, `with_standin`), `crates/server/tests/schema.rs`, `crates/server/tests/routing.rs`, `tools/dev/stack.mjs`, `tools/walk3a/walk.mjs` (the changed `price set` arguments)

**Interfaces:**
- Produces the tables below and `admin::set_price(db, provider, model, usd_per_second: &[(&str, f64)], video_input: &[(&str, f64)])` (`video_input` empty, or one entry per resolution of the model; 422 `bad_price` otherwise).

```sql
-- 0004_ledger.sql
ALTER TABLE price_table ADD COLUMN video_input jsonb NOT NULL DEFAULT '{}';     -- USD per second by resolution when there is input video
UPDATE price_table SET video_input = (SELECT jsonb_object_agg(k, video_input_usd_per_second) FROM jsonb_object_keys(usd_per_second) AS k)
 WHERE video_input_usd_per_second > 0;                                          -- the old single figure is not read any more
ALTER TABLE provider_accounts ADD COLUMN rev int NOT NULL DEFAULT 0, ADD COLUMN last_fault text, ADD COLUMN last_fault_at timestamptz;
ALTER TABLE generations ADD COLUMN held_usd numeric(12,6);                      -- the open hold's amount (NULL: none); never sent to a laptop

CREATE TABLE usage_ledger (
  id bigserial PRIMARY KEY,
  at timestamptz NOT NULL DEFAULT now(),
  kind text NOT NULL CHECK (kind IN ('hold','release','settle','drift')),
  hold_id bigint REFERENCES usage_ledger,          -- on a release and a settle: the hold it closes
  generation_id uuid REFERENCES generations,
  user_id uuid REFERENCES users,
  project_id uuid REFERENCES projects,
  provider_account_id uuid REFERENCES provider_accounts,
  provider text, model text,
  actor text NOT NULL DEFAULT 'human',
  amount_usd numeric(12,6) NOT NULL CHECK (amount_usd >= 0),
  detail jsonb NOT NULL DEFAULT '{}',
  CHECK ((kind IN ('release','settle')) = (hold_id IS NOT NULL))
);
CREATE UNIQUE INDEX usage_ledger_closes ON usage_ledger (hold_id, kind) WHERE kind IN ('release','settle');
CREATE INDEX usage_ledger_generation ON usage_ledger (generation_id);
CREATE INDEX usage_ledger_settled_user ON usage_ledger (user_id, at) WHERE kind = 'settle';
CREATE INDEX usage_ledger_settled_at ON usage_ledger (at) WHERE kind = 'settle';
CREATE FUNCTION ledger_append_only() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'usage_ledger is append-only'; END $$;
CREATE TRIGGER usage_ledger_append_only BEFORE UPDATE OR DELETE ON usage_ledger FOR EACH ROW EXECUTE FUNCTION ledger_append_only();
CREATE TRIGGER usage_ledger_no_truncate BEFORE TRUNCATE ON usage_ledger FOR EACH STATEMENT EXECUTE FUNCTION ledger_append_only();

CREATE TABLE budgets (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  scope text NOT NULL CHECK (scope IN ('team','user')),
  user_id uuid REFERENCES users,                    -- scope 'user': NULL is the default for everyone
  period text NOT NULL CHECK (period IN ('day','month')),
  limit_usd numeric(12,2) NOT NULL CHECK (limit_usd >= 0),
  enabled boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now(),
  CHECK (scope = 'user' OR user_id IS NULL),
  UNIQUE NULLS NOT DISTINCT (scope, user_id, period)
);
CREATE TABLE provider_uploads (                     -- a reference already at a provider, reusable until expires_at
  provider_account_id uuid NOT NULL REFERENCES provider_accounts,
  ref_id uuid NOT NULL REFERENCES ref_files,
  url text NOT NULL, expires_at timestamptz NOT NULL, created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (provider_account_id, ref_id)
);
CREATE TABLE provider_balance_snapshots (
  id bigserial PRIMARY KEY, provider_account_id uuid NOT NULL REFERENCES provider_accounts,
  at timestamptz NOT NULL DEFAULT now(), balance_usd numeric(14,6) NOT NULL
);
CREATE TABLE login_ip_failures (
  ip inet PRIMARY KEY, failures int NOT NULL DEFAULT 0, locked_until timestamptz, last_failed_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX login_ip_failures_last_failed ON login_ip_failures (last_failed_at);
```

- Harness prices become the list prices: `route_to` and `with_standin` call `set_price(.., &[("480p", 0.09), ("720p", 0.21)], &[("480p", 0.06), ("720p", 0.15)])`.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/ledger.rs`, `schema.rs`)

```rust
#[tokio::test]
async fn the_ledger_is_append_only_and_a_hold_closes_once() {
    // insert a hold; UPDATE, DELETE and TRUNCATE on usage_ledger all fail with "usage_ledger is append-only"
    // a release for the hold inserts; a second release for the same hold fails (unique); a settle for it inserts once
    // a release without hold_id and a hold with hold_id both fail the CHECK; amount_usd -1 fails
}
#[tokio::test]
async fn prices_are_per_resolution_for_input_video() {
    // set_price(revana, seedance-2.5, [480p 0.09, 720p 0.21], [480p 0.06, 720p 0.15]) -> the row's video_input == {"480p":0.06,"720p":0.15}
    // video_input naming only 480p -> 422 bad_price; empty video_input is allowed; the audit row has both maps
    // a database migrated from 0003 with video_input_usd_per_second 0.03 reads video_input == {"480p":0.03,"720p":0.03}
}
#[tokio::test]
async fn budgets_hold_one_row_per_scope_person_and_period() {
    // (team, NULL, day) twice -> unique violation; (user, NULL, day) and (user, U, day) both insert; (team, U, day) fails the CHECK
}
// crates/server/tests/schema.rs: the table list gains the five new tables; generation views never read held_usd
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test ledger --test schema`.
- [ ] **Step 3: Implement.** CLI: `--video-input 480p=0.06` repeats like `--per-second`. Update `stack.mjs` and the 3a walk's `price set` calls and run `node --test tools/dev/*.test.mjs tools/walk3a/*.test.mjs`.
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): ledger, budget and upload tables; input-video prices per resolution"`

### Task 6: The ledger: estimates, holds, settles, releases

**Files:**
- Create: `crates/server/src/ledger.rs`
- Modify: `crates/server/src/lib.rs` (`pub mod ledger`), `crates/server/tests/ledger.rs`

**Interfaces:**
- Consumes: the tables of Task 5.
- Produces (`takes_server::ledger`):

```rust
pub const LEDGER_LOCK_CLASS: i32 = 6_000_004;
pub struct Price { pub per_second: HashMap<String, f64>, pub video_input: HashMap<String, f64> }
pub struct JobFacts<'a> { pub mode: &'a str, pub resolution: &'a str, pub duration_s: Option<u32> /* None: auto */, pub input_video_ms: u64 }
pub fn billed_seconds(f: &JobFacts, auto_seconds: u32) -> u32;
pub fn estimate_usd(p: &Price, f: &JobFacts, auto_seconds: u32, margin: f64) -> Result<f64, String>;
pub async fn price(db: impl PgExecutor<'_>, provider: &str, model: &str) -> Result<Option<Price>, sqlx::Error>;
pub struct HoldFor<'a> { pub generation: Uuid, pub user: Uuid, pub project: Uuid, pub account: Uuid, pub provider: &'a str, pub model: &'a str, pub actor: &'a str }
pub async fn lock(tx: &mut PgConnection) -> Result<(), sqlx::Error>;                       // pg_advisory_xact_lock(6000004, 0)
pub async fn hold(tx: &mut PgConnection, h: &HoldFor<'_>, amount_usd: f64) -> Result<i64, sqlx::Error>;   // inserts the hold, sets generations.held_usd
pub async fn release(tx: &mut PgConnection, generation: Uuid, why: &str) -> Result<bool, sqlx::Error>;    // false: no open hold (nothing written)
pub async fn settle(tx: &mut PgConnection, generation: Uuid, cost_usd: Option<f64>) -> Result<Option<f64>, sqlx::Error>;  // release + settle; None: no open hold
pub async fn open_hold(db: impl PgExecutor<'_>, generation: Uuid) -> Result<Option<(i64, f64)>, sqlx::Error>;
pub async fn sweep(db: &PgPool) -> Result<u64, sqlx::Error>;    // closes holds of rows already done (settle) or failed/cancelled (release); returns how many
```
- `billed_seconds`: output = `duration_s`, or for `None` `auto_seconds`, or in mode `edit` the input video's length rounded up; billed = output + input video seconds rounded up. `estimate_usd`: rate = `video_input[resolution]` when `input_video_ms > 0` (falling back to `per_second[resolution]` when that map has no entry), else `per_second[resolution]`; amount = billed × rate × margin, rounded **up** to 4 decimals (a product within 1e-9 of a 4-decimal figure is that figure, so 4 × 0.09 is 0.36 and not 0.3601); `Err` when the resolution has no price. `release` and `settle` find the open hold through `generations.held_usd IS NOT NULL` and the newest hold row of the generation without a release, write their rows with `ON CONFLICT DO NOTHING` on `usage_ledger_closes`, and set `held_usd = NULL`; both are safe to call twice. `settle(.., None)` settles the hold's own amount with `detail {"estimated": true}`; a settle above the hold writes the audit row `settle_over_hold` (`detail`: hold, charge). `sweep` is called once at server start (`lib.rs::start`) and logs how many it closed.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/ledger.rs`, added)

```rust
fn list() -> Price { /* per_second {480p: 0.09, 720p: 0.21}, video_input {480p: 0.06, 720p: 0.15} */ }
#[test]
fn estimates_at_list_prices() {
    let f = |mode, res, d, ms| JobFacts { mode, resolution: res, duration_s: d, input_video_ms: ms };
    assert_eq!(estimate_usd(&list(), &f("text", "480p", Some(4), 0), 5, 1.0), Ok(0.36));
    assert_eq!(estimate_usd(&list(), &f("text", "720p", Some(10), 0), 5, 1.0), Ok(2.10));
    assert_eq!(estimate_usd(&list(), &f("text", "480p", None, 0), 5, 1.0), Ok(0.45));          // auto on Revana
    assert_eq!(estimate_usd(&list(), &f("text", "480p", None, 0), 30, 1.0), Ok(2.70));         // auto on Kie
    assert_eq!(estimate_usd(&list(), &f("refs", "480p", Some(6), 9_200), 5, 1.0), Ok(0.96));   // (6 + 10) x 0.06
    assert_eq!(estimate_usd(&list(), &f("edit", "720p", None, 8_000), 5, 1.0), Ok(2.40));      // (8 + 8) x 0.15
    assert_eq!(estimate_usd(&list(), &f("text", "480p", Some(4), 0), 5, 1.45), Ok(0.522));
    assert!(estimate_usd(&list(), &f("text", "1080p", Some(4), 0), 5, 1.0).is_err());
}
#[tokio::test]
async fn hold_then_settle_then_nothing_is_open() {
    // hold(0.36) -> one hold row, generations.held_usd == 0.36, open_hold == Some((id, 0.36))
    // settle(Some(0.31)) -> Some(0.31): a release (0.36) and a settle (0.31) row, both with hold_id, held_usd NULL, open_hold None
    // settle again -> None and no new rows; release -> false and no new rows
}
#[tokio::test]
async fn a_release_alone_on_failure() { /* hold(0.36); release("failed") -> true: one release row with detail.why "failed", no settle; again -> false */ }
#[tokio::test]
async fn a_settle_without_a_reported_charge_and_one_above_the_hold() {
    // settle(None) -> Some(0.36), detail.estimated == true
    // another generation: hold 0.36, settle(Some(0.50)) -> Some(0.50) and audit_log has settle_over_hold with hold 0.36 and charge 0.50
}
#[tokio::test]
async fn the_sweep_closes_holds_of_finished_rows() {
    // a row forced to state 3 with an open hold -> released; a row in state 2 with provider_cost_usd 0.4 and an open hold -> settled at 0.4;
    // a row in state 1 with an open hold is untouched; sweep returns 2
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test ledger`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): the spend ledger's estimates, holds, settles and releases"`

### Task 7: The hold and the limits at submit, and the budget commands

**Files:**
- Create: `crates/server/src/budgets.rs`, `crates/server/tests/budgets.rs`
- Modify: `crates/server/src/http/generations.rs` (the `// 3b: hold` marker), `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/src/config.rs` (`budget_tz`), `crates/server/src/lib.rs` (startup check of the time zone), `crates/server/tests/submit.rs`

**Interfaces:**
- Consumes: `ledger::{lock, price, estimate_usd, hold, JobFacts, HoldFor}`, `Provider::{ref_limits, auto_seconds}`.
- Produces:

```rust
// budgets.rs
#[derive(Debug, Clone, Copy, PartialEq)] pub enum Scope { Team, User }
#[derive(Debug, Clone, Copy, PartialEq)] pub enum Period { Day, Month }
pub struct Over { pub scope: Scope, pub period: Period }
pub struct Spend { pub day_usd: f64, pub month_usd: f64, pub held_usd: f64 }     // settled since the period began; open holds (all of them)
pub async fn spend_of(db: impl PgExecutor<'_>, user: Option<Uuid>, tz: &str) -> Result<Spend, sqlx::Error>;   // None: the team
pub async fn limits_of(db: impl PgExecutor<'_>, user: Option<Uuid>) -> Result<(Option<f64>, Option<f64>), sqlx::Error>;  // (day, month)
/// Call with the ledger lock held. The first limit that `add_usd` would pass, checked in this order: person day, person month, team day, team month.
pub async fn would_pass(tx: &mut PgConnection, user: Uuid, add_usd: f64, tz: &str) -> Result<Option<Over>, sqlx::Error>;
pub fn over_limit(o: Over) -> ApiError;      // 402 over_limit with the exact sentence
// admin.rs
pub async fn set_budget(db, scope: Scope, email: Option<&str>, period: Period, usd: f64) -> Result<(), ApiError>;
pub async fn clear_budget(db, scope: Scope, email: Option<&str>, period: Period) -> Result<bool, ApiError>;   // enabled = false; false: there was none
pub async fn list_budgets(db) -> Result<Vec<String>, ApiError>;   // one line each: "team day 150.00", "user * month 300.00", "user a@x day 25.00"
```
- A limit is passed when `settled in the period + open holds + add_usd > limit`. A person's limits: their own enabled row for the period, else the enabled default row (`user_id` NULL), else none. Period starts are `date_trunc(period, now() AT TIME ZONE tz) AT TIME ZONE tz`.
- In `submit`, after step 5 and before the transaction: the input video milliseconds are summed from the server's own `ref_files.duration_ms` of the references with role `video` or `source`; each reference's `bytes` is checked against `route.provider.ref_limits()` by its kind (422 `ref_too_large` with the provider's own three figures in whole MB); the price is read (`no_route` when the pair has none). In the transaction, where the marker is, after the active count: `ledger::lock`, `would_pass` (a hit → rollback and `over_limit`), then the insert, then `ledger::hold` with the estimate × the account's `hold_margin` (`options.hold_margin`, default 1.0, at least 1.0). A replayed `client_key` returns before any of this. The estimate needs the account's options: `Route` gains `pub hold_margin: f64`.
- `Config` gains `budget_tz: String` (`TAKES_BUDGET_TZ`, default `UTC`); `start` refuses to run when Postgres does not know the zone ("TAKES_BUDGET_TZ is not a time zone Postgres knows").
- CLI: `budget set`, `budget clear`, `budget list` as in the commands table; `--email` is required for scope `user` only when a person's own limit is meant (without it: the default for everyone); it is refused with scope `team`. Audit: `budget_set`, `budget_cleared` (scope, person, period, figure).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/budgets.rs`)

```rust
#[tokio::test]
async fn a_submit_places_one_hold_at_the_list_price() {
    // with_standin; a 5 s 480p text request -> 201; usage_ledger has exactly one row: kind hold, amount 0.45, the editor, the project, provider "revana",
    // model "seedance-2.5", the account; generations.held_usd == 0.45; the answer (and GET /v1/changes) has none of FORBIDDEN_KEYS and no "held"
}
#[tokio::test]
async fn a_replayed_request_holds_once() { /* the same client_key twice -> 201 then 200; one hold row */ }
#[tokio::test]
async fn a_person_over_their_day_limit_is_refused_with_the_sentence() {
    // set_budget(User, Some(editor), Day, 1.00); two 5 s 480p requests pass (0.90 held); the third -> 402 over_limit,
    // message == "You have reached your limit for today. Ask your manager."; no row and no hold were written for it; the message has no digit and no "$"
    // another editor (no row, no default) still gets 201
}
#[tokio::test]
async fn the_default_applies_until_a_person_has_their_own() {
    // set_budget(User, None, Month, 0.50) -> editor A's second request -> "…for this month…"; set_budget(User, Some(A), Month, 5.00) -> A passes again
    // clear_budget(User, Some(A), Month) -> A is refused again (the default is back)
}
#[tokio::test]
async fn settled_spend_counts_and_yesterday_does_not() {
    // a settle of 0.95 dated now + a 1.00 day limit -> a 0.45 request is refused; the same settle dated 26 h ago -> accepted;
    // with budget_tz "Asia/Karachi" a settle dated yesterday 20:00 UTC (today 01:00 there) counts as today
}
#[tokio::test]
async fn two_people_at_the_edge_of_the_team_limit() {
    // team day limit 0.50; two editors submit a 0.45 request at the same instant (tokio::join!), 20 rounds on fresh keys with the holds released between:
    // every round has exactly one 201 and one 402 "Your team has reached its limit for today. Ask your manager."
}
#[tokio::test]
async fn a_reference_too_large_for_the_provider_is_refused_in_plain_words() {
    // a ref_files row of kind video with bytes 60 MB routed to Revana -> 422 ref_too_large,
    // "A reference file is too large. Pictures up to 30 MB, videos up to 50 MB and sound up to 15 MB."
}
#[tokio::test]
async fn input_video_raises_the_hold() { /* refs mode, 6 s 480p, one 9.2 s reference video -> hold 0.96 */ }
#[tokio::test]
async fn the_budget_commands() {
    // cli::run(budget set --scope team --period day --usd 150) -> "team limit per day set"; list -> ["team day 150.00"];
    // --scope team --email a@x -> an error naming the rule; --usd -1 -> an error; clear -> "team limit per day cleared", then list is empty; audit rows exist
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test budgets`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes (`submit.rs` tests now also see a hold row; update the two that count rows).
- [ ] **Step 5: Commit** — `git commit -m "feat(server): hold at submit, limits per person and team, budget commands"`

### Task 8: Settle and release in the queue, the per-job ceiling, a retry budget per phase

**Files:**
- Modify: `crates/server/src/queue.rs` (`fail`, `succeeded`, `save_task`, `downloaded`), `crates/server/src/worker.rs` (the `// 3b: hold` marker in `submit`)
- Create: `crates/server/tests/settle.rs`

**Interfaces:**
- Consumes: `ledger::{settle, release, open_hold}`.
- Produces: `queue::fail` and `queue::succeeded` keep their signatures and become one transaction each: the lease-checked `UPDATE` first (nothing else happens when it changes no row), then `ledger::release(tx, id, "failed")` or `ledger::settle(tx, id, cost_usd)`. `queue::save_task`, `queue::succeeded` and `queue::downloaded` also set `attempt = 0`. In `worker::submit` the job's `max_cost_usd` is `open_hold`'s amount (`None` when the row has no hold, as in 3a's old rows).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/settle.rs`)

```rust
#[tokio::test]
async fn a_finished_video_is_settled_at_the_reported_charge() {
    // with_standin (5 s 480p): after done, the ledger has hold 0.45, release 0.45, settle 0.45 (the stand-in's cost_usd); held_usd NULL;
    // budgets::spend_of(editor) == { day 0.45, month 0.45, held 0.0 }
}
#[tokio::test]
async fn a_success_without_a_reported_charge_settles_the_hold() { /* FakeProvider Succeeded { cost_usd: None } -> settle == the hold, detail.estimated */ }
#[tokio::test]
async fn a_charge_above_the_hold_is_recorded_and_audited() { /* cost_usd Some(0.80) on a 0.45 hold -> settle 0.80, audit settle_over_hold */ }
#[tokio::test]
async fn a_refused_or_failed_request_is_released_and_spends_nothing() {
    // "#fail" -> state 3: hold + release, no settle; spend_of == 0; the same for a submit that fails invalid_input and for a time-out
}
#[tokio::test]
async fn a_paid_video_that_cannot_be_read_stays_settled() { /* "#garbage": settle exists, state 3 bad_output, no second release, spend_of.day == the charge */ }
#[tokio::test]
async fn the_hold_is_the_ceiling_sent_to_the_provider() {
    // FakeProvider records each Job: max_cost_usd == Some(0.45) for a 5 s 480p request; with hold_margin 1.45 on the account -> Some(0.6525)
}
#[tokio::test]
async fn each_phase_has_its_own_retry_budget() {
    // FakeProvider: submit busy 6 times then taken (attempt 6) -> after save_task attempt == 0;
    // fetch fails 7 times with Network then works -> the row ends done (it would have failed with 8 tries shared);
    // after succeeded attempt == 0; after downloaded attempt == 0
}
#[tokio::test]
async fn a_worker_that_lost_its_lease_writes_no_ledger_row() { /* fail and succeeded with a stale lease -> false, and the ledger is unchanged */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test settle`.
- [ ] **Step 3: Implement.** Remove the three `// 3b:` comments as each is done.
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): settle and release with the job's state; a retry budget per phase"`

### Task 9: References reused at the provider, and the idempotency conflict

**Files:**
- Modify: `crates/server/src/worker.rs` (`submit`, `on_error`), `crates/providers/src/lib.rs` (`upload_reference` return type), `crates/providers/src/revana.rs`, `crates/providers/src/kie.rs`, `crates/server/src/testutil.rs`
- Create: `crates/server/tests/uploads.rs`

**Interfaces:**
- Produces: `pub struct Uploaded { pub url: String, pub expires_at: Option<SystemTime> }`; `Provider::upload_reference(&self, file) -> Result<Uploaded, ProviderError>` (Revana: the ticket's `expires_at`; Kie: now + 24 h). The worker reads `provider_uploads` for (account, reference): a row whose `expires_at` is more than 2 h away is used as it is; otherwise the file is uploaded and the row upserted (`expires_at` = the adapter's value, or now + 20 h when it gave none; Kie's is cut to now + 20 h). `on_error`: `Http { status: 409, .. }` from a submit fails the row as `submit_unknown` / `unknown` on every provider.

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/uploads.rs`)

```rust
#[tokio::test]
async fn a_reference_is_uploaded_once_per_account() {
    // two requests with the same picture through the stand-in -> stats.uploads == 1; both jobs name the same address; one provider_uploads row
}
#[tokio::test]
async fn an_expiring_upload_is_made_again() {
    // set the row's expires_at to now + 1 h -> the next request uploads again (stats.uploads == 2) and the row has the new address and time
}
#[tokio::test]
async fn a_resubmit_after_a_crash_sends_the_same_body() {
    // a refs request; the worker is stopped right after the stand-in took the create (state 5 left behind, as 3a's restart test does);
    // after start_server the same Idempotency-Key and the same body arrive: stats.jobs == 1, the row ends done, no 409 was answered
}
#[tokio::test]
async fn a_key_conflict_is_never_retried_under_a_new_key() {
    // FakeProvider (idempotent) answering Http { status: 409 } -> state 3 submit_unknown after one submit; hold released
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test uploads`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): reuse references at the provider; a key conflict is final"`

### Task 10: Provider account commands and adapters that follow a key change

**Files:**
- Modify: `crates/server/src/routing.rs`, `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/tests/routing.rs`
- Create: `crates/server/tests/accounts.rs`

**Interfaces:**
- Produces:

```rust
// routing.rs: the cache holds (rev, adapter); route_of reads `rev`, `options` with the limits and rebuilds when rev differs
pub struct Route { pub account_id: Uuid, pub provider: Arc<dyn Provider>, pub max_submits_per_10s: u32, pub max_in_flight: i64, pub enabled: bool, pub hold_margin: f64 }
// admin.rs — each bumps provider_accounts.rev and writes an audit row; none returns or logs a key
pub async fn rotate_key(db, cfg, label: &str, key: &str) -> Result<(), ApiError>;                 // audit provider_key_rotated {last4}
pub async fn set_account(db, cfg, label: &str, options: &[(String, Value)], max_in_flight: Option<i32>, per_10s: Option<i32>) -> Result<(), ApiError>;
pub async fn enable_account(db, label: &str, on: bool) -> Result<(), ApiError>;                   // audit provider_enabled / provider_disabled
pub async fn list_accounts(db) -> Result<Vec<String>, ApiError>;   // "<label> <provider> on|off key …<last4> in-flight <n> [fault: <words>]"
pub async fn account_balance(db, providers: &Providers, label: &str) -> Result<f64, ApiError>;    // asks the adapter, writes a provider_balance_snapshots row
pub fn parse_options(items: &[String]) -> Result<Vec<(String, Value)>, String>;                   // "k=v": a number, true/false, or text; download_hosts=a.com,b.com -> an array
```
- `set_account` and `rotate_key` build the adapter once with the new values before writing (a Kie account without `usd_per_credit`, an unknown option name, a bad `upload_base` are refused with a sentence; known names: `usd_per_credit`, `upload_base`, `download_hosts`, `hold_margin`). `route()` joins `price_table` and skips an account whose provider has no price row for the model (Q4). `secret_variable` answers `TAKES_PROVIDER_KEY` only for `provider add` and `provider rotate-key`.
- `provider balance` prints `"<label>: <n.nn> USD"` (a manager's terminal; it is never sent to the app).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/accounts.rs`)

```rust
#[tokio::test]
async fn a_rotated_key_is_used_without_a_restart() {
    // add the stand-in account with the key "wrong-key-123": a request waits (the provider says Auth; state stays 0 or 5, never 3);
    // rotate_key(.., "standin-key") from a second pool (as the CLI would) -> the request ends done; key_last4 == "-key";
    // the audit row has last4 only; the sealed bytes changed; rev went up by 1
}
#[tokio::test]
async fn options_are_checked_and_stored() {
    // parse_options(["usd_per_credit=0.005", "download_hosts=a.example,b.example", "hold_margin=1.45"]) -> number, array, number
    // set_account(kie account, [("usd_per_credit", 0)]) -> a refusal; ("colour","red") -> "unknown option colour"; a good set -> options merged, rev + 1
    // provider add --provider kie without usd_per_credit -> "a Kie account needs usd_per_credit"
}
#[tokio::test]
async fn a_switched_off_account_takes_no_new_request_but_finishes_its_videos() {
    // one video running on the account; enable_account(.., false): GET /v1/models == [] and a new submit is 422 no_route;
    // the running video still ends done (by_account ignores the switch)
}
#[tokio::test]
async fn an_account_without_a_price_is_skipped() { /* two accounts in the model's list, the first's provider has no price row -> route() gives the second */ }
#[tokio::test]
async fn list_and_balance() {
    // list_accounts -> one line per account with last4 and never more of the key; account_balance(standin) == 100.0 and one snapshot row
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test accounts --test routing`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): provider account commands; adapters follow key and option changes"`

### Task 11: Key, credit and switch trouble makes a job wait instead of failing

**Files:**
- Modify: `crates/server/src/worker.rs` (`submit`, `on_error`, `poll`, `download`, `retry_download`), `crates/server/src/queue.rs` (`Claimed.since_created`), `crates/server/src/config.rs` (`ops_wait`, `ops_retry`), `crates/server/src/routing.rs` (`note_fault`, `clear_fault`)
- Create: `crates/server/tests/ops_wait.rs`

**Interfaces:**
- Produces: `Config { ops_wait: Duration /* 24 h; tests 2 s */, ops_retry: Duration /* 60 s; tests 50 ms */ }`; `Claimed.since_created: Duration` (database clock, like `since_submit`); `Providers::note_fault(db, account, words: &str)` (sets `last_fault`, `last_fault_at`; `words` is one of `key refused`, `no credit`) and `clear_fault(db, account)` (after any successful provider call when a fault is set).
- Rule ("ops trouble" = `ProviderError::Auth`, `NoCredit`, or the row's account is switched off while the row is still queued):
  - **Submit** (nothing sent yet, state 0, or `Auth` / `NoCredit` answered by the create call, which is a definite refusal): the row goes back to queued with `queue::later(ops_retry)`, no attempt spent, until `since_created` passes `ops_wait`; then it fails `provider_error` / `error` (`Auth`) or `provider_busy` / `busy` (`NoCredit`, switched off). Task 12 tries a fallback first.
  - **Poll**: as 3a (polled again, no attempt spent); the fault is noted.
  - **Download** (`Auth` or `NoCredit` from `fetch_outputs`): `queue::later(ops_retry)`, no attempt spent, until the time since the provider finished (`since_submit`) passes `job_timeout + ops_wait`; then `bad_output` / `unreadable`. This replaces 3a's "an `Auth` on download is a definite no".

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/ops_wait.rs`)

```rust
#[tokio::test]
async fn a_bad_key_makes_jobs_wait_and_a_good_one_releases_them() {
    // FakeProvider failing_first([Auth; 12]) (more than max_attempts): the row is still queued after 12 submits, attempt == 0,
    // provider_accounts.last_fault == "key refused"; then it is taken and ends running; last_fault is NULL again
}
#[tokio::test]
async fn no_credit_waits_and_then_fails_as_busy() {
    // FakeProvider::failing(NoCredit) with ops_wait 2 s -> after about 2 s the row is state 3 provider_busy / busy, the hold released, last_fault "no credit"
}
#[tokio::test]
async fn a_finished_video_is_downloaded_after_the_key_is_fixed() {
    // fetch_failing_first_with(15, Auth): the row stays state 6 (never 3), attempt stays 0, then ends done; the settle row was written once
}
#[tokio::test]
async fn a_key_that_is_never_fixed_ends_the_download_as_unreadable() { /* fetch always Auth, job_timeout 1 s + ops_wait 2 s -> bad_output; the settle stays */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test ops_wait`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): key, credit and switch trouble waits instead of failing a job"`

### Task 12: The route list and fallback to the next provider

**Files:**
- Create: `crates/server/src/fallback.rs`, `crates/server/tests/fallback.rs`
- Modify: `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/src/queue.rs` (`reroute`), `crates/server/src/worker.rs`, `crates/server/src/config.rs` (`fallback_after`, `fallback_factor`), `crates/server/src/lib.rs`

**Interfaces:**
- Consumes: `ledger`, `budgets::would_pass`, `Providers`, `Provider::{caps, ref_limits, auto_seconds}`.
- Produces:

```rust
// admin.rs
pub async fn add_route(db, model: &str, label: &str) -> Result<(), ApiError>;        // priority = the list's highest + 1; needs a price row (422 no_price)
pub async fn disable_route(db, model: &str, label: &str) -> Result<(), ApiError>;    // enabled = false; the row stays
pub async fn list_routes(db, model: &str) -> Result<Vec<String>, ApiError>;          // in order: "1 <label> <provider> on|off"
// fallback.rs
pub enum Next { Moved { account: Uuid }, Stay(&'static str) }     // Stay's word: none | option | reference | ceiling | limit
pub async fn try_next(state: &AppState, c: &Claimed) -> Result<Next, Stop>;
// queue.rs — one transaction: ledger lock, budgets::would_pass, the lease-checked UPDATE (provider_account_id, provider, provider_task_id NULL,
// submitted_at NULL, state 0, progress 0, attempt 0, run_after now, lease cleared), ledger::release(.., "rerouted"), ledger::hold on the new account
pub async fn reroute(db: &PgPool, lease: &Lease, to: &ledger::HoldFor<'_>, amount_usd: f64, tz: &str) -> Result<Rerouted, sqlx::Error>;
pub enum Rerouted { Done, OverLimit, Lost }
```
- `try_next` picks the first enabled account after the row's own in the model's order (`model_policy.priority` greater than the current one's, account enabled, price row present), then refuses with `Stay`: `option` when the row's stored params have `return_last_frame` or `web_search` true and the next adapter's `caps()` lacks it; `reference` when a reference is above the next adapter's `ref_limits()`; `ceiling` when the new estimate is above `fallback_factor` × the row's open hold; `limit` when `reroute` answers `OverLimit`; `none` when there is no such account.
- When the worker calls it (and only then):
  1. the create call answered `Busy` or `NoCredit` and `attempt + 1 >= fallback_after`;
  2. a poll answered `Failed` with code `provider_busy` (the provider says the task is over and was not charged);
  3. the row is queued and its account is switched off, or its ops wait ran out (Task 11).
  On `Moved` the step ends (the row is queued on the new account). On `Stay` the 3a path continues: a busy create is requeued with its backoff until `max_attempts`, then `provider_busy`; a failed poll fails the row with the provider's words.
- It is never called for: `submit_unknown`, a network error, a time-out, `content_policy`, `invalid_input`, `bad_output`, or any row that has a `provider_task_id` whose poll did not say failed.
- `Config { fallback_after: u32 /* 3; tests 2 */, fallback_factor: f64 /* 2.0 */ }`. Audit: `rerouted` (generation short id, from, to, why).

- [ ] **Step 1: Write the failing tests** (`crates/server/tests/fallback.rs`; helper `two_accounts(first: FakeProvider, second: FakeProvider)` adds `first` (provider `revana`) with `route set` and `second` (provider `kie`, priced 0.14 / 0.315, video 0.085 / 0.19) with `route add`)

```rust
#[tokio::test]
async fn a_busy_first_provider_hands_the_request_to_the_next() {
    // first: failing(Busy { None }); second: takes it. The row ends running on the second account: provider == "kie";
    // first.submits() == 2 (fallback_after), second.submits() == 1; ledger: hold 0.45 (revana), release (why rerouted), hold 0.70 (kie);
    // audit has rerouted; the generation's view still has none of FORBIDDEN_KEYS
}
#[tokio::test]
async fn a_task_the_provider_says_failed_busy_moves_on_without_a_second_charge() {
    // first: taken, then poll Failed { code: provider_busy }; second: taken and finishes -> done; first.submits() == 1, second.submits() == 1;
    // exactly one settle row, on the second account
}
#[tokio::test]
async fn a_timed_out_or_unknown_request_is_never_sent_elsewhere() {
    // (a) first: taken, polls Running for ever, job_timeout 1 s -> state 3 timeout; second.submits() == 0
    // (b) first: idempotent(false), submit answers Network -> state 3 submit_unknown; second.submits() == 0
    // (c) first: submit answers Refused(content_policy / real_person) -> state 3; second.submits() == 0
    // (d) first: submit answers Invalid -> state 3 invalid_input; second.submits() == 0
}
#[tokio::test]
async fn a_provider_only_option_keeps_the_request_where_it_is() {
    // first is the Kie-shape fake with caps [return_last_frame, web_search], second has caps []; the request has return_last_frame true;
    // first busy for ever -> after max_attempts state 3 provider_busy; second.submits() == 0
}
#[tokio::test]
async fn the_ceiling_and_the_limits_hold_for_the_second_provider_too() {
    // fallback_factor 1.2 (0.70 > 1.2 x 0.45) -> Stay: the row ends provider_busy on the first; second.submits() == 0
    // fallback_factor 2.0 and a person day limit of 0.50 (0.45 held; 0.70 would pass it) -> Stay as well
}
#[tokio::test]
async fn a_switched_off_account_hands_its_queued_requests_on() {
    // a queued row on the first account (workers not started); enable_account(first, false); start the workers -> it runs on the second
}
#[tokio::test]
async fn the_route_commands() {
    // route set A, route add B -> list_routes == ["1 a revana on", "2 b kie on"]; route set B -> B first; disable_route(B) -> "… off", the row stays;
    // add_route for a provider without a price -> 422 no_price
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test fallback`.
- [ ] **Step 3: Implement.** `reroute` takes the ledger lock before the row (the lock order of Global Constraints).
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): an ordered route list and fallback that never sends twice"`

### Task 13: A whole job on the Kie shape through the server

**Files:**
- Create: `crates/server/tests/kie_worker.rs`
- Modify: `crates/server/src/testutil.rs` (`with_standin_kie`), `crates/server/src/http/models.rs` (only if a test fails)

**Interfaces:**
- Produces: `TestApp::with_standin_kie(&mut self, job_ms: u64) -> &Standin` (the same stand-in process as `with_standin` when one is running; adds the account `standin-kie`, provider `kie`, options `{"usd_per_credit": 0.005, "upload_base": "<stand-in api>"}`, prices 0.14 / 0.315 and 0.085 / 0.19, and puts it first in the model's list).

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn a_video_with_a_reference_and_its_last_frame_through_kie() {
    // GET /v1/models: caps == ["return_last_frame", "web_search"]; a refs request (one picture, 5 s 480p, return_last_frame true) ends done;
    // outputs has original, poster, preview, proxy and last_frame; ledger: hold 0.70, release, settle 0.45 (the stand-in bills both shapes at its one price: 90 credits x 0.005)
}
#[tokio::test]
async fn kie_refusals_reach_the_editor_in_the_same_words() {
    // "#fail" -> state 3 content_policy / real_person; "#refuse" -> content_policy / refused; provider_detail keeps "501: …"; holds released
}
#[tokio::test]
async fn a_cut_off_create_on_kie_is_never_sent_again() {
    // the 3a restart test on the Kie account: a row left in state 5 fails submit_unknown after the restart; stats.jobs is not raised by it
}
#[tokio::test]
async fn kie_is_throttled_per_ten_seconds() { /* max_submits_per_10s 2 on the account, 5 requests: at most 2 creates in any 10 s window (stats + times) */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test kie_worker`.
- [ ] **Step 3: Implement** the harness helper; fix what the tests find in the adapter or the worker.
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "test(server): whole jobs through the Kie shape"`

### Task 14: Spend and provider health in the manager's overview

**Files:**
- Modify: `crates/server/src/http/overview.rs`
- Create: `crates/server/tests/overview.rs`

**Interfaces:**
- Consumes: `budgets::{spend_of, limits_of}`.
- Produces: `GET /v1/admin/overview` as in the API table. Figures are numbers rounded to 4 decimals; `in_flight` counts the account's rows in states 1 and 5; `last_fault` is the stored words or `null`. The route still needs the manager role; it is the only route that carries a figure.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn the_overview_shows_spend_per_person_and_for_the_team() {
    // editor A: one done video (0.45) and one running (hold 0.45); editor B: nothing; team day limit 150, A's own day limit 25:
    // users[A] == { spent_day_usd 0.45, spent_month_usd 0.45, held_usd 0.45, limit_day_usd 25.0, limit_month_usd null, disabled false, … }
    // users[B] spends 0 with null limits; team == { 0.45, 0.45, 0.45, 150.0, null }
    // accounts[0] == { label "standin", provider "revana", enabled true, key_last4 "-key", in_flight 1, last_fault null, last_fault_at null }
    // no value anywhere in the answer contains the key
}
#[tokio::test]
async fn an_editor_never_gets_it() {
    // an editor's token -> 403 forbidden; no token -> 401; and no other route's answer for an editor (me, models, changes, a submit answer,
    // the 402 over_limit body) contains any of FORBIDDEN_KEYS or the keys spent_day_usd, held_usd, limit_day_usd
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test overview`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(server): spend per person, team spend and account health in the overview"`

### Task 15: Switching a person off and on

**Files:**
- Modify: `crates/server/src/admin.rs`, `crates/server/src/cli.rs`, `crates/server/src/queue.rs` (`cancel_unsent_of`), `crates/server/src/http/stream.rs`
- Create: `crates/server/tests/user_switch.rs`

**Interfaces:**
- Produces: `admin::disable_user(db, email: &str) -> Result<(u64, u64), ApiError>` (sessions revoked, requests cancelled) and `admin::enable_user(db, email)`; `queue::cancel_unsent_of(db, user: Uuid) -> Result<u64, sqlx::Error>`: every row of the person in state 0 that no worker holds (`lease_until` NULL or past) becomes state 4 with `error_code` `cancelled`, `error_reason` `cancelled`, `finished_at` now, its hold released (`why` `cancelled`), one transaction per row. Rows in states 1, 5, 6, 7 are left to finish. `disable_user` sets `users.disabled`, sets `revoked_at` on every live session, cancels, and writes the audit row `user_disabled` (counts); it refuses to switch off the last enabled admin (422 `last_admin`, "There must be one admin left."). `enable_user` only clears the flag (audit `user_enabled`); the person signs in again. The live stream ends an open stream within one keep-alive interval after its session was revoked or its user switched off (it re-reads the session on each keep-alive tick; this replaces 3a's "read once" note).
- CLI: `user disable --email <e>` prints `"<e> switched off: <n> sessions ended, <m> requests cancelled"`; `user enable --email <e>` prints `"<e> switched on"`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn a_switched_off_person_is_out_at_once() {
    // editor with two sessions, one queued request (workers not started) and one running video:
    // disable_user -> (2, 1); GET /v1/me with either token -> 401; POST /v1/sessions with the right password -> 401 bad_credentials (as 3a);
    // the queued row is state 4, cancelled / cancelled, hold released (hold + release rows); the running one still ends done and is settled;
    // nothing was deleted: users, sessions, generations row counts are unchanged; audit has user_disabled
}
#[tokio::test]
async fn an_open_stream_ends() { /* an open GET /v1/stream of the person ends within 2 keep-alive intervals (test interval 100 ms) */ }
#[tokio::test]
async fn switching_back_on_needs_a_new_sign_in() { /* enable_user -> the old tokens stay 401; a new sign-in works; the cancelled request stays cancelled */ }
#[tokio::test]
async fn the_last_admin_stays() { /* disable_user(the only admin) -> 422 last_admin */ }
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test user_switch`.
- [ ] **Step 3: Implement.** The stream's keep-alive interval becomes a `Config` field (`stream_keep_alive`, 15 s; tests 100 ms).
- [ ] **Step 4: Run** — the workspace passes; `npm test` in `app/` passes (a state-4 tile already shows "Cancelled").
- [ ] **Step 5: Commit** — `git commit -m "feat(server): switch a person off: sessions revoked, unsent requests cancelled"`

### Task 16: The sign-in limit per network address, behind a trusted proxy

**Files:**
- Create: `crates/server/src/netaddr.rs`, `crates/server/tests/ip_limit.rs`
- Modify: `crates/server/src/http/sessions.rs`, `crates/server/src/lib.rs` (`into_make_service_with_connect_info::<SocketAddr>()`), `crates/server/src/config.rs` (`trusted_proxies`, `ip_max_failures`), `crates/server/Cargo.toml` (`ipnet`), `deploy/.env.example`, `deploy/README.md`, `deploy/docker-compose.yml`

**Interfaces:**
- Produces: `netaddr::client_ip(peer: IpAddr, forwarded_for: Option<&str>, trusted: &[IpNet]) -> IpAddr`: the peer itself unless it is inside `trusted`; then the right-most entry of `X-Forwarded-For` that is a valid address and is not inside `trusted` (the peer when there is none). `netaddr::bucket(ip: IpAddr) -> IpNet` (an IPv4 address itself; an IPv6 address's /64). `Config { trusted_proxies: Vec<IpNet> /* TAKES_TRUSTED_PROXIES */, ip_max_failures: i32 /* 30 */ }`; a bad entry refuses to start with a sentence naming the variable.
- `sign_in` and `accept` count a wrong try against the address's bucket in `login_ip_failures` (in the same transaction and under the same care as the per-email count: counted before any password work, a success does **not** clear the address's count); 30 in 15 minutes lock the bucket for 15 minutes: every try from it answers 429 `locked` ("Too many tries. Wait 15 minutes and try again.") without password work. Rows idle for a day are removed. The log names a bucket only as a short hash.
- `deploy/`: `TAKES_TRUSTED_PROXIES` is set to the Compose network's range in `.env.example`, with two lines in `README.md` saying why (without it every person shares Caddy's address and one bad script locks the whole team out; with a wrong value anyone can fake their address).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_client_address_behind_proxies() {
    let t = [ "10.0.0.0/8".parse().unwrap() ];
    // peer 203.0.113.7, header "1.2.3.4", no trust -> 203.0.113.7 (the header is ignored)
    // peer 10.0.0.2 (trusted), header "198.51.100.9" -> 198.51.100.9
    // peer 10.0.0.2, header "6.6.6.6, 198.51.100.9, 10.0.0.3" -> 198.51.100.9 (right-most untrusted: a faked left entry does not count)
    // peer 10.0.0.2, header "junk" or None -> 10.0.0.2
    // bucket(2001:db8:1:2:aaaa::1) == 2001:db8:1:2::/64; bucket(198.51.100.9) == 198.51.100.9/32
}
#[tokio::test]
async fn thirty_wrong_tries_lock_the_address_not_the_emails() {
    // from one address: 30 wrong tries spread over 30 different emails (so no email is locked) -> the 31st, with a right password, is 429 locked
    // and auth::hashes_made() did not rise for it; the same right sign-in from another address works
    // the lock's row has locked_until about 15 minutes away; setting it into the past lets the address in again
}
#[tokio::test]
async fn a_forwarded_address_counts_only_through_a_trusted_proxy() {
    // trusted_proxies = [127.0.0.1/32] (the test client's own address): tries with X-Forwarded-For 198.51.100.1 lock that address only;
    // with X-Forwarded-For 198.51.100.2 the sign-in still works
    // trusted_proxies = []: the header changes nothing; the peer address is counted
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test ip_limit`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes (the harness serves with connect info too).
- [ ] **Step 5: Commit** — `git commit -m "feat(server): a sign-in limit per network address behind trusted proxies"`

### Task 17: The app asks for the model list only on connect and when idle

**Files:**
- Modify: `crates/app-core/src/sync.rs`, `crates/app-core/src/drain.rs` (a `no_route` refusal asks for a refresh), `crates/app-core/tests/sync.rs`

**Interfaces:**
- Produces: `SyncTiming` gains `models_every: Duration` (10 min; tests set it). `round()` fetches the models when none were fetched since the engine started, when the last round ended `Offline` or `Server` (Task 19), when `models_every` has passed, or when the last drain met `no_route`; otherwise it does not call `Remote::models`. Still best effort (Q33).

- [ ] **Step 1: Write the failing tests** (`crates/app-core/tests/sync.rs`; the counting fake `Remote` of that file gains a `models_calls` counter)

```rust
#[test]
fn the_model_list_is_fetched_on_connect_and_when_idle_not_on_every_event() {
    // 50 rounds woken by stream events within a second -> models_calls == 1
    // after models_every (set to 200 ms) the next round fetches again -> 2
    // an Offline round, then a good one -> fetched again
    // a drain that met no_route -> the next round fetches again
}
```

- [ ] **Step 2: Run and see it fail** — `cargo test -p takes-app-core --test sync`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "fix(app-core): fetch the model list on connect and when idle only"`

### Task 18: Outbox tries are spaced out

**Files:**
- Create: `crates/client-db/migrations/0004_outbox_spacing.sql` (`ALTER TABLE outbox ADD COLUMN next_try_at INTEGER NOT NULL DEFAULT 0;`)
- Modify: `crates/client-db/src/sync.rs` (`outbox_ready(now)`, `bump_tries(id, now)`), `crates/client-db/src/schema.rs`, `crates/app-core/src/drain.rs`, `crates/client-db/tests/*` and `crates/app-core/tests/sync.rs` (call sites)

**Interfaces:**
- Produces: `Db::outbox_ready(&self, now: i64) -> Result<Vec<OutboxJob>, DbError>` (only rows with `next_try_at <= now`); `Db::bump_tries(&self, generation_id: i64, now: i64)` sets `tries = tries + 1` and `next_try_at = now + min(300, 5 × 2^tries)` with the new `tries`; `pub fn retry_wait_secs(tries: i64) -> i64` (10, 20, 40, 80, 160, 300, 300 for 1 to 7). `MAX_TRIES` stays 8 and `STUCK` stays. A request that was never tried, and one kept by a 429 or `no_route` (not its own fault), is not delayed.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/client-db/tests (the sync test file)
#[test]
fn a_bumped_request_waits_before_its_next_try() {
    // retry_wait_secs for 1..=8 == [10, 20, 40, 80, 160, 300, 300, 300]
    // bump_tries(id, 1000) -> outbox_ready(1009) lacks it, outbox_ready(1010) has it; a second bump at 1010 -> due at 1030
    // another request in the outbox is ready throughout
}
// crates/app-core/tests/sync.rs
#[test]
fn a_request_the_server_keeps_failing_is_not_hammered() {
    // a Remote whose submit answers 500 for one request: 20 drain rounds within the same second send it once; rounds at the due times send it
    // 8 times in all, then it is rejected with STUCK; the other request in the outbox was sent in the first round
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-client-db -p takes-app-core`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "fix(app): space out outbox tries"`

### Task 19: A server that answers but fails is not called Offline

**Files:**
- Modify: `crates/app-core/src/remote.rs`, `crates/app-core/src/sync.rs`, `crates/app-core/src/drain.rs`, `crates/app-core/src/fetch.rs`, `crates/app-core/src/generate.rs`, `crates/app-core/src/host.rs`, `app/src-tauri/src/lib.rs` (the event's payload), `app/src/lib/events.ts`, `app/src/state/session.ts`, `app/src/project/TopBar.tsx`, `app/src/project/TopBar.test.tsx`, `crates/app-core/tests/remote.rs`, `crates/app-core/tests/sync.rs`

**Interfaces:**
- Produces: `RemoteError::Server(String)` for a 5xx answer and for an answer the app cannot read (`Offline` is now only "no answer": transport errors and local IO as before). `sentence()` for it: `The server has a problem. Try again in a moment.` The sync engine's link state becomes `pub enum Link { Online, Offline, Trouble }` (the `on_online: Fn(bool)` callback becomes `on_link: Fn(Link)`); the event the UI gets carries `"link": "online" | "offline" | "trouble"`. A round ending in `Server` sets `Trouble` and backs off like `Offline`. In the drain a `Server` answer to one request is that request's own failure (`bump_tries`, Task 18's spacing) and the round goes on; two in a row end the round. Posters and media treat `Server` like `Offline`. Project changes answer the sentence above instead of the offline one.
- UI: the top bar shows `Server trouble` with the title from the copy table (same place and style as `Offline`); `Offline` and its title are unchanged.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/app-core/tests/remote.rs (against the tiny local HTTP server those tests already use)
#[test]
fn a_500_and_an_unreadable_answer_are_server_trouble_and_no_answer_is_offline() {
    // 500 and 503 -> Server; 200 with a body that is not JSON -> Server; 404 with an error body -> Api; a closed port -> Offline; 401 -> Unauthorized
}
// crates/app-core/tests/sync.rs
#[test]
fn the_link_state_tells_trouble_from_offline() {
    // rounds: Server -> on_link(Trouble); a good round -> on_link(Online); Offline -> on_link(Offline); the same state twice calls on_link once
}
```
```tsx
// app/src/project/TopBar.test.tsx
test('says Server trouble with its explanation, and Offline as before', async () => {
  // link "trouble" -> getByText('Server trouble') with title 'The server has a problem. Your requests are kept and sent when it is fixed.'
  // link "offline" -> 'Offline' with its 3a title; link "online" -> neither label
});
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-app-core`, `npm test` in `app/`.
- [ ] **Step 3: Implement.** Every `match` on `RemoteError` names `Server`; no `_` arm hides it.
- [ ] **Step 4: Run** — the workspace and `npm test` pass; `npm run build` in `app/` passes.
- [ ] **Step 5: Commit** — `git commit -m "feat(app): server trouble is told apart from offline"`

### Task 20: The last frame comes down with Download

**Files:**
- Modify: `crates/server/src/http/media.rs`, `crates/server/src/http/mod.rs` (`ROUTES`), `crates/app-core/src/remote.rs` (`Remote::last_frame`), `crates/app-core/src/download.rs`, `crates/app-core/src/sim.rs`, `crates/server/tests/media.rs`, `crates/app-core/tests/download.rs`

**Interfaces:**
- Produces: `GET /v1/generations/{id}/last-frame` (owner only, like `original`): 200 `image/jpeg` for the `outputs` row of kind `last_frame`, `ord` 0; 404 `not_found` when there is none or the video is another person's; 409 `not_ready` before it is done. `Remote::last_frame(&self, server_id: &str, dest: &Path) -> Result<bool, RemoteError>` (false on 404). `download` writes the video as before, then, for a request whose stored params have `return_last_frame` true, `<same name without .mp4>_last.jpg` beside it; a missing or failed last frame never fails the download and adds no sentence.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/server/tests/media.rs
#[tokio::test]
async fn the_last_frame_goes_to_its_owner_only() {
    // a done video with a last_frame output: the owner gets 200 image/jpeg with the stored bytes; another member of the project 404; no token 401;
    // a video without one 404; a running one 409 not_ready
}
// crates/app-core/tests/download.rs
#[test]
fn download_puts_the_last_frame_beside_the_video() {
    // a request with return_last_frame true: Takes/<project>/<name>.mp4 and <name>_last.jpg exist, the jpg equal to the remote's bytes
    // return_last_frame false -> last_frame is not asked for (the fake counts calls); a remote answering false or Offline for it -> the mp4 is
    // still saved and the answer is the same path as before
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-server --test media`, `cargo test -p takes-app-core --test download`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — the workspace passes.
- [ ] **Step 5: Commit** — `git commit -m "feat: Download saves the last frame beside the video"`

### Task 21: `takes-live`: the gated first calls to the real providers

**Files:**
- Create: `crates/devtools/src/live.rs`, `crates/devtools/src/bin/takes-live.rs`, `crates/devtools/tests/live.rs`
- Modify: `crates/devtools/Cargo.toml` (depends on `takes-providers`, `tokio`), `crates/devtools/src/lib.rs`

**Interfaces:**
- Consumes: `takes_providers::{build, Job, JobRef, Poll, RefUpload, FetchMax}`.
- Produces (`takes_devtools::live`):

```rust
pub struct Case { pub provider: String, pub id: String, pub mode: String, pub image: Option<PathBuf>, pub prompt: String }
pub fn plan(providers: &[&str], images: &[PathBuf]) -> Vec<Case>;        // per provider: text-control, then ref-<stem> and frame-<stem> per image (at most 3 images)
pub fn expected_usd(cases: &[Case]) -> f64;                               // 4 s at 480p: revana 0.36, kie 0.56 each; rounded to cents
pub fn read_env(text: &str) -> HashMap<String, String>;                   // KEY=value lines; values are never printed
pub fn scrub(v: &Value) -> Value;                                         // every URL loses its query; values of keys named like key, token, secret,
                                                                          // authorization, signature and upload_headers become "<removed>"
pub struct Done { pub provider: String, pub case_id: String, pub task_id: String }    // dev-data/live/state.json, written at once after each create
pub fn todo<'a>(cases: &'a [Case], state: &[Done]) -> Vec<(&'a Case, Option<String>)>;
```
- Binary `takes-live [--provider revana|kie|both] [--refs <dir>] [--yes] [--resume] [--out dev-data/live]`:
  1. Without `dev-data/live/.env`: prints `No keys found. Put them in dev-data/live/.env first.` and exits 2. A provider whose key is absent is left out with one line; Kie also needs `KIE_USD_PER_CREDIT`.
  2. Always prints the plan first: one line per case (provider, case, 480p, 4 s, sound off) and `Expected: $<n> at list prices`. Without `--yes` it then prints `Add --yes to send these paid requests.` and exits 2 **without any network call**.
  3. With `--yes`, per provider: the balance before; per case: upload the picture if it has one, the free quote on Revana (printed beside the list price), one create (**never retried**; the task id is saved to `state.json` at once), poll every 5 s for a minute then every 15 s, at most 20 minutes; on success `fetch_outputs` into `<out>/<provider>-<case>.mp4` with `local_ok` false and no `download_hosts` (the public-host rule only); then the balance after.
  4. Writes `<out>/report.md` and `report.json`: per case the verdict (`ACCEPTED`, `REFUSED_FACE`, `REFUSED_OTHER`, `ERROR`, `TIMEOUT`), the provider's raw failure words, seconds taken, the reported charge beside the expected one, **the host names** of every upload, result and redirect address seen (hosts only), and every raw JSON answer after `scrub` under `<out>/fixtures/<provider>/<step>.json`. `--resume` polls what `state.json` lists and creates only what is missing.
- Revana jobs carry `max_cost_usd` = the expected price × 1.5. Models: the two provider model ids of Global Constraints. Prompts: phase 0's three (`A red ball rolls across a wooden table. Handheld phone video.`, `@Image1 looks into the camera and smiles. Handheld phone video.`, `The person looks into the camera and smiles. Handheld phone video.`).
- This binary is in no test, no script and no walk-through. No task of this plan runs it with `--yes`.

- [ ] **Step 1: Write the failing tests** (`crates/devtools/tests/live.rs`)

```rust
#[test]
fn the_plan_and_what_it_should_cost() {
    assert_eq!(plan(&["revana", "kie"], &[]).iter().map(|c| format!("{}/{}", c.provider, c.id)).collect::<Vec<_>>(), ["revana/text-control", "kie/text-control"]);
    assert_eq!(expected_usd(&plan(&["revana", "kie"], &[])), 0.92);
    assert_eq!(expected_usd(&plan(&["revana", "kie"], &["a.png".into()])), 2.76);
    assert_eq!(expected_usd(&plan(&["revana", "kie"], &["a.png".into(), "b.jpg".into(), "c.webp".into()])), 6.44);
    assert_eq!(expected_usd(&plan(&["kie"], &[])), 0.56);
    assert_eq!(plan(&["kie"], &["a.png".into(), "b.png".into(), "c.png".into(), "d.png".into()]).len(), 7);   // three pictures at most
}
#[test]
fn resume_never_creates_what_already_has_a_task() { /* state [kie/ref-a -> t1] -> todo gives (kie/ref-a, Some("t1")) and None for the rest */ }
#[test]
fn scrubbed_answers_hold_no_secret() {
    // {"url":"https://h.example/a.mp4?X-Sig=abc","upload_headers":{"x-token":"t"},"data":{"api_key":"k","downloadUrl":"https://h/f?token=1"}}
    // -> urls end at the path, upload_headers == "<removed>", api_key == "<removed>"; the text of the result contains none of "abc", "\"t\"", "token=1"
}
#[test]
fn the_binary_spends_nothing_without_yes() {
    // run target/debug/takes-live --out <temp> with a .env holding fake keys and HTTPS_PROXY/ALL_PROXY set to a closed local port:
    // exit code 2, stdout has "Expected: $0.92 at list prices" and "Add --yes to send these paid requests.", neither key is in stdout or stderr,
    // and nothing but the given .env exists under <temp>
    // without the .env: exit code 2 and "No keys found. Put them in dev-data/live/.env first."
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-devtools --test live`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes. By hand, with no key file: `cargo run -p takes-devtools --bin takes-live` prints the no-keys sentence and exits 2. Do not create a key file.
- [ ] **Step 5: Commit** — `git commit -m "feat(devtools): takes-live, the gated first calls to the real providers"`

### Task 22: The development stack and the deployment files know both providers

**Files:**
- Modify: `tools/dev/stack.mjs`, `tools/dev/lib.mjs`, `tools/dev/lib.test.mjs`, `deploy/.env.example`, `deploy/README.md`, `deploy/Caddyfile`

**Interfaces:**
- Produces: `stack.mjs up` adds two accounts on the stand-in with the server's own commands: `standin` (`revana`, list prices, first) and `standin-kie` (`kie`, `--option usd_per_credit=0.005 --option upload_base=<stand-in api>`, list prices, added with `route add` as the fallback). `lib.mjs` exports `providerSetup(standinApi: string): string[][]` (the argument lists of those commands, in order; keys are passed in the child's environment, never as arguments). `deploy/.env.example` documents `TAKES_BUDGET_TZ`, `TAKES_TRUSTED_PROXIES`, `TAKES_MAX_OUTPUT_BYTES`, `TAKES_OPS_WAIT_HOURS`, `TAKES_FALLBACK_AFTER`, `TAKES_FALLBACK_FACTOR` with their defaults; `deploy/README.md` gains "First real provider" (the commands to add a real account, set prices, route, set a team limit, rotate a key; where the key is typed: stdin, never an argument) and says the files are still untested. `Caddyfile` sets `X-Forwarded-For` to the client address only (it does not pass a client's own header on).

- [ ] **Step 1: Write the failing test** (`tools/dev/lib.test.mjs`)

```js
test('the stack sets up a first provider and a fallback, with no key on a command line', () => {
  const cmds = providerSetup('http://127.0.0.1:8788');
  // in order: provider add (revana, standin), price set revana with both --video-input, route set standin,
  //           provider add (kie, standin-kie, the two --option), price set kie, route add standin-kie
  // no argument of any command contains 'standin-key'
});
```

- [ ] **Step 2: Run and see it fail** — `node --test tools/dev/*.test.mjs`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — passes; by hand `node tools/dev/stack.mjs up`, then `takes-server route list --model seedance-2.5` (with the stack's environment) prints the two lines, then `node tools/dev/stack.mjs down`.
- [ ] **Step 5: Commit** — `git commit -m "chore(dev): the stack and deployment files know both providers"`

### Task 23: Both providers, the ledger and the limits in one test process

**Files:**
- Create: `crates/e2e/tests/providers.rs`
- Modify: `crates/e2e/tests/common/mod.rs` (a helper that adds the Kie-shape account as the fallback)

**Interfaces:**
- Consumes: the e2e harness of 3a's Task 22 (server + stand-in + app-core in one process), everything above.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn a_busy_first_provider_is_invisible_to_the_editor() {
    // the app generates with a "#down-revana" prompt: the local tile goes queued -> running -> done and plays; on the server the row's provider is
    // "kie" and the ledger has hold, release (rerouted), hold, release, settle; the local database has no cell with a WORDS match (3a's word list)
}
#[tokio::test]
async fn an_over_limit_request_fails_with_the_sentence_and_nothing_else() {
    // a person day limit of 0.50; the app generates twice (5 s 480p): the first is done; the second's local row is failed, error_code "rejected",
    // error_reason == "You have reached your limit for today. Ask your manager."; the outbox is empty (it is not sent again);
    // raising the limit and pressing Generate again (a new request) works
}
#[tokio::test]
async fn save_the_last_frame_appears_only_with_a_provider_that_has_it() {
    // routed to the Revana shape first: the app's models() has caps []; with the Kie shape first: caps has return_last_frame;
    // a request with it set downloads <name>.mp4 and <name>_last.jpg
}
#[tokio::test]
async fn a_switched_off_person_is_signed_out_of_the_app() {
    // disable_user while the app is syncing: the engine reports the session ended (on_expired once) within 2 rounds; local rows are untouched
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p takes-e2e --test providers`.
- [ ] **Step 3: Implement** the helper; fix what the tests find.
- [ ] **Step 4: Run** — `cargo test --workspace --exclude takes-app`, `npm test` in `app/`, and `node --test tools/pg/*.test.mjs tools/dev/*.test.mjs tools/walk3a/*.test.mjs tools/walk/*.test.mjs tools/sample-media/*.test.mjs` all pass.
- [ ] **Step 5: Commit** — `git commit -m "test(e2e): fallback, limits, the last frame and a switched-off person end to end"`

### Task 24: The walk-through, the results and the roadmap

**Files:**
- Create: `tools/walk3b/walk.mjs`, `tools/walk3b/lib.mjs`, `tools/walk3b/lib.test.mjs`, `docs/phase3b-results.md`, `docs/phase3b-screens/*.png`
- Modify: `docs/plans/ROADMAP.md` (only if the build changed what this plan's roadmap edit says)

**Interfaces:**
- Consumes: `tools/walk3a/lib.mjs` (start the app, drive it, `findWords`, `WORDS`, `STRICT_WORDS`), `tools/walk/shot.ps1`, `tools/dev/stack.mjs`.
- Produces: `node tools/walk3b/walk.mjs` on the release build, printing one PASS or FAIL line per step and `ALL PASS`. Database `takes_walk3b`, data under `dev-data/walk3b`, both removed and made again on every run (Q37). Passwords and keys are generated in the run, never printed, never on a command line. `lib.mjs` exports `ledgerOf(rows)` (groups ledger rows per generation into `{holds, releases, settles}`) with a unit test. Every server-side check reads Postgres through the admin URL file (Q9) or the admin's token.

Steps (each a PASS line; the numbers in the results doc come from this run only):
  1. **Stack with two providers.** `stack.mjs up --job-ms 4000 --database takes_walk3b`; `route list` shows the Revana shape first and the Kie shape second; an admin and two editors (A, B) as in 3a.
  2. **A video, and its money.** A generates 5 s at 480p: done and plays. Ledger: hold 0.45, release, settle 0.45. Screenshot `01-done.png`.
  3. **The limit.** `budget set --scope user --email <A> --period day --usd 1.00`. A generates two more: the first passes (0.90 held and spent today), the next tile says the sentence (`02-over-limit.png`); the ledger has no row for it; B can still generate. Then `budget clear`.
  4. **Team limit.** `budget set --scope team --period day --usd <spent so far + 0.50>`: one more video passes for B, the next of A is refused with the team sentence. Then `budget clear`.
  5. **Fallback.** A generates with `#down-revana`: done; the row's provider is `kie`; ledger hold (revana), release, hold (kie), release, settle; audit has `rerouted`. A `#timeout` prompt (job time-out set to 20 s for the walk) fails as timed out and the Kie stand-in got no create for it.
  6. **Kie first: the last frame.** `route set` the Kie shape first; the app shows "Save the last frame" under More within one models refresh (restart the app to force it); a video with it set is done; Download writes the `.mp4` and `_last.jpg` (`03-last-frame.png` is the app window; the JPEG is checked by reading its size). `route set` the Revana shape first again.
  7. **A key goes bad and is fixed.** `provider rotate-key --label standin` with a wrong key (generated): A's next video stays queued, the overview's account shows `last_fault: "key refused"`; `rotate-key` with the right key: the video is done with no restart; `last_fault` is null.
  8. **Server trouble is not Offline.** Postgres is stopped by `pg.mjs stop` while the server stays up: the top bar says `Server trouble` (`04-server-trouble.png`), not `Offline`; Postgres up again: the label goes. Then the server is stopped by its PID: `Offline` as in 3a.
  9. **A person is switched off.** `user disable --email <B>` while B has one queued request (workers held busy by a `#slow` prompt of A): B's app shows the sign-in screen (`05-switched-off.png`); B's queued row is cancelled and its hold released; `user enable`, B signs in again and sees their videos.
  10. **The overview.** With the admin's token: A's and B's `spent_day_usd` equal the sums of their settle rows; the team's equals both; an editor's token is refused (the walk signs a third editor in over HTTP for this, so no app token is read).
  11. **No cost, price or provider word** in either window's text or in any cell of both local databases (3a's step 10, with the same word lists).
  12. **The sign-in limit.** 31 wrong sign-ins over HTTP from the walk's address with different emails: the 31st is 429; the row is then removed by the walk through SQL so the editors can go on.
  13. **Bench twice** (`npm run bench`; the second run is judged): B1 to B8 pass, unchanged.
  14. **Tests and shutdown** as 3a's step 13: stack down, then all Rust, front-end and Node tests; the walk's database dropped; none of this project's processes left; every Credential Manager entry the walk made is removed (Q5).

- [ ] **Step 1: Write the failing test** (`tools/walk3b/lib.test.mjs`)

```js
test('ledger rows group into holds, releases and settles per generation', () => {
  // five rows of two generations in mixed order -> { g1: { holds: [0.45], releases: [0.45], settles: [0.45] }, g2: { holds: [0.45, 0.7], releases: [0.45], settles: [] } }
});
```

- [ ] **Step 2: Run and see it fail** — `node --test tools/walk3b/*.test.mjs`.
- [ ] **Step 3: Write `walk.mjs`**, build the release app (`npm run tauri build -- --no-bundle` in `app/`), and run it until `ALL PASS`. A step that fails for a reason in the product is fixed in the product with a test that failed first (list it in the results doc's "Fixes made during the walk-through"); a step is never loosened to pass.
- [ ] **Step 4: Write `docs/phase3b-results.md`** in the shape of `docs/phase3a-results.md`: what was built; the walk-through with its numbers; the screenshots table (PrintWindow only; they show test names and the local address, nothing secret); fixes made during the walk; **what failed or could not be checked** (at least: no real provider was called; the deployment files were not run; the assumptions A1 to A9 are unconfirmed); and **Owner steps for the first real run**, exactly:
  1. Put `REVANA_API_KEY`, `KIE_API_KEY` and `KIE_USD_PER_CREDIT` in `dev-data/live/.env` (the worker never opens this file).
  2. `cargo run -p takes-devtools --bin takes-live` prints the plan and `Expected: $0.92 at list prices` (text only), or with `--refs <folder of 1 to 3 avatar pictures>` $2.76, $4.60 or $6.44. This is the phase 0 face test as well.
  3. Only after the owner says to spend it: the same command with `--yes`. Then read `dev-data/live/report.md`.
  4. From the report: add the printed hosts as `download_hosts` on each account; correct any assumption that turned out wrong (a fix task each, with the scrubbed answers under `dev-data/live/fixtures` copied into `crates/providers/tests/fixtures/`); decide the route order from the face verdicts.
  5. Add the real accounts on the server with `provider add`, set prices, routes and a team limit (the commands are in `deploy/README.md`).
- [ ] **Step 5: Commit** — `git add tools/walk3b docs/phase3b-results.md docs/phase3b-screens docs/plans/ROADMAP.md` then `git commit -m "docs: phase 3b walk-through, results and the owner's steps for the first real run"`

---

## Self-review notes (for the controller)

- Spec coverage: section 5 (adapter per provider, price before switching on) Tasks 3, 4, 5, 10; section 6 field map and provider behaviour Tasks 3, 4, 9, 13; section 8 ledger and caps Tasks 5 to 8; section 12a real cost, fallback, no hard delete Tasks 4, 8, 12, 15; section 11 keys never returned Tasks 10, 14; speed rules: untouched code paths, proven again by the bench in Task 24. Not covered on purpose: `provider_balance_snapshots` is written only on demand (decision 1), `drift` rows are phase 6.
- Names used across tasks: `OutFile`/`OutKind` (2), `FetchMax` (1), `RefLimits`/`auto_seconds` (3), `Uploaded` (9), `ledger::{lock, hold, release, settle, open_hold, estimate_usd, JobFacts, HoldFor, Price}` (6), `budgets::{would_pass, spend_of, limits_of, over_limit}` (7), `Route.hold_margin`/`Route.enabled` (7, 10), `queue::reroute`/`Rerouted` and `fallback::try_next`/`Next` (12), `RemoteError::Server`/`Link` (19).
- Order: Tasks 1 to 4 (providers) and 5 to 8 (ledger) are two chains that meet at Task 9; 16 to 19 are independent of the rest and of each other; 13, 20 need 4; 23 needs all server and app tasks; 24 is last.
