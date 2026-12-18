# Tavio Generator (`Tavio-Team-App`)

![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)
![React](https://img.shields.io/badge/React-19-149ECA?logo=react&logoColor=white)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL-17-336791?logo=postgresql&logoColor=white)
![Cloudflare Workers](https://img.shields.io/badge/Cloudflare_Workers-Key_Guard-F38020?logo=cloudflare&logoColor=white)
![Version](https://img.shields.io/badge/version-2.0.0-4F46E5)

**Tavio Generator** is a cross-team desktop platform for AI video and image generation built with **Rust**, **Tauri v2**, **React 19**, **PostgreSQL 17**, and **Cloudflare Workers**. Its user-facing name is *Tavio Generator*, while workspace crates, binaries (`takes-app`, `takes-server`, `takes`), and `TAKES_*` environment variables retain the internal name *Takes*.

In v2, **generation runs on each team member's laptop** while **a lightweight team server owns identity, RBAC, routing, spend ledger, queues, and compressed posters**. Full video files and raw references never traverse the team server, and plaintext provider API keys never touch any laptop.

---

## Key Capabilities

- **Laptop-side execution, central control plane:** The desktop app (`takes-app-core`) claims up to 4 leased jobs at a time (`POST /v1/work/claim`), uploads references, submits and polls providers, downloads full outputs directly into project folders, and sends back only compact WebP posters and metadata.
- **Zero-key laptops via Cloudflare Key Guard:** Provider keys are encrypted at rest on the server with **XChaCha20-Poly1305** (`TAKES_MASTER_KEY`). Laptops receive short-lived **AES-256-GCM** sealed keys (default 10-minute TTL, renewed every 40 seconds) that only the zero-dependency Cloudflare Worker (`guard/worker.js`) can open and inject for whitelisted `ALLOWED_HOSTS`.
- **Multi-provider routing & fallback:** Supports **Revana**, **Kie**, and **Google Flow** (via a local FastAPI/Playwright helper + Chrome MV3 extension on `127.0.0.1:8612`), plus a dynamic model catalogue and a local `takes-standin` mock server for offline testing.
- **Role-based access & spend governance:** Strict separation between **Owner** (`admin`), **Manager**, and **Editor** roles. Editors never receive pricing, costs, budgets, provider names, or key metadata. Managers control allowed models/parameters, per-person and per-model key routes, daily/monthly USD budgets (with ledger holds, quotes, and settlements), invite/reset links, and update deadlines.
- **Real-time sync & high-scale gallery:** Incremental cursor sync (`GET /v1/changes`) backed by Server-Sent Events (`GET /v1/stream`), a bundled SQLite + FTS cache (`takes-client-db`), BLAKE3 content-addressed storage, ThumbHash placeholders, and a compact little-endian binary tile index (`16`-byte header + fixed `64`-byte records) engineered for 50,000+ takes.
- **Single company Google Drive hub:** The Owner connects one Google Workspace/Drive account once (PKCE OAuth; refresh token sealed on the server). Laptops upload full finished files directly to Google via server-brokered resumable upload URLs (`POST /v1/drive/uploads`), and the server verifies each file's metadata and project folder before recording the link.
- **On-demand 2K / 4K upscaled downloads (Google Flow):** Finished Google Flow images (2K / 4K) and videos (1080p / 4K) can be requested through `POST /api/takes/{id}/bigger` on the local helper, with built-in credit guards, pacing, and queue-safety handling.
- **CLI & MCP agent integration:** The `takes` binary supports scripted JSONL batch workflows (`submit`, `wait`, `sheet`, `retry`, `pull`) and acts as a stdio **MCP server** (`takes mcp`) exposing **36 tools** from a single canonical schema (`crates/cli/src/mcp/table.rs`). Mutating/local-file operations route through the running desktop app's authenticated loopback door (`agent-door.json`) and are audited as `actor = agent`.
- **Hardened desktop shell & signed auto-updates:** Strict WebView2 CSP (zero direct external network requests from React), custom async `media:` URI scheme with HTTP Range support, OS keychain token storage (Windows Credential Manager), signed passive NSIS updates (`tauri-plugin-updater`, `requireSignedVersion: true`), and server-enforced update deadlines (`426`).

---

## System Architecture

```mermaid
flowchart TB
  subgraph laptop["Team Member Laptop (Windows Desktop)"]
    ui["React 19 UI (Vite / Astryx / Zustand)"]
    tauri["Tauri v2 Shell (takes-app, 107 IPC commands)"]
    core["App Core Engine (takes-app-core, 4-slot worker)"]
    sqldb[("SQLite + FTS (takes-client-db)")]
    store[("Local Media Store (BLAKE3 / Downloads)")]
    door["Local Agent Door (127.0.0.1 ephemeral port)"]
    cli["CLI and MCP Server (takes / takes mcp, 36 tools)"]
    agent["AI Agent or Terminal (Claude Code / skills)"]
    helper["Flow Helper (FastAPI + Playwright, 127.0.0.1:8612)"]
    ext["Chrome MV3 Extension (chrome.debugger)"]

    ui -->|"Tauri IPC / media scheme"| tauri
    tauri --> core
    core --> sqldb
    core --> store
    agent -->|"stdio JSON-RPC 2.0"| cli
    cli -->|"HTTP + Bearer secret"| door
    door --> core
    core -->|"HTTP + X-Flow-Token"| helper
    helper <-->|"WS /ext/ws and /ext/cdp"| ext
  end

  subgraph edge["Edge Security Layer"]
    guard["Cloudflare Worker Key Guard (guard/worker.js)"]
  end

  subgraph cloud["Team Server (Amazon Lightsail / Docker Compose)"]
    caddy["Caddy 2 Reverse Proxy (ports 80 / 443, TLS)"]
    srv["Rust API Server (takes-server, port 8787, 105 routes)"]
    pg[("PostgreSQL 17 (24 migrations)")]
    vols[("Docker Volumes (posters and releases)")]

    caddy -->|"HTTP / SSE (flush_interval -1)"| srv
    srv --> pg
    srv --> vols
  end

  subgraph external["External Providers and Google"]
    revana["Revana API (api.revana.si)"]
    kie["Kie API (api.kie.ai / upload host)"]
    gflow["Google Flow (flow.google.com)"]
    gdrive["Company Google Drive and OAuth"]
  end

  core <-->|"HTTPS JSON / SSE (X-Takes-Device)"| caddy
  cli -->|"HTTPS read and manage calls"| caddy
  core -->|"POST/GET /pass (X-Takes-Key sealed)"| guard
  guard -->|"HTTPS + real API key"| revana
  guard -->|"HTTPS + real API key"| kie
  core -->|"Direct result download / signed upload"| revana
  core -->|"Direct result download"| kie
  core -->|"Resumable upload URL (no server proxy)"| gdrive
  ext <-->|"User-signed-in Chrome tab"| gflow
  srv -->|"OAuth verify / Drive upload URLs / balance"| gdrive
  srv -->|"Balance and catalogue checks"| revana
  srv -->|"Balance and catalogue checks"| kie

  classDef app fill:#1e3a5f,stroke:#60a5fa,color:#ffffff
  classDef infra fill:#1e4620,stroke:#4ade80,color:#ffffff
  classDef sec fill:#7c2d12,stroke:#fb923c,color:#ffffff
  classDef ext fill:#4c1d95,stroke:#c084fc,color:#ffffff
  classDef data fill:#334155,stroke:#94a3b8,color:#ffffff

  class ui,tauri,core,door,cli,agent,helper,ext app
  class caddy,srv infra
  class guard sec
  class revana,kie,gflow,gdrive ext
  class sqldb,store,pg,vols data
```

---

## End-to-End Generation, 4K & Sync Flow

```mermaid
sequenceDiagram
  autonumber
  actor User as Editor or AI Agent
  participant App as Desktop App (takes-app-core)
  participant Srv as Team Server (takes-server)
  participant Guard as Key Guard (Cloudflare Worker)
  participant Prov as Provider API (Revana / Kie)
  participant Flow as Flow Helper and Extension
  participant Drive as Company Google Drive
  participant Peer as Teammate Laptop

  User->>App: Submit take (UI Make form or takes mcp via agent-door)
  App->>Srv: POST /v1/generations or /v1/batches (X-Takes-Device)
  Note over Srv: Validate RBAC, model policy, budgets, place ledger hold
  Srv-->>App: 200 Queued (generation id and seq)

  App->>Srv: POST /v1/work/claim (holding active ids)
  Note over Srv: Mint AES-256-GCM sealed key (10 min TTL)
  Srv-->>App: Work lease (120 s) + route + sealed key

  alt API Provider (Revana or Kie)
    App->>Srv: POST /v1/work/{id}/quote (advance to submitting, raise hold)
    App->>Guard: POST /pass (X-Takes-Target, X-Takes-Key)
    Guard->>Prov: Forward request with injected API key
    Prov-->>App: Task id (via Guard)
    App->>Srv: POST /v1/work/{id}/task
    loop Every 3 s poll (renew lease and sealed key every 40 s)
      App->>Guard: GET /pass (poll task status)
      Guard->>Prov: Forward status check
      Prov-->>App: Progress or succeeded output URLs
    end
    App->>Prov: Download full video or image directly (.part file)
  else Google Flow Route
    App->>Flow: POST /api/takes (127.0.0.1:8612, X-Flow-Token)
    Flow-->>App: Saved output file path from Flow project
    opt On-demand 2K or 4K upscale
      User->>App: Request bigger size
      App->>Flow: POST /api/takes/{id}/bigger
      Flow-->>App: Upscaled file path (2K / 4K / 1080p)
    end
  end

  App->>Srv: PUT /v1/work/{id}/poster (compact WebP + dimensions)
  App->>Srv: POST /v1/work/{id}/finished (settle ledger hold, metadata)
  Srv-->>Peer: SSE /v1/stream wake + GET /v1/changes (poster and metadata)

  opt Share full file via Company Drive
    User->>App: Click Send to Drive
    App->>Srv: POST /v1/drive/uploads (generation metadata)
    Srv->>Drive: Create resumable upload session
    Srv-->>App: upload_url (one-time session)
    App->>Drive: Stream file chunks directly
    App->>Srv: PUT /v1/generations/{id}/drive (file_id)
    Srv->>Drive: Verify metadata, size, and project folder
    Srv-->>Peer: SSE update (Open in Drive link when enabled)
  end
```

---

## Workspace Crates & Module Dependencies

Solid arrows indicate runtime Cargo dependencies (`Cargo.toml`); dashed arrows indicate IPC, optional feature gates, or `dev-dependencies`.

```mermaid
flowchart LR
  subgraph frontend["Frontend and Edge"]
    react["app/src (React 19 + TS)"]
    flowext["flow/ (Python Helper + MV3 Ext)"]
    worker["guard/ (Cloudflare Worker)"]
  end

  subgraph binaries["Binaries and Shell"]
    tapp["takes-app (app/src-tauri)"]
    tcli["takes-cli (takes binary + MCP)"]
    tsrv["takes-server (Axum API)"]
    tdev["takes-devtools (seed / live)"]
    tstand["takes-standin (mock API)"]
  end

  subgraph libraries["Shared Rust Libraries"]
    acore["takes-app-core"]
    cdb["takes-client-db"]
    media["takes-media"]
    prov["takes-providers"]
    core["takes-core"]
  end

  subgraph tests["Integration Suite"]
    e2e["takes-e2e"]
  end

  react -.->|"Tauri IPC"| tapp
  tapp --> acore
  tapp --> cdb
  tapp --> media

  tcli --> acore
  tcli --> core
  tcli -.->|"dev / HTTP"| tsrv

  tsrv --> core
  tsrv --> media
  tsrv --> prov
  tsrv -.->|"test-util feature"| tstand

  acore --> core
  acore --> cdb
  acore --> media
  acore --> prov
  acore -.->|"HTTP 8612"| flowext

  tdev --> core
  tdev --> cdb
  tdev --> media
  tdev --> prov

  cdb --> core
  media --> core
  prov --> core
  prov -.->|"HTTP /pass"| worker

  e2e -.->|"dev-deps"| acore
  e2e -.->|"dev-deps"| tsrv
  e2e -.->|"dev-deps"| tstand

  classDef fe fill:#1e3a5f,stroke:#60a5fa,color:#ffffff
  classDef bin fill:#1e4620,stroke:#4ade80,color:#ffffff
  classDef lib fill:#334155,stroke:#94a3b8,color:#ffffff
  classDef tst fill:#581c87,stroke:#c084fc,color:#ffffff

  class react,flowext,worker fe
  class tapp,tcli,tsrv,tdev,tstand bin
  class acore,cdb,media,prov,core lib
  class e2e tst
```

---

## Repository Structure

```text
Tavio-Team-App/
├── Cargo.toml                 # Cargo workspace (10 crates + app/src-tauri)
├── Cargo.lock                 # Locked Rust dependencies
├── app/                       # Desktop frontend (React 19 + Vite + Astryx) & Tauri v2 shell
│   ├── package.json           # Frontend scripts and dependencies
│   ├── src/                   # UI pages (v2/), composer, gallery, player, stores, tests
│   ├── src-tauri/             # Rust Tauri v2 wrapper, 107 IPC commands, icons, tauri.conf.json
│   └── themes/                # Custom Astryx 'tavio' theme definition and generated tokens
├── crates/
│   ├── core/                  # Shared types, manifests, wire structs, binary tile index
│   ├── media/                 # BLAKE3 store, HTTP Range responder, loopback server, ThumbHash
│   ├── client-db/             # Bundled SQLite + FTS cache, sync cursors, 14 migrations
│   ├── providers/             # Provider trait, Revana/Kie/Flow adapters, SSRF guard, Key Guard auth
│   ├── app-core/              # Headless app engine, laptop worker, agent door, Drive & Flow client
│   ├── server/                # Axum team server, RBAC, ledger, routing, SSE, 24 Postgres migrations
│   ├── cli/                   # `takes` CLI + stdio MCP server (36 tools)
│   ├── standin/               # Local mock provider (Revana & Kie shapes)
│   ├── devtools/              # `takes-seed`, `takes-live`, `takes-revana-bodies`, `takes-flow-models`
│   └── e2e/                   # End-to-end Rust integration tests
├── flow/                      # Google Flow local automation bridge
│   ├── build.mjs              # Builds windowless PyInstaller helper + extension zip
│   ├── helper/                # FastAPI/Uvicorn/Playwright helper (127.0.0.1:8612)
│   └── extension/             # Chrome MV3 extension ("Tavio Generator: Google Flow")
├── guard/                     # Cloudflare Worker Key Guard (worker.js, wrangler.toml)
├── deploy/                    # Docker Compose, multi-stage Dockerfile, Caddyfile, setup.sh, backup.sh
├── skills/takes/              # Agent skill guide (SKILL.md) and setup instructions
├── tools/
│   ├── deploy/                # `pack.mjs` and `lightsail.mjs` SSH deploy/release/backup CLI
│   ├── dev/                   # Local stack (`stack.mjs`), team server (`team.mjs`), guard runner
│   ├── pg/                    # Portable PostgreSQL 17 manager (127.0.0.1:54329)
│   ├── release/               # Keygen, signed NSIS build, and `latest.json` publisher
│   ├── sample-media/          # Synthetic FFmpeg clip generator for benchmarks and seeding
│   └── walk* / run-bench.mjs  # Automated UI walk-throughs and 50k-tile benchmark harness
├── fixtures/                  # Shared golden fixtures (`composer_cases_v1.json`, `tile_index_v1.bin`)
├── bench/results/             # Recorded benchmark verdicts (budgets B1-B8)
├── design/                    # Standalone HTML design mockup
└── docs/                      # Architecture notes, v2 contracts, plans, and `agent/TOOLS.md`
```

---

## API, CLI & MCP Overview

### Team Server HTTP API (`takes-server`, default `127.0.0.1:8787`, 105 routes)

| Area | Representative Endpoints | Auth / Role |
|---|---|---|
| Health & Pages | `GET /v1/health`, `GET /`, `GET /privacy`, `GET /download`, `GET /invite/{token}`, `GET /reset/{token}` | Public |
| Auth & Sessions | `GET /v1/sign-in-ways`, `POST /v1/sessions`, `POST /v1/sessions/google/*`, `DELETE /v1/sessions/current`, `GET /v1/me` | Public / Session |
| Invites & Resets | `POST /v1/invites/accept`, `POST /v1/admin/invites`, `POST /v1/admin/people/{id}/reset-link`, `PUT /v1/me/password` | Public / Manager / Self |
| Projects & Sharing | `GET/POST /v1/projects`, `PATCH /v1/projects/{id}`, `GET /v1/team`, `GET/PUT/DELETE /v1/projects/{id}/members/{user}` | Member |
| Generations & Batches | `POST/GET /v1/generations`, `POST /v1/generations/{id}/cancel\|remove\|restore`, `POST/GET /v1/batches`, `POST /v1/batches/{id}/retry\|cancel` | Member (`X-Takes-Device` to create) |
| Laptop Work Protocol | `POST /v1/work/claim`, `POST /v1/work/{id}/renew\|uploaded\|quote\|task\|progress\|succeeded\|downloaded\|finished\|error`, `PUT /v1/work/{id}/poster` | Worker device + lease |
| Sync & Media | `GET /v1/changes`, `GET /v1/stream` (SSE), `POST /v1/refs/{hash}/claim`, `PUT /v1/refs/{hash}`, `PUT/GET /v1/refs/{id}/preview`, `GET /v1/media/{kind}/{hex}` | Session |
| Team Library | `GET /v1/library`, `GET /v1/library/rev`, `GET /v1/library/marks`, `PUT/DELETE /v1/library/{id}` | Member |
| Company Google Drive | `GET /v1/drive/status`, `PUT/DELETE /v1/manage/drive`, `POST /v1/drive/uploads`, `PUT /v1/generations/{id}/drive`, `PUT /v1/projects/{id}/drive` | Member / Owner |
| Keys & Providers | `GET/POST /v1/admin/keys`, `POST /v1/admin/keys/{id}/key\|balance`, `PATCH/DELETE /v1/admin/keys/{id}`, `PUT /v1/admin/flow` | Manager / Owner |
| Models & Routing | `GET /v1/models`, `GET /v1/manage/models`, `PATCH /v1/manage/models/{id}`, `PUT /v1/manage/models/{id}/routes`, `POST /v1/manage/models/refresh\|switch\|seen` | Member (read) / Manager |
| Oversight & Spend | `GET /v1/admin/overview`, `GET /v1/admin/cost`, `GET/PATCH /v1/admin/people`, `GET /v1/manage/projects`, `GET /v1/manage/history`, `POST /v1/manage/generations/{id}/give-up` | Manager / Owner |
| Agent Tokens | `POST/GET /v1/agent-tokens`, `DELETE /v1/agent-tokens/{id}` | Session |
| Updates & Deadlines | `GET /v1/app/update/{target}/{arch}/{current_version}`, `GET /v1/app/files/{name}`, `GET /v1/app/deadline`, `GET/PUT/DELETE /v1/manage/update-deadline` | Public / Manager / Owner |

### Local Agent Door (`takes-app-core`, loopback + `agent-door.json`) & Flow Helper (`127.0.0.1:8612`)

| Surface | Key Endpoints | Auth |
|---|---|---|
| App Agent Door | `POST /ui/show`, `POST /work/who`, `POST /work/refs`, `POST /work/generate`, `POST /work/retry`, `POST /work/cancel`, `POST /work/files` | `Authorization: Bearer <secret>` (per-start) |
| Flow Helper HTTP | `GET /api/status`, `GET /api/models`, `POST/GET /api/takes`, `GET /api/takes/{id}`, `POST /api/takes/{id}/cancel`, `POST /api/takes/{id}/bigger`, `POST /api/queue/pause\|resume\|wait`, `GET/PUT /api/settings`, `POST /api/shutdown` | `X-Flow-Token` (no `Origin`, loopback `Host`) |
| Flow Helper WS | `ws://127.0.0.1:8612/ext/ws` (Chrome extension), `ws://127.0.0.1:8612/ext/cdp` (Playwright internal) | `chrome-extension://` origin / per-process secret |
| Key Guard Worker | `GET /health`, `GET\|HEAD\|POST /pass` | `X-Takes-Key` (sealed AES-256-GCM) + `X-Takes-Target` |

### `takes` CLI & MCP Server (`crates/cli`)

- **CLI commands:** `login`, `logout`, `status`, `models [id]`, `project new|ls`, `ref add`, `submit -f shots.jsonl [--dry-run]`, `wait <batch>`, `ls`, `show <id>`, `sheet <batch>`, `retry <batch> --failed`, `pull <batch> [--to <dir>]`, `cost --by user|project|model|provider|actor`, `cancel <id>`, `agent-token new|ls|revoke`, `manage models|model|routes`, `mcp [--print-tools]`.
- **MCP tools (`takes mcp`, 36 total — see [docs/agent/TOOLS.md](docs/agent/TOOLS.md)):**
  - *Read (9):* `briefing`, `models`, `projects_list`, `project_get`, `items_list`, `item_get`, `library_search`, `jobs_wait`, `help`.
  - *Actions (12):* `project_create`, `project_share`, `project_unshare`, `refs_add`, `generate`, `cancel`, `retry_failed`, `pull`, `item_remove`, `item_restore`, `library_save`, `library_remove`.
  - *Management (14, Manager/Owner only):* `manage_models_get`, `manage_models_refresh`, `manage_model_set`, `manage_routes_set`, `manage_keys_list`, `manage_key_set`, `manage_people_list`, `manage_person_set`, `manage_invite`, `manage_reset_link`, `manage_projects`, `manage_history`, `manage_spend`, `manage_update_deadline`.
  - *UI navigation (1):* `ui_show`.
- **Server admin CLI (`takes-server`):** `serve`, `migrate`, `admin create`, `invite`, `user disable|enable|reset-link`, `project add-member`, `provider add|set|rotate-key|disable|enable|list|balance`, `price set`, `route set|add|disable|list`, `budget set|clear|list`, `drive status|disconnect`, `guard check`, `dev seed-history` (requires `TAKES_DEV=1`).

---

## Prerequisites & Setup

### Prerequisites

- **Rust** toolchain (edition 2021; `deploy/Dockerfile` targets Rust 1.96) + C++ build tools & WebView2 (Windows)
- **Node.js** 20+ (and npm)
- **PostgreSQL 17** — or use the bundled portable installer (`node tools/pg/pg.mjs up`) on Windows
- **Python 3.12** *(optional, only to build the Google Flow helper via `flow/build.mjs`)*
- **FFmpeg / FFprobe** *(optional, only for `takes sheet` contact sheets and `tools/sample-media/make.mjs`; the team server does not require FFmpeg)*
- **Docker + Compose v2 + Buildx** *(for production server deployment)*

### 1. Local Development Stack (Mock Providers)

```bash
# Install frontend dependencies
cd app && npm install && cd ..

# Start portable PostgreSQL (127.0.0.1:54329), local Key Guard,
# stand-in providers (8788 / 8789), and takes-server (127.0.0.1:8787)
node tools/dev/stack.mjs up

# Launch the Tauri v2 desktop app in development mode
cd app && npm run tauri dev
```

Stop the local stack with `node tools/dev/stack.mjs down`.

### 2. Deploy the Cloudflare Key Guard

```bash
# Generate a shared 32-byte base64 secret (save locally in dev-data/live/guard.key, never commit)
node -e "console.log(require('crypto').randomBytes(32).toString('base64'))"

cd guard
npx wrangler login
npx wrangler deploy
npx wrangler secret put GUARD_KEY
```

Verify with `curl https://tavio-key-guard.<your-subdomain>.workers.dev/health` (`{"ok":true}`) and `takes-server guard check`. See [guard/README.md](guard/README.md) for details.

### 3. Build the CLI, Desktop App & Flow Helper

```bash
# Build `takes` CLI / MCP server
cargo build --release -p takes-cli

# Build desktop app (no bundle)
cd app && npm run tauri build -- --no-bundle

# Optional: build windowless Google Flow helper + Chrome extension zip (requires Python 3.12)
node flow/build.mjs

# Optional: signed NSIS release installer + latest.json
node tools/release/release.mjs keygen   # once; private key stays in dev-data/release/
node tools/release/release.mjs build 2.0.0 --server https://takes.example.com
```

### 4. Production Deployment (Amazon Lightsail / Ubuntu)

See [docs/v2/LIGHTSAIL.md](docs/v2/LIGHTSAIL.md) and [deploy/README.md](deploy/README.md):

```bash
# Pack server-only sources, upload via SSH, and run deploy/setup.sh
node tools/deploy/lightsail.mjs up \
  --host <SERVER_IP> \
  --ssh-key "~/Downloads/LightsailDefaultKey.pem" \
  --guard-url "https://tavio-key-guard.<your-subdomain>.workers.dev" \
  --owner-email "owner@example.com"

# Publish a desktop release for /download and auto-updates
node tools/deploy/lightsail.mjs release 2.0.0

# Pull a verified backup (database.dump, media.tar.gz, settings.env)
node tools/deploy/lightsail.mjs backup
```

### 5. Running Tests & Benchmarks

```bash
# Rust workspace tests (start portable Postgres first)
node tools/pg/pg.mjs up
cargo test --workspace --exclude takes-app

# Frontend tests (Vitest)
cd app && npm test

# Node tooling tests
node --test tools/*/*.test.mjs

# Optional: 50,000-tile UI benchmark (budgets B1-B8)
node tools/sample-media/make.mjs --out dev-data/samples
cargo run --release -p takes-devtools --bin takes-seed -- \
  --db dev-data/takes-dev.db --media dev-data/store \
  --samples dev-data/samples/samples.json --items 50000
cd app && npm run bench
```

---

## Configuration

Copy [`deploy/.env.example`](deploy/.env.example) as the reference template (on Lightsail, `deploy/setup.sh` generates `~/tavio/.env` automatically):

| Variable | Description |
|---|---|
| `POSTGRES_PASSWORD` | PostgreSQL password (generated by `setup.sh`, e.g. `openssl rand -hex 24`). |
| `TAKES_MASTER_KEY` | Base64 of 32 random bytes (`openssl rand -base64 32`); seals API keys and Drive tokens with XChaCha20-Poly1305. |
| `TAKES_DOMAIN` | Custom server domain (e.g. `takes.example.com`). Leave empty to auto-use `<ip-with-dashes>.sslip.io`. |
| `SERVER_NAME` / `TAKES_PUBLIC_URL` | Written from `TAKES_DOMAIN` or public IP; used by Caddy TLS and client update URLs. |
| `TAKES_GUARD_URL` / `TAKES_GUARD_KEY` | Deployed Cloudflare Key Guard URL and shared 32-byte base64 secret (`GUARD_KEY`). |
| `TAKES_GOOGLE_SIGNIN_CLIENT_ID` / `_SECRET` | Optional Google Desktop-app OAuth client for *Continue with Google* and Company Google Drive. |
| `TAKES_BUDGET_TZ` | IANA time zone for daily/monthly budget boundaries (default `UTC`). |
| `TAKES_CONTACT_EMAIL` | Optional email rendered on the public `/privacy` page. |
| `TAKES_DRIVE_UPLOAD_BEARER` | Optional (`1` or empty); sends a short-lived bearer token alongside Drive resumable upload URLs if required. |
| `TAVIO_RELEASES` / `TAKES_RELEASES_DIR` | Host/container folder holding published installers, `.sig` files, and `latest.json`. |
| `BUILD_JOBS` | Parallel `cargo build` jobs inside Docker (`1` for `< 1.5 GB` RAM, `2` for 2 GB). |

> **Security note:** Never enable `TAKES_DEV` or `ALLOW_LOCAL` on a production server or Cloudflare Worker, and never commit `deploy/.env`, `dev-data/`, `*.key`, `*.pem`, or `google.txt`.

---

## Notes on Excluded Data & Runtime Artifacts

To keep this public repository lean and free of secrets or machine-local data, the following directories and files are excluded via `.gitignore` and generated locally at build or runtime:

- **Build outputs & installers:** `target/`, `node_modules/`, `dist/`, `dist-release/`, `dist-deploy/`, `app/src-tauri/gen/`, `deploy/releases/`, `flow/helper/.venv/`, `flow/build/`, `flow/dist/`, `flow/Tavio-Flow-Extension.zip`.
- **Runtime state, secrets & portable tools:** `dev-data/` (local PostgreSQL cluster, `master.key`, `guard.key`, `sign-in.txt`, `google.txt`, release signing private key, cloud backups), `dev-tools/` (portable PostgreSQL 17 binaries), `deploy/.env`, `tools/face-test/`.
- **Walk-through screenshot dumps:** `docs/v2/shots/`, `docs/phase*-screens/`, and `docs/manager-screens/` (486 generated verification screenshots, ~68 MB) are excluded from the repository; they are regenerated when running `tools/walk*/walk.mjs`.
- **Binary fixtures note:** `fixtures/tile_index_v1.bin` (208 bytes) is intentionally retained because both `crates/core/tests/golden.rs` and the TypeScript `tileIndex` test suite verify byte-level compatibility against it.

---

## Further Documentation

- [`docs/2026-11-11-takes-design.md`](docs/2026-11-11-takes-design.md) — Core system design
- [`docs/v2/LAPTOP.md`](docs/v2/LAPTOP.md) — Laptop-side worker, sealed key guard contract, and Company Google Drive
- [`docs/v2/FLOW.md`](docs/v2/FLOW.md) — Google Flow helper API and Chrome MV3 extension architecture
- [`docs/v2/MCP.md`](docs/v2/MCP.md) — `takes mcp` contract, agent door protocol, and `ui_show` filters
- [`docs/agent/TOOLS.md`](docs/agent/TOOLS.md) — Generated reference for all 36 MCP tools
- [`docs/v2/KEYS.md`](docs/v2/KEYS.md) — API key storage and threat model
- [`docs/v2/LIGHTSAIL.md`](docs/v2/LIGHTSAIL.md) & [`deploy/README.md`](deploy/README.md) — Cloud deployment and operations
- [`docs/release.md`](docs/release.md) — Release signing, NSIS bundling, and auto-updater workflow
