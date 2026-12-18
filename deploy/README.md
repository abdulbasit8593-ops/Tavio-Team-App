# The team server in the cloud: the short technical reference

**The quick-start guide is [`docs/v2/LIGHTSAIL.md`](../docs/v2/LIGHTSAIL.md).** It walks through the AWS setup and
the deployment commands. This page is for whoever looks after the machine.

These files are for version 2 on one small Ubuntu machine (written for Amazon Lightsail). **They have not been run
yet:** there is no Docker on the development computer and no cloud account. What was checked without them, and what
was not, is at the end.

## What runs

Three containers, started by `docker-compose.yml` (the project is called `tavio`):

- `db`: Postgres 17. Its data is in the volume `tavio_db`. No port is published.
- `server`: `takes-server serve`, built here from the code by `Dockerfile`. It is the team's database, queue,
  ledger, small pictures and keys. It makes no video and runs no ffmpeg: the laptops do the making. Its media folder
  is the volume `tavio_media`. It listens on port 8787 inside the Compose network, and on `127.0.0.1:8787` of the
  machine for checks.
- `caddy`: ports 80 and 443. It gets the https certificate by itself and passes requests on to the server.

## The files on the machine

Everything is in `~/tavio` of the user `ubuntu`:

| Path | What it is |
|---|---|
| `~/tavio/code/` | The unpacked archive (this folder is `code/deploy`). Replaced at every update. |
| `~/tavio/.env` | The settings and secrets. Made by `setup.sh`, never replaced. `code/deploy/.env` is a link to it. |
| `~/tavio/releases/` | The app's installers and `latest.json` (`TAKES_RELEASES_DIR`). |
| `~/tavio/backups/` | Dated copies written by `backup.sh`. |
| `~/tavio/settings.env` | Only during a run of `setup.sh`: settings handed over, then deleted. |
| `~/tavio/first-sign-in.txt` | The owner's first sign-in, until `lightsail.mjs up` moves it to the build computer. |

## The commands

On the build computer (Windows), in the repository folder:

| Command | What it does |
|---|---|
| `node tools/deploy/pack.mjs` | Packs the last commit's server code into `dist-deploy/tavio-server-<version>-<commit>.tar.gz`. |
| `node tools/deploy/lightsail.mjs up --host <IP> --ssh-key <file>` | Packs, sends, unpacks, runs `setup.sh`, brings the owner's sign-in back, checks https. Also for every update (then `up` alone). |
| `node tools/deploy/lightsail.mjs release <version>` | Sends `dist-release/<version>/` into `~/tavio/releases` (installer first, `latest.json` last). |
| `node tools/deploy/lightsail.mjs backup` | Runs `backup.sh` there and brings the copy to `dev-data/cloud/backups/`. |
| `node tools/deploy/lightsail.mjs check` | The three checks, and the key guard. |
| `node tools/dev/team.mjs key <file> --server https://<name>` | Stores the API key on the cloud server, the way the Keys page does. |

On the machine, in `~/tavio/code/deploy`:

| Command | What it does |
|---|---|
| `bash setup.sh` | Everything, from a fresh Ubuntu. Safe to run again. |
| `bash backup.sh` | One dated copy now. |
| `sudo docker compose ps` | The three parts and their state. |
| `sudo docker compose logs -f server` | The server's log. |
| `sudo docker compose restart server` | Starts the server again (after a change in `~/tavio/.env`: `sudo docker compose up -d`). |
| `sudo docker compose exec server takes-server <command>` | The server's own commands, for example `guard check`, `drive status`, `invite --email <e> --role editor`, `user reset-link --email <e>`. |

## Without the sending tool

`lightsail.mjs up` does only this, and it can be done by hand:

1. `node tools/deploy/pack.mjs`, then copy the archive to the machine as `~/tavio/tavio-server.tar.gz`.
2. There: `cd ~/tavio && rm -rf code && mkdir code && tar -xzf tavio-server.tar.gz -C code`.
3. Optional: write `~/tavio/settings.env` with the values to hand over (the names of `.env.example`, one
   `NAME=value` a line, plus `PUBLIC_IP`, `OWNER_EMAIL`, `OWNER_NAME`). `chmod 600` it. `setup.sh` reads and deletes it.
4. `bash ~/tavio/code/deploy/setup.sh`. At a terminal it shows the owner's first password once.

## What `setup.sh` does

In this order, asking nothing: Docker with Compose and the builder (Ubuntu's own packages), ports 80 and 443 in the
machine's firewall when that is on, a 4 GB swap file when the machine has under 4 GB of memory, `~/tavio/.env`
(the database password and the master key are made once and kept), the server's name, the build, the start, a wait
for `/v1/health` on the machine and then over https, the owner's first account when the database has no account,
`takes-server guard check`, and a nightly backup (`/etc/cron.d/tavio-backup`, 21:15 UTC).

It ends with exit code 0 when all is well, 2 when the server runs but something needs attention (it says what under
NEEDS ATTENTION), 1 when it stopped.

## The server's name and https

The app takes only an https address for a server that is not its own computer, and app updates need https.

- **One setting decides: `TAKES_DOMAIN` in `~/tavio/.env`.** Empty: the free name made from the machine's public
  address, for example `203-0-113-7.sslip.io` (sslip.io answers every such name with the address inside it; no
  account is needed). A domain of your own: write it there, point its DNS **A** record at the machine's static IP,
  and run `setup.sh` again (or `lightsail.mjs up --domain <name>`).
- `setup.sh` writes `SERVER_NAME` and `TAKES_PUBLIC_URL` from it at every run. The address for the free name is the
  one `lightsail.mjs up` connects to (`PUBLIC_IP` in `settings.env`). A run by hand keeps the free name it has; only
  a first run by hand asks the machine for its own address (Amazon's metadata, then `checkip.amazonaws.com`).
- Caddy asks Let's Encrypt for the certificate (and ZeroSSL when that fails) and renews it by itself. Ports 80 and
  443 must be open for that.
- With a domain on Cloudflare: Proxy status **DNS only** (grey cloud). Through Cloudflare's proxy the free plan
  refuses uploads over 100 MB.
- **Changing the name later** changes the server's address for every app: each person signs out once and signs in
  with the new address, and the next installer is built with it. Choose before the team installs.
- The free name depends on the static IP. Keep the static IP attached; a new IP is a new name.

## Settings

`.env.example` lists every setting of `~/tavio/.env`. The Compose file sets these for the server:
`TAKES_DATABASE_URL`, `TAKES_MASTER_KEY`, `TAKES_PUBLIC_URL`, `TAKES_LISTEN`, `TAKES_MEDIA_DIR`,
`TAKES_TRUSTED_PROXIES`, `TAKES_RELEASES_DIR`, `TAKES_GUARD_URL`, `TAKES_GUARD_KEY`,
`TAKES_GOOGLE_SIGNIN_CLIENT_ID`, `TAKES_GOOGLE_SIGNIN_CLIENT_SECRET`, `TAKES_DRIVE_UPLOAD_BEARER`,
`TAKES_BUDGET_TZ`, `TAKES_CONTACT_EMAIL`.

- `TAKES_TRUSTED_PROXIES` is the Compose network's range (`172.28.0.0/24`, fixed in `docker-compose.yml`). Without
  it every person shares Caddy's address and one bad script locks the whole team out of signing in. Change it only
  together with the `subnet` there.
- `TAKES_GUARD_URL` and `TAKES_GUARD_KEY`: the key guard on Cloudflare (`guard/README.md`). Without both the server
  hands out no work.
- The Google client is the one of type "Desktop app". Google sends the browser back to the app on the laptop, not to
  the server, so nothing in Google's console names the server's address for sign-in.

### Settings left out

The server's code reads these too. They are left out on purpose:

| Setting | Why it is not set |
|---|---|
| `TAKES_WORKERS`, `TAKES_FFMPEG`, `TAKES_FFPROBE` | The old worker. The laptops do the making; the server starts no worker and runs no ffmpeg. |
| `TAKES_GOOGLE_CLIENT_ID`, `TAKES_GOOGLE_CLIENT_SECRET`, `TAKES_DRIVE_ROOT_NAME`, `TAKES_DRIVE_WARN_GB`, `TAKES_ARCHIVE_KEEP_DAYS`, `TAKES_DRIVE_WORKERS` | The old Drive archive, switched off in the code. The company's Google Drive uses the sign-in client above. |
| `TAKES_GOOGLE_OAUTH_URL`, `TAKES_GOOGLE_API_URL`, `TAKES_GOOGLE_SHEETS_URL`, `TAKES_GOOGLE_SIGNIN_AUTH_URL`, `TAKES_GOOGLE_SIGNIN_TOKEN_URL`, `TAKES_GOOGLE_SIGNIN_KEYS_URL`, `TAKES_REVANA_URL`, `TAKES_KIE_URL`, `TAKES_KIE_UPLOAD_URL` | Where Google and the APIs are. The real addresses are the defaults. |
| `TAKES_MAX_OUTPUT_BYTES`, `TAKES_OPS_WAIT_HOURS`, `TAKES_FALLBACK_AFTER`, `TAKES_FALLBACK_FACTOR`, `TAKES_JOB_TIMEOUT_SECS`, `TAKES_LAPTOP_WAIT_SECS`, `TAKES_LAPTOP_SILENT_S`, `TAKES_IP_MAX_FAILURES`, `TAKES_GUARD_SEALED_S` | Limits and waits. The defaults are the ones meant. To change one, add it under `environment:` in `docker-compose.yml`. |
| `TAKES_DEV`, `TAKES_TEST_PG` | Development and tests only. Never on a real server. |
| `TAKES_ADMIN_PASSWORD`, `TAKES_PROVIDER_KEY` | Read by single commands. `setup.sh` sends the first password on standard input; keys are stored through the app or `team.mjs key`. |

## The machine: memory, disk, time

- **The plan: 2 GB of memory, 2 vCPUs, 60 GB disk** (Lightsail's 12 dollar plan). Running needs little: the three
  containers use a few hundred MB. The build is what needs memory: the Rust compiler. `setup.sh` adds a 4 GB swap
  file for it and compiles 2 things at once (1 on a machine with under 1.5 GB).
- The 1 GB plan (7 dollars) would most likely run the server, and may build it with the swap file, slowly. It was
  not tried. A Lightsail plan cannot be made smaller afterwards, only larger (through a snapshot).
- **Time.** The first build compiles about 240 crates: expect 20 to 40 minutes on that plan. Lightsail's small plans
  may slow the processor down after a long burst; the build then takes longer and still ends. A later build compiles
  only the server's own code (Docker keeps the rest): a few minutes. Measured on the build computer with 2 jobs: see
  `docs/v2/BUILD.md`, "Ready for Lightsail".
- Disk: the build image and its kept files take about 5 GB, the swap file 4 GB.
- **Building on Windows for Linux is not practical** without Docker or WSL: two parts of the server (`ring`, and
  OpenSSL for its https calls) need a C compiler for Linux. So the machine builds its own server.

## App updates

`node tools/release/release.mjs build <version> --server https://<name>` on the build computer, then
`node tools/deploy/lightsail.mjs release <version>`. The server then offers the installer on `https://<name>/download`
and installed apps update themselves (`docs/release.md`). `https://<name>/v1/app/update/windows/x86_64/0.0.0` answers
204 while nothing is published.

## Backups

`backup.sh` writes `~/tavio/backups/<date>_<time>/` with `database.dump`, `media.tar.gz` and `settings.env` (a copy
of `.env`: without the master key in it, nothing sealed in the database can be read). It runs every night and keeps
the newest 7. A copy on the same machine does not survive the loss of the machine: `lightsail.mjs backup` brings one
to the build computer (`dev-data/cloud/backups/`, free). Lightsail's own snapshots are the paid way: see the owner's
page.

To put a copy back on a machine set up with `setup.sh` (it replaces what is there):

```
cd ~/tavio/code/deploy
sudo docker compose stop server
sudo docker compose exec -T db pg_restore -U takes -d takes --clean --if-exists < ~/tavio/backups/<name>/database.dump
sudo docker compose run --rm -T --no-deps --user root --entrypoint sh server -c 'rm -rf /data/media/* && tar -C /data -xzf - && chown -R takes:takes /data/media' < ~/tavio/backups/<name>/media.tar.gz
# TAKES_MASTER_KEY in ~/tavio/.env must be the one of the copy's settings.env
sudo docker compose up -d
```

These lines were written, not run.

## Starting fresh, not moving

The cloud server starts **empty**. What is on the development computer's team server (`node tools/dev/team.mjs`:
three made-up sign-ins, test projects, one API key sealed with that computer's master key) is not moved:

- the key is stored again with one command (`team.mjs key <file> --server https://<name>`), the owner connects the
  company's Google Drive again in the app, and people are invited again from Manage > People;
- every app must sign in again anyway, because the server's address changes, and it then reads everything afresh;
- a move would carry that computer's master key and a database copy across, for nothing the team needs.

Not carried over by starting fresh: what a manager set on Models and APIs, limits, and the records of test takes.

If a move is ever wanted: `pg_dump -Fc` of the old database, the old media folder and the old `TAKES_MASTER_KEY`
into `~/tavio/.env` before the first start, then `pg_restore` as above. The migrations' files have the same bytes on
Windows and Linux (`.gitattributes`), so the database's own record of them fits.

## Checked without Docker, and not checked

Checked on the development computer (2026-11-25): the Compose file parses and every `${NAME}` in it is in
`.env.example`; every `TAKES_*` setting the server's code reads is set there or in the table above; `bash -n` on
both scripts, and the settings helpers of `setup.sh` run in Git Bash; the archive unpacks and
`cargo check --locked -p takes-server` and `cargo build --release --locked -p takes-server` pass from the unpacked
copy on Windows; the image tags (`rust:1.96-bookworm`, `debian:bookworm-slim`, `postgres:17`, `caddy:2`) exist;
`team.mjs key --server` against a local server.

Not checked, because it needs Docker, Linux or the machine: the image build (and that the server compiles on
Linux), the Compose stack, Caddy and the certificate for the free name, `setup.sh` and `backup.sh` as a whole,
`lightsail.mjs` over a real SSH connection, the restore lines above.
