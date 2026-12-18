# Phase 1: Foundation and Speed Proofs Implementation Plan

**Goal:** A Windows desktop app that opens a local history of 50,000 videos and proves, with measurements written to disk, the three speed requirements of the design before any feature is built.

**Architecture:** A Cargo workspace with small library crates: `takes-core` (shared types and the binary tile index format, no IO), `takes-client-db` (local SQLite), `takes-media` (content-addressed file store, HTTP Range answers, a loopback server), `takes-app-core` (the app's testable logic), `takes-devtools` (seed tool), and a thin Tauri 2 shell with a React front end. The front end gets a whole project's tiles as one binary index (64 bytes per video), computes the masonry itself from the stored sizes, and renders only what is on screen. A bench mode drives the three proofs and writes a pass/fail report.

**Tech Stack:** Tauri 2; Rust 1.96, edition 2021; rusqlite (bundled SQLite, WAL, FTS5), blake3, tiny_http, thumbhash, image; React 19, TypeScript, Vite, Tailwind 4, Zustand, Vitest; ffmpeg (already installed) for sample media.

**Spec:** `docs/2026-11-11-takes-design.md`: section 4 (stack and speed rules), 7 (screens), 7a (look), 8 (data).

## Global Constraints

From the spec, verbatim:
- "Grid tiles are a small poster `<img>` only. Never a `<video>` in a tile."
- "Each row carries a ThumbHash; it paints at once, so fast scrolling never shows blanks."
- "Width and height are stored per item; row layout is computed, not measured."
- "Posters are content-hashed files served with immutable caching."
- "Hover plays the 360p preview in a pooled player after ~100 ms; the poster stays until the first frame."
- "Opening an item plays the local H.264 proxy; neighbours are prefetched on arrow keys."
- "All MP4s are written with the index first (`+faststart`)."
- Player: "Native `<video>`, a pool of 2–4 elements". Laptop data: "SQLite (rusqlite, WAL, FTS5), keyset paging".
- `core` has no IO and no Tauri types. `src-tauri` is thin. Windows first.
- Look (section 7a): page `#0A0A0A`, panel `#131313`, fill `#1C1C1C`, fill-hi `#262626`, pop `#222222`, lines `#1E1E1E` / `#2A2A2A` / `#3D3D3D`, text `#EEEEEE` / `#AEAEAE` / `#8C8C8C`, accent `#D1FE17`, hover `#DCFF52`, text on accent `#0A0A0A`, accent-soft `#2C3214`, danger `#FA6863`. One font family, Inter 400–700. Radii 20 / 12 / 8 / 4 px.
- The editor app never shows cost, provider, ratings or other people's work.

Decisions this plan makes where the spec leaves the choice:
- The masonry and its windowing are our own code (spec section 13 leaves this to the builder). TanStack Virtual is not used in this phase.
- The wall loads one project's whole tile index at once: 64 bytes per video, so 50,000 videos are 3.2 MB. Keyset paging applies to detail rows, fetched by id.
- Media URLs are content-addressed: `<base>/<kind>/<32 lowercase hex>.<ext>` with kinds `poster` (`webp`), `preview` (`mp4`), `proxy` (`mp4`). Two transports serve the same paths: the custom scheme `media` (`http://media.localhost` on Windows) and a loopback server (`http://127.0.0.1:<port>/<token>`). The bench measures both and Task 14 picks one.
- At most four `<video>` elements exist in the document: the player, one prefetch element, two in the hover pool.
- Inter ships inside the app (`@fontsource-variable/inter`, family name `Inter Variable`). The app makes no network request.
- "Takes" is a placeholder name. It appears only in `app/src-tauri/tauri.conf.json` and `app/src/lib/appName.ts`.
- Testable logic lives in library crates. `app/src-tauri` has no unit tests (test binaries of a Tauri crate fail to start on Windows without the app manifest).
- Git: local commits only, never push. `dev-data/` is git-ignored.

Budgets (the spec says "scrolls smoothly" and "no visible wait"; these numbers are this plan's):
- **B1 fling:** 50,000 items scrolled at 12,000 px/s for 10 s: 95th-percentile frame time at most 20 ms, and at most 1 % of frames over 50 ms.
- **B2 jump:** after each of 40 random jumps, no visible tile is without its ThumbHash two frames later, and all visible posters are decoded within 300 ms (95th percentile).
- **B3 index:** `tile_index` for 50,000 items in at most 150 ms; parse plus layout in at most 50 ms.
- **B4 open:** selecting a video to the first frame of its proxy: at most 200 ms (95th percentile of 36 opens).
- **B5 seek:** setting `currentTime` to the first new frame: at most 150 ms (95th percentile of 120 seeks).
- **B6 hover:** hover intent (after the 100 ms delay) to the first preview frame: at most 250 ms (95th percentile of 60 hovers), never more than four `<video>` elements, never one inside a tile.

## Review Focus

1. A media path with `..`, an absolute path, upper-case hex, a wrong extension or extra segments must answer 404 and never touch a file outside the store. Tests in Tasks 5, 6 and 9.
2. Range requests at the edges: `bytes=0-`, a suffix range, a start at or past the end (416), several ranges, a wrong unit, garbage, an empty file. Tests in Task 5.
3. An empty project, a single video, and videos with zero or missing sizes must give a valid index and a layout without `NaN`. Tests in Tasks 4 and 10.
4. A video whose poster or proxy file is not on the laptop: the tile keeps its ThumbHash, the player says so in words, nothing retries forever. Tests in Tasks 5 and 11.
5. Search text with quotes, `*`, `-`, operators or non-Latin letters must never raise an SQL error. Tests in Task 3.

## File Map

```
Cargo.toml                         workspace
crates/core/                       takes-core: types.rs, tile.rs
crates/client-db/                  takes-client-db: schema.rs, write.rs, fts.rs, tiles.rs, rows.rs, projects.rs, migrations/0001_init.sql
crates/media/                      takes-media: store.rs, range.rs, respond.rs, loopback.rs
crates/app-core/                   takes-app-core: config.rs, scheme.rs, report.rs
crates/devtools/                   takes-devtools: lib.rs, bin/takes-seed.rs
fixtures/tile_index_v1.bin         written by the Rust encoder, read by the TypeScript parser
tools/sample-media/                make.mjs, lib.mjs (ffmpeg sample clips)
tools/run-bench.mjs
app/src/lib/                       appName.ts, ipc.ts, tileIndex.ts, masonry.ts, thumbs.ts, mediaUrl.ts
app/src/wall/                      useWall.ts, Wall.tsx, Tile.tsx
app/src/player/                    Player.tsx, hoverPool.ts, prefetch.ts
app/src/shell/ProofShell.tsx
app/src/bench/                     budgets.ts, scenarios.ts, Bench.tsx
app/src-tauri/src/                 lib.rs, main.rs (commands and wiring only)
bench/results/                     reports written by the bench
dev-data/                          samples, store and database for development (git-ignored)
```

---

### Task 1: Workspace and app window

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `README.md`, `app/` (scaffold), `app/src/lib/appName.ts`, `app/src/styles/tokens.css`
- Modify: `app/package.json`, `app/vite.config.ts`, `app/src/App.tsx`, `app/src/main.tsx`, `app/src-tauri/Cargo.toml`, `app/src-tauri/tauri.conf.json`
- Test: `app/src/App.test.tsx`

**Interfaces:**
- Produces: workspace members `crates/*` and `app/src-tauri` (package `takes-app`, binary `target/release/takes-app.exe`); npm scripts in `app/`: `dev`, `build`, `test` (`vitest run`), `tauri`; `export const APP_NAME = 'Takes'`; the CSS custom properties below on `:root`.

- [ ] **Step 1: Start the repository**

In `<PROJECT_DIR>`: run `git init` if there is no repository, write `.gitignore` (`target/`, `node_modules/`, `dist/`, `app/src-tauri/gen/`, `dev-data/`, `*.db`, `*.db-wal`, `*.db-shm`, `tools/face-test/.env`, `tools/face-test/refs/`, `tools/face-test/out/`) and commit the existing `docs/` and `design/` folders.

- [ ] **Step 2: Scaffold the app and the workspace**

Run `npm create tauri-app@latest app -- --template react-ts --manager npm --yes` (if a flag is rejected, run it with `--help` and pick the same choices: React, TypeScript, npm). In `app/`: `npm install`, `npm i zustand thumbhash @fontsource-variable/inter`, `npm i -D tailwindcss @tailwindcss/vite vitest jsdom @testing-library/react @testing-library/jest-dom`.

Root `Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["crates/*", "app/src-tauri"]

[workspace.package]
edition = "2021"
version = "0.1.0"

[profile.release]
lto = "thin"
```

In `app/src-tauri/Cargo.toml` set the package name to `takes-app`. In `tauri.conf.json` set `productName` `Takes`, `identifier` `com.takes.desktop`, one window with `title` `Takes`, `width` 1600, `height` 900, `minWidth` 1100, `minHeight` 700, and `bundle.targets` `["nsis"]`. In `vite.config.ts` add the Tailwind plugin and `test: { environment: 'jsdom', globals: true }`.

- [ ] **Step 3: Write the failing test**

```tsx
import { render, screen } from '@testing-library/react';
import App from './App';
import { APP_NAME } from './lib/appName';

test('shows the app name', () => {
  render(<App />);
  expect(APP_NAME).toBe('Takes');
  expect(screen.getByText(APP_NAME)).toBeTruthy();
});
```

- [ ] **Step 4: Run it and see it fail**

Run: `npm test` in `app/`
Expected: FAIL, cannot resolve `./lib/appName`.

- [ ] **Step 5: Implement**

`appName.ts`, an `App.tsx` that renders the name on the page colour, and `app/src/styles/tokens.css` imported from `main.tsx` together with `@fontsource-variable/inter` and Tailwind:

```css
:root{color-scheme:dark;--page:#0a0a0a;--panel:#131313;--fill:#1c1c1c;--fill-hi:#262626;--pop:#222222;
--line-soft:#1e1e1e;--line:#2a2a2a;--line-strong:#3d3d3d;--text:#eeeeee;--text-2:#aeaeae;--text-3:#8c8c8c;
--accent:#d1fe17;--accent-hi:#dcff52;--on-accent:#0a0a0a;--accent-soft:#2c3214;--danger:#fa6863;
--r-panel:20px;--r-card:12px;--r-ctl:8px;--r-tile:4px;--font:"Inter Variable","Segoe UI",system-ui,sans-serif}
html,body,#root{height:100%}
body{margin:0;background:var(--page);color:var(--text);font:400 14px/1.45 var(--font);overflow:hidden}
```

`README.md` lists the commands this plan introduces (it grows in Tasks 7, 8 and 13).

- [ ] **Step 6: Verify**

Run: `npm test` in `app/`. Expected: 1 test passes.
Run: `npm run tauri build -- --no-bundle` in `app/`. Expected: it finishes and `target/release/takes-app.exe` exists at the repository root.

- [ ] **Step 7: Commit**

```bash
git add -A
git commit -m "chore: workspace, Tauri app shell and design tokens"
```

### Task 2: `takes-core`: shared types and the tile index format

**Files:**
- Create: `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/src/types.rs`, `crates/core/src/tile.rs`, `fixtures/tile_index_v1.bin`
- Test: unit tests in `tile.rs` and `types.rs`, `crates/core/tests/golden.rs`

**Interfaces:**
- Produces:

```rust
// types.rs
#[repr(u8)] pub enum Status { Queued = 0, Running = 1, Done = 2, Failed = 3 }      // Copy, Clone, Debug, PartialEq, Eq; TryFrom<u8>
#[repr(u8)] pub enum Resolution { P480 = 0, P720 = 1, P1080 = 2 }                 // same derives; TryFrom<u8>
pub struct Hash128(pub [u8; 16]);                                                 // Copy, Clone, Debug, PartialEq, Eq, Hash
impl Hash128 {
    pub fn of(bytes: &[u8]) -> Hash128;            // first 16 bytes of blake3
    pub fn to_hex(&self) -> String;                // 32 lowercase hex characters
    pub fn from_hex(s: &str) -> Option<Hash128>;   // exactly 32 characters of 0-9a-f, else None
}
pub enum MediaKind { Poster, Preview, Proxy }     // Copy, Clone, Debug, PartialEq, Eq
impl MediaKind {
    pub fn dir(self) -> &'static str;              // "poster" | "preview" | "proxy"
    pub fn ext(self) -> &'static str;              // "webp" | "mp4" | "mp4"
    pub fn parse(dir: &str) -> Option<MediaKind>;
}
// tile.rs
pub const TILE_HEADER: usize = 16;
pub const TILE_RECORD: usize = 64;
pub const THUMB_MAX: usize = 28;
pub const DEFAULT_ASPECT: f32 = 0.5625;
pub const FLAG_DOWNLOADED: u8 = 1; pub const FLAG_AUDIO: u8 = 2; pub const FLAG_POSTER: u8 = 4;
pub const FLAG_PREVIEW: u8 = 8;    pub const FLAG_PROXY: u8 = 16;
pub struct TileRecord { pub id: u32, pub created_at: u32, pub aspect: f32, pub duration_ds: u16, pub status: Status,
    pub flags: u8, pub resolution: Resolution, pub progress: u8, pub poster: Hash128, pub thumbhash: Vec<u8> }   // Clone, Debug, PartialEq
pub enum TileError { BadMagic, BadVersion(u32), BadLength }
pub fn encode_tiles(records: &[TileRecord]) -> Vec<u8>;
pub fn decode_tiles(bytes: &[u8]) -> Result<Vec<TileRecord>, TileError>;
pub fn aspect_of(width: u32, height: u32) -> f32;   // width / height, DEFAULT_ASPECT when either is 0
```

The format, all little-endian:

```
Header, 16 bytes:  "TKIX" | u32 version = 1 | u32 count | u32 record size = 64
Record, 64 bytes:
  0  u32 id            12  u16 duration_ds (tenths of a second)   17  u8 progress (0-100)
  4  u32 created_at    14  u8  status                             18  u8 thumbhash length (0-28)
  8  f32 aspect        15  u8  flags                              19  u8 zero
                       16  u8  resolution                         20  16 bytes poster hash
                                                                  36  28 bytes thumbhash, zero padded
```

A thumbhash longer than 28 bytes is written as length 0.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn layout_is_exact() {
    let r = TileRecord { id: 7, created_at: 1_800_000_000, aspect: 0.5625, duration_ds: 100, status: Status::Done,
        flags: FLAG_POSTER | FLAG_AUDIO, resolution: Resolution::P720, progress: 100, poster: Hash128([0xAB; 16]), thumbhash: vec![1, 2, 3] };
    let b = encode_tiles(&[r.clone()]);
    assert_eq!(b.len(), 16 + 64);
    assert_eq!(&b[0..4], b"TKIX");
    assert_eq!(&b[4..8], &1u32.to_le_bytes());
    assert_eq!(&b[8..12], &1u32.to_le_bytes());
    assert_eq!(&b[12..16], &64u32.to_le_bytes());
    let rec = &b[16..];
    assert_eq!(&rec[0..4], &7u32.to_le_bytes());
    assert_eq!(&rec[4..8], &1_800_000_000u32.to_le_bytes());
    assert_eq!(&rec[8..12], &0.5625f32.to_le_bytes());
    assert_eq!(&rec[12..14], &100u16.to_le_bytes());
    assert_eq!([rec[14], rec[15], rec[16], rec[17], rec[18], rec[19]], [2, 6, 1, 100, 3, 0]);
    assert_eq!(&rec[20..36], &[0xAB; 16]);
    assert_eq!(&rec[36..39], &[1, 2, 3]);
    assert!(rec[39..64].iter().all(|&x| x == 0));
    assert_eq!(decode_tiles(&b).unwrap(), vec![r]);
}
#[test]
fn rejects_damaged_input() {
    assert!(matches!(decode_tiles(b"abc"), Err(TileError::BadLength)));
    let mut b = encode_tiles(&[]);
    assert_eq!(decode_tiles(&b).unwrap().len(), 0);
    b[0] = b'X';
    assert!(matches!(decode_tiles(&b), Err(TileError::BadMagic)));
    let mut v = encode_tiles(&[]); v[4] = 2;
    assert!(matches!(decode_tiles(&v), Err(TileError::BadVersion(2))));
    let mut t = encode_tiles(&[]); t[8] = 1;            // says one record, has none
    assert!(matches!(decode_tiles(&t), Err(TileError::BadLength)));
}
#[test]
fn long_thumbhash_is_dropped() {
    let mut r = sample(); r.thumbhash = vec![9; 29];
    assert_eq!(decode_tiles(&encode_tiles(&[r])).unwrap()[0].thumbhash.len(), 0);
}
#[test]
fn aspect_falls_back() {
    assert_eq!(aspect_of(720, 1280), 0.5625);
    assert_eq!(aspect_of(0, 1280), DEFAULT_ASPECT);
    assert_eq!(aspect_of(720, 0), DEFAULT_ASPECT);
}
#[test]
fn hash_hex() {
    let h = Hash128::of(b"abc");
    assert_eq!(h.to_hex().len(), 32);
    assert_eq!(Hash128::from_hex(&h.to_hex()), Some(h));
    assert_eq!(Hash128::from_hex(&"A".repeat(32)), None);
    assert_eq!(Hash128::from_hex("../x"), None);
}
#[test]
fn media_kinds() {
    assert_eq!((MediaKind::Poster.dir(), MediaKind::Poster.ext()), ("poster", "webp"));
    assert_eq!((MediaKind::Preview.dir(), MediaKind::Preview.ext()), ("preview", "mp4"));
    assert_eq!(MediaKind::parse("proxy"), Some(MediaKind::Proxy));
    assert_eq!(MediaKind::parse("etc"), None);
}
```

`sample()` is a test helper that returns the record used in `layout_is_exact`.

`crates/core/tests/golden.rs` encodes these three records and compares the bytes with `fixtures/tile_index_v1.bin`; with the environment variable `UPDATE_FIXTURES=1` it writes the file instead:

| | id | created_at | aspect | duration_ds | status | flags | resolution | progress | poster | thumbhash |
|---|---|---|---|---|---|---|---|---|---|---|
| A | 1 | 1794000000 | 0.5625 | 100 | Done | 30 | P480 | 100 | bytes `00 01 … 0f` | bytes 1 to 21 |
| B | 2 | 1793990000 | 16.0 / 9.0 | 50 | Running | 0 | P720 | 42 | all zero | empty |
| C | 3 | 1793900000 | 1.0 | 150 | Failed | 0 | P480 | 0 | all zero | empty |

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-core`
Expected: FAIL to compile, `encode_tiles` not found.

- [ ] **Step 3: Implement `types.rs` and `tile.rs`** (dependency: `blake3`)

- [ ] **Step 4: Write the fixture, then run everything**

Run: `UPDATE_FIXTURES=1 cargo test -p takes-core --test golden` once, then `cargo test -p takes-core`.
Expected: all tests pass and `fixtures/tile_index_v1.bin` is 208 bytes.

- [ ] **Step 5: Commit**

```bash
git add crates/core fixtures/tile_index_v1.bin Cargo.lock
git commit -m "feat(core): shared types and the tile index format"
```

### Task 3: `takes-client-db`: schema, writes and the search expression

**Files:**
- Create: `crates/client-db/Cargo.toml`, `src/lib.rs`, `src/schema.rs`, `src/write.rs`, `src/fts.rs`, `migrations/0001_init.sql`
- Test: `crates/client-db/tests/schema.rs`, unit tests in `fts.rs`

**Interfaces:**
- Consumes: `Status`, `Resolution`, `Hash128` from Task 2.
- Produces:

```rust
pub struct Db { /* one rusqlite::Connection */ }
pub enum DbError { Sql(rusqlite::Error), Other(String) }      // implements std::error::Error and Display
impl Db {
    pub fn open(path: &std::path::Path) -> Result<Db, DbError>;   // creates the file; WAL; foreign_keys ON; synchronous NORMAL; migrates
    pub fn open_in_memory() -> Result<Db, DbError>;
    pub fn conn(&self) -> &rusqlite::Connection;
    pub fn insert_project(&self, p: &NewProject) -> Result<i64, DbError>;
    pub fn insert_generations(&mut self, rows: &[NewGeneration]) -> Result<(), DbError>;   // one transaction
}
pub struct NewProject { pub name: String, pub archived: bool, pub created_at: i64, pub opened_at: i64 }
pub struct NewGeneration { pub project_id: i64, pub created_at: i64, pub status: Status, pub progress: u8, pub mode: String,
    pub prompt: String, pub params_json: String, pub width: u32, pub height: u32, pub duration_ms: u32, pub resolution: Resolution,
    pub has_audio: bool, pub downloaded: bool, pub error_code: Option<String>, pub error_reason: Option<String>,
    pub poster: Option<Hash128>, pub preview: Option<Hash128>, pub proxy: Option<Hash128>, pub thumbhash: Option<Vec<u8>> }
pub fn match_expr(user_text: &str) -> Option<String>;
```

`migrations/0001_init.sql` (the migration level is kept in `PRAGMA user_version`, 1 after this file):

```sql
CREATE TABLE projects(
  id INTEGER PRIMARY KEY, server_id TEXT UNIQUE, name TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, opened_at INTEGER NOT NULL);
CREATE TABLE generations(
  id INTEGER PRIMARY KEY, server_id TEXT UNIQUE, project_id INTEGER NOT NULL REFERENCES projects(id),
  created_at INTEGER NOT NULL, state INTEGER NOT NULL, progress INTEGER NOT NULL DEFAULT 0,
  mode TEXT NOT NULL, prompt TEXT NOT NULL, params TEXT NOT NULL,
  width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
  resolution INTEGER NOT NULL, has_audio INTEGER NOT NULL DEFAULT 0, downloaded INTEGER NOT NULL DEFAULT 0,
  error_code TEXT, error_reason TEXT,
  poster_hash BLOB, preview_hash BLOB, proxy_hash BLOB, thumbhash BLOB);
CREATE INDEX generations_feed ON generations(project_id, created_at DESC, id DESC);
CREATE VIRTUAL TABLE generations_fts USING fts5(prompt, content='generations', content_rowid='id',
  tokenize='unicode61 remove_diacritics 2');
CREATE TABLE sync_state(k TEXT PRIMARY KEY, v TEXT NOT NULL);
```

plus the three triggers that keep `generations_fts` in step with inserts, updates and deletes on `generations`.

`match_expr`: split on whitespace, drop pieces without any letter or digit, wrap each piece in double quotes with inner double quotes doubled, put `*` after the last piece, join with spaces. No usable piece gives `None`.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/schema.rs
#[test]
fn opens_in_wal_and_migrates_once() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.db");
    {
        let db = Db::open(&p).unwrap();
        let mode: String = db.conn().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        let v: i64 = db.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 1);
    }
    Db::open(&p).unwrap();
}
#[test]
fn search_follows_inserts() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    db.insert_generations(&[generation(pid, 100, "a red ball rolls"), generation(pid, 200, "golden retriever in the garden")]).unwrap();
    let hits = |q: &str| -> i64 { db.conn().query_row("SELECT count(*) FROM generations_fts WHERE generations_fts MATCH ?1", [match_expr(q).unwrap()], |r| r.get(0)).unwrap() };
    assert_eq!(hits("retr"), 1);
    assert_eq!(hits("red ball"), 1);
    assert_eq!(hits("garden ball"), 0);
}
#[test]
fn hostile_search_text_never_errors() {
    let db = Db::open_in_memory().unwrap();
    for q in ["\"", "*", "(", "a OR b", "col:x", "he said \"hi\"", "-drop* NEAR", "ｆｕｌｌ", "café"] {
        if let Some(m) = match_expr(q) {
            db.conn().query_row("SELECT count(*) FROM generations_fts WHERE generations_fts MATCH ?1", [m], |r| r.get::<_, i64>(0)).unwrap();
        }
    }
}
// fts.rs
#[test]
fn builds_quoted_prefix_queries() {
    assert_eq!(match_expr("red ball").as_deref(), Some("\"red\" \"ball\"*"));
    assert_eq!(match_expr("he said \"hi\"").as_deref(), Some("\"he\" \"said\" \"\"\"hi\"\"\"*"));
    assert_eq!(match_expr("-drop* NEAR").as_deref(), Some("\"-drop*\" \"NEAR\"*"));
    assert_eq!(match_expr("café").as_deref(), Some("\"café\"*"));
    assert_eq!(match_expr("   "), None);
    assert_eq!(match_expr("* \" ("), None);
}
```

`project(name)` and `generation(project_id, created_at, prompt)` are test helpers in `crates/client-db/tests/common/mod.rs`. They fill the other fields with a done 720 x 1280, 10,000 ms, 480p video without hashes. Task 4 uses them too.

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-client-db`
Expected: FAIL to compile, `Db` not found.

- [ ] **Step 3: Implement** (`cargo add -p takes-client-db rusqlite --features bundled`, `cargo add -p takes-client-db --dev tempfile`)

- [ ] **Step 4: Run the tests and see them pass**

Run: `cargo test -p takes-client-db`
Expected: 4 tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/client-db Cargo.lock
git commit -m "feat(client-db): schema, writes and safe search expressions"
```

### Task 4: `takes-client-db`: tile index, rows and project cards

**Files:**
- Create: `crates/client-db/src/tiles.rs`, `src/rows.rs`, `src/projects.rs`
- Modify: `crates/client-db/src/lib.rs`, `Cargo.toml` (`serde` with `derive`)
- Test: `crates/client-db/tests/tiles.rs`

**Interfaces:**
- Consumes: `TileRecord`, `encode_tiles`, `aspect_of`, the `FLAG_*` constants (Task 2); `Db`, `NewGeneration`, `match_expr` (Task 3).
- Produces:

```rust
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Filter { pub query: String, pub since: Option<i64>, pub hide_failed: bool, pub downloaded_only: bool }
#[derive(Clone, Debug, serde::Serialize)]
pub struct Row { pub id: i64, pub project_id: i64, pub created_at: i64, pub status: u8, pub progress: u8, pub mode: String,
    pub prompt: String, pub params_json: String, pub width: u32, pub height: u32, pub duration_ms: u32, pub resolution: u8,
    pub has_audio: bool, pub downloaded: bool, pub error_code: Option<String>, pub error_reason: Option<String>,
    pub poster: Option<String>, pub preview: Option<String>, pub proxy: Option<String> }        // hashes as 32-hex text
#[derive(Clone, Debug, serde::Serialize)]
pub struct ProjectCard { pub id: i64, pub name: String, pub archived: bool, pub opened_at: i64, pub count: i64,
    pub last_created_at: Option<i64>, pub running: i64, pub covers: Vec<String> }               // posters of the 4 newest done videos
impl Db {
    pub fn tile_index(&self, project_id: i64, f: &Filter) -> Result<Vec<u8>, DbError>;   // newest first: created_at DESC, id DESC
    pub fn rows(&self, ids: &[i64]) -> Result<Vec<Row>, DbError>;                         // in the order asked; unknown ids skipped
    pub fn list_projects(&self, archived: bool) -> Result<Vec<ProjectCard>, DbError>;     // opened_at DESC
}
```

`since` keeps videos with `created_at >= since`. A `query` for which `match_expr` returns `None` means no search. `duration_ds` is `duration_ms / 100`, capped at 65,535.

- [ ] **Step 1: Write the failing tests**

Test setups: `five()` returns a database and the id of its one project, with videos created at 100, 200, 300, 400 and 500 (row ids 1 to 5 in that order); the one at 300 failed, the one at 200 is downloaded, and the prompts at 100 and 500 contain "ball". Every test below that names `db` and `pid` without building them starts from `five()`, unless its comment describes other rows.

```rust
fn times(db: &Db, pid: i64, f: &Filter) -> Vec<u32> {
    decode_tiles(&db.tile_index(pid, f).unwrap()).unwrap().iter().map(|t| t.created_at).collect()
}
#[test]
fn newest_first_and_every_filter() {
    let (db, pid) = five();
    assert_eq!(times(&db, pid, &Filter::default()), vec![500, 400, 300, 200, 100]);
    assert_eq!(times(&db, pid, &Filter { hide_failed: true, ..Default::default() }), vec![500, 400, 200, 100]);
    assert_eq!(times(&db, pid, &Filter { downloaded_only: true, ..Default::default() }), vec![200]);
    assert_eq!(times(&db, pid, &Filter { since: Some(300), ..Default::default() }), vec![500, 400, 300]);
    assert_eq!(times(&db, pid, &Filter { query: "ball".into(), ..Default::default() }), vec![500, 100]);
    assert_eq!(times(&db, pid, &Filter { query: "*".into(), ..Default::default() }), vec![500, 400, 300, 200, 100]);
}
#[test]
fn another_project_never_leaks_in() {
    let (mut db, pid) = five();
    let other = db.insert_project(&project("B")).unwrap();
    db.insert_generations(&[generation(other, 999, "ball")]).unwrap();
    assert_eq!(times(&db, pid, &Filter::default()).len(), 5);
    assert_eq!(times(&db, other, &Filter::default()), vec![999]);
}
#[test]
fn a_record_carries_the_row() {
    // one done video: 720 x 1280, 10_000 ms, 720p, audio, poster + preview + proxy, thumbhash [9; 21]
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.aspect, 0.5625);
    assert_eq!(t.duration_ds, 100);
    assert_eq!(t.status, Status::Done);
    assert_eq!(t.flags, FLAG_AUDIO | FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY);
    assert_eq!(t.resolution, Resolution::P720);
    assert_eq!(t.thumbhash, vec![9; 21]);
}
#[test]
fn zero_size_gets_the_default_aspect() {
    // one done video with width 0 and height 0
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.aspect, DEFAULT_ASPECT);
}
#[test]
fn an_empty_project_is_a_valid_empty_index() {
    // a project with no videos
    let b = db.tile_index(pid, &Filter::default()).unwrap();
    assert_eq!(b.len(), 16);
    assert_eq!(decode_tiles(&b).unwrap().len(), 0);
}
#[test]
fn rows_keep_the_asked_order() {
    assert_eq!(db.rows(&[3, 1, 99]).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), vec![3, 1]);
}
#[test]
fn project_cards() {
    // project A: 6 done videos with posters created at 100 to 600, 1 running video created at 700; project B archived
    let cards = db.list_projects(false).unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].count, cards[0].running, cards[0].covers.len()), (7, 1, 4));
    assert_eq!(cards[0].last_created_at, Some(700));
    assert_eq!(db.list_projects(true).unwrap().len(), 1);
}
#[test]
#[ignore]
fn index_of_50_000_under_150_ms() {
    // insert 50_000 done videos
    let t = std::time::Instant::now();
    let b = db.tile_index(pid, &Filter::default()).unwrap();
    assert_eq!(b.len(), 16 + 50_000 * 64);
    assert!(t.elapsed() < std::time::Duration::from_millis(150), "{:?}", t.elapsed());
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-client-db --test tiles`
Expected: FAIL to compile, `Filter` not found.

- [ ] **Step 3: Implement `tiles.rs`, `rows.rs`, `projects.rs`**

- [ ] **Step 4: Run the tests, then the timing test**

Run: `cargo test -p takes-client-db`. Expected: all pass, 1 ignored.
Run: `cargo test -p takes-client-db --release -- --ignored`. Expected: `index_of_50_000_under_150_ms` passes (budget B3).

- [ ] **Step 5: Commit**

```bash
git add crates/client-db Cargo.lock
git commit -m "feat(client-db): tile index, detail rows and project cards"
```

### Task 5: `takes-media`: the store, Range and answers

**Files:**
- Create: `crates/media/Cargo.toml`, `src/lib.rs`, `src/store.rs`, `src/range.rs`, `src/respond.rs`
- Test: unit tests in `range.rs`, `crates/media/tests/respond.rs`

**Interfaces:**
- Consumes: `Hash128`, `MediaKind` (Task 2).
- Produces:

```rust
pub struct Store { /* root folder */ }
impl Store {
    pub fn open(root: impl Into<std::path::PathBuf>) -> std::io::Result<Store>;
    pub fn put_file(&self, kind: MediaKind, src: &std::path::Path) -> std::io::Result<Hash128>;   // copies only when absent
    pub fn path(&self, kind: MediaKind, hash: Hash128) -> std::path::PathBuf;   // <root>/<dir>/<first 2 hex>/<hex>.<ext>
    pub fn exists(&self, kind: MediaKind, hash: Hash128) -> bool;
}
pub enum RangeSpec { Full, Partial { start: u64, end: u64 }, Unsatisfiable }    // end inclusive; Debug, PartialEq
pub fn parse_range(header: Option<&str>, len: u64) -> RangeSpec;
pub struct MediaRequest<'a> { pub path: &'a str, pub range: Option<&'a str>, pub if_none_match: Option<&'a str> }   // path: no leading slash, no query
pub enum Body { Empty, FileRange { path: std::path::PathBuf, start: u64, len: u64 } }   // Debug, PartialEq
pub struct MediaResponse { pub status: u16, pub headers: Vec<(&'static str, String)>, pub body: Body }
pub const NO_CHUNK_LIMIT: u64 = u64::MAX;
pub fn respond(store: &Store, req: &MediaRequest, max_chunk: u64) -> MediaResponse;
pub fn read_body(body: &Body) -> std::io::Result<Vec<u8>>;
```

Rules:
- A path is served only when it is exactly `<dir>/<32 lowercase hex>.<ext>` with a dir and ext pair from `MediaKind`. Anything else is 404, without touching the file system. A missing file is 404.
- `If-None-Match` equal to `"<hex>"` answers 304 with `Body::Empty`.
- `Full` answers 200 with the whole file. `Partial` answers 206 with `Content-Range: bytes <start>-<end>/<len>`, cut to `max_chunk` bytes from `start`. `Unsatisfiable` answers 416 with `Content-Range: bytes */<len>`.
- Several ranges, a unit other than `bytes`, a reversed range and unreadable text all count as no Range.
- 200, 206 and 304 carry `Content-Type` (`image/webp` or `video/mp4`), `Accept-Ranges: bytes`, `ETag: "<hex>"` and `Cache-Control: public, max-age=31536000, immutable`. 200 and 206 also carry `Content-Length`.

- [ ] **Step 1: Write the failing tests**

```rust
// range.rs
#[test]
fn parses() {
    assert_eq!(parse_range(None, 1000), RangeSpec::Full);
    assert_eq!(parse_range(Some("bytes=0-"), 1000), RangeSpec::Partial { start: 0, end: 999 });
    assert_eq!(parse_range(Some("bytes=100-199"), 1000), RangeSpec::Partial { start: 100, end: 199 });
    assert_eq!(parse_range(Some("bytes=900-5000"), 1000), RangeSpec::Partial { start: 900, end: 999 });
    assert_eq!(parse_range(Some("bytes=-200"), 1000), RangeSpec::Partial { start: 800, end: 999 });
    assert_eq!(parse_range(Some("bytes=-5000"), 1000), RangeSpec::Partial { start: 0, end: 999 });
    assert_eq!(parse_range(Some("bytes=1000-"), 1000), RangeSpec::Unsatisfiable);
    assert_eq!(parse_range(Some("bytes=0-"), 0), RangeSpec::Unsatisfiable);
    assert_eq!(parse_range(Some("bytes=5-2"), 1000), RangeSpec::Full);
    assert_eq!(parse_range(Some("bytes=0-1,5-6"), 1000), RangeSpec::Full);
    assert_eq!(parse_range(Some("items=0-5"), 1000), RangeSpec::Full);
    assert_eq!(parse_range(Some("bytes=abc"), 1000), RangeSpec::Full);
}
// tests/respond.rs: a temporary store holding one 10_000-byte proxy whose byte i is (i % 251) as u8; HEX is its hash,
// `path` is "proxy/<HEX>.mp4", `src` is the file it was put from.
// Helpers: req(path, range) builds a MediaRequest without If-None-Match; header(&r, name) returns that header's value.
#[test]
fn whole_file_and_a_range() {
    let r = respond(&store, &req(&path, None), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Length")), (200, "10000"));
    let r = respond(&store, &req(&path, Some("bytes=100-199")), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Range"), header(&r, "Content-Length")), (206, "bytes 100-199/10000", "100"));
    assert_eq!(read_body(&r.body).unwrap(), (100..200).map(|i| (i % 251) as u8).collect::<Vec<_>>());
}
#[test]
fn answers_are_cut_to_the_chunk_limit() {
    let r = respond(&store, &req(&path, Some("bytes=0-")), 4096);
    assert_eq!((r.status, header(&r, "Content-Range")), (206, "bytes 0-4095/10000"));
    assert_eq!(read_body(&r.body).unwrap().len(), 4096);
}
#[test]
fn caching_headers_and_304() {
    let r = respond(&store, &req(&path, None), NO_CHUNK_LIMIT);
    assert_eq!(header(&r, "ETag"), format!("\"{HEX}\""));
    assert_eq!(header(&r, "Cache-Control"), "public, max-age=31536000, immutable");
    assert_eq!(header(&r, "Accept-Ranges"), "bytes");
    assert_eq!(header(&r, "Content-Type"), "video/mp4");
    let etag = format!("\"{HEX}\"");
    let r = respond(&store, &MediaRequest { path: &path, range: None, if_none_match: Some(&etag) }, NO_CHUNK_LIMIT);
    assert_eq!((r.status, r.body), (304, Body::Empty));
}
#[test]
fn a_start_past_the_end_is_416() {
    let r = respond(&store, &req(&path, Some("bytes=10000-")), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Range")), (416, "bytes */10000"));
}
#[test]
fn only_store_paths_are_served() {
    let upper = format!("proxy/{}.mp4", HEX.to_uppercase());
    let short = format!("proxy/{}.mp4", &HEX[..31]);
    let wrong_ext = format!("proxy/{HEX}.webp");
    let wrong_dir = format!("poster/{HEX}.mp4");
    let extra = format!("proxy/{HEX}.mp4/extra");
    for p in ["", "../secret.txt", "proxy/../../x.mp4", "C:/Windows/win.ini", "/etc/passwd", &upper, &short, &wrong_ext, &wrong_dir, &extra] {
        assert_eq!(respond(&store, &req(p, None), NO_CHUNK_LIMIT).status, 404, "{p}");
    }
}
#[test]
fn a_missing_file_is_404() {
    let p = format!("proxy/{}.mp4", "0".repeat(32));
    assert_eq!(respond(&store, &req(&p, None), NO_CHUNK_LIMIT).status, 404);
}
#[test]
fn put_is_content_addressed() {
    let a = store.put_file(MediaKind::Proxy, &src).unwrap();
    let b = store.put_file(MediaKind::Proxy, &src).unwrap();
    assert_eq!(a, b);
    let hex = a.to_hex();
    assert!(store.path(MediaKind::Proxy, a).ends_with(std::path::Path::new("proxy").join(&hex[..2]).join(format!("{hex}.mp4"))));
    assert!(store.exists(MediaKind::Proxy, a));
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-media`
Expected: FAIL to compile, `respond` not found.

- [ ] **Step 3: Implement `store.rs`, `range.rs`, `respond.rs`**

- [ ] **Step 4: Run the tests and see them pass**

Run: `cargo test -p takes-media`
Expected: 8 tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/media Cargo.lock
git commit -m "feat(media): content-addressed store and Range answers"
```

### Task 6: `takes-media`: the loopback server

**Files:**
- Create: `crates/media/src/loopback.rs`
- Modify: `crates/media/src/lib.rs`, `Cargo.toml` (`tiny_http`, `getrandom`; dev: `ureq` version 2)
- Test: `crates/media/tests/loopback.rs`

**Interfaces:**
- Consumes: `Store`, `respond`, `NO_CHUNK_LIMIT`, `Body` (Task 5).
- Produces:

```rust
pub struct Loopback { pub addr: std::net::SocketAddr, pub token: String }
impl Loopback { pub fn base(&self) -> String }     // "http://127.0.0.1:<port>/<token>"
pub fn serve_loopback(store: std::sync::Arc<Store>) -> std::io::Result<Loopback>;
```

Rules: binds `127.0.0.1:0`; the token is 32 random hex characters; four worker threads; only `GET` and `HEAD`; the path must start with `/<token>/`, otherwise 404; the query string is ignored; a `Body::FileRange` is streamed from the file, never read whole into memory.

- [ ] **Step 1: Write the failing tests** (same 10,000-byte proxy as Task 5)

```rust
#[test]
fn serves_a_range_behind_the_token() {
    let lb = serve_loopback(store.clone()).unwrap();
    let r = ureq::get(&format!("{}/proxy/{HEX}.mp4", lb.base())).set("Range", "bytes=100-199").call().unwrap();
    assert_eq!(r.status(), 206);
    assert_eq!(r.header("Content-Range"), Some("bytes 100-199/10000"));
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut r.into_reader(), &mut body).unwrap();
    assert_eq!(body, (100..200).map(|i| (i % 251) as u8).collect::<Vec<_>>());
}
#[test]
fn a_wrong_token_is_404() {
    let lb = serve_loopback(store.clone()).unwrap();
    let url = format!("http://{}/nope/proxy/{HEX}.mp4", lb.addr);
    assert!(matches!(ureq::get(&url).call(), Err(ureq::Error::Status(404, _))));
}
#[test]
fn the_query_is_ignored() {
    let lb = serve_loopback(store.clone()).unwrap();
    assert_eq!(ureq::get(&format!("{}/proxy/{HEX}.mp4?o=7", lb.base())).call().unwrap().status(), 200);
}
#[test]
fn listens_on_loopback_only_with_a_long_token() {
    let lb = serve_loopback(store.clone()).unwrap();
    assert!(lb.addr.ip().is_loopback());
    assert_eq!(lb.token.len(), 32);
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-media --test loopback`
Expected: FAIL to compile, `serve_loopback` not found.

- [ ] **Step 3: Implement `loopback.rs`**

- [ ] **Step 4: Run the tests and see them pass**

Run: `cargo test -p takes-media`
Expected: 12 tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/media Cargo.lock
git commit -m "feat(media): loopback server with a per-launch token"
```

### Task 7: Sample media

**Files:**
- Create: `tools/sample-media/lib.mjs`, `tools/sample-media/make.mjs`
- Modify: `README.md`
- Test: `tools/sample-media/lib.test.mjs`

**Interfaces:**
- Produces: `node tools/sample-media/make.mjs --out dev-data/samples`, which writes each sample's proxy, preview and posters plus `samples.json`:

```json
[{ "name": "s01", "w": 720, "h": 1280, "duration_ms": 5000, "has_audio": true,
   "proxy": "s01_proxy.mp4", "preview": "s01_preview.mp4", "posters": ["s01_p001.webp", "..."] }]
```

- `lib.mjs` exports `SAMPLES`, `previewSize(w, h)`, `posterSize(w, h)`, `proxyArgs(s)`, `previewArgs(s)`, `posterArgs(s)`, `faststart(buf)`.

The fourteen samples:

| Samples | Size | | Rule | Value |
|---|---|---|---|---|
| s01–s06 | 720 x 1280 | | Durations, s01 to s14, in seconds | 5, 6, 8, 10, 10, 12, 15, 5, 6, 8, 10, 10, 12, 15 |
| s07–s09 | 1280 x 720 | | Picture source, repeating | `testsrc2`, `mandelbrot`, `gradients` |
| s10–s11 | 960 x 960 | | Sound | odd-numbered samples carry a 440 Hz sine, even ones are silent |
| s12 | 720 x 960 | | Preview size | short side 360, other side scaled and rounded to an even number |
| s13 | 960 x 720 | | Poster size | long side 480, other side scaled and rounded to an even number |
| s14 | 1680 x 720 | | Posters per sample | about 43, spread over the clip |

ffmpeg arguments:
- Proxy: `-f lavfi -i <source>=size=<w>x<h>:rate=30` (and `-f lavfi -i sine=frequency=440:sample_rate=48000` when it has sound) `-t <seconds> -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p -g 30` (and `-c:a aac -b:a 128k`) `-movflags +faststart -y <name>_proxy.mp4`
- Preview: `-i <name>_proxy.mp4 -an -vf scale=<pw>:<ph> -c:v libx264 -preset veryfast -crf 28 -pix_fmt yuv420p -g 15 -movflags +faststart -y <name>_preview.mp4`
- Posters: `-i <name>_proxy.mp4 -vf fps=43/<seconds>,scale=<qw>:<qh> -c:v libwebp -quality 78 -y <name>_p%03d.webp`

`make.mjs` runs ffmpeg for every sample, checks `faststart` on every MP4 (exit 1 if one fails), lists the poster files that exist, writes `samples.json` and prints `14 samples, <n> posters`.

- [ ] **Step 1: Write the failing tests**

```js
import test from 'node:test';
import assert from 'node:assert/strict';
import { SAMPLES, previewSize, posterSize, proxyArgs, faststart } from './lib.mjs';

const boxes = (...types) => Buffer.concat(types.map(t => { const b = Buffer.alloc(8); b.writeUInt32BE(8, 0); b.write(t, 4, 'latin1'); return b; }));

test('fourteen samples in six shapes', () => {
  assert.equal(SAMPLES.length, 14);
  assert.equal(new Set(SAMPLES.map(s => `${s.w}x${s.h}`)).size, 6);
  assert.deepEqual(SAMPLES.map(s => s.seconds), [5, 6, 8, 10, 10, 12, 15, 5, 6, 8, 10, 10, 12, 15]);
});
test('preview and poster sizes', () => {
  assert.deepEqual(previewSize(720, 1280), [360, 640]);
  assert.deepEqual(previewSize(1680, 720), [840, 360]);
  assert.deepEqual(posterSize(720, 1280), [270, 480]);
  assert.deepEqual(posterSize(1680, 720), [480, 206]);
});
test('proxy arguments carry the fixed encoding choices', () => {
  const a = proxyArgs(SAMPLES[0]).join(' ');
  for (const part of ['testsrc2=size=720x1280:rate=30', '-t 5', '-c:v libx264', '-crf 23', '-pix_fmt yuv420p', '-g 30', '-movflags +faststart', 'sine=frequency=440'])
    assert.ok(a.includes(part), part);
  assert.ok(!proxyArgs(SAMPLES[1]).join(' ').includes('sine'));
});
test('faststart means moov comes before mdat', () => {
  assert.equal(faststart(boxes('ftyp', 'moov', 'mdat')), true);
  assert.equal(faststart(boxes('ftyp', 'mdat', 'moov')), false);
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `node --test tools/sample-media/`
Expected: FAIL, cannot find `lib.mjs`.

- [ ] **Step 3: Implement `lib.mjs` and `make.mjs`**

- [ ] **Step 4: Run the tests, then make the media**

Run: `node --test tools/sample-media/`. Expected: 4 tests pass.
Run: `node tools/sample-media/make.mjs --out dev-data/samples`. Expected: the line `14 samples, <n> posters` with n of at least 560, and exit code 0.

- [ ] **Step 5: Commit**

```bash
git add tools/sample-media README.md
git commit -m "feat(tools): sample clips, previews and posters from ffmpeg"
```

### Task 8: The seed tool

**Files:**
- Create: `crates/devtools/Cargo.toml`, `src/lib.rs`, `src/bin/takes-seed.rs`
- Modify: `README.md`
- Test: `crates/devtools/tests/seed.rs`

**Interfaces:**
- Consumes: `Db`, `NewProject`, `NewGeneration` (Task 3); `Store::put_file` (Task 5); the `samples.json` shape (Task 7).
- Produces:

```rust
pub struct SeedOptions { pub items: u32, pub seed: u64 }
pub struct SeedReport { pub projects: u32, pub generations: u32, pub posters: u32 }
pub fn seed(db: &mut Db, store: &Store, samples_json: &std::path::Path, opt: &SeedOptions) -> Result<SeedReport, Box<dyn std::error::Error>>;
```

- Command: `takes-seed --db <file> --media <folder> --samples <samples.json> [--items 50000] [--seed 7]`. It prints `<p> projects, <g> generations, <n> posters`. On a database that already has a project it prints `database is not empty` and exits 1.

Data rules:
- Projects and sizes: "Speed proof" (`--items`), "Joint drops UGC" 64, "Hair serum b-rolls" 48, "Sleep gummies hooks" 37, "Clinic story" 29, "Kitchen demo" 18, and one archived, "Summer sale cutdowns" 41.
- In each project the newest video is 9 minutes old and each next one is older by `2 + 260 x u^3` minutes (u uniform in 0..1).
- The two newest videos of "Speed proof" are `Running` with progress 24 and 66 and no media. 4.5 % of all other videos are `Failed` with no media, `error_code` `content_policy` and `error_reason` `real_person`. The rest are `Done`.
- Done video number i uses sample `i mod 14` and that sample's poster `(i / 14) mod (its poster count)`; width, height, duration and sound come from the sample; 65 % are 480p and the rest 720p; 30 % are downloaded; `mode` cycles `refs`, `text`, `frames`, `edit`.
- Its thumbhash is the poster's ThumbHash (decode the WebP, scale to at most 100 px, `thumbhash::rgba_to_thumb_hash`), with the low two bits of bytes 0, 1 and 2 replaced by bits 0–1, 2–3 and 4–5 of i. This keeps thumbnails from all sharing one decoded image, as real ones will not.
- The prompt is one of the 15 prompts of `design/mockup.html` (`PROMPTS`), in turn, followed by ` #<i>`.
- The same `--seed` gives the same rows apart from the timestamps' starting point.

- [ ] **Step 1: Write the failing tests**

The test builds its own samples folder: two samples with two small WebP posters each (written with the `image` crate) and two small files standing in for the MP4s.

```rust
#[test]
fn seeds_the_expected_shape() {
    let rep = seed(&mut db, &store, &samples, &SeedOptions { items: 1000, seed: 7 }).unwrap();
    assert_eq!(rep.projects, 7);
    assert_eq!(rep.generations, 1000 + 64 + 48 + 37 + 29 + 18 + 41);
    let cards = db.list_projects(false).unwrap();
    assert_eq!(cards.len(), 6);
    let speed = cards.iter().find(|c| c.name == "Speed proof").unwrap();
    assert_eq!((speed.count, speed.running), (1000, 2));
    let tiles = decode_tiles(&db.tile_index(speed.id, &Filter::default()).unwrap()).unwrap();
    assert!(tiles.windows(2).all(|w| w[0].created_at >= w[1].created_at));
    let failed = tiles.iter().filter(|t| t.status == Status::Failed).count();
    assert!((20..=75).contains(&failed), "{failed}");
    let done: Vec<_> = tiles.iter().filter(|t| t.status == Status::Done).collect();
    for t in &done {
        assert_ne!(t.flags & FLAG_POSTER, 0);
        assert!(store.exists(MediaKind::Poster, t.poster));
        assert!((5..=25).contains(&t.thumbhash.len()));
    }
    let unique: std::collections::HashSet<_> = done.iter().map(|t| t.thumbhash.clone()).collect();
    assert!(unique.len() > 60, "{}", unique.len());
}
#[test]
fn the_same_seed_gives_the_same_rows() { /* two fresh databases, seed 7: equal (prompt, status, width) lists for "Speed proof" */ }
#[test]
fn a_database_with_projects_is_refused() { /* second seed() call returns Err whose text contains "database is not empty" */ }
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-devtools`
Expected: FAIL to compile, `seed` not found.

- [ ] **Step 3: Implement** (`thumbhash`, `image` with only `webp`, `png`, `jpeg`; `serde`, `serde_json`)

- [ ] **Step 4: Run the tests, then seed the development data**

Run: `cargo test -p takes-devtools`. Expected: 3 tests pass.
Run: `cargo run --release -p takes-devtools --bin takes-seed -- --db dev-data/takes-dev.db --media dev-data/store --samples dev-data/samples/samples.json --items 50000`
Expected: `7 projects, 50237 generations, <n> posters`.

- [ ] **Step 5: Commit**

```bash
git add crates/devtools README.md Cargo.lock
git commit -m "feat(devtools): seed tool for a 50,000-video history"
```

### Task 9: App wiring

**Files:**
- Create: `crates/app-core/Cargo.toml`, `src/lib.rs`, `src/config.rs`, `src/scheme.rs`
- Modify: `app/src-tauri/src/lib.rs`, `app/src-tauri/Cargo.toml`, `app/src-tauri/tauri.conf.json`, `app/src-tauri/capabilities/default.json`
- Test: unit tests in `config.rs` and `scheme.rs`

**Interfaces:**
- Consumes: `Db`, `Filter`, `Row`, `ProjectCard` (Tasks 3, 4); `Store`, `respond`, `read_body`, `serve_loopback`, `Loopback` (Tasks 5, 6).
- Produces, in `takes-app-core`:

```rust
pub struct Config { pub db: std::path::PathBuf, pub media: std::path::PathBuf, pub bench: bool }
pub fn parse_config(args: &[String], env: &dyn Fn(&str) -> Option<String>, default_dir: &std::path::Path) -> Config;
pub const SCHEME_CHUNK: u64 = 2 * 1024 * 1024;
pub fn scheme_base() -> &'static str;      // "http://media.localhost" on Windows, "media://localhost" elsewhere
pub fn answer_scheme(store: &Store, req: &http::Request<Vec<u8>>) -> http::Response<Vec<u8>>;
```

- Produces, as Tauri commands in `app/src-tauri/src/lib.rs` (the names the front end calls):

```rust
#[derive(serde::Serialize)]
pub struct AppInfo { pub name: String, pub version: String, pub bench: bool, pub scheme_base: String, pub loopback_base: String, pub default_transport: String }
#[tauri::command] fn app_info(state: tauri::State<AppState>) -> AppInfo                                   // default_transport: "scheme"
#[tauri::command] fn list_projects(state: tauri::State<AppState>, archived: bool) -> Result<Vec<ProjectCard>, String>
#[tauri::command] fn tile_index(state: tauri::State<AppState>, project_id: i64, filter: Filter) -> Result<tauri::ipc::Response, String>   // raw bytes
#[tauri::command] fn rows(state: tauri::State<AppState>, ids: Vec<i64>) -> Result<Vec<Row>, String>
```

Rules:
- Settings come from flags `--db <path>`, `--media <path>`, `--bench`, or from the environment variables `TAKES_DB`, `TAKES_MEDIA`, `TAKES_BENCH=1`. A flag beats a variable. Defaults: `<app local data dir>/takes.db` and `<app local data dir>/media`.
- `AppState` holds the `Db` behind a mutex, the `Store` in an `Arc`, the `Loopback` and the `Config`.
- The `media` scheme is registered with `register_asynchronous_uri_scheme_protocol`; the file is read on a blocking thread, never on the UI thread. It uses `SCHEME_CHUNK`.
- `answer_scheme` takes the path from the request URI (no leading slash, query dropped) and the `Range` and `If-None-Match` headers, and copies status, headers and body from `respond`.
- Content security policy (`app.security.csp`): `default-src 'self' ipc: http://ipc.localhost; img-src 'self' data: media: http://media.localhost http://127.0.0.1:*; media-src 'self' media: http://media.localhost http://127.0.0.1:*; style-src 'self' 'unsafe-inline'; font-src 'self' data:`. `app.security.devCsp` adds only what Vite's dev server needs.

- [ ] **Step 1: Write the failing tests**

```rust
// config.rs
fn s(a: &[&str]) -> Vec<String> { a.iter().map(|x| x.to_string()).collect() }
#[test]
fn defaults_flags_and_environment() {
    let d = std::path::Path::new("C:/x");
    let none = |_: &str| None;
    let c = parse_config(&s(&["app.exe"]), &none, d);
    assert_eq!((c.db, c.media, c.bench), (d.join("takes.db"), d.join("media"), false));
    let c = parse_config(&s(&["app.exe", "--bench", "--db", "D:/a.db", "--media", "D:/m"]), &none, d);
    assert_eq!((c.db, c.media, c.bench), ("D:/a.db".into(), "D:/m".into(), true));
    let env = |k: &str| match k { "TAKES_DB" => Some("E:/e.db".to_string()), "TAKES_BENCH" => Some("1".to_string()), _ => None };
    let c = parse_config(&s(&["app.exe"]), &env, d);
    assert_eq!((c.db, c.media, c.bench), ("E:/e.db".into(), d.join("media"), true));
    let c = parse_config(&s(&["app.exe", "--db", "D:/a.db"]), &env, d);
    assert_eq!(c.db, std::path::PathBuf::from("D:/a.db"));
}
// scheme.rs: a temporary store with one 5 MiB proxy, HEX is its hash
#[test]
fn answers_ranges_in_chunks_and_ignores_the_query() {
    let req = http::Request::builder().uri(format!("http://media.localhost/proxy/{HEX}.mp4?o=3")).header("Range", "bytes=0-").body(vec![]).unwrap();
    let res = answer_scheme(&store, &req);
    assert_eq!(res.status(), 206);
    assert_eq!(res.headers()["Content-Range"], format!("bytes 0-{}/{}", SCHEME_CHUNK - 1, 5 * 1024 * 1024));
    assert_eq!(res.body().len() as u64, SCHEME_CHUNK);
}
#[test]
fn foreign_paths_are_404() {
    for uri in ["http://media.localhost/..%2F..%2Fsecret", "http://media.localhost/proxy/../../x.mp4", "http://media.localhost/"] {
        let req = http::Request::builder().uri(uri).body(vec![]).unwrap();
        assert_eq!(answer_scheme(&store, &req).status(), 404, "{uri}");
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p takes-app-core`
Expected: FAIL to compile, `parse_config` not found.

- [ ] **Step 3: Implement `takes-app-core`, then wire `app/src-tauri/src/lib.rs`**

- [ ] **Step 4: Verify**

Run: `cargo test -p takes-app-core`. Expected: 3 tests pass.
Run: `npm run tauri build -- --no-bundle` in `app/`. Expected: it builds.

- [ ] **Step 5: Commit**

```bash
git add crates/app-core app/src-tauri Cargo.lock
git commit -m "feat(app): commands, media scheme and loopback wiring"
```

### Task 10: Front-end data layer

**Files:**
- Create: `app/src/lib/ipc.ts`, `tileIndex.ts`, `masonry.ts`, `thumbs.ts`, `mediaUrl.ts`, `app/src/test/fakeIndex.ts`
- Test: `app/src/lib/tileIndex.test.ts`, `masonry.test.ts`, `mediaUrl.test.ts`

**Interfaces:**
- Consumes: the commands of Task 9; `fixtures/tile_index_v1.bin` (Task 2).
- Produces:

```ts
// ipc.ts
export interface AppInfo { name: string; version: string; bench: boolean; scheme_base: string; loopback_base: string; default_transport: Transport }
export interface Filter { query: string; since: number | null; hide_failed: boolean; downloaded_only: boolean }
export interface Row { id: number; project_id: number; created_at: number; status: number; progress: number; mode: string; prompt: string;
  params_json: string; width: number; height: number; duration_ms: number; resolution: number; has_audio: boolean; downloaded: boolean;
  error_code: string | null; error_reason: string | null; poster: string | null; preview: string | null; proxy: string | null }
export interface ProjectCard { id: number; name: string; archived: boolean; opened_at: number; count: number; last_created_at: number | null; running: number; covers: string[] }
export function appInfo(): Promise<AppInfo>;
export function listProjects(archived: boolean): Promise<ProjectCard[]>;
export function tileIndex(projectId: number, filter: Filter): Promise<ArrayBuffer>;
export function rows(ids: number[]): Promise<Row[]>;
// tileIndex.ts
export const STATUS = { queued: 0, running: 1, done: 2, failed: 3 } as const;
export const FLAG = { downloaded: 1, audio: 2, poster: 4, preview: 8, proxy: 16 } as const;
export interface TileIndex { count: number; id: Uint32Array; createdAt: Uint32Array; aspect: Float32Array; durationDs: Uint16Array;
  status: Uint8Array; flags: Uint8Array; resolution: Uint8Array; progress: Uint8Array; posterHex(i: number): string; thumb(i: number): Uint8Array }
export function parseTileIndex(buf: ArrayBuffer): TileIndex;      // throws Error('bad tile index')
// masonry.ts
export interface MasonryInput { count: number; aspect: Float32Array; cols: number; colWidth: number; gap: number; sectionStart?: Uint32Array; headerHeight?: number }
export interface MasonryLayout { x: Float32Array; y: Float32Array; h: Float32Array; col: Uint8Array; colItems: Uint32Array[]; sectionY: Float32Array; height: number }
export interface Anchor { index: number; offset: number }
export function layoutMasonry(input: MasonryInput): MasonryLayout;
export function visibleItems(layout: MasonryLayout, top: number, bottom: number): number[];    // ascending indices
export function anchorAt(layout: MasonryLayout, scrollTop: number): Anchor;
export function scrollTopFor(layout: MasonryLayout, anchor: Anchor): number;
export function daySections(createdAt: Uint32Array, count: number, tzOffsetMin: number): Uint32Array;
// thumbs.ts
export function thumbUrl(bytes: Uint8Array): string;             // '' for empty input; keeps the last 2,000 decoded images
// mediaUrl.ts
export type Transport = 'scheme' | 'loopback';
export function mediaUrl(info: AppInfo, kind: 'poster' | 'preview' | 'proxy', hex: string, transport?: Transport, bust?: number): string;
// test/fakeIndex.ts (test helpers, also used by Tasks 11 and 13)
export function seededAspects(n: number, seed: number): number[];    // n values between 0.4 and 2.4 from a seeded generator
export function fakeIndex(aspects: number[]): TileIndex;             // ids 1..n, all done, with poster flags, created one minute apart
```

Layout rules:
- Column c is at `x = c * (colWidth + gap)`. Item i is `Math.round(colWidth / a)` high, where a is `aspect[i]` when it is finite and above 0, otherwise 0.5625.
- Each item goes into the shortest column. A column counts as shorter only when it is more than 0.5 px shorter, so ties go to the leftmost. The next item in a column starts `gap` below.
- With `sectionStart`, section s begins `gap` below the tallest column of the section before (0 for the first). Its heading is at `sectionY[s]` and its first items at `sectionY[s] + headerHeight`. Without it, `sectionY` is empty.
- `height` is the bottom of the tallest column. `colItems[c]` lists column c's items from top to bottom.
- `visibleItems` returns the items with `y < bottom` and `y + h > top`, found per column by binary search.
- `anchorAt` returns the lowest index among the visible items at `scrollTop` and `scrollTop - y[index]`. `scrollTopFor` returns `y[index] + Math.min(offset, h[index] - 1)`, never below 0.
- `daySections` returns the index where each local day starts (`Math.floor((createdAt[i] + tzOffsetMin * 60) / 86400)` changes).
- `mediaUrl`: `<base>/<kind>/<hex>.<webp for posters, mp4 otherwise>`, plus `?o=<bust>` when `bust` is given. The base is `scheme_base` or `loopback_base`; `transport` defaults to `info.default_transport`.

- [ ] **Step 1: Write the failing tests**

```ts
// tileIndex.test.ts
import { readFileSync } from 'node:fs';
import { parseTileIndex } from './tileIndex';

const file = readFileSync(new URL('../../../fixtures/tile_index_v1.bin', import.meta.url));
const golden = file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength);

test('reads the index the Rust encoder wrote', () => {
  const t = parseTileIndex(golden);
  expect(t.count).toBe(3);
  expect(Array.from(t.id)).toEqual([1, 2, 3]);
  expect(Array.from(t.createdAt)).toEqual([1794000000, 1793990000, 1793900000]);
  expect(t.aspect[0]).toBeCloseTo(0.5625, 6);
  expect(t.aspect[1]).toBeCloseTo(16 / 9, 5);
  expect(Array.from(t.durationDs)).toEqual([100, 50, 150]);
  expect(Array.from(t.status)).toEqual([2, 1, 3]);
  expect(t.flags[0]).toBe(30);
  expect(Array.from(t.resolution)).toEqual([0, 1, 0]);
  expect(t.progress[1]).toBe(42);
  expect(t.posterHex(0)).toBe('000102030405060708090a0b0c0d0e0f');
  expect(Array.from(t.thumb(0))).toEqual(Array.from({ length: 21 }, (_, i) => i + 1));
  expect(t.thumb(1).length).toBe(0);
});
test('rejects damaged input', () => {
  expect(() => parseTileIndex(new ArrayBuffer(3))).toThrow('bad tile index');
  const bad = golden.slice(0); new Uint8Array(bad)[0] = 88;
  expect(() => parseTileIndex(bad)).toThrow('bad tile index');
  expect(() => parseTileIndex(golden.slice(0, 100))).toThrow('bad tile index');
});

// masonry.test.ts
test('shortest column, leftmost on ties', () => {
  const L = layoutMasonry({ count: 5, aspect: new Float32Array([0.5, 1, 1, 2, 1]), cols: 2, colWidth: 100, gap: 4 });
  expect(Array.from(L.col)).toEqual([0, 1, 1, 0, 1]);
  expect(Array.from(L.h)).toEqual([200, 100, 100, 50, 100]);
  expect(Array.from(L.x)).toEqual([0, 104, 104, 0, 104]);
  expect(Array.from(L.y)).toEqual([0, 0, 104, 204, 208]);
  expect(L.height).toBe(308);
  expect(L.colItems.map(c => Array.from(c))).toEqual([[0, 3], [1, 2, 4]]);
});
test('zero, NaN and negative sizes fall back to 9:16', () => {
  const L = layoutMasonry({ count: 3, aspect: new Float32Array([0, NaN, -1]), cols: 2, colWidth: 90, gap: 4 });
  expect(Array.from(L.h)).toEqual([160, 160, 160]);
  expect(L.height).toBe(324);
});
test('empty and single', () => {
  expect(layoutMasonry({ count: 0, aspect: new Float32Array(0), cols: 3, colWidth: 100, gap: 4 }).height).toBe(0);
  const L = layoutMasonry({ count: 1, aspect: new Float32Array([1]), cols: 3, colWidth: 100, gap: 4 });
  expect(L.height).toBe(100);
  expect(visibleItems(L, 0, 50)).toEqual([0]);
  expect(visibleItems(L, 100, 200)).toEqual([]);
});
test('a section starts below the tallest column of the one before', () => {
  const L = layoutMasonry({ count: 3, aspect: new Float32Array([0.5, 1, 1]), cols: 2, colWidth: 100, gap: 4, sectionStart: new Uint32Array([0, 2]), headerHeight: 30 });
  expect(Array.from(L.sectionY)).toEqual([0, 234]);
  expect(Array.from(L.y)).toEqual([30, 30, 264]);
  expect(Array.from(L.col)).toEqual([0, 1, 0]);
  expect(L.height).toBe(364);
});
test('visible items agree with a brute-force check', () => {
  // 2,000 aspects between 0.4 and 2.4 from a seeded generator; cols 5, colWidth 180, gap 4
  // for 50 seeded windows [top, top + 900]: visibleItems equals the indices i with y[i] < bottom && y[i] + h[i] > top
});
test('the anchored item is still on screen after a relayout', () => {
  const a = anchorAt(L5, 5000);                                   // L5: the 2,000-item layout above
  const L4 = layoutMasonry({ ...input, cols: 4, colWidth: 226 });
  const top = scrollTopFor(L4, a);
  expect(visibleItems(L4, top, top + 800)).toContain(a.index);
});
test('day sections', () => {
  const day = 86400;
  const t = new Uint32Array([3 * day + 10, 3 * day + 5, 2 * day + 50, day + 1]);
  expect(Array.from(daySections(t, 4, 0))).toEqual([0, 2, 3]);
  expect(Array.from(daySections(t, 0, 0))).toEqual([]);
});

// mediaUrl.test.ts
const info = { scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:5000/tok', default_transport: 'scheme' } as AppInfo;
const hex = 'ab'.repeat(16);
test('urls', () => {
  expect(mediaUrl(info, 'poster', hex)).toBe(`http://media.localhost/poster/${hex}.webp`);
  expect(mediaUrl(info, 'proxy', hex, 'loopback', 7)).toBe(`http://127.0.0.1:5000/tok/proxy/${hex}.mp4?o=7`);
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `npm test` in `app/`
Expected: FAIL, cannot resolve `./tileIndex`.

- [ ] **Step 3: Implement the five files** (`thumbs.ts` uses `thumbHashToDataURL` from the `thumbhash` package)

- [ ] **Step 4: Run the tests and see them pass**

Run: `npm test` in `app/`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/lib
git commit -m "feat(app): tile index parser, masonry layout and media URLs"
```

### Task 11: The wall and the player

**Files:**
- Create: `app/src/wall/useWall.ts`, `Wall.tsx`, `Tile.tsx`, `app/src/player/Player.tsx`, `app/src/shell/ProofShell.tsx`
- Modify: `app/src/App.tsx`
- Test: `app/src/wall/useWall.test.ts`, `Tile.test.tsx`, `app/src/player/Player.test.tsx`, `app/src/shell/ProofShell.test.tsx`

**Interfaces:**
- Consumes: everything Task 10 produces.
- Produces:

```ts
// useWall.ts
export const GAP = 4; export const OVERSCAN = 600; export const HEADER_HEIGHT = 34;
export interface WallModel { index: TileIndex; layout: MasonryLayout; cols: number; colWidth: number }
export function buildWall(index: TileIndex, width: number, cols: number, split: boolean, tzOffsetMin: number): WallModel;   // colWidth = (width - GAP * (cols - 1)) / cols
export function windowFor(model: WallModel, scrollTop: number, viewport: number): number[];      // visibleItems with OVERSCAN above and below
export function sameWindow(a: number[], b: number[]): boolean;
export function neighbour(model: WallModel, from: number, dir: 'left' | 'right' | 'up' | 'down'): number | null;
// Wall.tsx
export interface WallHandle { scrollEl(): HTMLElement; layer(): HTMLElement; model(): WallModel; visible(): number[] }
export interface WallProps { info: AppInfo; index: TileIndex; cols: number; split: boolean; selected: number | null; onSelect(i: number): void; transport?: Transport; bust?: boolean }
export const Wall: React.ForwardRefExoticComponent<WallProps & React.RefAttributes<WallHandle>>;
// Tile.tsx
export interface TileProps { x: number; y: number; w: number; h: number; thumb: string; poster: string | null; status: number; progress: number; selected: boolean; onClick(): void }
export const Tile: React.MemoExoticComponent<(p: TileProps) => JSX.Element>;
// Player.tsx
export interface PlayerHandle { video(): HTMLVideoElement | null }
export const Player: React.ForwardRefExoticComponent<{ src: string | null; missing: boolean } & React.RefAttributes<PlayerHandle>>;
```

Rules:
- The scroll element has `overflow-y: auto`. Inside it sit one spacer as high as `layout.height`, the tiles, and one empty layer element (`layer()`) used by Task 12. Tiles are placed with `transform: translate(<x>px, <y>px)`.
- A scroll event only schedules one `requestAnimationFrame`. The visible set is recomputed there, and React state changes only when `sameWindow` is false.
- With the `bust` prop, every poster URL carries `?o=<video id>`, so the bench never gets a poster from the browser's cache.
- A tile is a `div.tile` whose background image is the ThumbHash, with one `<img decoding="async" draggable={false}>` on top when the video has a poster. Running tiles show the progress number. Failed tiles show "Not generated". A selected tile has a 2 px inner ring in `--accent`.
- When the width or the column count changes, the item at the top stays at the top (`anchorAt` before, `scrollTopFor` after).
- `neighbour`: `left` and `right` are the previous and next index; `up` and `down` are the nearest item above or below in the same column; `null` at the ends.
- Arrow keys move the selection and scroll it into view. Space plays and pauses.
- `Player` is one `<video playsInline preload="auto">` that fills its panel with `object-fit: contain`. With `missing`, or after the video's `error` event, it shows "This video is not on this computer yet." and does not retry.
- `ProofShell`: a top row with a project `<select>`, the video count and a column stepper (2 to 7, default `Math.max(2, Math.min(7, Math.round(wallWidth / 240)))`); the wall on the left; the player in a right column `min(round((window height - 16) * 9 / 16), window width - 748)` px wide. With no projects it shows "No projects yet."
- `App` shows `ProofShell` unless `appInfo().bench` is true (Task 13).

- [ ] **Step 1: Write the failing tests**

```tsx
// useWall.test.ts: index5 = fakeIndex([0.5, 1, 1, 2, 1]); index2000 = fakeIndex(seededAspects(2000, 1))
test('column width and neighbours', () => {
  const m = buildWall(index5, 204, 2, false, 0);
  expect(m.colWidth).toBe(100);
  expect(neighbour(m, 0, 'right')).toBe(1);
  expect(neighbour(m, 0, 'left')).toBeNull();
  expect(neighbour(m, 4, 'right')).toBeNull();
  expect(neighbour(m, 0, 'down')).toBe(3);
  expect(neighbour(m, 1, 'down')).toBe(2);
  expect(neighbour(m, 2, 'up')).toBe(1);
  expect(neighbour(m, 1, 'up')).toBeNull();
});
test('the window is compared by content', () => {
  expect(sameWindow([1, 2, 3], [1, 2, 3])).toBe(true);
  expect(sameWindow([1, 2, 3], [1, 2, 4])).toBe(false);
  expect(sameWindow([1, 2], [1, 2, 3])).toBe(false);
});
test('the window reaches 600 px past both edges', () => {
  const m = buildWall(index2000, 916, 5, false, 0);            // 2,000 seeded aspects
  expect(windowFor(m, 5000, 900)).toEqual(visibleItems(m.layout, 4400, 6500));
});
// Tile.test.tsx
test('a tile without a poster keeps its thumbnail and has no img or video', () => {
  const { container } = render(<Tile x={0} y={0} w={100} h={178} thumb="data:image/png;base64,AA==" poster={null} status={2} progress={100} selected={false} onClick={() => {}} />);
  const el = container.querySelector('.tile') as HTMLElement;
  expect(el.style.backgroundImage).toContain('data:image/png');
  expect(container.querySelector('img')).toBeNull();
  expect(container.querySelector('video')).toBeNull();
});
test('running and failed tiles say so', () => {
  render(<Tile x={0} y={0} w={100} h={178} thumb="" poster={null} status={1} progress={42} selected={false} onClick={() => {}} />);
  expect(screen.getByText('42%')).toBeTruthy();
  render(<Tile x={0} y={0} w={100} h={178} thumb="" poster={null} status={3} progress={0} selected={false} onClick={() => {}} />);
  expect(screen.getByText('Not generated')).toBeTruthy();
});
// Player.test.tsx
test('a missing file is said in words', () => {
  render(<Player src={null} missing />);
  expect(screen.getByText('This video is not on this computer yet.')).toBeTruthy();
});
test('a video error switches to the same message', () => {
  const { container } = render(<Player src="http://media.localhost/proxy/x.mp4" missing={false} />);
  fireEvent.error(container.querySelector('video')!);
  expect(screen.getByText('This video is not on this computer yet.')).toBeTruthy();
});
// ProofShell.test.tsx (ipc mocked: listProjects resolves [])
test('an empty database shows an empty state', async () => {
  render(<ProofShell info={info} />);
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `npm test` in `app/`
Expected: FAIL, cannot resolve `./useWall`.

- [ ] **Step 3: Implement the five files and switch `App.tsx` to `ProofShell`**

- [ ] **Step 4: Verify**

Run: `npm test` and `npm run build` in `app/`. Expected: all tests pass and the type check is clean.

- [ ] **Step 5: Commit**

```bash
git add app/src
git commit -m "feat(app): windowed masonry wall and the player"
```

### Task 12: Hover pool and neighbour prefetch

**Files:**
- Create: `app/src/player/hoverPool.ts`, `app/src/player/prefetch.ts`
- Modify: `app/src/wall/Wall.tsx`, `app/src/shell/ProofShell.tsx`
- Test: `app/src/player/hoverPool.test.ts`, `prefetch.test.ts`

**Interfaces:**
- Consumes: `WallHandle.layer()`, `rows`, `mediaUrl`, `neighbour`.
- Produces:

```ts
export const HOVER_DELAY_MS = 100;
export const HOVER_POOL_SIZE = 2;
export interface HoverTarget { key: number; rect: { x: number; y: number; w: number; h: number }; url(): Promise<string | null> }
export class HoverPool {
  constructor(layer: HTMLElement, size?: number, delayMs?: number);
  onFirstFrame?: (key: number, msSinceIntent: number) => void;
  enter(target: HoverTarget): void;
  leave(key: number): void;
  dispose(): void;
}
export class Prefetcher {
  constructor(host: HTMLElement);
  warm(url: string | null): void;       // one hidden <video preload="auto" muted>, re-pointed on every call
  dispose(): void;
}
```

Rules:
- `enter` starts a 100 ms timer. `leave` before it fires cancels it and no video is touched.
- When the timer fires, `url()` is resolved first. With `null` nothing happens. Otherwise the pool takes a free `<video muted loop playsInline>`, or the one used longest ago, sets its `src`, places it over the tile's rect inside `layer` (absolute, `pointer-events: none`), keeps it at `opacity: 0` and calls `play()`.
- It turns to `opacity: 1` on its first presented frame (`requestVideoFrameCallback`, or the `playing` event where that is missing), so the poster stays until then. `onFirstFrame` gets the time since the timer fired.
- `leave` sets `opacity: 0`, pauses, removes `src` and calls `load()`.
- The pool never creates more than `size` elements. The layer is a sibling of the tiles, so a `<video>` is never inside `.tile`.
- The wall calls `enter` on `pointerenter` of a done tile that has the preview flag (the URL comes from `rows([id])`, field `preview`), and `leave` on `pointerleave` and when scrolling starts.
- On an arrow-key move, the shell calls `Prefetcher.warm` with the proxy URL of the next item in the same direction (or `null` at the end).

- [ ] **Step 1: Write the failing tests** (fake timers; `play`, `pause` and `load` of `HTMLMediaElement.prototype` are stubbed)

```ts
const t = (key: number, url: string | null = `http://x/${key}.mp4`): HoverTarget => ({ key, rect: { x: 0, y: 0, w: 100, h: 178 }, url: async () => url });

test('leaving before 100 ms touches no video', async () => {
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(99);
  pool.leave(1);
  await vi.advanceTimersByTimeAsync(500);
  expect(layer.querySelectorAll('video').length).toBe(0);
});
test('never more than two videos', async () => {
  for (const k of [1, 2, 3, 4]) { pool.enter(t(k)); await vi.advanceTimersByTimeAsync(100); }
  expect(layer.querySelectorAll('video').length).toBe(2);
});
test('hidden until the first frame, then reported', async () => {
  const seen: number[] = [];
  pool.onFirstFrame = key => seen.push(key);
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(100);
  const v = layer.querySelector('video')!;
  expect(v.style.opacity).toBe('0');
  v.dispatchEvent(new Event('playing'));
  expect(v.style.opacity).toBe('1');
  expect(seen).toEqual([1]);
});
test('leave releases the file', async () => {
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(100);
  const v = layer.querySelector('video')!;
  pool.leave(1);
  expect(v.getAttribute('src')).toBeNull();
  expect(v.style.opacity).toBe('0');
});
test('a tile without a preview is skipped', async () => {
  pool.enter(t(1, null));
  await vi.advanceTimersByTimeAsync(100);
  expect(layer.querySelectorAll('video').length).toBe(0);
});
test('prefetch keeps one element', () => {
  p.warm('a'); p.warm('b');
  expect(host.querySelectorAll('video').length).toBe(1);
  expect(host.querySelector('video')!.getAttribute('src')).toBe('b');
  p.warm(null);
  expect(host.querySelector('video')!.getAttribute('src')).toBeNull();
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `npm test` in `app/`
Expected: FAIL, cannot resolve `./hoverPool`.

- [ ] **Step 3: Implement both classes and connect them in `Wall.tsx` and `ProofShell.tsx`**

- [ ] **Step 4: Run the tests and see them pass**

Run: `npm test` and `npm run build` in `app/`
Expected: all pass, type check clean.

- [ ] **Step 5: Commit**

```bash
git add app/src
git commit -m "feat(app): hover preview pool and neighbour prefetch"
```

### Task 13: Bench mode and budgets

**Files:**
- Create: `app/src/bench/budgets.ts`, `scenarios.ts`, `Bench.tsx`, `crates/app-core/src/report.rs`, `tools/run-bench.mjs`
- Modify: `app/src/App.tsx`, `app/src-tauri/src/lib.rs`, `app/src-tauri/capabilities/default.json`, `app/package.json`, `README.md`
- Test: `app/src/bench/budgets.test.ts`, unit tests in `report.rs`

**Interfaces:**
- Consumes: `Wall`, `WallHandle`, `Player`, `PlayerHandle`, `HoverPool`, `rows`, `tileIndex`, `mediaUrl`.
- Produces:

```ts
// budgets.ts
export const BUDGETS = { flingP95Ms: 20, flingOver50MsShare: 0.01, jumpPostersP95Ms: 300, indexMs: 150, layoutMs: 50,
  openP95Ms: 200, seekP95Ms: 150, hoverP95Ms: 250, maxVideos: 4 } as const;
export function percentile(samples: number[], p: number): number;      // nearest rank
export interface Measured { machine: Record<string, string | number>; items: number; indexMs: number; layoutMs: number; fling: number[];
  jumpsThumbMissing: number; jumpPosters: number[]; transports: Record<Transport, { open: number[]; seek: number[]; hover: number[] }>;
  maxVideos: number; videoInTile: boolean }
export interface Verdict { id: 'B1' | 'B2' | 'B3' | 'B4' | 'B5' | 'B6'; pass: boolean; detail: string }
export function evaluate(m: Measured, transport: Transport): Verdict[];   // six verdicts, B1 to B6
export function pickTransport(m: Measured): Transport;   // more passing verdicts wins; then the lower open p95; then 'scheme'
```

```rust
// crates/app-core/src/report.rs
pub fn write_report(dir: &std::path::Path, stamp: &str, report: &serde_json::Value) -> std::io::Result<std::path::PathBuf>;   // <dir>/<stamp>.json
// app/src-tauri/src/lib.rs
#[tauri::command] fn bench_report(report: serde_json::Value) -> Result<String, String>   // writes into <current dir>/bench/results, returns the path
#[tauri::command] fn exit_app(app: tauri::AppHandle, code: i32)
```

- npm script in `app/package.json`: `"bench": "tauri build --no-bundle && node ../tools/run-bench.mjs"`.

The run, in this order (all picks come from one seeded generator, so two runs do the same thing):
1. Focus the window. Load the project named "Speed proof". Time the `tile_index` call (`indexMs`) and `parseTileIndex` plus `buildWall` (`layoutMs`).
2. Fling: for 10 s add `12000 x dt / 1000` px to `scrollTop` on every animation frame, starting again from the top at the end; record every frame's `dt` (`fling`).
3. Jumps: 40 times, set `scrollTop` to a random position, wait two animation frames, add the number of visible tiles with an empty background image to `jumpsThumbMissing`, then time until every visible poster `<img>` is `complete` with `naturalWidth > 0` (`jumpPosters`).
4. For `scheme`, then `loopback`, with a new `bust` number on every URL:
   - Opens: select 36 done videos in turn; time from setting the player's `src` to its first presented frame (`open`).
   - Seeks: on 12 of them, 10 random `currentTime` values each; time from the assignment to the first frame presented after `seeked` (`seek`).
   - Hovers: `enter` 60 visible done tiles 400 ms apart and `leave` each after 300 ms; collect the `onFirstFrame` times (`hover`).
   - Throughout: keep the largest `document.querySelectorAll('video').length` (`maxVideos`) and whether `.tile video` ever matches (`videoInTile`).
5. Call `bench_report` with `{ measured, verdicts: { scheme, loopback }, picked }`, then `exit_app(0)` when every verdict of the picked transport passes, otherwise `exit_app(1)`.

Verdict rules: B1 needs the fling p95 at most 20 ms and at most 1 % of frames over 50 ms. B2 needs `jumpsThumbMissing === 0` and the poster p95 at most 300 ms. B3 needs both times within budget. B4, B5 and B6 use the 95th percentile of `open`, `seek` and `hover`; B6 also needs `maxVideos <= 4` and `videoInTile === false`. Videos are muted during the run. `machine` records `navigator.hardwareConcurrency`, `deviceMemory`, the screen size, `devicePixelRatio` and the user agent.

`write_report` accepts only stamps made of letters, digits, `-` and `_` (otherwise `InvalidInput`) and creates the folder. `bench_report` uses the local time as the stamp, written `YYYY-MM-DD_HH-MM-SS`. `tools/run-bench.mjs` starts `target/release/takes-app.exe --bench --db dev-data/takes-dev.db --media dev-data/store` from the repository root, waits for it, prints one `PASS` or `FAIL` line per verdict of the picked transport from the newest report, and exits with the app's exit code.

- [ ] **Step 1: Write the failing tests**

```ts
const ok: Measured = { machine: {}, items: 50000, indexMs: 90, layoutMs: 20, fling: Array(600).fill(16.7), jumpsThumbMissing: 0, jumpPosters: Array(40).fill(120),
  transports: { scheme: { open: Array(36).fill(90), seek: Array(120).fill(60), hover: Array(60).fill(140) },
                loopback: { open: Array(36).fill(300), seek: Array(120).fill(60), hover: Array(60).fill(140) } },
  maxVideos: 4, videoInTile: false };
const verdict = (m: Measured, id: string, t: Transport = 'scheme') => evaluate(m, t).find(v => v.id === id)!.pass;

test('nearest-rank percentile', () => {
  expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 95)).toBe(10);
  expect(percentile([3, 1, 2], 50)).toBe(2);
  expect(percentile([5], 95)).toBe(5);
});
test('a clean run passes all six on the scheme and picks it', () => {
  expect(evaluate(ok, 'scheme').map(v => v.id)).toEqual(['B1', 'B2', 'B3', 'B4', 'B5', 'B6']);
  expect(evaluate(ok, 'scheme').every(v => v.pass)).toBe(true);
  expect(verdict(ok, 'B4', 'loopback')).toBe(false);
  expect(pickTransport(ok)).toBe('scheme');
});
test('each budget can fail on its own', () => {
  expect(verdict({ ...ok, fling: [...Array(590).fill(16.7), ...Array(10).fill(60)] }, 'B1')).toBe(false);   // 1.7 % of frames over 50 ms
  expect(verdict({ ...ok, fling: Array(600).fill(21) }, 'B1')).toBe(false);
  expect(verdict({ ...ok, jumpsThumbMissing: 1 }, 'B2')).toBe(false);
  expect(verdict({ ...ok, jumpPosters: Array(40).fill(301) }, 'B2')).toBe(false);
  expect(verdict({ ...ok, indexMs: 151 }, 'B3')).toBe(false);
  expect(verdict({ ...ok, layoutMs: 51 }, 'B3')).toBe(false);
  expect(verdict({ ...ok, maxVideos: 5 }, 'B6')).toBe(false);
  expect(verdict({ ...ok, videoInTile: true }, 'B6')).toBe(false);
});
```

```rust
#[test]
fn writes_only_under_the_given_folder() {
    let dir = tempfile::tempdir().unwrap();
    let p = write_report(dir.path(), "2026-11-12_10-00-00", &serde_json::json!({ "picked": "scheme" })).unwrap();
    assert_eq!(p, dir.path().join("2026-11-12_10-00-00.json"));
    assert!(std::fs::read_to_string(&p).unwrap().contains("scheme"));
    for bad in ["../x", "a/b", "a\\b", "", "a.b"] {
        assert_eq!(write_report(dir.path(), bad, &serde_json::json!({})).unwrap_err().kind(), std::io::ErrorKind::InvalidInput, "{bad}");
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `npm test` in `app/` and `cargo test -p takes-app-core`
Expected: FAIL, `./budgets` and `write_report` not found.

- [ ] **Step 3: Implement `budgets.ts`, `report.rs`, `scenarios.ts`, `Bench.tsx`, the two commands and `tools/run-bench.mjs`; show `Bench` when `appInfo().bench` is true**

- [ ] **Step 4: Run the tests and see them pass**

Run: `npm test` and `npm run build` in `app/`, and `cargo test --workspace`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add app crates/app-core tools/run-bench.mjs README.md Cargo.lock
git commit -m "feat(bench): scripted speed proofs with budgets and a report"
```

### Task 14: Run the proofs and record the result

**Files:**
- Create: `docs/phase1-results.md`, `bench/results/<stamp>.json` (written by the run)
- Modify: `app/src-tauri/src/lib.rs` (`default_transport`), and only if step 3 needs it: `crates/app-core/src/scheme.rs` (`SCHEME_CHUNK`), `app/src/wall/useWall.ts` (`OVERSCAN`), `tools/sample-media/lib.mjs` (poster size)

**Interfaces:**
- Consumes: `npm run bench` (Task 13), the development data (Tasks 7, 8).
- Produces: the measured result phase 2 builds on, and the transport the app uses.

- [ ] **Step 1: Make sure the data is there**

`dev-data/samples/samples.json` and `dev-data/takes-dev.db` exist (Tasks 7 and 8). If not, run the two commands from those tasks.

- [ ] **Step 2: Run the proofs**

Run: `npm run bench` in `app/`, with nothing else heavy running and the window left in front.
Expected: six `PASS` lines for the picked transport and exit code 0. A report appears in `bench/results/`.

- [ ] **Step 3: If a budget fails**

Do not change a budget. Record the numbers, then try these in order, running the bench again after each: `SCHEME_CHUNK` at 1 MiB, then at 4 MiB (B4, B5); `OVERSCAN` at 300, then at 900 (B1, B2); posters with a long side of 360 (B2, needs Tasks 7 and 8 run again). If it still fails, stop and give the owner the numbers: the stack choice in design section 4 then needs a decision.

- [ ] **Step 4: Fix the transport**

Set `default_transport` in `app_info` to the picked transport. Run `npm run bench` once more. Expected: exit code 0.

- [ ] **Step 5: Build and try the installer**

Run: `npm run tauri build` in `app/`.
Expected: `target/release/bundle/nsis/Takes_0.1.0_x64-setup.exe`. Install it and start it: the window opens and shows "No projects yet."

- [ ] **Step 6: Run on an editor's laptop (owner's help)**

Copy `target/release/takes-app.exe` and the `dev-data` folder to one editor's laptop, run `takes-app.exe --bench --db dev-data\takes-dev.db --media dev-data\store` there, and copy the report back into `bench/results/`.

- [ ] **Step 7: Write `docs/phase1-results.md`**

For each machine: its `machine` block, every budget with the measured number and pass or fail, the transport picked and why, and anything changed in step 3.

- [ ] **Step 8: Commit**

```bash
git add docs/phase1-results.md bench/results app crates tools
git commit -m "docs: phase 1 speed proof results and the chosen media transport"
```
