# Tavio Generator: where the build stands (2026-11-15)

The app is called **Tavio Generator** (the code keeps its working name "Takes": `takes-server`, the `takes` command
line, the `TAKES_*` settings). Everything planned is built except Higgsfield, the history screens for senior editors,
Google sign-in for managers, Kie's callback and a macOS version. On 2026-11-14 the manager side (the Manage page with
People and Keys), invites by Slack name, right-click Download and the new name were added and tested: 751 Rust,
344 app and 86 tool tests pass, all four walk-throughs of the real app pass (one is new: the manager walk), and
all 8 speed proofs pass. **The Google Drive archive passed its first live test** (step d): your Google account is
connected, and test videos reached your Drive with their prompts, records and index sheet, and came back byte for byte.
No real provider has been called yet: the Revana test waits for your go (step c).

## What it can do now

- **Editor app (Windows).** A projects page and a project page; a composer for Seedance 2.5 (prompt, reference
  pictures and videos, start and end frames, 480p or 720p); a history that scrolls 50,000+ videos without lag; a
  preview with Reuse and Download; a Cancel button while a video is still waiting. **New:** a right-click on any video
  (grid, masonry or list) offers Download and Reuse. Downloads go to
  `Downloads\Tavio Generator\<project>\<date>_<time>_<id>.mp4` (the id is the one the video's Drive archive files
  carry), and a message offers Show in folder. Editors see only their own videos and never a cost, a key or a provider.
  When the server cannot be reached the app says so and sends waiting requests later.
- **Manage page (new; managers and admins only).** The same app: a manager or admin sees a **Manage** button in the top
  bar, editors never do, and the server refuses every manager answer to an editor.
  - **People:** everyone with their key and their spend today, this week (from Monday), this month and in all, plus the
    team's four totals. **Invite person** asks for the name exactly as it shows in Slack, the email and the role, and
    gives a message to paste into Slack with the download link and the invite link (it works for 7 days). Per person:
    rename, change key, switch off or on. Open invites can be cancelled. A role is chosen in the invite; the app has no
    button yet to change it later.
  - **Keys:** add a Revana or Kie key with a label (Kie also asks its dollars per credit). Each key shows only its last
    four characters, its balance, how many people use it and its spend. Make one key the team default, replace a key,
    switch one off or on, or read its balance now. A key is checked with the provider as it is added; a refused key is
    marked at once.
  - Each person can be put on one key; everyone else uses the team default. When a key is busy or out of credit, the
    video moves to the next key by the old fallback rules.
- **Invites.** The invite link opens a small page on the server with a **Download Tavio Generator** button. The
  editor installs the app, opens it and pastes the same link; the app greets them by the invite's name and asks only
  for a password.
- **Team server.** Editor, manager and admin roles; many videos at once for the whole team. It records who made what,
  with which model, key and provider, and what it cost. A person can be switched off at once.
- **Revana and Kie.** Both are connected through the server. Keys are added from the Manage page (or `takes-server`),
  stored sealed on the server, never on a laptop, and can be replaced without a restart.
- **Spend ledger, budgets and fallback.** Before a video is sent, its price is held against the limits; when it is
  done, the provider's real cost is booked. Limits per person and for the team, per day or per month (set with
  `takes-server budget set`). Once an hour each key's balance is compared with the ledger.
- **Google Drive archive.** Each finished video goes to one Google account's Drive (folder "Tavio Generator Archive")
  with its prompt, settings and references, checked by checksum, in folders by project and date, with an index sheet
  per project. The server keeps its own copy for 30 days, then downloads come from Drive. Nothing in Drive is ever
  deleted.
- **`takes` command line and the Claude Code skill.** Claude Code can run whole batches: send a list of shots, wait,
  make contact sheets, retry the failed ones, download the files and, for managers, show the cost. Everything it does
  is marked as agent work. Sending the same list twice never pays twice.
- **Installer and updates.** A Windows installer for one user (no administrator rights). The server's `/download`
  address gives invited people the newest installer. The app updates itself from your server; every update is signed
  and checked; editors press Restart when "A new version is ready." shows.

Not built: Higgsfield (it needs its API details and its own adapter), the history screens where senior editors review
a person's work, Google sign-in for managers, Kie's callback (the server asks Kie for news every few seconds instead),
a macOS version, a command to retry Drive uploads that gave up.

## Release builds made on 2026-11-14

All were built after the last fix, so they contain every fix listed under "What was tested".

| File | Size | What |
|---|---|---|
| `target\release\bundle\nsis\Tavio Generator_0.1.0_x64-setup.exe` | 5.3 MB | the installer, not installed; no update signature yet (that needs the key of step e); published as `Tavio_Generator_0.1.0_x64-setup.exe` |
| `target\release\takes-app.exe` | 19.8 MB | the app itself (the installer holds it) |
| `target\release\takes-server.exe` | 16.0 MB | the team server (the real server builds its own copy with Docker) |
| `target\release\takes.exe` | 3.8 MB | the `takes` command line for Claude Code (step g) |
| `target\release\takes-standin.exe` | 2.2 MB | the fake provider for development; never used on the real server |

The old `Takes_0.1.0_x64-setup.exe` of 2026-11-13 is still in the same folder; it is the old name, do not hand it out.

## What was tested (2026-11-14)

- **Every automated test passes:** 751 Rust tests (server, providers, stand-in, local database, app core, the
  `takes` command line, end to end), 344 app tests and 86 tool tests. None fails; one slow speed test is
  skipped on purpose. On 2026-11-13 there were 680, 295 and 68. The new tests cover people, invites by name, the invite
  page and `/download`, keys, routing by person, the four spend periods in the server's time zone, right-click Download
  and the file names, and an end-to-end test that drives the real server through the app's own core. Plan: `docs/plans/2026-11-14-manager-side.md`.
- **All four walk-throughs of the real app pass** on the merged build: the local one (10 of 10), the server one (13 of
  13), the phase 3b one (15 of 15) and the new manager one (a to j). In the manager walk an admin invites "Sara Khan
  (walk)" from Manage > People. She joins from the link and is greeted by that name, with no Manage button. A key is
  added and she is put on it. Her video is made on that key, and the Manage page shows the same $0.45 as the ledger. A
  right-click downloads it with the right name, byte for byte. Switching her off signs her out. No money, key or
  provider word reaches her app or its database. Details and five screenshots: `docs/manager-side-results.md`.
- **All 8 speed proofs pass** (`bench/results/2026-11-14_05-57-25.json`).
- **2 more real bugs were found and fixed on 2026-11-14:**
  - Pressing the brand or Manage while the app opened its first screen was undone a moment later, when the last
    project opened over it (found by the local walk-through).
  - When a provider did not answer while a key was added or its balance read, the app gave up after 30 s and said
    "Could not reach the server", although the key was saved; trying again then said the label was taken. The server
    now waits at most 10 s for the provider and always answers (found by the end-to-end test).
- **Earlier (2026-11-13):** the tests written for the quick-mode parts found 14 real bugs, all fixed:
  - a request the server kept failing was sent again forever;
  - a video that might already have reached Revana could also be sent to Kie and paid twice;
  - a cancel could be lost in three ways, and a double click on Cancel answered wrongly;
  - four Drive bugs (a folder deleted by hand, Windows device names such as CON, a damaged file kept, names that
    differ only in capitals);
  - two in the `takes` command line;
  - the release tool could print the private key;
  - "Offline" shown instead of "Server trouble", and the first sign-in after a server restart failing.

  The five gaps those tests left open were closed afterwards: a cancel that cannot reach the server is kept and sent
  again; the first request after a server restart is retried; each video has one row in its Drive index sheet; an
  original deleted by hand in Drive says so; and two projects whose names differ only in capitals get separate folders.

## What was NOT tested

- **No real call to Revana or Kie was ever made.** Every test uses stand-ins, so what the adapters assume about the real
  providers is unconfirmed until your first real run (step c).
- **Google Drive was tested live once, on this computer** (2026-11-14, the local server with the stand-in provider): your
  account connected through the sign-in code; 4 test videos in 2 projects each got their own folder (project, month,
  day, video) with the video, its prompt and its record file, all checked against Drive's checksum, one row each in the
  project's `_index` sheet, and no error or warning in the server's log. One original was then fetched back from Drive
  (the server's copy set aside) and was byte for byte the same. Not tested live: references in Drive, Google's daily
  upload limit, the 30-day clean-up of the server's copies, and a sign-in that Google ended.
- **The deploy files (Docker, Caddy) never ran** (Docker is not installed on this computer).
- The installer was built but never installed, so the publisher "Tavio" in Apps & features was not seen, and no update
  was ever delivered.
- **Not walked in the real app** (covered by automated tests only): a Kie key with dollars per credit, Replace key,
  Make default, a key switched off and on, Rename, Cancel invite, switching a person on again, and a manager who is not
  an admin.
- **Limits that remain** (each rare or by design):
  - A role changed on the server shows after the person signs in again: a new manager gets the Manage button then; a
    former manager keeps the button until then, but every manager answer is refused.
  - After a person is moved between a Revana key and a Kie key, their composer can show the old provider's options for
    up to 10 minutes.
  - Switching off signs out an idle app within 15 seconds (at once when the person has a request waiting).
  - If the connection drops at the very moment a manager sends an invite or a new key, the app may send it again: that
    makes a second invite (cancel one), or answers "label taken" for the key, which was saved the first time.
  - If the database fails halfway through adding a key, the key is saved but not used; Make default (or
    `takes-server route add`) puts it to work.
  - A cancel that could not reach the server is sent again every 10 seconds to 5 minutes until the server answers. If
    the server starts making the video before then, the video is made.
  - The Drive index sheet finds a video's row by its Id column. Deleting that column by hand, or sorting the sheet at the
    very moment a row is rewritten, can still add a second row or overwrite another one.
  - An original deleted in Drive is reported as deleted only while the Google account that archived it is connected.
  - The archive's locks work inside one server process, which is how the server is deployed.
- **Not covered by tests:** when the installed app checks for updates; `takes wait` riding out a dropped connection;
  failed downloads in `takes pull` and `takes sheet`; a Drive job that loses its turn halfway; a graceful stop of the
  server with Ctrl+C.

To run the tests again (or ask Claude Code to run them and fix what fails), from the repository folder:

```
node tools/pg/pg.mjs start
cargo test --workspace --exclude takes-app
node --test tools/*/*.test.mjs
cd app && npm test
```

The walk-throughs of the real app (`tools/walk`, `tools/walk3a`, `tools/walk3b`, `tools/walk4`) are in `README.md`.

`node tools/pg/pg.mjs stop` stops the test database afterwards.

## Your steps, in order

On the server, every `takes-server ...` command below is typed in the `deploy` folder as
`docker compose run --rm --entrypoint takes-server server ...`. Passwords and keys are typed on the line the command
waits for, never written into the command.

**(a) The server.** It must run all the time and be reachable by every editor's app. No paid server is needed. Two
free ways, your choice is still open:
- **Oracle Cloud "Always Free"** (recommended): a Linux server with 2 cores, 12 GB of memory and 200 GB of disk at no
  charge. Sign-up asks for a card to check who you are; Always Free servers are not charged. Two catches: a region can
  run out of free servers at sign-up (try again later or another region), and Oracle can take back a free server that
  stays idle for a week.
- **A PC that stays on** (at the office or at home), with Docker. Your router must pass ports 80 and 443 to it, and the
  internet connection must be up whenever the team works.

Either way, a free address from DuckDNS (for example `your-team.duckdns.org`) points at it; the server gets its
own certificate. Disk: it keeps each original for 30 days (`TAKES_ARCHIVE_KEEP_DAYS`) and a small copy of every video
for good; everything is also in Drive.
1. Copy the repository to it (the setup is in its `deploy` folder; Docker builds the server from the repository).
2. In `deploy`, copy `.env.example` to `.env` and fill it in: the server's name and address, a database password and a
   master key (`openssl rand -base64 32`). Keep a copy of the master key somewhere safe.
3. `docker compose up -d --build`
4. Make the first admin: `takes-server admin create --email you@example.com --name "Your Name"` (type a password of at
   least 10 characters). Everything after this is done in the app: sign in with that account on the Manage page.

Full guide: `deploy/README.md`.

**(b) Keys.** Needs: an API key at Revana and at Kie, with credit on each, and Kie's dollars per credit (from your
top-up). Costs: only the credit you buy.
1. In the app: **Manage > Keys > Add key**. Pick the provider, give the key a label ("Revana main"), paste the key (and
   for Kie its dollars per credit). The first key becomes the team default. The balance shows at once; "key refused"
   means the provider did not take it.
2. Put people on keys in **Manage > People** (More > Change key); everyone else uses the team default.
3. Prices: each provider gets the list prices of every model (Seedance 2.5, Kling 4.0, Nano Banana 2.1, Seedream 5.5)
   when its first key is added. If yours differ:
   `takes-server price set --provider revana --model seedance-2.5 --per-second 480p=0.09 --per-second 720p=0.21 --video-input 480p=0.059 --video-input 720p=0.15`
   (a picture model is priced per picture: `--model nano-banana-2.1 --per-image 1K=0.03 --per-image 2K=0.03 --per-image 4K=0.04`).
4. Limits (optional): `takes-server budget set --scope team --period month --usd 500`; one person:
   `takes-server budget set --scope user --email editor@example.com --period day --usd 20`.

**(c) The first real run: `takes-live`.** Runs on this computer; the server is not needed. Your Revana key is already
in `dev-data\live\.env` (that folder is never committed). Revana only, for now: $0.36 with no pictures, up to $2.52 with
3 avatar pictures (list prices). Tell Claude when to run it, or:
1. `cargo run -p takes-devtools --bin takes-live -- --provider revana --refs "<picture folder>"` prints the plan and the
   cost; it spends nothing.
2. The same command with `--yes` at the end sends the paid requests.
3. Read `dev-data\live\report.md`: accepted or refused (faces), seconds, charged against expected.
Kie later: add `KIE_API_KEY=...` and `KIE_USD_PER_CREDIT=...` to the same file and use `--provider kie` or `both`.

**(d) Google Drive.** You made the Google Cloud project "Tavio Generator", turned on the Drive and Sheets APIs, filled
in the consent screen and made the client; its ID and secret are in `dev-data\live\.env`, and Google accepts them.
Costs: nothing (Google allows about 750 GB of uploads a day; the server warns at 600 GB).
1. **Done (2026-11-14):** your account was added under Google Auth Platform > Audience > Test users, connected with
   `node tools/dev/stack.mjs drive-connect --database takes_live`, and the live test passed. The test files are in the
   Drive folder "Tavio Generator Archive (test)"; you may delete that folder whenever you like.
2. **Publish the app before the real server goes live.** While Google Auth Platform says "Testing", Google ends the
   sign-in after 7 days and the archive stops until someone connects again. Publish app stays greyed out until the
   Branding page has an **Application home page** and an **Application privacy policy link** on a website you own,
   with that website's domain under **Authorized domains**. The team server has both pages (added 2026-11-15):
   `https://<your server's address>/` and `https://<your server's address>/privacy`. Once the server runs at its
   address, put those two links in Branding, add the address under Authorized domains, save, then press Publish app.
   Do not upload a logo: a logo makes Google review the app first.
3. On the real server: put the same client ID and secret into `deploy/.env` as `TAKES_GOOGLE_CLIENT_ID` and
   `TAKES_GOOGLE_CLIENT_SECRET`, run `docker compose up -d`, then `takes-server drive connect --by you@example.com` (sign
   in the same way) and check with `takes-server drive status`.

**(e) Releases.** Needs: this computer (Rust and Node are set up). Costs: nothing, unless you buy a code-signing
certificate. The name is done ("Tavio Generator").
1. Once: `node tools/release/release.mjs keygen`. Back up `dev-data\release\updater.key` somewhere safe: without it no
   update can ever reach the installed apps. Commit `tauri.conf.json`, never the key.
2. Each release: `node tools/release/release.mjs build 0.1.0 --notes "What changed"`, try the installer on one computer,
   then `node tools/release/release.mjs publish 0.1.0 --to <folder>` and copy that folder to `deploy/releases` on the
   server (installer and `.sig` first, `latest.json` last). From then on the invite's Download button gives this
   installer.
3. Optional: a code-signing certificate (a yearly fee) makes Windows name your company as the publisher instead of
   warning "Windows protected your PC". Without it, editors press "More info" > "Run anyway" once.

Details: `docs/release.md`.

**(f) Invite the team.** In the app: **Manage > People > Invite person**. Type the name exactly as it shows in Slack,
the email and the role, then Copy and paste the message into Slack. The editor clicks the download link, installs,
opens Tavio Generator, pastes the invite link and chooses a password. Managers are invited the same way with the role
Manager (only an admin can make another admin).

**(g) Claude Code.** Needs: ffmpeg on the PATH for contact sheets. Costs: nothing extra (its videos cost what any
video costs).
1. `cargo build --release -p takes-cli` (done), then copy `target\release\takes.exe` to a folder on your PATH.
2. Copy `skills\takes` to `%USERPROFILE%\.claude\skills\takes`.
3. `takes login https://<your server> user@example.com` (you type the password).
4. `takes agent-token new` (once; from then on Claude's work is marked as agent work).

Details: `skills/takes/README.md`.

**(h) Hand checks still open.**
- Install the installer on one computer, open the app, join with an invite.
- Drag a file from Explorer onto the composer's references card and onto the End slot (the automatic try failed).
- Hover a video tile with a real mouse in the installed app.
- Run the speed check on an editor's laptop: copy `takes-app.exe` and the `dev-data` folder there, run
  `takes-app.exe --bench --db dev-data\takes-dev.db --media dev-data\store`, copy the report back into `bench/results/`.

## More detail

- Roadmap and status per phase: `docs/plans/ROADMAP.md`
- The manager side, its decisions and the server's answers: `docs/plans/2026-11-14-manager-side.md`
- What fast mode changed and every build decision: `docs/plans/2026-11-12-phase3b-rulings.md`
- The tests written for the quick-mode parts: `docs/plans/2026-11-13-fast-mode-tests.md`
- Results: `docs/phase1-results.md`, `docs/phase2-results.md`, `docs/phase3a-results.md`, `docs/phase3b-results.md`,
  `docs/manager-side-results.md`
