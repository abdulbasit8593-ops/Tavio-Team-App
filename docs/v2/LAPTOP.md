# Making on the laptop (the contract)

The owner, 2026-11-23: "all the stuff will be done on users laptop not on the team server the team server is only for
databases and story small stuff and keys our server will not be generating anything." Asked who sends the request to
the API, the owner chose: **the laptop sends it** (nothing passes through the server). At first the server handed
the app the key each time; since 2026-11-24 it hands the app a sealed key that only the key guard can open, and the
laptop never holds a key ("The key in the app" and "The key guard" below). Also: "the Google drive will also be handled individually by the users not by the server", and an editor's
"Send to Drive" button, yes; no "Ask for the media" flow now.

This replaces the way of versions 1 and 2 so far, where the team server sent every request, fetched every result,
made its pictures and copies with ffmpeg, kept every file and archived to one team Drive.

## What lives where

| What | The maker's laptop | The team server | The team's Google Drive (the company's one account) |
|---|---|---|---|
| Accounts, projects, sharing, the library list, every generation's record (prompt, settings, state, cost, who) | a copy for the app | **the record** | no |
| A small compressed picture of every take and of every reference picture | made here | **a copy** | no |
| The API keys | never. Only a sealed key that the key guard alone can open, in the app core's memory while it works a request | **kept, sealed** | no |
| The full file of a take (video or picture) | **the only copy** | never | after "Send to Drive" |
| The full file of a reference | **the only copy** | never | no |

## The idea

**The worker moves from the server to the laptop; the queue stays on the server as the record.** Everything
`crates/server/src/worker.rs` does today (upload the references to the provider, ask for the price, submit, poll,
download, make the pictures) is done by the app core of the laptop that sent the request, with `takes-providers`
linked into the app. Everything `crates/server/src/queue.rs`, `ledger.rs`, `routing.rs` and `fallback.rs` decide today
(which key, the in-flight limits, holds and settlements, what to do after an error, what a failure is called) stays on
the server and is asked for over small HTTP calls. So: all work on the laptop, all policy and all records on the
server, no file through the server.

## The flow

1. **Generate is pressed.** As today: the app writes its local row and its outbox entry and sends the request
   (`POST /v1/generations`; `takes` and Claude use `POST /v1/batches`). The server checks what it checks today (the
   managers' allowed settings, the model's switch, the person, the project and its access, the update deadline) and
   records the row as queued. New: every request names the device it came from, header `X-Takes-Device: <id>` (a
   random id the app makes once and keeps in its data folder, `settings.json`). The row keeps it (`generations.device`).
   A request without it is refused: 422 `no_device`, "Making happens in the app on your laptop. Open Tavio Generator
   there and send it again." (until phase 2 this is what `takes` and Claude's `generate` answer; a batch's dry run and
   `POST /v1/batches/{id}/retry` answer it too.) The device is 1 to 128 visible ASCII characters.
2. **The laptop claims its own rows.** The app core asks `POST /v1/work/claim` (with `X-Takes-Device`) whenever it
   has a free slot (at most 4 rows at once per laptop; the server counts too and answers 204 to a fifth): at sign-in,
   after a request was sent, after each of its own steps, and when the stream wakes it. The server runs today's claim
   (`queue::claim`: rows that were started first, then the oldest; the in-flight limit of each key) over the rows of
   **this person and this device** only, and answers 204 or the work (the types are in `crates/core/src/wire.rs`:
   `Work`, `WorkRef`, `WorkRoute`, `WorkAnswer` and the bodies):

   ```json
   { "id": "<generation>", "lease": "<token>", "lease_s": 120, "state": 0, "attempt": 0,
     "model": "seedance-2.5", "mode": "refs", "prompt": "...", "params": { },
     "refs": [ { "role": "image", "hash": "<hex>", "ext": "png", "name": "jar.png", "kind": "image", "bytes": 81234,
                 "upload": { "id": "<the provider's id or address>", "valid_until": 1795400000 } } ],
     "task_id": null, "files": [],
     "route": { "account": "<uuid>", "provider": "kie", "base_url": "https://...", "upload_base": "https://...",
                "guard": { "url": "https://<the key guard>", "sealed": "<the sealed key>", "expires_at": 1795400600 },
                "options": { }, "local_ok": false },
     "max_cost_usd": 0.9, "poll_s": 3, "fetch_max": { "video_bytes": 1073741824, "image_bytes": 52428800 } }
   ```

   `params` are the job's (`Job.params`). `upload` is there when this key's provider already holds that reference
   for more than two more hours (today's cache of uploads per key stays on the server); `valid_until` is seconds since
   1970. `task_id` is there when the row was already sent, `files` (`[{kind, url}]`, kind `video`, `image` or
   `last_frame`) when it finished at the provider: a row that is claimed again goes on from its `state` (0 queued:
   nothing was sent; 5 submitting: an earlier create may have reached the provider, send it again under the same
   idempotency key with the same body and ceiling, no `quote`; 1 running: poll `task_id`; 6 downloading: fetch `files`;
   7 processing: make the small picture, then `finished`). It is never sent twice: a row in state 5 on a key whose
   provider has no idempotency key is failed by the claim itself (`submit_unknown`), as today. `route` is what
   `takes_providers::build_with(provider, base_url, Auth::Guard { url, sealed }, options, local_ok)` takes
   (`upload_base` is also inside `options`). There is no key in it: `route.guard` is the key guard's address, a
   sealed key and when that one runs out (seconds since 1970). A server without a key guard hands out nothing:
   `claim` answers 409 `guard_off`, "The key guard is not set up on the team server.", and takes no row.
   `max_cost_usd` is the row's hold: the most the provider may charge (`Job.max_cost_usd`). `poll_s` is how often to
   poll, `fetch_max` the byte limits of the download (`FetchMax`).

   The optional body `{"holding": ["<id>", ...]}` names the rows this app is working on now. A row of this device that
   is still leased but is not in the list was left behind by an app that was closed: it is handed out again at once
   (so an app that starts again sends `{"holding": []}` and does not wait two minutes for its old leases). Without a
   body only rows whose lease ran out are handed out. The route and the hold of a row are set when the request is
   taken in, as today, not at the claim.
3. **The steps, on the laptop** (a port of `worker.rs`). Each write names the device (`X-Takes-Device`) and the lease:
   the header `X-Takes-Lease: <token>` (or `lease` in a JSON body, or `?lease=`; the poster's body is the picture, so
   it takes the header or the query). A write answers `{"ok": true}` (HTTP 200), or a decision (below), or 409
   `lease_lost` when the row was cancelled or is no longer this claim's: the laptop then stops and drops the sealed
   key. A
   write that does not fit the row's state is 409 `wrong_step` (with `state`); a row that is not the caller's is 404.
   Every write also renews the lease.

   | Step | The laptop does | It tells the server |
   |---|---|---|
   | submitting | sends each reference the provider does not hold yet | `POST /v1/work/{id}/uploaded` `{hash, upload: {id, valid_until?}}` after each |
   | | asks the provider's price when the provider gives one | **always, just before a first create** (state 0): `POST /v1/work/{id}/quote` `{usd}` (`usd` null when the provider gives no price). The hold is raised when the price is above it, the row is marked as being sent (state 5), and the answer is `{"ok": true, "max_cost_usd": n}`: the ceiling the create carries. Or the answer is `{"next": "failed"}` (the higher hold would pass a spending limit: `over_limit`). Not sent for a row claimed in state 5 |
   | | submits (idempotency key = the generation's id) | `POST /v1/work/{id}/task` `{task_id}` |
   | running | polls | `POST /v1/work/{id}/progress` `{percent}` (null when the provider gives none; `{"queued": true}` when it has not started; not more than every 5 s). The time-out is decided here: the answer can be `{"next": "failed"}` (`timeout`) |
   | | the provider says done | `POST /v1/work/{id}/succeeded` `{files: [{kind, url}], cost_usd?}`: the hold is settled as today; the answer carries `files` under the kind the row itself says (a picture row's results are pictures) |
   | downloading | fetches the result into the project's folder | `POST /v1/work/{id}/downloaded` |
   | processing | makes the small picture and reads the facts | `PUT /v1/work/{id}/poster` (WebP body, at most 512 KiB) answers `{"ok": true, "hash": "<hex>"}`; then `POST /v1/work/{id}/finished` `{bytes, ext, width, height, duration_ms, has_audio, poster_hash, thumbhash?, extras?, last_frame?, hash?}` (`ext`: `mp4`, or a picture's `png`, `jpg`, `webp`; `thumbhash` base64; `extras`: how many further result files were kept; `last_frame`: true or false; `hash`: the full file's own content hash, when at hand) |

   **Errors.** The laptop does not decide what an error means. It reports what the provider said,
   `POST /v1/work/{id}/error` `{step, kind, status?, retry_after_s?, limit?, code?, reason?, sent?, message?}` (the fields of
   `takes_providers::ProviderError` and `Failure`), and the server decides exactly as `worker::on_error`,
   `ops_trouble`, `server_trouble` and `fallback` do today (wait, note the key's fault, move to the next key, fail
   with the plain sentence, release the hold) and answers what the laptop does next. `step` is `upload`, `submit`,
   `poll`, `download` or `process`. `kind` is the `ProviderError` in lower case (`busy`, `refused`, `invalid`, `auth`,
   `network`, `http`, `other`, `no_credit`, `too_large`, `bad_url`, `over_ceiling`), or `failed` (a poll that says the
   task ended as failed: `Poll::Failed`), `unreadable` (the result is empty, or no video or picture) or `local` (the
   laptop could not do its own part: its disk, a folder, a reference file it cannot read), or `guard` (the key guard
   refused, or cannot be reached: the provider gave no answer and its key is not to blame; `code` is the guard's own
   word, such as `guard_sealed_bad` or the laptop's `guard_unreachable`, and `sent` says whether the request may have
   gone on to the provider all the same). `code` and `reason` are a
   `Failure`'s (the neutral words the editor's sentence is made from), `message` its `detail` or the error's own text
   (kept on the server for managers; it must never hold a key or a sealed key). For `guard` the server notes no fault
   on the key, spends no attempt and moves the row to no other key: it answers `wait` (15 seconds) until the guard is
   back, and managers read why on the Keys page. One case ends the take: a create that may have been passed on
   (`sent`) to a provider without an idempotency key is `submit_unknown`, as with a lost connection. The answers:

   - `{"next": "wait", "seconds": 4, "state": 0, "attempt": 1}`: keep the row and the lease, go on from `state` after
     `seconds` (state 0: start the submitting step again, with `quote`).
   - `{"next": "drop", "seconds": 60}`: the row was given back; forget it and drop the sealed key. It is not handed out
     again before `seconds` have passed: ask `claim` again then. (A wait longer than 30 seconds is a drop, so a key
     that is refused or out of credit does not fill a laptop's four places.)
   - `{"next": "reroute", "route": { ...another key... }, "refs": [...], "max_cost_usd": n, "state": 0, "attempt": 0}`:
     the row is queued on another key and still this laptop's (the lease stays); start again from state 0 with that
     key, its uploads (`refs`) and its ceiling.
   - `{"next": "failed", "error_code": "content_policy", "error_reason": "copyright"}`: the row is over.
4. **The lease.** 120 seconds, renewed by the laptop every 40 seconds while it works the row
   (`POST /v1/work/{id}/renew`, which answers `{"ok": true, "guard": {url, sealed, expires_at}}`: a fresh sealed key
   each time, so the one in hand never runs out while the laptop works). A laptop that is closed or offline: the lease runs out and the row stays as it is
   (its state and its `task_id` kept). No other device takes it. When the app is back it claims the row again and
   goes on (a submitted row is polled, a finished one is fetched). A row that waits for its laptop is shown to
   everyone as "Waiting for <name>'s laptop" once its lease is 10 minutes old. **How an app can tell:** the row's view
   (`GenerationView`, in the change feed and everywhere else) has `waiting: true`, and `made_by_name` is the name. The
   state number does not change (it stays queued, running, ...). The server sets it when the row has been ready to
   be taken for 10 minutes and no laptop holds it, and clears it when the laptop claims the row; both give the row a
   new `seq` and wake the streams of everyone who sees it.
5. **Cancel** stays as it is for a row that was not sent yet. A row a laptop holds is marked, and the laptop's next
   write answers 409.

## Files on the laptop

- **The full file** goes straight from the provider into `<files folder>\<project name>\<date>_<time>_<short id>.<ext>`
  (the folder and the name today's Download uses; `<files folder>` is the downloads folder the app already has). The
  local row is marked downloaded with that path at once, so Download becomes "Show in folder". The app's `media` scheme
  serves that file to the web view (with ranges) for the viewer and for playing under the pointer: an own video plays
  from its own file; there is no preview or proxy copy any more.
- **The small picture** is a WebP, longest side 512, about 15 to 60 KB. Of a picture: made by the app core (the
  `image` crate, as `intake.rs` makes thumbnails). Of a video: the web view draws one frame of the local file on a
  canvas (at one tenth of its length) and hands the bytes and the measured facts (width, height, length) to the app
  core, which keeps it in the local store, sends it (`PUT /v1/work/{id}/poster`, at most 200 KB) and then `finished`.
  A window that is closed at that moment: the row waits in "processing" and is finished at the next start.
- The server writes the poster as the generation's `poster` output and the original as an output **without a file**
  (`where: "laptop"`, the device), so every other app knows where the full file is: a finished row's view has
  `file: {"where": "laptop", "device": "<the maker's device>", "ext": "mp4", "bytes": 1963329}` (`where` is `server`
  for a take from before this change whose files the server still has; `drive` comes with phase 2). An app compares
  `device` with its own device id to know that the file is on this very laptop. `preview` and `proxy` are null for a
  take made on a laptop.

## References

- The full file stays in the laptop's own store, where `intake.rs` puts it today. The server never receives it:
  `PUT /v1/refs/{hash}` now takes the facts as JSON (`{name, ext?, kind, bytes, width?, height?, duration_ms?}`; `ext`
  is the file's type, read from the end of `name` when left out, or from `?ext=` as before; 201 when the server
  learned of the file, 200 when it knew it) and `PUT /v1/refs/{hash}/preview` the small picture (a WebP of at most
  512 KiB; pictures: the thumbnail the app core already makes; videos: one frame from the web view; sound: none; 204).
  That picture is also the reference's `thumb` in a generation's view (`/v1/media/poster/<hex>`, as before).
  `POST /v1/refs/{hash}/claim` stays: 204 when the server already knows the file, 404 when the app has to tell its
  facts. `GET /v1/refs/{hash}` (the full file) is gone (404); `GET /v1/refs/{id}/preview` stays for managers and
  teammates and answers the laptop's WebP (`Content-Type` says what it is: an older reference still has a JPEG). A
  body that is a whole file is refused: 422 `file_not_taken`.
- Using another person's take or reference as a reference needs its file on this laptop. When it is not there the app
  says "The file is on <name>'s laptop." and, once it is in Drive, offers "Open in Drive".

## What other people get

The record and the small picture. Managers (History, Production), the people of a shared project and the Library show
another person's video as its still picture, with its prompt, settings, state and cost (cost to managers only), and
say where the full file is: "On <name>'s laptop" or "In Drive" with "Open in Drive". `GET /v1/generations/{id}/original`
and the preview and proxy kinds of `GET /v1/media/...` answer 404 (for every take made on a laptop: the server never
had those files. A take from before, whose files are still in the server's media folder, is served as it was).

## Money

The same rules, behind the routes: the hold when the request is taken in (as today; the claim hands it out as the
ceiling), the hold raised at the provider's quote, settled at `succeeded` (what the provider reports, else the hold's
own amount), released at a failure. Nothing the laptop says can lower a charge below the price table's figure for
what was asked: a reported charge below the list price is settled at the list price.

## The key in the app (rules)

Rewritten on 2026-11-24, when the key guard was built (`docs/v2/BUILD.md`, "The key guard as built"). Before that the
server handed the app the key itself, which a skilled person could have taken out of their own computer.

1. **A laptop never holds an API key.** Not in the app core's memory, not in the web view, a file, the local database,
   a log, an error sentence or `Debug` output. No answer of the team server to an app carries a key, in any case.
2. What the app core holds while it works a request is a **sealed key**: the API key, the hosts it may go to, the
   headers that carry it and when it runs out, sealed so that only the key guard can open it. It is good for 10
   minutes (`TAKES_GUARD_SEALED_S`) and for the hosts of its own API only. A fresh one comes with every claim, every
   renewal of the lease (every 40 seconds) and every reroute.
3. The sealed key lives in the app core's memory only, like the key before it: never in the web view, a file, the
   local database, a log or an error sentence. It is dropped when the row's work ends, at sign-out and at exit.
4. Every request that needs the key goes to the key guard, which puts the real key on and passes it on. Requests that
   need no key go straight to their host: a result file on a plain link, an upload to an address the provider signed.
5. Every hand-out is an audit row on the server (`key_handed_out`: who, which key, which generation, the device, why,
   `sealed: true` and until when). A renewal brings a fresh sealed key for the same hand-out and writes no further row.
6. `local_ok` is true only when the server itself runs with local provider addresses (the test stacks).
7. What this protects, and what not. The key cannot be copied out of a laptop, so a person who leaves takes no key
   along, and nothing on a stolen or infected laptop gives it away. While a person's app works a request, that
   laptop can still send requests of its own to the same API through the guard for as long as its sealed key is
   good: that can spend money on the key, and the provider's own record shows it, but it never reveals the key.
   Switching a person off ends their sign-in, so they get no new sealed key.
8. The team server's own calls with a key (a balance, the check of a new key) use the key directly; it never leaves
   the server there.

## The key guard (the contract)

A small program of its own, on Cloudflare (`guard/worker.js`, a Worker; `guard/README.md` says how it is put there).
In development the same file runs on this computer (`tools/dev/guard.mjs`). It makes nothing and keeps nothing.

- **The team server's settings:** `TAKES_GUARD_URL` (the guard's address), `TAKES_GUARD_KEY` (base64 of 32 random
  bytes, the same value the guard has as its secret `GUARD_KEY`; never logged) and `TAKES_GUARD_SEALED_S` (how long a
  sealed key is good for; 600). Without the first two the server hands out no work. `takes-server guard check` asks
  the guard to open something the server sealed, and says whether the two fit.
- **The call:** `GET`, `HEAD` or `POST` on `<guard>/pass`, with `X-Takes-Target: <the full https address of the API
  call>` and `X-Takes-Key: <the sealed key>`. The body goes on as a stream. `GET <guard>/health` answers
  `{"ok":true}`. Any other method is refused (`guard_bad_request`) before the sealed key is opened: the adapters send
  only GET and POST with a key, `TRACE` would ask a server to send the request back with the key in it, and `PUT`,
  `PATCH` and `DELETE` could change things at the API (in the file since 2026-11-25; on Cloudflare once the Worker is
  put there again, see `docs/v2/KEYS.md`).
- **The sealed key:** base64url of a 12-byte nonce followed by the AES-256-GCM cipher text with its tag; the extra
  data is the text `takes-guard-v1`; the key is the shared secret. The plain text is JSON
  `{"v":1,"exp":<unix seconds>,"hosts":["api.example.com"],"set":[["Authorization","Bearer ..."]],"gen":"<generation>","who":"<person>"}`.
  `hosts` and `set` come from the adapter itself (`takes_providers::key_use`): the API's host, and for Kie the upload
  host too. A host is written in lower case, with `:port` when the port is not the usual one.
- **What the guard checks:** the target is https (plain http only to this computer, and only in the local runner);
  the sealed key opens; it has not run out (5 seconds of grace); the target's host is one of `hosts` (and on the
  guard's own list `ALLOWED_HOSTS`, when that is filled in).
- **What it passes on:** the request headers `content-type`, `content-length`, `accept`, `range`, `content-range` and
  `idempotency-key` (the adapters send no `x-` header of their own to an address that needs the key), then the
  headers of `set`. Never `Authorization`, `Cookie`, `Host`, `X-Takes-*`, `CF-*` or `X-Forwarded-*` of the caller.
  It never follows a redirect: a 3xx goes back as it is, so the key is never sent on to another host.
- **What comes back:** the API's own status and body, with `content-type`, `content-length`, `content-range`,
  `retry-after`, `location`, `etag` and the API's request id, marked `X-Takes-Guard: pass`. Never `Set-Cookie`.
- **The guard's own refusals** are JSON `{"error":{"code","message"}}`, marked `X-Takes-Guard: <code>`:
  `guard_bad_request` 400, `guard_sealed_bad` 401 (it cannot be opened), `guard_expired` 401, `guard_host` 403,
  `guard_upstream` 502 (it could not reach the API). An answer without the mark came from neither the guard nor the
  API (Cloudflare itself): the adapter calls it `guard_edge`, and a guard that cannot be reached `guard_unreachable`.
- **What the app core does with them:** `guard_expired`: it renews its lease at once, which brings a fresh sealed key,
  and sends that request once more. Every other trouble of the guard is told to the server as kind `guard` (above):
  the take waits and goes on when the guard is back. Editors read "Waiting"; managers read the reason on the Keys
  page (`GET /v1/admin/keys` has `guard: {set_up, problem, since}`).
- **Its log:** at most one line for each call (the time, the generation, the person, the target's host, the status),
  never a header's value or a sealed key.

## What is switched off on the server

`worker::run` is not started. `mediaproc` (ffmpeg) is not used; the server needs no ffmpeg. The media folder keeps
posters and reference previews only. `drive::archive` is off (the server never uploads a file). Since "As built: one
company Google Drive" the server does hold one Drive sign-in: the company account's, which the owner connects. The code
stays in the tree for now; nothing that exists is deleted from a database or a disk.

## Phase 2 (after the walk of phase 1)

- **Claude's door and `takes`** (built: "As built: Claude's door" below): `generate`, `retry_failed`, `refs_add`,
  `cancel` and `pull` go to the running app through its door (`docs/v2/MCP.md`), which sends them as the app's own,
  so the laptop works them; with the app closed they answer "Open Tavio Generator on this laptop first."
- **Google Drive** (as first built; replaced by one company Drive, see "As built: one company Google Drive" at the
  end): Settings > "Connect Google Drive" signs the person's own Google account in on
  this laptop (the desktop way with PKCE, scope `drive.file`; the token is kept in the Windows keychain; the server
  only hands out the Google client's id and secret). "Send to Drive" on a project sends every full file of it that
  this laptop has and Drive does not, into `Tavio Generator/<project>` in that Drive, carries on after a restart, and
  writes each file's Drive id and the folder's link to the server (small things), so everyone who sees the project
  reads "In Drive" and can press "Open in Drive".

## Who builds phase 1

- **Server** (`crates/server`, `crates/core/src/wire.rs`): the `work` routes over the existing queue, ledger, routing
  and fallback code; `device` on generations; references as facts and small pictures; outputs without files; what is
  switched off; the test stack's settings.
- **App** (`crates/app-core`, `crates/client-db`, `app/src-tauri`, and in the web view only what making needs): the
  worker on the laptop, the device id, files in the project folder, the `media` scheme for own files, the small
  picture of a video from the web view, references without the upload of the full file, and where the app shows
  another person's take.

## As built: server

Built on branch `v2-laptop-server` (2026-11-23). The shapes above are the ones the server answers: where the first
version of this contract was silent or the build needed more, the text above was corrected in place. The details,
the choices and what was seen working are in `docs/v2/BUILD.md`, "Making on the laptop: the server side as built".
What an app builder must know that the first version did not say:

1. **`quote` is sent before every first create, also when the provider gives no price** (`{"usd": null}`). It is the
   moment the server marks the row as being sent (state 5), which is what keeps a request from being sent twice when
   a laptop stops between the create and `task`; and its answer carries the ceiling (`max_cost_usd`) the create must
   carry. A row claimed in state 5 skips it and uses the claim's `max_cost_usd`.
2. **The lease goes in the header `X-Takes-Lease`** (or `lease` in a JSON body or the query), the device in
   `X-Takes-Device` on every `work` call.
3. **The claim's answer has more:** `refs[].ext`, `max_cost_usd`, `poll_s`, `fetch_max`; and the claim takes
   `{"holding": [...]}` so that an app that starts again gets its rows back at once.
4. **Decisions carry what the laptop needs to go on:** `wait` has `state` and `attempt`; `drop` has `seconds`;
   `reroute` has `route`, `refs`, `max_cost_usd` and keeps the lease; `failed` has `error_code` and `error_reason`.
   `quote` and `progress` can answer `{"next": "failed"}` too (a spending limit; the time-out).
5. **The error body has `reason` and `limit`,** and three kinds that are not a `ProviderError`: `failed`,
   `unreadable`, `local`.
6. **`poster` answers the hash** that `finished` names; `succeeded` answers the files under their final kinds.
7. **A row's view says `waiting` and `file`** (`GenerationView.waiting`, `GenerationView.file`).
8. **References:** the facts may carry `ext`; the small picture is a WebP and is also the reference's `thumb`.
9. **The hold is placed when the request is taken in**, as it always was, not at the claim; the route too.
10. **Takes from before** keep their files on the server and are served as they were; only a take made on a laptop
    answers 404 for its original (it has no preview or proxy at all). The full file of a reference is given by no
    route, old or new.

## As built: app

Built on branch `v2-laptop-app` (2026-11-23), against the shapes above. The details, the commands, the choices and
what was walked are in `docs/v2/BUILD.md`, "Making on the laptop: the app side as built". What the contract did not
say and the app does:

1. The device id goes with every signed-in request of the app, not only the ones that make something.
2. The app asks for work also every 5 seconds while it has takes in the making (a row that was given back for a
   while is found that way).
3. A reference whose full file is not on this laptop is refused at Generate, before anything is sent.
4. A take of one's own that another of the person's laptops made says "On another laptop of yours". A take whose
   file the server says is on this very laptop, and that is not in its folder, says it was moved or deleted.
5. A take that waits for its laptop says so on its tile ("Waiting for its laptop") and in the viewer.
6. A picture's small picture is drawn by the web view too, like a video's frame (some 20 KB). The app core can only
   write WebP without loss, which for a photograph is larger than the photograph (150 KB against 96 KB in the walk);
   it makes the small picture itself only when no window answers within 8 seconds, so a picture never waits for a
   window.
7. A fetched result is in the project's folder as `<date>_<time>_<short id>.<ext>.part` until it could be read (its
   small picture was drawn): the app's own temporary file, not a take. Only then it gets its real name and the row is
   marked downloaded. A result that cannot be read is taken away again and the take fails, so nothing unreadable
   stays in the project's folder. The row names the `.part` file meanwhile, so an app that was closed in between goes
   on with the same file.

## As built: Claude's door

Built on branch `v2-door` (2026-11-23): phase 2, first point. The contract is `docs/v2/MCP.md`, "How the making tools
reach the app"; the details, the choices and what was walked are in `docs/v2/BUILD.md`, "Claude makes through the
app, as built". What this contract did not say:

1. **A request without a device is still refused** (422 `no_device`), and `takes` no longer sends one: it asks the
   running app, which sends the request with its own sign-in and its device. With the app closed, signed out or
   signed in as someone else, `takes` answers one sentence that says so ("Tavio Generator is not open on this laptop.
   Open it and sign in, then send this again: making happens in the app. Nothing was sent.") and sends nothing.
2. **`X-Takes-Actor: agent`** on a request the app sends for the person's agent: the server records it as an
   agent's (`actor = agent`), as it recorded an agent token's request. It is taken from a person's own sign-in
   only, and changes nothing but the mark.
3. **`refs_add` gives the server no file** either: the app keeps the file and tells the facts, like a file dropped
   into the Make form.
4. **`pull` downloads nothing:** it copies the files that are on this laptop, and says of every other one where it
   is ("The file is on <name>'s laptop.").

## As built: each person's own Google Drive

**Replaced on 2026-11-24 by "As built: one company Google Drive" (at the end of this file).** What follows is the
record of the first design.

Built on branch `v2-drive` (2026-11-23). The details, the owner's steps in Google's console and what was walked are
in `docs/v2/BUILD.md`, "Each person's own Google Drive as built". What the lines of phase 2 above did not say:

1. **`file.where` stays `laptop`; `file.drive` is the link.** A take that was sent has `file: {"where": "laptop",
   "device": "...", "ext": "mp4", "bytes": 1963329, "drive": "https://drive.google.com/file/d/.../view"}`. The file
   is in both places; an app says "On this laptop · In Drive" to its maker and "In Drive" with "Open in Drive" to
   everyone else. `drive` is left out for a take that is not in Drive.
2. **A project's view has `drive`:** `[{by, by_name, link, anyone}]`, the folder of each person who sent files of it
   (each in that person's own Drive). `anyone`: its owner let anyone with the link open it.
3. **Three routes:** `GET /v1/drive/client` (the Google client and Google's addresses, for the app core only; 404
   `drive_off` when the team has none), `PUT /v1/generations/{id}/drive` `{id, link}` (the take's maker) and
   `PUT /v1/projects/{id}/drive` `{folder_id, link, anyone}` (a member, of their own folder). Each write gives the
   row a new `seq`. The server calls Google for none of this and holds no Drive sign-in.
4. **The laptop swaps Google's code itself** and keeps the refresh token in the Windows keychain, one entry per
   person and server (`drive|<server>|<person>`); sign-out keeps it, Disconnect removes it.
5. **A send is a record in the laptop's own database**, so it goes on by itself after a restart; an upload goes on
   from the byte Drive says it has.

## As built: giving up on a take whose laptop went silent

Built on branch `v2-needs` (2026-11-24); the details are in `docs/v2/BUILD.md`, "Needs you as built". What point 4
above ("The lease") did not say:

1. **A take can be stuck.** A take that is still in the making and that no laptop has held for
   `TAKES_LAPTOP_SILENT_S` (12 hours), counted from the moment its last lease ran out, is `stuck` in the managers'
   history (`GET /v1/manage/history`; `silent_since` says since when, and `stuck=true` asks for those rows only).
   Editors are told nothing new: for them the take still "waits for its laptop".
2. **A manager can give up on it:** `POST /v1/manage/generations/{id}/give-up` (managers and the owner). The take
   becomes failed with `error_code` and `error_reason` `laptop_gone` ("The laptop that was making it did not come
   back."), its hold is closed as a failure closes one, and the audit row is `generation_given_up`. 409 `not_stuck`
   when its laptop came back meanwhile.
3. **The laptop is told with what was there:** the take is over, so `claim` does not hand it out again; its lease is
   gone, so a write of a laptop that still holds it answers 409 `lease_lost` and the laptop stops and drops the sealed key;
   and the failed take comes with the change feed.

## As built: one company Google Drive

Built on branch `v2-company-drive` (2026-11-24). It replaces "each person's own Google Drive": that was a misreading.
The owner: "I want to use Google drive of our company account as a hub for all of our company data ... I dont want
each member to have his or her own account for any reason at all." The details, the routes, the owner's steps in
Google's console and what was walked are in `docs/v2/BUILD.md`, "One company Google Drive as built". What holds now:

1. **One Google account for the whole team, connected by the owner once**, in Settings > Company Google Drive. The
   owner's app does the desktop sign-in (PKCE; the permissions `drive.file` and `email`), hands Google's refresh
   token to the team server (`PUT /v1/manage/drive`) and forgets it. The server proves it, seals it with the master
   key and keeps it next to the API keys. Nobody else signs in to Google for Drive, no laptop keeps a Drive sign-in
   (the keychain entry `drive|<server>|<person>` of the first design is removed at the next start), and only the
   owner is told whose account it is.
2. **The full files still never pass through the server.** For each file the laptop asks `POST /v1/drive/uploads`
   `{generation, name, bytes, mime}` (with `X-Takes-Device`); the server opens a resumable upload at Google in the
   project's folder (`Tavio Generator/<project>` in the company's Drive, one folder per project) and answers
   `{upload_url, expires_at}`. The laptop sends the bytes to that address in pieces, with no `Authorization` header,
   and goes on from the byte Google has after a break or a restart (the address is kept per file in the laptop's
   database; one Google no longer knows is asked for again).
3. **The laptop's word is checked.** `PUT /v1/generations/{id}/drive` `{file_id}`: the server reads the file's facts
   from Google with its own sign-in and records the link only when it is the file of the upload it opened (the take's
   mark, the folder, the size, the name, not in the bin); else 409 `drive_wrong_file`.
4. **A take's `file`** has `drive` (the link, once it is in the team's Drive) and `drive_open` (anyone who has the
   link can open it). `where` stays `laptop`. An app shows "Open in Drive" only to a person the link opens for: the
   owner always, everyone else only while `drive_open` is true; otherwise the plain words "In Drive".
5. **A project's `drive`** is a list of one entry at most, `{link, anyone}`: its folder in the company's Drive.
   `PUT /v1/projects/{id}/drive` `{anyone}` (managers and the owner) sets or removes "anyone with the link can view"
   on that folder at Google; laptops no longer send folder ids.
6. **`GET /v1/drive/status`** -> `{set_up, connected, needs_connect}` for everyone (the owner also gets `email`,
   `since`, `by`). When Google ends the sign-in (`invalid_grant`), `needs_connect` is true, uploads are refused with
   409 `drive_not_connected`, the laptops' sends wait and go on by themselves once the owner has connected again, and
   the owner's Needs you says "Google Drive needs you to connect again."
7. **`TAKES_DRIVE_UPLOAD_BEARER=1`** (off by default) is for one case that is not proven with the real Google: an
   upload address that is not taken without a token. The upload's answer then also has `bearer`, a short-lived access
   token the app core sends on the upload requests and keeps in memory only.
