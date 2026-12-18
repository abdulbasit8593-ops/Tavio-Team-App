# Phase 2: Editor Screens on Local Data Implementation Plan

**Goal:** The approved mockup (`design/mockup.html`) becomes the real app for one editor: projects page, composer drawn from a model manifest, history with Filter and View in two layouts, and the full-height preview with Reuse and Download, all on the local SQLite database and media store.

**Architecture:** The Rust side grows a `Core` object in `takes-app-core` that owns a database pool (one writer, two read-only connections) and the media store; every Tauri command is an `async fn` that runs one `Core` method on a blocking thread. Generate validates the request against the model manifest (data in `takes-core`), writes a queued generation, its references and an outbox row; a development-only simulator moves queued rows to done or failed. The front end keeps one binary tile index per open project and merges changed records into it by video id (in place when the layout does not change), so progress never reloads the wall. Screens are React components that reuse the mockup's class names over a ported copy of its CSS.

**Tech Stack:** Tauri 2.12, Rust 1.96 (rusqlite 0.42 bundled, blake3, image 0.25, chrono, getrandom), `tauri-plugin-dialog` 2.8.4; React 19, TypeScript 6, Vite 8, Zustand 5.1, `@base-ui/react` 1.9.0, `@tauri-apps/plugin-dialog` 2.8.4, Vitest 5 with Testing Library and `@testing-library/user-event` 14.6.9.

**Spec:** `docs/2026-11-11-takes-design.md` (section 0 owner's decisions, 5 manifest, 6 composer rules, 7 screens, 7a look, 8 data). Visual and behavioural reference: `design/mockup.html` (read its CSS and its script before any UI task). Where the mockup and section 7 differ, section 7 rules. Phase 1: `docs/plans/2026-11-11-phase1-foundation-speed-proofs.md`, `docs/phase1-results.md`.

## Global Constraints

From the spec, verbatim:
- "An editor sees only their own work." No "manager switch, no cost, no provider choice, no ratings and no pick / reject / redo" anywhere in the UI. One press of Generate "makes one video"; Quality is "480p or 720p" only.
- "The composer is drawn from the manifest." Anti-goal: "adding a model means rewriting screens".
- "Rules the composer enforces: frames and references cannot be mixed; frames and edit lock the ratio to adaptive; the app always sends sound explicitly".
- Limits: prompt "up to 20,480 chars"; "Reference images up to 30", "Reference videos up to 10, 30 s total", "Reference audio up to 10, 30 s total"; "Source video (edit) one 4–30 s clip"; "End frame 1 image, needs a start frame"; Duration "4–30 s, or Auto"; Aspect ratio "Auto, 9:16, 16:9, 1:1, 3:4, 4:3, 21:9".
- "References are mentioned in the prompt as `@Image1`, `@Video1`, `@Audio1` in array order".
- "Generate (Ctrl+Enter): one press makes one video. It never locks".
- "Card size: a slider from 2 to 7 columns (in List it sets the row height)". Filter: "search prompts (ours), Date (All time, Today, Last 7 days, Last 30 days), Hide failed, Downloaded."
- Preview: "Two icon buttons sit on the video and nothing else: Reuse ... and Download." The panel "never squeezes the history below 380 px, and can be dragged".
- "Keyboard: arrows move, Space plays, Ctrl+Enter generates, Esc closes menus." "Nothing is deleted."
- Speed rules of section 4 stay hard: "Grid tiles are a small poster `<img>` only. Never a `<video>` in a tile."; at most four `<video>` elements in the document.
- Look (7a): the tokens in `app/src/styles/tokens.css`; "One font family everywhere (Inter ... weights 400–700): 12 px labels, 14 px text, values and menu rows, 16 px / 600 on Generate. No monospace, no all-caps labels."; "Radii: 20 px panels, 12 px cards, 8 px controls, 4 px video tiles. Motion only as feedback, under 200 ms."; composer 320 px wide, 8 px between panels.

Project rules:
- Windows first. The repository path may contain a space (e.g. `D:\My Work\Takes`): quote it in every command.
- `app/src-tauri` stays thin and has no tests (its test binary cannot start on Windows). Testable Rust lives in `crates/*`. Rust tests run as `cargo test --workspace --exclude takes-app`; front-end tests as `npm test` in `app/`; Node tool tests as `node --test <folder>/*.test.mjs`.
- `takes-core` does no IO and has no Tauri types.
- The app makes no network request. Nothing secret is committed. Commits are local, never pushed.
- "Takes" appears only in `app/src-tauri/tauri.conf.json` and `app/src/lib/appName.ts` (plus the Downloads folder name, read from `APP_NAME` / `AppInfo.name`).
- Phase 1's six budgets (B1 to B6 in `app/src/bench/budgets.ts`) must still pass at the end, unchanged.

Decisions this plan makes where the spec leaves the choice:
1. **Primitives:** `@base-ui/react` 1.9.0 (exact) supplies Popover, Menu, Dialog, Slider, Switch and Tooltip; the spec's "shadcn/ui (Base UI)" generator is not used. Styling is the mockup's own CSS, ported to `app/src/styles/app.css` with its class names and element ids kept (`.pcard`, `.tile`, `.row`, `.cell`, `.pop`, `.opt`, `.tog`, `#genBtn`, `#prompt`, `#filterBtn`, `#viewBtn`, `#reuseBtn`, `#dlBtn`, `#projSwitch`, `#pNew`, `#pSearch`, `#pSort`). Icons are the mockup's own SVG paths (no icon package). Not added: TanStack Query, TanStack Virtual, TanStack Table, react-resizable-panels, dnd-kit, cmdk.
2. **UI state:** Zustand stores. View choices (layout, columns, split by date, preview width) and the composer draft live in the web view's `localStorage` under `takes.view` and `takes.draft`; filters are not kept.
3. **Statuses in this phase:** queued 0, running 1, done 2, failed 3. Any other status byte is drawn as queued and any other resolution byte has an empty label; neither may fail a query or the parser.
4. **Tile index:** format version stays 1. Byte 19 of a record (always 0 until now) becomes the failure reason: 0 none, 1 refused, 2 timed out, 3 other. Changes reach the wall as a small index blob of the changed records (`tiles_for`), merged by id.
5. **Manifest:** JSON in `crates/core/manifests/`, embedded at build time. It holds no prices and no provider names (those stay on the server, phase 3). Options that need a provider feature carry `needs`; in phase 2 the supported features come from the start-up setting `--caps` (default: `return_last_frame,web_search`; `--caps none` hides More). Phase 3 replaces this with the server's routing.
6. **Two rule checkers, one fixture:** `normalize` exists in Rust (the authority, run by `generate`) and in TypeScript (instant feedback). Both run `fixtures/composer_cases_v1.json`.
7. **References:** the original file is copied into the media store as `ref/<2 hex>/<32 hex>.<ext>`; images get a WebP thumbnail made in Rust (long side 384 px) stored as a `poster`; videos and audio are probed in the web view with an element that is never attached to the document (length, size, one frame as thumbnail). A length that cannot be read counts as 0 and is accepted; the server re-checks in phase 3. Allowed types: png, jpg, jpeg, webp; mp4, mov, webm; mp3, wav, m4a. Largest file: 200 MB.
8. **Removing a reference** renumbers the later `@` mentions of the same kind in the prompt so each still names the same file. A mention with no reference is shown in the danger colour and stops Generate.
9. **Project names:** trimmed, 1 to 60 characters, unique among the editor's projects without regard to case.
10. **Download** copies the local proxy MP4 (the original arrives with the server in phase 3) to `<Downloads>\Takes\<project name made safe>\<YYYY-MM-DD>_<HHMM>_<id>.mp4` (local time), overwriting the same name, and sets the downloaded flag. There is no folder chooser in the UI; `--downloads <folder>` changes the base folder.
11. **Simulator:** `--simulate` (or `TAKES_SIMULATE=1`), off by default. It moves only rows created by this app's Generate (they have a `client_key`); seeded rows are never touched. `#fail` in a prompt makes it fail as refused, `#timeout` as timed out.
12. **Preview:** a selected finished video plays at once, looped, with its sound. The Drive line of the record reads "Not in Drive yet" (archive is phase 4).
13. **Left out on purpose:** the mockup's avatar and "Mockup with example data" note; the narrow-window overlay (the window's minimum width is 1100 px, so the 1040 px layout cannot occur).
14. **Budget B7 (new):** 50 running tiles get new progress 10 times a second for 6 s: frame time p95 at most 20 ms, at most 1 % of frames over 50 ms, no tile element is remounted and the scroll position does not move.

Copy (exact; Rust and TypeScript use the same sentences):

| Code | Sentence |
|---|---|
| `bad_mode` | This model cannot make that kind of video. |
| `prompt_empty` | Write a prompt first. |
| `prompt_too_long` | The prompt is too long. The limit is 20,480 characters. |
| `mixed_inputs` | Frames and references cannot be used together. |
| `source_missing` | Add the video you want to edit. |
| `start_missing` | Add a start frame. |
| `end_without_start` | Add a start frame before the end frame. |
| `too_many` | That is the limit: 30 images per video. (`10 videos`, `10 audio clips`, `1 start frame` ... from the input's `max` and label) |
| `refs_too_long` | Reference videos can be 30 seconds in total. / Reference audio can be 30 seconds in total. |
| `source_length` | The source video must be 4 to 30 seconds long. |
| `bad_mention` | The prompt mentions @Image3, but there is no such reference. (the first such mention) |
| `bad_value` | Duration has a value this model does not accept. (the parameter's label) |

IPC surface (JS argument names; Tauri maps them to snake_case). Every command is `async` and returns `Result<_, String>`:

| Command | Arguments | Returns | Task |
|---|---|---|---|
| `app_info` | | `AppInfo` (gains `simulate: boolean`) | 2 |
| `list_projects` | `archived` | `ProjectCard[]` | 2 |
| `tile_index` / `tiles_for` | `projectId, filter` / `projectId, filter, ids` | `ArrayBuffer` | 2 |
| `rows` | `ids` | `Row[]` (gains `model`, `download_path`, `refs`) | 2, 4 |
| `ref_add_paths` | `paths` | `RefResult[]` | 6 |
| `ref_add_bytes` | raw body, header `x-name` | `RefFile` | 6 |
| `ref_set_probe` | `id, width, height, durationMs, thumb` | `RefFile` | 6 |
| `ref_files` | `ids` | `RefFile[]` | 6 |
| `models` | | `ModelView[]` | 7 |
| `generate` | `req` | `Generated` | 7 |
| `download` | `id` | `string` (the saved path) | 7 |
| `running_count` | | `number` | 7 |
| `project_create` / `project_rename` / `project_set_archived` / `project_open` | `name` / `id, name` / `id, archived` / `id` | `ProjectCard` / nothing | 7 |
| `bench_tick` | `projectId, step` | `number[]` (bench mode only) | 19 |

Event `gens-changed`, payload `{ project_id: number, ids: number[] }` (Task 8).

## Review Focus

1. **A reference is removed while the prompt mentions later ones.** `@Image2` must go on naming the same file (it becomes `@Image1`); a mention left without a file is marked and stops Generate with the `bad_mention` sentence. Tests in Tasks 5 and 15.
2. **A file that is not what it claims.** A text file named `.jpg`, a 0-byte file, a `.gif`, a dropped folder, a file over 200 MB, a video the web view cannot decode: each is refused with one plain sentence or accepted with unknown length, the other files of the same drop still go in, and no broken tile appears. Tests in Tasks 6 and 17.
3. **Project names that break later steps.** Empty or only spaces, 61 characters, "Clinic story" against "clinic STORY", and names Windows cannot use as a folder (`a/b:c`, `CON`, a trailing dot) when Download builds its path. Tests in Tasks 4 and 7.
4. **Generate pressed 30 times in two seconds, or while a filter would hide the new video.** Exactly one row and one outbox entry per press, newest first, the filter is cleared so the new tile is seen, the selection and the scroll position of the history survive every merge. Tests in Tasks 7, 12 and 16.
5. **A video changes while it is on screen.** It finishes while selected (the preview switches to the player), it fails while "Hide failed" is on (the tile leaves and the selection moves to its neighbour), a poster file is missing (the placeholder stays and a later poster still shows), an old row's settings JSON lacks fields when Reuse reads it. Tests in Tasks 3, 12 and 18.

## File Map

```
crates/core/src/                 tile.rs (raw status bytes, reason byte), types.rs (RefKind, REF_EXTS), manifest.rs (new)
crates/core/manifests/           seedance-2.5.json (new)
crates/client-db/src/            pool.rs, refs.rs, requests.rs (new); schema.rs, tiles.rs, rows.rs, projects.rs, write.rs
crates/client-db/migrations/     0002_phase2.sql (new)
crates/media/src/                store.rs (references), respond.rs (ref paths, CORS header)
crates/app-core/src/             core.rs, intake.rs, generate.rs, download.rs, sim.rs (new); config.rs
crates/devtools/src/lib.rs       seed with real settings, references and the "Progress proof" project
fixtures/composer_cases_v1.json  shared by the Rust and TypeScript rule tests (new)
app/src-tauri/src/lib.rs         async commands, dialog plugin, simulator thread
app/src/lib/                     ipc.ts, events.ts, tileIndex.ts, mediaUrl.ts, format.ts, prefs.ts, manifest.ts, mentions.ts, record.ts, rowCache.ts
app/src/state/                   nav.ts, ui.ts, view.ts, history.ts, composer.ts
app/src/ui/                      Icon.tsx, Pop.tsx, Toast.tsx
app/src/styles/                  tokens.css, app.css
app/src/shell/Shell.tsx          brand bar and page switch (ProofShell.tsx is deleted in Task 12)
app/src/projects/                ProjectsPage.tsx, ProjectCardView.tsx, NamePop.tsx
app/src/project/                 ProjectPage.tsx, TopBar.tsx, Splitter.tsx, fitPreview.ts
app/src/history/                 HistoryPanel.tsx, FilterMenu.tsx, ViewMenu.tsx, ListView.tsx, listLayout.ts
app/src/wall/                    Wall.tsx, Tile.tsx, useWall.ts
app/src/composer/                Composer.tsx, ParamCells.tsx, PromptBox.tsx, RefsCard.tsx, Slots.tsx, intake.ts, probe.ts, useGenerate.ts
app/src/preview/                 PreviewPanel.tsx, Stage.tsx, RecordView.tsx
app/src/bench/                   budgets.ts, scenarios.ts, Bench.tsx (B7)
tools/walk/                      walk.mjs, lib.mjs, shot.ps1 (walk-through and window screenshots)
docs/phase2-results.md, docs/screens/phase2/
```

---

### Task 1: Database pool, tile bytes that cannot fail, tiles by id

**Files:**
- Create: `crates/client-db/src/pool.rs`, `crates/client-db/tests/pool.rs`
- Modify: `crates/core/src/tile.rs`, `crates/core/tests/golden.rs`, `crates/client-db/src/schema.rs`, `crates/client-db/src/tiles.rs`, `crates/client-db/src/lib.rs`, `crates/client-db/tests/tiles.rs`

**Interfaces:**
- Produces:

```rust
// takes-core tile.rs: status and resolution are the stored bytes; reason is byte 19 of the record
pub const REASON_NONE: u8 = 0; pub const REASON_REFUSED: u8 = 1; pub const REASON_TIMED_OUT: u8 = 2; pub const REASON_OTHER: u8 = 3;
pub struct TileRecord { pub id: u32, pub created_at: u32, pub aspect: f32, pub duration_ds: u16, pub status: u8, pub flags: u8,
    pub resolution: u8, pub progress: u8, pub reason: u8, pub poster: Hash128, pub thumbhash: Vec<u8> }
// takes-client-db
impl Db { pub fn open_read_only(path: &Path) -> Result<Db, DbError>;        // SQLITE_OPEN_READ_ONLY, no migration
          pub fn tiles_for(&self, project_id: i64, f: &Filter, ids: &[i64]) -> Result<Vec<u8>, DbError>; }  // the asked ids that are in the project and pass the filter, newest first
pub struct DbPool;   // one writer, `readers` read-only connections, each behind its own Mutex
impl DbPool { pub fn open(path: &Path, readers: usize) -> Result<DbPool, DbError>;
              pub fn read<T>(&self, f: impl FnOnce(&Db) -> Result<T, DbError>) -> Result<T, DbError>;       // first free reader, else waits for reader 0
              pub fn write<T>(&self, f: impl FnOnce(&mut Db) -> Result<T, DbError>) -> Result<T, DbError>; }
```

- Reason byte from the row: not failed 0; failed with `error_code` `content_policy` 1, `timeout` 2, anything else 3.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/core/src/tile.rs (unit tests); change `sample()` to `status: Status::Done as u8, resolution: Resolution::P720 as u8, reason: 0`
#[test]
fn unknown_bytes_and_the_reason_survive() {
    let mut r = sample();
    (r.status, r.resolution, r.reason) = (9, 7, REASON_TIMED_OUT);
    let b = encode_tiles(&[r.clone()]);
    assert_eq!((b[16 + 14], b[16 + 16], b[16 + 19]), (9, 7, 2));
    assert_eq!(decode_tiles(&b).unwrap(), vec![r]);
}
```

```rust
// crates/client-db/tests/pool.rs
#[test]
fn readers_see_writes_and_cannot_write() {
    let dir = tempfile::tempdir().unwrap();
    let pool = DbPool::open(&dir.path().join("t.db"), 2).unwrap();
    pool.write(|db| db.insert_project(&common::project("A"))).unwrap();
    assert_eq!(pool.read(|db| db.list_projects(false)).unwrap().len(), 1);
    assert!(pool.read(|db| db.insert_project(&common::project("B"))).is_err());
}
#[test]
fn a_read_does_not_wait_for_the_writer() {
    // a thread holds pool.write for 300 ms (sleep inside the closure); meanwhile pool.read(list_projects) returns in under 100 ms
}
```

```rust
// crates/client-db/tests/tiles.rs (add; update the existing asserts to `Status::Done as u8`)
#[test]
fn unknown_state_or_resolution_does_not_empty_the_wall() {
    let (db, pid) = five();
    db.conn().execute("UPDATE generations SET state = 9, resolution = 7 WHERE id = 1", []).unwrap();
    let t = decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap();
    assert_eq!(t.len(), 5);
    let r = t.iter().find(|r| r.id == 1).unwrap();
    assert_eq!((r.status, r.resolution), (9, 7));
}
#[test]
fn failed_rows_carry_a_reason() {
    // error_code content_policy -> 1, timeout -> 2, "x" -> 3, NULL on a failed row -> 3, a done row -> 0
}
#[test]
fn tiles_for_gives_only_asked_ids_that_pass_the_filter() {
    // ids [1, 3, 999] -> records 3 and 1 (newest first); with hide_failed and 3 failed -> only 1; an id of another project -> absent
}
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-core -p takes-client-db` — FAIL: no field `reason`, no `DbPool`, no `tiles_for`.

- [ ] **Step 3: Implement.** `decode_tiles` accepts every status and resolution byte. `tile_of` reads `error_code` and passes the state and resolution through as `u8` (values outside 0..=255 become 255). `tile_index` and `tiles_for` share one query builder; `tiles_for` adds `AND id IN (...)` with bound values and returns an empty index for an empty `ids`. `golden.rs` keeps the fixture bytes unchanged (reason 0).

- [ ] **Step 4: Run and see them pass.** `cargo test -p takes-core -p takes-client-db` — PASS, including `matches_golden_fixture` and `index_of_50_000_under_150_ms`.

- [ ] **Step 5: Commit.** `git add crates && git commit -m "feat(db): read-only pool, tile bytes that cannot fail, tiles by id"`

---

### Task 2: `Core` and async commands

**Files:**
- Create: `crates/app-core/src/core.rs`, `crates/app-core/tests/core.rs`
- Modify: `crates/app-core/src/config.rs`, `crates/app-core/src/lib.rs`, `crates/app-core/Cargo.toml` (add `takes-client-db`, `takes-core`), `app/src-tauri/src/lib.rs`, `app/src/lib/ipc.ts`

**Interfaces:**
- Consumes: `DbPool`, `Db::tiles_for` (Task 1).
- Produces:

```rust
// config.rs: new fields and flags. --simulate | TAKES_SIMULATE=1; --downloads <folder> | TAKES_DOWNLOADS; --caps <a,b|none> | TAKES_CAPS
pub struct Config { pub db: PathBuf, pub media: PathBuf, pub bench: bool, pub simulate: bool, pub downloads: Option<PathBuf>, pub caps: Option<Vec<String>> }
// core.rs
pub const READERS: usize = 2;
pub struct Core { pub db: DbPool, pub store: Arc<Store>, pub config: Config, pub downloads: PathBuf }
impl Core {
    pub fn open(config: Config, default_downloads: PathBuf) -> Result<Core, String>;   // creates the folders; `downloads` = config.downloads or the default
    pub fn list_projects(&self, archived: bool) -> Result<Vec<ProjectCard>, String>;   // every read below goes through db.read
    pub fn tile_index(&self, project_id: i64, filter: &Filter) -> Result<Vec<u8>, String>;
    pub fn tiles_for(&self, project_id: i64, filter: &Filter, ids: &[i64]) -> Result<Vec<u8>, String>;
    pub fn rows(&self, ids: &[i64]) -> Result<Vec<Row>, String>;
}
```

```rust
// app/src-tauri/src/lib.rs
pub struct AppState { core: Arc<Core>, loopback: Loopback }
async fn blocking<T: Send + 'static>(state: &tauri::State<'_, AppState>, f: impl FnOnce(&Core) -> Result<T, String> + Send + 'static) -> Result<T, String>;
// clones the Arc and awaits tauri::async_runtime::spawn_blocking; every command is `async fn` and calls it
```

```ts
// ipc.ts
export function tilesFor(projectId: number, filter: Filter, ids: number[]): Promise<ArrayBuffer>;
export interface AppInfo { /* as before */ simulate: boolean }
```

- [ ] **Step 1: Write the failing tests**

```rust
// crates/app-core/tests/core.rs
#[test]
fn opens_and_reads_while_a_write_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let core = Arc::new(Core::open(config_in(dir.path()), dir.path().join("dl")).unwrap());   // config_in: db = <dir>/a/takes.db, media = <dir>/m
    assert!(dir.path().join("a").is_dir() && dir.path().join("m").is_dir());
    // thread: core.db.write(|_| { sleep(300 ms); Ok(()) }); main thread after 50 ms: core.list_projects(false) returns Ok in under 100 ms
    assert_eq!(core.downloads, dir.path().join("dl"));
}
// config.rs unit test
// parse_config(["app.exe","--simulate","--downloads","D:/d","--caps","web_search"]) -> simulate true, downloads Some("D:/d"), caps Some(["web_search"])
// "--caps none" -> Some([]); no flag and no variable -> simulate false, downloads None, caps None; TAKES_SIMULATE=1 -> true
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-app-core` — FAIL: no `Core`.

- [ ] **Step 3: Implement.** In `lib.rs` of the app: `setup` builds `Core::open(config, app.path().download_dir()?)`; the `media` scheme handler uses `state.core.store`; `app_info`, `list_projects`, `tile_index`, `tiles_for`, `rows`, `bench_report`, `exit_app` become `async fn` on `blocking` (`tile_index` and `tiles_for` still answer with `tauri::ipc::Response`). The bench-only guard stays.

- [ ] **Step 4: Verify.** `cargo test --workspace --exclude takes-app` — PASS. `cargo check -p takes-app` — no errors. `npm test` in `app/` — PASS.

- [ ] **Step 5: Commit.** `git commit -m "feat(app): Core object and async commands on a read connection"`

---

### Task 3: The wall follows videos by id

**Files:**
- Modify: `app/src/lib/tileIndex.ts`, `app/src/test/fakeIndex.ts`, `app/src/wall/useWall.ts`, `app/src/wall/Wall.tsx`, `app/src/wall/Tile.tsx`, `app/src/shell/ProofShell.tsx`, `app/src/bench/Bench.tsx`, `app/src/bench/scenarios.ts`
- Test: `app/src/lib/tileIndex.test.ts`, `app/src/wall/useWall.test.ts`, `app/src/wall/Tile.test.tsx`

**Interfaces:**
- Produces:

```ts
// tileIndex.ts
export interface TileIndex { /* as before, plus: */ reason: Uint8Array; bytes: Uint8Array /* the whole blob; records are patched in it */ }
export type StatusKind = 'queued' | 'running' | 'done' | 'failed';
export function statusKind(b: number): StatusKind;        // 1 running, 2 done, 3 failed, every other byte queued
export function resolutionLabel(b: number): string;        // 0 '480p', 1 '720p', 2 '1080p', else ''
export function positionOf(index: TileIndex, id: number): number;   // -1 when absent; the id map is built once per index object
export interface Merge { index: TileIndex; changed: number[]; structural: boolean }
/** `patch` is a tile index of the records that came back for `ids`. A record whose id is present and whose aspect is
 *  unchanged is overwritten in place (same index object). Otherwise (new id, removed id = asked but not in the patch,
 *  or a changed aspect) a new index is built, newest first (createdAt desc, id desc), and `structural` is true. */
export function mergeTiles(index: TileIndex, ids: number[], patch: ArrayBuffer): Merge;
// test/fakeIndex.ts
export interface FakeRecord { id: number; createdAt: number; aspect?: number; durationDs?: number; status?: number; flags?: number; resolution?: number; progress?: number; reason?: number; posterHex?: string; thumb?: number[] }
export function encodeTiles(records: FakeRecord[]): ArrayBuffer;   // same bytes as the Rust encoder; fakeIndex() is rebuilt on it
// useWall.ts
/** Scroll position in `after` that keeps the video at the top of `before` where it was, found by id. 0 stays 0.
 *  When that video is gone, the next older video that still exists anchors. */
export function keepAnchor(before: WallModel, after: WallModel, scrollTop: number): number;
// Wall.tsx
export interface WallProps { info: AppInfo; index: TileIndex; rev: number; listKey: string; cols: number; split: boolean;
  selectedId: number | null; onSelect(id: number): void; transport?: Transport; bust?: boolean | number; pointerHover?: boolean }
export interface WallHandle { /* as before, plus: */ positionOf(id: number): number }
// Tile.tsx: props gain `id: number` (written to data-id; data-i stays)
```

- Wall rules: tiles are keyed by video id. A new `index` object with the same `listKey` keeps the anchor (`keepAnchor`); a new `listKey` starts at the top. `rev` only forces a re-render. A poster that fails to load is hidden for that URL only: it is tried again when `poster`, `status` or `flags` change and when the tile is mounted again.

- [ ] **Step 1: Write the failing tests**

```ts
// tileIndex.test.ts
const rec = (id: number, createdAt: number, more: Partial<FakeRecord> = {}): FakeRecord => ({ id, createdAt, ...more });
const base = () => parseTileIndex(encodeTiles([rec(3, 300, { status: 1, progress: 10 }), rec(2, 200), rec(1, 100)]));
test('progress is patched in place', () => {
  const ix = base();
  const m = mergeTiles(ix, [3], encodeTiles([rec(3, 300, { status: 1, progress: 55 })]));
  expect(m.index).toBe(ix); expect(m.structural).toBe(false); expect(m.changed).toEqual([0]); expect(ix.progress[0]).toBe(55);
});
test('a finished video with the same shape is patched in place, poster included', () => {
  const ix = base();
  const m = mergeTiles(ix, [3], encodeTiles([rec(3, 300, { status: 2, progress: 100, flags: 4, posterHex: 'ab'.repeat(16) })]));
  expect(m.index).toBe(ix); expect(ix.posterHex(0)).toBe('ab'.repeat(16)); expect(statusKind(ix.status[0])).toBe('done');
});
test('a new shape, a new id and a removed id are structural', () => {
  const ix = base();
  expect(mergeTiles(ix, [3], encodeTiles([rec(3, 300, { aspect: 1.7778 })])).structural).toBe(true);
  const added = mergeTiles(ix, [4], encodeTiles([rec(4, 250)]));
  expect(Array.from(added.index.id)).toEqual([3, 4, 2, 1]); expect(added.index).not.toBe(ix);
  expect(Array.from(mergeTiles(ix, [2], encodeTiles([])).index.id)).toEqual([3, 1]);
});
test('equal times order by id, newest id first', () => {
  expect(Array.from(mergeTiles(base(), [9], encodeTiles([rec(9, 200)])).index.id)).toEqual([3, 9, 2, 1]);
});
test('unknown bytes parse', () => {
  const ix = parseTileIndex(encodeTiles([rec(1, 1, { status: 9, resolution: 7, reason: 2 })]));
  expect(statusKind(ix.status[0])).toBe('queued'); expect(resolutionLabel(ix.resolution[0])).toBe(''); expect(ix.reason[0]).toBe(2);
});
```

```ts
// useWall.test.ts
test('the top video stays put when one is inserted above it', () => {
  const before = buildWall(index2000, 916, 5, false, 0);
  const a = anchorAt(before.layout, 5000);
  const topId = before.index.id[a.index];
  const merged = mergeTiles(before.index, [9999], encodeTiles([{ id: 9999, createdAt: before.index.createdAt[0] + 60 }])).index;
  const after = buildWall(merged, 916, 5, false, 0);
  expect(keepAnchor(before, after, 5000)).toBeCloseTo(after.layout.y[positionOf(merged, topId)] + a.offset, 0);
  expect(keepAnchor(before, after, 0)).toBe(0);
});
test('when the top video is gone the next older one anchors', () => { /* remove topId, expect the y of the item that followed it */ });
```

```tsx
// Tile.test.tsx
test('a failed poster is hidden for that address only', () => {
  const p = { i: 0, id: 7, x: 0, y: 0, w: 100, h: 178, thumb: 'data:image/png;base64,AA==', status: 2, progress: 100, selected: false, onClick() {} };
  const { container, rerender } = render(<Tile {...p} poster="http://m/poster/a.webp" />);
  fireEvent.error(container.querySelector('img')!);
  expect(container.querySelector('img')).toBeNull();
  expect((container.querySelector('.tile') as HTMLElement).style.backgroundImage).toContain('data:image/png');
  rerender(<Tile {...p} poster="http://m/poster/b.webp" />);
  expect(container.querySelector('img')).not.toBeNull();
  expect((container.querySelector('.tile') as HTMLElement).dataset.id).toBe('7');
});
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/lib/tileIndex.test.ts src/wall` in `app/` — FAIL: `mergeTiles` is not exported.

- [ ] **Step 3: Implement.** `parseTileIndex` keeps `bytes` and fills `reason` from byte 19. A structural merge splices the 64-byte records into a new buffer and parses it. In `Wall.tsx` replace `keepTop` by `keepAnchor` under the `listKey` rule; `ProofShell` and `Bench` pass `rev={0}`, a fixed `listKey`, and select by id (`ProofShell` keeps the selected id in state and maps arrow keys through `positionOf`). `scenarios.ts` keeps finding tiles by `data-i`.

- [ ] **Step 4: Run and see them pass.** `npm test` in `app/` — PASS (all files). `npm run build` in `app/` — no type errors.

- [ ] **Step 5: Commit.** `git commit -m "feat(wall): merge by video id, kept scroll anchor, posters retried"`

---

### Task 4: Schema for projects, references and the outbox

**Files:**
- Create: `crates/client-db/migrations/0002_phase2.sql`, `crates/client-db/src/refs.rs`, `crates/client-db/src/requests.rs`, `crates/client-db/tests/projects.rs`, `crates/client-db/tests/requests.rs`
- Modify: `crates/core/src/types.rs`, `crates/client-db/src/schema.rs`, `projects.rs`, `rows.rs`, `write.rs`, `lib.rs`, `crates/client-db/tests/common/mod.rs`, `tests/schema.rs`, `crates/devtools/src/lib.rs` (new fields only), `app/src/lib/ipc.ts`

**Interfaces:**
- Produces:

```sql
-- 0002_phase2.sql
ALTER TABLE generations ADD COLUMN model TEXT NOT NULL DEFAULT 'seedance-2.5';
ALTER TABLE generations ADD COLUMN client_key TEXT;
ALTER TABLE generations ADD COLUMN download_path TEXT;
CREATE UNIQUE INDEX generations_client_key ON generations(client_key) WHERE client_key IS NOT NULL;
CREATE INDEX generations_active ON generations(project_id) WHERE state < 2;
CREATE TABLE ref_files(id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, kind TEXT NOT NULL, ext TEXT NOT NULL, name TEXT NOT NULL,
  bytes INTEGER NOT NULL, width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
  thumb_hash BLOB, created_at INTEGER NOT NULL);
CREATE TABLE generation_refs(generation_id INTEGER NOT NULL REFERENCES generations(id), role TEXT NOT NULL, ord INTEGER NOT NULL,
  ref_id INTEGER NOT NULL REFERENCES ref_files(id), PRIMARY KEY(generation_id, role, ord)) WITHOUT ROWID;
CREATE TABLE outbox(id INTEGER PRIMARY KEY, generation_id INTEGER NOT NULL UNIQUE REFERENCES generations(id), created_at INTEGER NOT NULL, sent_at INTEGER);
```

```rust
// takes-core types.rs
#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum RefKind { Image, Video, Audio }      // as_str(): "image" | "video" | "audio"
/// Lower-case extension -> kind and content type: png, jpg, jpeg, webp (image/png, image/jpeg, image/jpeg, image/webp);
/// mp4, mov, webm (video/mp4, video/quicktime, video/webm); mp3, wav, m4a (audio/mpeg, audio/wav, audio/mp4). Anything else None.
pub fn ref_ext(ext: &str) -> Option<(RefKind, &'static str)>;
// takes-client-db
pub enum DbError { Sql(rusqlite::Error), Other(String), Invalid(&'static str) }   // Invalid carries a sentence for the editor
pub fn clean_name(raw: &str) -> Result<String, DbError>;   // trimmed; "" -> Invalid("Give the project a name."); over 60 chars -> Invalid("A project name can have up to 60 characters.")
impl Db {
    pub fn create_project(&self, name: &str, now: i64) -> Result<i64, DbError>;       // a name already used (any case, archived or not) -> Invalid("You already have a project with that name.")
    pub fn rename_project(&self, id: i64, name: &str) -> Result<(), DbError>;          // same rules; its own name in another case is allowed
    pub fn set_project_archived(&self, id: i64, archived: bool) -> Result<(), DbError>;
    pub fn touch_project(&self, id: i64, now: i64) -> Result<(), DbError>;             // opened_at = now
    pub fn project_card(&self, id: i64) -> Result<Option<ProjectCard>, DbError>;
    pub fn upsert_ref_file(&self, f: &NewRefFile) -> Result<i64, DbError>;             // the existing id when the hash is known
    pub fn set_ref_probe(&self, id: i64, width: u32, height: u32, duration_ms: u32, thumb: Option<Hash128>) -> Result<(), DbError>;
    pub fn ref_files(&self, ids: &[i64]) -> Result<Vec<RefFile>, DbError>;             // in the asked order, unknown ids skipped
    pub fn insert_request(&mut self, r: &NewRequest) -> Result<i64, DbError>;          // one transaction: generation (queued, progress 0), its refs, one outbox row, project opened_at = created_at
    pub fn outbox_pending(&self) -> Result<Vec<OutboxItem>, DbError>;                  // sent_at IS NULL, oldest first
    pub fn set_downloaded(&self, id: i64, path: &str) -> Result<(), DbError>;
    pub fn running_count(&self) -> Result<i64, DbError>;                               // states 0 and 1, all projects
    pub fn update_generation(&self, id: i64, p: &GenPatch) -> Result<(), DbError>;
}
pub struct NewRefFile { pub hash: Hash128, pub kind: RefKind, pub ext: String, pub name: String, pub bytes: u64, pub width: u32, pub height: u32, pub duration_ms: u32, pub thumb: Option<Hash128>, pub created_at: i64 }
#[derive(Clone, Debug, Serialize)] pub struct RefFile { pub id: i64, pub hash: String, pub kind: String, pub ext: String, pub name: String, pub bytes: i64, pub width: u32, pub height: u32, pub duration_ms: u32, pub thumb: Option<String> }
#[derive(Clone, Debug, Serialize)] pub struct RefUse { pub role: String, pub ord: u32, pub file: RefFile }
pub struct NewRequest { pub project_id: i64, pub created_at: i64, pub model: String, pub mode: String, pub prompt: String, pub params_json: String,
    pub width: u32, pub height: u32, pub duration_ms: u32, pub resolution: Resolution, pub has_audio: bool, pub client_key: String, pub refs: Vec<(String, i64)> /* (role, ref id), in order */ }
pub struct OutboxItem { pub id: i64, pub generation_id: i64, pub client_key: String, pub created_at: i64 }
pub struct Media { pub width: u32, pub height: u32, pub duration_ms: u32, pub has_audio: bool, pub poster: Option<Hash128>, pub preview: Option<Hash128>, pub proxy: Option<Hash128>, pub thumbhash: Option<Vec<u8>> }
#[derive(Default)] pub struct GenPatch { pub status: Option<Status>, pub progress: Option<u8>, pub error: Option<(String, String)>, pub media: Option<Media> }
// Row gains: pub model: String, pub download_path: Option<String>, pub refs: Vec<RefUse>   (order: source, start, end, image, video, audio; then ord)
// NewGeneration gains: pub model: String, pub refs: Vec<(String, i64)>
// ProjectCard.running now counts states 0 and 1
```

- Roles: `image`, `video`, `audio`, `start`, `end`, `source`. `ord` counts from 0 within a role.
- `ipc.ts`: `RefFile`, `RefUse`, and `Row` gain the same fields.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/projects.rs
#[test]
fn names_are_trimmed_limited_and_unique_without_case() {
    let db = Db::open_in_memory().unwrap();
    let id = db.create_project("  Clinic story ", 10).unwrap();
    assert_eq!(db.project_card(id).unwrap().unwrap().name, "Clinic story");
    for bad in ["", "   ", &"x".repeat(61), "clinic STORY"] {
        assert!(matches!(db.create_project(bad, 11), Err(DbError::Invalid(_))), "{bad:?}");
    }
    assert!(db.create_project(&"é".repeat(60), 12).is_ok());                 // 60 characters, 120 bytes
    db.rename_project(id, "CLINIC STORY").unwrap();                           // its own name in another case
    db.set_project_archived(id, true).unwrap();
    assert!(matches!(db.create_project("Clinic Story", 13), Err(DbError::Invalid(_))));   // archived names still count
    assert_eq!(db.list_projects(true).unwrap().len(), 1);
}
#[test]
fn queued_and_running_both_count_as_running() { /* one queued, one running, one done -> card.running == 2, db.running_count() == 2 */ }
```

```rust
// tests/requests.rs
#[test]
fn a_request_is_one_row_its_refs_and_one_outbox_entry() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let img = db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap();   // ref_file(n, kind, ext): hash [n; 16], name "f<n>.<ext>"
    let aud = db.upsert_ref_file(&ref_file(2, RefKind::Audio, "mp3")).unwrap();
    assert_eq!(db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap(), img);
    let id = db.insert_request(&request(pid, 500, "key-1", vec![("image".into(), img), ("image".into(), img), ("audio".into(), aud)])).unwrap();
    let row = &db.rows(&[id]).unwrap()[0];
    assert_eq!((row.status, row.progress, row.model.as_str()), (0, 0, "seedance-2.5"));
    assert_eq!(row.refs.iter().map(|r| (r.role.as_str(), r.ord)).collect::<Vec<_>>(), [("image", 0), ("image", 1), ("audio", 0)]);
    let out = db.outbox_pending().unwrap();
    assert_eq!((out.len(), out[0].generation_id, out[0].client_key.as_str()), (1, id, "key-1"));
    assert_eq!(db.project_card(pid).unwrap().unwrap().opened_at, 500);
    assert!(db.insert_request(&request(pid, 501, "key-1", vec![])).is_err());   // the same key twice
    assert_eq!(db.outbox_pending().unwrap().len(), 1);                          // and nothing half-written
}
#[test]
fn update_generation_sets_only_what_is_given() { /* progress alone; then status Done + media; then error; rows() shows each */ }
#[test]
fn set_downloaded_marks_the_tile() { /* FLAG_DOWNLOADED in tile_index, row.download_path == Some(path) */ }
```

```rust
// tests/schema.rs (add)
#[test]
fn a_phase_1_database_is_upgraded_in_place() {
    // create a file with 0001_init.sql applied by hand and user_version = 1, one project and one generation; Db::open it:
    // user_version == 2, the row is still there and rows() gives model "seedance-2.5", refs empty, download_path None
}
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-client-db` — FAIL: `create_project` not found.

- [ ] **Step 3: Implement.** Add the migration to `MIGRATIONS`. `Display` for `DbError::Invalid` prints the sentence alone. `rows` reads refs with one prepared statement per row. Give `common::generation` and the seed's `NewGeneration` the new fields (`model: "seedance-2.5"`, `refs: vec![]`).

- [ ] **Step 4: Run and see them pass.** `cargo test --workspace --exclude takes-app` — PASS.

- [ ] **Step 5: Commit.** `git commit -m "feat(db): project writes, reference files, requests and the outbox"`

---

### Task 5: The model manifest and its rules

**Files:**
- Create: `crates/core/manifests/seedance-2.5.json`, `crates/core/src/manifest.rs`, `crates/core/tests/manifest.rs`, `fixtures/composer_cases_v1.json`
- Modify: `crates/core/src/lib.rs`, `crates/core/Cargo.toml` (add `serde` with `derive`, `serde_json`)

**Interfaces:**
- Produces: the manifest file, exactly:

```json
{
  "id": "seedance-2.5", "name": "Seedance 2.5", "prompt_max_chars": 20480,
  "modes": [
    { "id": "text",   "tab": "create", "inputs": [],                          "required": [] },
    { "id": "refs",   "tab": "create", "inputs": ["image", "video", "audio"], "required": [] },
    { "id": "frames", "tab": "create", "inputs": ["start", "end"],            "required": ["start"] },
    { "id": "edit",   "tab": "edit",   "inputs": ["source", "image"],         "required": ["source"] }
  ],
  "inputs": [
    { "role": "image",  "kind": "image", "max": 30, "mention": "Image", "label": "Image",  "plural": "images" },
    { "role": "video",  "kind": "video", "max": 10, "max_total_ms": 30000, "mention": "Video", "label": "Video", "plural": "videos" },
    { "role": "audio",  "kind": "audio", "max": 10, "max_total_ms": 30000, "mention": "Audio", "label": "Audio", "plural": "audio clips" },
    { "role": "start",  "kind": "image", "max": 1, "label": "Start frame", "plural": "start frame", "hint": "First image of the video" },
    { "role": "end",    "kind": "image", "max": 1, "label": "End frame", "plural": "end frame", "hint": "Optional", "requires": "start" },
    { "role": "source", "kind": "video", "max": 1, "min_ms": 4000, "max_ms": 30000, "label": "Source video", "plural": "source video", "hint": "The video you want to change" }
  ],
  "params": [
    { "id": "duration", "label": "Duration", "kind": "int_or_auto", "min": 4, "max": 30, "default": 10, "presets": ["auto", 5, 8, 10, 15, 20, 30], "unit": "s", "place": "cell", "hint": "4 to 30 seconds. Auto lets the model choose." },
    { "id": "aspect_ratio", "label": "Aspect ratio", "kind": "enum", "options": ["auto", "9:16", "16:9", "1:1", "3:4", "4:3", "21:9"], "default": "9:16", "place": "cell",
      "lock": { "modes": ["frames", "edit"], "value": "auto", "hint": "Follows the frame or the source video" } },
    { "id": "resolution", "label": "Quality", "kind": "enum", "options": ["480p", "720p"], "default": "480p", "place": "cell" },
    { "id": "sound", "label": "Sound", "kind": "bool", "default": true, "place": "prompt" },
    { "id": "return_last_frame", "label": "Save the last frame", "kind": "bool", "default": false, "place": "more", "needs": "return_last_frame", "hint": "Keeps the final frame as an image, ready to start the next clip." },
    { "id": "web_search", "label": "Web search", "kind": "bool", "default": false, "place": "more", "needs": "web_search", "hint": "Lets the model look up real places and objects named in the prompt." }
  ]
}
```

```rust
// manifest.rs (all types Clone + Debug + Serialize + Deserialize; optional fields default to None / empty)
pub struct Manifest { pub id: String, pub name: String, pub prompt_max_chars: usize, pub modes: Vec<ModeDef>, pub inputs: Vec<InputDef>, pub params: Vec<ParamDef> }
pub struct ModeDef { pub id: String, pub tab: String, pub inputs: Vec<String>, pub required: Vec<String> }
pub struct InputDef { pub role: String, pub kind: String, pub max: u32, pub label: String, pub plural: String, pub mention: Option<String>, pub hint: Option<String>,
    pub requires: Option<String>, pub max_total_ms: Option<u32>, pub min_ms: Option<u32>, pub max_ms: Option<u32> }
pub struct ParamDef { pub id: String, pub label: String, pub kind: String, pub place: String, pub default: serde_json::Value, pub min: Option<i64>, pub max: Option<i64>,
    pub options: Vec<String>, pub presets: Vec<serde_json::Value>, pub unit: Option<String>, pub hint: Option<String>, pub needs: Option<String>, pub lock: Option<Lock> }
pub struct Lock { pub modes: Vec<String>, pub value: serde_json::Value, pub hint: String }
#[derive(Clone, Debug, Serialize)] pub struct ModelView { pub manifest: Manifest, pub caps: Vec<String> }
#[derive(Clone, Debug, Deserialize)] pub struct RefMeta { pub role: String, pub kind: String, pub duration_ms: u32 }
#[derive(Clone, Debug, Deserialize)] pub struct Request { pub mode: String, pub prompt: String, pub params: serde_json::Map<String, serde_json::Value>, pub refs: Vec<RefMeta> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub struct Normalized { pub mode: String, pub params: serde_json::Map<String, serde_json::Value> }
#[derive(Clone, Debug, PartialEq, Serialize)] pub struct Problem { pub code: String, pub message: String }
pub fn builtin_models() -> Vec<Manifest>;                 // parses the embedded file; panics only on a broken build
pub fn normalize(m: &Manifest, caps: &[String], req: &Request) -> Result<Normalized, Problem>;
```

- `normalize` returns the first problem, checked in this order: `bad_mode` (mode not in the manifest); `prompt_empty` (after trimming); `prompt_too_long` (characters, not bytes); `mixed_inputs` (a ref whose role is not among the mode's `inputs`, or whose `kind` differs from the input's); `source_missing` / `start_missing` (a `required` role absent); `end_without_start` (`requires`); `too_many`; `refs_too_long` (sum of known lengths over `max_total_ms`); `source_length` (a known length outside `min_ms`..`max_ms`; 0 = unknown passes); `bad_mention` (`@<mention word><n>` with n greater than the number of refs of that role, or n = 0; other `@words` are plain text); `bad_value` (not an integer in `min`..`max` or the string `auto`; not one of `options`; not a boolean).
- The result holds every parameter of the manifest: a missing one gets its `default`; a parameter locked in this mode gets the lock's `value` whatever was sent; a parameter whose `needs` is not in `caps` is left out (never an error). `sound` is therefore always present.

`fixtures/composer_cases_v1.json` (both languages run every case; `full` stands for `["return_last_frame","web_search"]`; write the file with these 16 cases in this shape):

```json
[
 {"name":"text defaults","caps":["return_last_frame","web_search"],"req":{"mode":"text","prompt":"A dog runs.","params":{},"refs":[]},
  "ok":{"mode":"text","params":{"duration":10,"aspect_ratio":"9:16","resolution":"480p","sound":true,"return_last_frame":false,"web_search":false}}},
 {"name":"no caps leaves More out","caps":[],"req":{"mode":"text","prompt":"x","params":{"web_search":true},"refs":[]},
  "ok":{"mode":"text","params":{"duration":10,"aspect_ratio":"9:16","resolution":"480p","sound":true}}},
 {"name":"frames lock the ratio","caps":[],"req":{"mode":"frames","prompt":"x","params":{"aspect_ratio":"16:9","resolution":"720p"},"refs":[{"role":"start","kind":"image","duration_ms":0}]},
  "ok":{"mode":"frames","params":{"duration":10,"aspect_ratio":"auto","resolution":"720p","sound":true}}},
 {"name":"edit locks the ratio, auto length, sound off","caps":[],"req":{"mode":"edit","prompt":"Swap the mug for @Image1.","params":{"duration":"auto","sound":false},"refs":[{"role":"source","kind":"video","duration_ms":8000},{"role":"image","kind":"image","duration_ms":0}]},
  "ok":{"mode":"edit","params":{"duration":"auto","aspect_ratio":"auto","resolution":"480p","sound":false}}},
 {"name":"unknown lengths pass","caps":[],"req":{"mode":"refs","prompt":"@Video3","params":{},"refs":[{"role":"video","kind":"video","duration_ms":0},{"role":"video","kind":"video","duration_ms":0},{"role":"video","kind":"video","duration_ms":0}]},
  "ok":{"mode":"refs","params":{"duration":10,"aspect_ratio":"9:16","resolution":"480p","sound":true}}}
]
```

and eleven problem cases, each `{"name", "caps": [], "req", "problem": "<code>"}`: mode `draft` → `bad_mode`; prompt `"   "` → `prompt_empty`; refs mode with a `start` ref → `mixed_inputs`; a `source` ref of kind `image` in edit → `mixed_inputs`; edit without a source → `source_missing`; frames with only an `end` ref → `start_missing`; two video refs of 20000 and 15000 ms → `refs_too_long`; a source of 3000 ms → `source_length`; prompt `"@Image3 waves"` with two images → `bad_mention`; `duration` 31 → `bad_value`; `resolution` `"1080p"` → `bad_value`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/core/tests/manifest.rs
#[test]
fn the_built_in_manifest_matches_the_spec() {
    let m = &builtin_models()[0];
    assert_eq!((m.id.as_str(), m.prompt_max_chars), ("seedance-2.5", 20480));
    let max = |role: &str| m.inputs.iter().find(|i| i.role == role).unwrap().max;
    assert_eq!((max("image"), max("video"), max("audio"), max("start"), max("end"), max("source")), (30, 10, 10, 1, 1, 1));
    let p = |id: &str| m.params.iter().find(|p| p.id == id).unwrap();
    assert_eq!(p("resolution").options, ["480p", "720p"]);
    assert_eq!(p("aspect_ratio").options, ["auto", "9:16", "16:9", "1:1", "3:4", "4:3", "21:9"]);
    assert_eq!((p("duration").min, p("duration").max), (Some(4), Some(30)));
}
#[test]
fn every_shared_case_holds() {
    // read ../../fixtures/composer_cases_v1.json (path from CARGO_MANIFEST_DIR); for each case: Ok(n) == case.ok, or Err(p).code == case.problem
    // and the file has 16 cases
}
#[test]
fn counts_and_sentences() {
    // 31 images -> too_many, "That is the limit: 30 images per video."; 11 audio -> "That is the limit: 10 audio clips per video."
    // "@Image3 waves" with 2 images -> message "The prompt mentions @Image3, but there is no such reference."
    // a prompt of 20,480 "é" passes; 20,481 -> prompt_too_long; "mail me @home" with no refs passes
}
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-core` — FAIL: no module `manifest`.
- [ ] **Step 3: Implement** `manifest.rs` (`include_str!` of the JSON) and write the fixture file.
- [ ] **Step 4: Run and see them pass.** `cargo test -p takes-core` — PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(core): model manifest as data and the composer rules"`

---

### Task 6: Reference files in the store

**Files:**
- Create: `crates/app-core/src/intake.rs`, `crates/app-core/tests/intake.rs`
- Modify: `crates/media/src/store.rs`, `crates/media/src/respond.rs`, `crates/media/tests/respond.rs`, `crates/app-core/Cargo.toml` (add `image` 0.25 with `png`, `jpeg`, `webp`), `crates/app-core/src/lib.rs`, `app/src-tauri/src/lib.rs`, `app/src/lib/ipc.ts`, `app/src/lib/mediaUrl.ts`

**Interfaces:**
- Consumes: `Core`, `Db::upsert_ref_file`, `set_ref_probe`, `ref_files`, `ref_ext`.
- Produces:

```rust
// store.rs
impl Store { pub fn put_bytes(&self, kind: MediaKind, bytes: &[u8]) -> io::Result<Hash128>;
             pub fn put_ref_bytes(&self, bytes: &[u8], ext: &str) -> io::Result<Hash128>;   // <root>/ref/<2 hex>/<hex>.<ext>
             pub fn ref_path(&self, hash: Hash128, ext: &str) -> PathBuf; }
// respond.rs: also answers `ref/<32 hex>.<ext>` for the extensions of `ref_ext`, with that content type;
// every 200, 206 and 304 answer carries `Access-Control-Allow-Origin: *`
// intake.rs
pub const MAX_REF_BYTES: u64 = 200 * 1024 * 1024;
pub const THUMB_SIDE: u32 = 384;
#[derive(Serialize)] pub struct RefResult { pub name: String, pub file: Option<RefFile>, pub error: Option<String> }
impl Core {
    pub fn ref_add_path(&self, path: &Path, now: i64) -> Result<RefFile, String>;
    pub fn ref_add_bytes(&self, name: &str, bytes: &[u8], now: i64) -> Result<RefFile, String>;
    pub fn ref_add_paths(&self, paths: &[String], now: i64) -> Vec<RefResult>;         // one result per path, in order
    pub fn ref_set_probe(&self, id: i64, width: u32, height: u32, duration_ms: u32, thumb_webp: Option<&[u8]>) -> Result<RefFile, String>;
    pub fn ref_files(&self, ids: &[i64]) -> Result<Vec<RefFile>, String>;
}
```

```ts
// ipc.ts
export interface RefResult { name: string; file: RefFile | null; error: string | null }
export function refAddPaths(paths: string[]): Promise<RefResult[]>;
export function refAddBytes(name: string, bytes: Uint8Array): Promise<RefFile>;   // invoke('ref_add_bytes', bytes, { headers: { 'x-name': encodeURIComponent(name) } })
export function refSetProbe(id: number, width: number, height: number, durationMs: number, thumb: number[] | null): Promise<RefFile>;
export function refFiles(ids: number[]): Promise<RefFile[]>;
// mediaUrl.ts
export function refUrl(info: AppInfo, file: { hash: string; ext: string }): string;   // <base>/ref/<hash>.<ext> on the default transport
export function refThumbUrl(info: AppInfo, file: { thumb: string | null }): string | null;   // the poster URL of the thumbnail
```

- Sentences: not a readable file (also a folder) "That file could not be opened."; unknown extension "That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio."; no bytes "That file is empty."; over the limit "That file is too large. The limit is 200 MB."; an image that does not decode "That image could not be read. Save it again as PNG or JPG and retry."
- Rules: the extension decides the kind (lower-cased); pasted bytes whose name has no known extension are named by `image::guess_format` (png, jpeg, webp) or refused. An image is decoded for its size and a thumbnail (long side at most 384 px, WebP, stored as `MediaKind::Poster`). Video and audio are stored with size and length 0 and no thumbnail. The same content added twice gives the same `RefFile` (first name kept). `ref_set_probe` accepts a thumbnail only when it starts with `RIFF` and holds `WEBP` at byte 8 and is at most 512 KiB; otherwise "That thumbnail could not be used." and nothing changes.
- The command `ref_add_bytes` takes `tauri::ipc::Request`: the body must be `InvokeBody::Raw`, the name is the percent-decoded `x-name` header.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/app-core/tests/intake.rs  (png(w, h) builds PNG bytes with the image crate; core() opens a Core in a temp folder)
#[test]
fn an_image_gets_its_size_and_a_thumbnail_once() {
    let (dir, core) = core();
    let p = dir.path().join("Hero Shot.PNG"); std::fs::write(&p, png(1600, 800)).unwrap();
    let f = core.ref_add_path(&p, 5).unwrap();
    assert_eq!((f.kind.as_str(), f.ext.as_str(), f.width, f.height, f.name.as_str()), ("image", "png", 1600, 800, "Hero Shot.PNG"));
    let thumb = Hash128::from_hex(f.thumb.as_deref().unwrap()).unwrap();
    let t = image::open(core.store.path(MediaKind::Poster, thumb)).unwrap();
    assert_eq!((t.width(), t.height()), (384, 192));
    assert!(core.store.ref_path(Hash128::from_hex(&f.hash).unwrap(), "png").is_file());
    assert_eq!(core.ref_add_bytes("again.png", &png(1600, 800), 6).unwrap().id, f.id);
}
#[test]
fn files_that_are_not_what_they_claim_are_refused_in_words() {
    // "notes.txt" -> "...not supported..."; "fake.jpg" holding text -> "That image could not be read..."; a 0-byte "a.png" -> "That file is empty.";
    // a folder path -> "That file could not be opened."; "anim.gif" -> "...not supported..."; bytes named "clipboard" holding a PNG -> ok, ext "png"
    // ref_add_paths([good.png, notes.txt, good2.jpg]) -> [file, error, file] in that order
}
#[test]
fn video_and_audio_wait_for_the_probe() {
    // "clip.mp4" with any bytes -> kind "video", width 0, duration_ms 0, thumb None
    // ref_set_probe(id, 720, 1280, 8000, Some(valid webp bytes)) -> those values and a thumb; ref_set_probe(id, .., Some(b"not webp")) -> Err, values unchanged
}
```

```rust
// crates/media/tests/respond.rs (add)
// respond(ref/<hex>.png) -> 200, Content-Type image/png, Access-Control-Allow-Origin "*"; ref/<hex>.jpg for the same file -> 404; ref/<hex>.exe -> 404;
// ref/../<hex>.png -> 404; poster answers also carry the Access-Control-Allow-Origin header
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-media -p takes-app-core` — FAIL.
- [ ] **Step 3: Implement.** Check the file size from metadata before reading it. Add the four commands to the app (`ref_add_paths`, `ref_add_bytes`, `ref_set_probe`, `ref_files`) and the `ipc.ts` functions.
- [ ] **Step 4: Verify.** `cargo test --workspace --exclude takes-app` — PASS; `cargo check -p takes-app`; `npm test` in `app/` — PASS (add a `mediaUrl.test.ts` case: `refUrl` gives `http://media.localhost/ref/<hash>.png`).
- [ ] **Step 5: Commit.** `git commit -m "feat(refs): reference files in the store with thumbnails"`

---

### Task 7: Projects, Generate, the outbox and Download in `Core`

**Files:**
- Create: `crates/app-core/src/generate.rs`, `crates/app-core/src/download.rs`, `crates/app-core/tests/generate.rs`, `crates/app-core/tests/download.rs`
- Modify: `crates/app-core/Cargo.toml` (add `chrono` 0.4 without default features, `getrandom` 0.4.3, `serde`), `crates/app-core/src/core.rs`, `lib.rs`, `app/src-tauri/src/lib.rs`, `app/src/lib/ipc.ts`

**Interfaces:**
- Consumes: `normalize`, `builtin_models`, `ModelView`, `Problem` (Task 5); `Db::insert_request`, project writes, `set_downloaded`, `running_count` (Task 4).
- Produces:

```rust
// generate.rs
#[derive(Deserialize)] pub struct RefPick { pub role: String, pub ref_id: i64 }
#[derive(Deserialize)] pub struct GenerateRequest { pub project_id: i64, pub model: String, pub mode: String, pub prompt: String,
    pub params: serde_json::Map<String, serde_json::Value>, pub refs: Vec<RefPick> }
#[derive(Serialize)] pub struct Generated { pub id: Option<i64>, pub problem: Option<Problem> }
pub const DEFAULT_CAPS: [&str; 2] = ["return_last_frame", "web_search"];
/// Size of the tile shown while the video is made. Short side 480 or 720; the long side follows the ratio, rounded to an even number.
/// "auto" (or an unknown ratio) uses `fallback` when it is given and not zero, else 9:16.
pub fn placeholder_size(aspect_ratio: &str, resolution: &str, fallback: Option<(u32, u32)>) -> (u32, u32);
impl Core {
    pub fn models(&self) -> Vec<ModelView>;                 // caps = config.caps or DEFAULT_CAPS
    pub fn generate(&self, req: &GenerateRequest, now: i64) -> Result<Generated, String>;
    pub fn running_count(&self) -> Result<i64, String>;
    pub fn project_create(&self, name: &str, now: i64) -> Result<ProjectCard, String>;
    pub fn project_rename(&self, id: i64, name: &str) -> Result<(), String>;
    pub fn project_set_archived(&self, id: i64, archived: bool) -> Result<(), String>;
    pub fn project_open(&self, id: i64, now: i64) -> Result<(), String>;
}
// download.rs
pub fn safe_folder_name(name: &str) -> String;
impl Core { pub fn download(&self, id: i64, utc_offset_min: i32) -> Result<String, String>; }
```

```ts
// ipc.ts
export interface GenerateRequest { project_id: number; model: string; mode: string; prompt: string; params: Record<string, string | number | boolean>; refs: { role: string; ref_id: number }[] }
export interface Generated { id: number | null; problem: { code: string; message: string } | null }
export function models(): Promise<ModelView[]>;            // ModelView and Manifest types live in lib/manifest.ts (Task 15); declare them there now as plain interfaces matching Task 5
export function generate(req: GenerateRequest): Promise<Generated>;
export function download(id: number): Promise<string>;
export function runningCount(): Promise<number>;
export function projectCreate(name: string): Promise<ProjectCard>;
export function projectRename(id: number, name: string): Promise<void>;
export function projectSetArchived(id: number, archived: boolean): Promise<void>;
export function projectOpen(id: number): Promise<void>;
```

- `generate`: an unknown model or project, or a `ref_id` that does not exist, is an `Err` string. Otherwise it builds the `Request` (each ref's kind and length from `ref_files`), runs `normalize`; a problem comes back as `Generated { id: None, problem }` and nothing is written. On success it stores `params_json` = the normalized params plus `"v": 1`, `"model"`, `"mode"`; `resolution` from the params; `duration_ms` = seconds × 1000 (0 for auto); `has_audio` = `sound`; `width`/`height` from `placeholder_size` with the start frame's or the source video's size as fallback; `client_key` = 32 lower-case hex characters from `getrandom`.
- `safe_folder_name`: each of `< > : " / \ | ? *` and every control character becomes `_`; trailing dots and spaces are cut; an empty result is `Project`; a reserved device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, any case, with or without an extension) gets `_` appended; at most 80 characters.
- `download`: only a done video with a proxy ("Only finished videos can be downloaded."); the proxy file must exist ("This video is not on this computer yet."). Destination `<core.downloads>/Takes/<safe project name>/<YYYY-MM-DD>_<HHMM>_<id>.mp4` in the given offset's local time; written beside the destination then renamed over it; then `set_downloaded`. Returns the path.
- App commands: `download` passes the machine's current UTC offset (`chrono::Local`); the ones that take `now` pass the system time in seconds.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/generate.rs  (core_with_project() -> (dir, core, pid); img(core) adds a 720x1280 PNG reference and returns its id)
#[test]
fn one_press_is_one_queued_row_one_outbox_entry_and_its_refs() {
    let (_d, core, pid) = core_with_project();
    let a = img(&core);
    let req = request(pid, "refs", "@Image1 waves", json!({"duration": 8, "resolution": "720p", "aspect_ratio": "16:9"}), &[("image", a)]);
    let g = core.generate(&req, 1000).unwrap();
    let row = &core.rows(&[g.id.unwrap()]).unwrap()[0];
    assert_eq!((row.status, row.mode.as_str(), row.width, row.height, row.duration_ms, row.resolution, row.has_audio), (0, "refs", 1280, 720, 8000, 1, true));
    let p: serde_json::Value = serde_json::from_str(&row.params_json).unwrap();
    assert_eq!((p["v"].clone(), p["model"].clone(), p["mode"].clone(), p["sound"].clone(), p["duration"].clone()), (json!(1), json!("seedance-2.5"), json!("refs"), json!(true), json!(8)));
    assert_eq!(core.db.read(|db| db.outbox_pending()).unwrap().len(), 1);
    assert_eq!(core.running_count().unwrap(), 1);
}
#[test]
fn thirty_fast_presses_are_thirty_rows() {
    // 30 generate calls with the same `now`: 30 distinct ids, 30 outbox rows with 30 distinct client keys; tile_index lists them newest id first
}
#[test]
fn a_problem_writes_nothing() {
    // empty prompt -> Generated { id: None, problem.code == "prompt_empty", message == "Write a prompt first." }; no generation, no outbox row
    // frames with a start frame of 1280x720 and aspect_ratio "9:16" -> stored aspect_ratio "auto", width 854, height 480 (the frame's shape at 480p)
    // ref_id 999 -> Err
}
#[test]
fn placeholder_sizes() {
    assert_eq!(placeholder_size("9:16", "480p", None), (480, 854));
    assert_eq!(placeholder_size("16:9", "720p", None), (1280, 720));
    assert_eq!(placeholder_size("1:1", "480p", None), (480, 480));
    assert_eq!(placeholder_size("21:9", "480p", None), (1120, 480));
    assert_eq!(placeholder_size("auto", "480p", None), (480, 854));
    assert_eq!(placeholder_size("auto", "720p", Some((1920, 1080))), (1280, 720));
    assert_eq!(placeholder_size("auto", "480p", Some((0, 0))), (480, 854));
}
#[test]
fn project_commands_speak_in_sentences() {
    // project_create("") -> Err("Give the project a name."); twice the same name -> Err("You already have a project with that name.")
    // project_create returns a card with count 0; project_open sets opened_at; models()[0].caps == DEFAULT_CAPS, and [] with config.caps = Some(vec![])
}
```

```rust
// tests/download.rs
#[test]
fn folder_names_windows_accepts() {
    for (raw, want) in [("Joint drops UGC", "Joint drops UGC"), ("a/b:c", "a_b_c"), ("CON", "CON_"), ("nul.txt", "nul.txt_"), ("dots. ", "dots"), ("", "Project"), ("  ", "Project"), ("q?*|<>\"\\", "q_______")] {
        assert_eq!(safe_folder_name(raw), want, "{raw:?}");
    }
    assert_eq!(safe_folder_name(&"x".repeat(200)).chars().count(), 80);
}
#[test]
fn download_copies_the_proxy_and_marks_the_video() {
    // a done generation (created_at 1794000000) with a proxy in the store, project "a/b:c", core.downloads = <tmp>/dl
    // core.download(id, 300) == <tmp>/dl/Takes/a_b_c/2026-11-07_0220_<id>.mp4 (1794000000 at +05:00), same bytes as the proxy
    // rows()[0].downloaded and download_path are set; a second call gives the same path and one file
    // a running video -> Err("Only finished videos can be downloaded."); a done one whose proxy file was deleted -> Err("This video is not on this computer yet.")
}
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-app-core` — FAIL.
- [ ] **Step 3: Implement**, add the eight commands to the app (`models`, `generate`, `download`, `running_count`, `project_create`, `project_rename`, `project_set_archived`, `project_open`) and the `ipc.ts` functions.
- [ ] **Step 4: Verify.** `cargo test --workspace --exclude takes-app` — PASS; `cargo check -p takes-app`.
- [ ] **Step 5: Commit.** `git commit -m "feat(core): generate into the outbox, project commands and download"`

---

### Task 8: The simulator and change events

**Files:**
- Create: `crates/app-core/src/sim.rs`, `crates/app-core/tests/sim.rs`, `app/src/lib/events.ts`
- Modify: `crates/client-db/src/requests.rs` (two queries), `crates/app-core/src/lib.rs`, `app/src-tauri/src/lib.rs`, `app/src-tauri/capabilities/default.json` (`core:event:default` if `core:default` does not already grant listening), `README.md`

**Interfaces:**
- Consumes: `Db::update_generation`, `GenPatch`, `Media` (Task 4), `Core`.
- Produces:

```rust
// client-db
pub struct ActiveGen { pub id: i64, pub project_id: i64, pub status: u8, pub progress: u8, pub created_at: i64, pub prompt: String, pub width: u32, pub height: u32, pub has_audio: bool }
impl Db { pub fn local_active(&self) -> Result<Vec<ActiveGen>, DbError>;        // state 0 or 1 AND client_key IS NOT NULL, oldest first
          pub fn sample_media(&self, limit: usize) -> Result<Vec<Media>, DbError>; }  // done rows with a proxy, one per distinct proxy, lowest id first
// sim.rs
pub const SIM_TICK_MS: u64 = 400;
#[derive(Clone, Debug, PartialEq, Serialize)] pub struct Change { pub project_id: i64, pub ids: Vec<i64> }
pub struct Simulator { /* cached sample media */ }
impl Simulator { pub fn new() -> Simulator;
                 pub fn step(&mut self, core: &Core, now: i64) -> Result<Vec<Change>, String>; }   // one Change per project, ids ascending
```

```ts
// events.ts
export interface GensChanged { project_id: number; ids: number[] }
export function onGensChanged(cb: (c: GensChanged) => void): Promise<() => void>;   // listen('gens-changed'); resolves to the unlisten function
```

- One `step`, per row of `local_active`: queued and `now - created_at >= 1` → running with progress 1. Running → progress + `4 + (id % 5)`. Then, on the new progress: a prompt containing `#fail` and progress ≥ 40 → failed with (`content_policy`, `real_person`); a prompt containing `#timeout` and progress ≥ 90 → failed with (`timeout`, `timeout`); progress ≥ 100 → done, progress 100, with the sample whose `width / height` is nearest to the row's (first one on a tie), `has_audio` = the sample's and the row's; with no sample at all → failed with (`sim_no_media`, `no sample media`). A failed row keeps its progress.
- The app starts a thread only when `config.simulate`: every `SIM_TICK_MS` it runs `step` and emits `gens-changed` once per `Change`. `app_info.simulate` reports the flag.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/sim.rs  (seeded(core): one project with three done rows of shapes 720x1280, 1280x720, 960x960, each with distinct fake proxy/poster hashes and no client_key, plus one seeded running row)
#[test]
fn a_request_runs_to_done_with_the_nearest_shape() {
    let id = generate(&core, pid, "A dog runs.", "16:9", 1000);
    let mut sim = Simulator::new();
    assert_eq!(sim.step(&core, 1000).unwrap(), vec![]);                        // younger than a second
    assert_eq!(sim.step(&core, 1001).unwrap(), vec![Change { project_id: pid, ids: vec![id] }]);
    let mut last = 0;
    for t in 0..40 { sim.step(&core, 1002 + t).unwrap(); let r = row(&core, id); assert!(r.progress >= last); last = r.progress; if r.status == 2 { break } }
    let r = row(&core, id);
    assert_eq!((r.status, r.progress, r.width, r.height), (2, 100, 1280, 720));
    assert!(r.proxy.is_some() && r.poster.is_some());
    assert_eq!(sim.step(&core, 2000).unwrap(), vec![]);                        // nothing left to move
}
#[test]
fn marked_prompts_fail_and_seeded_rows_are_left_alone() {
    // "#fail" -> status 3 with error_code "content_policy", error_reason "real_person", progress between 40 and 48
    // "#timeout" -> status 3, "timeout", progress >= 90; the seeded running row keeps its progress through 50 steps
}
#[test]
fn without_sample_media_a_request_fails_plainly() { /* empty database: error_code "sim_no_media" */ }
```

- [ ] **Step 2: Run and see them fail.** `cargo test -p takes-app-core --test sim` — FAIL.
- [ ] **Step 3: Implement.** README: add `takes-app.exe --simulate --db dev-data\takes-dev.db --media dev-data\store` and what `#fail` and `#timeout` do.
- [ ] **Step 4: Verify.** `cargo test --workspace --exclude takes-app` — PASS; `cargo check -p takes-app`.
- [ ] **Step 5: Commit.** `git commit -m "feat(dev): generation simulator and change events"`

---

### Task 9: Seed data that looks like the mockup

**Files:**
- Modify: `crates/devtools/src/lib.rs`, `crates/devtools/tests/seed.rs`, `crates/devtools/src/bin/takes-seed.rs` (report line), `README.md`

**Interfaces:**
- Consumes: `NewGeneration.model` / `.refs`, `upsert_ref_file`, `Store::put_ref_bytes` (Tasks 4, 6).
- Produces: the same `seed` / `seed_at` signatures; `SeedReport` gains `refs: u32`. Projects, in opened order: "Speed proof" (`items`), "Joint drops UGC" 64, "Hair serum b-rolls" 48, "Sleep gummies hooks" 37, "Clinic story" 29, "Kitchen demo" 18, "Progress proof" 60, and "Summer sale cutdowns" 41 (archived).

- Every seeded generation gets `params_json` `{"v":1,"model":"seedance-2.5","mode":…,"duration":…,"aspect_ratio":…,"resolution":…,"sound":…}`: duration = the sample's length in whole seconds, resolution as stored, sound = `has_audio`, ratio = the sample's shape (`9:16`, `16:9`, `1:1`, `3:4`, `4:3`, `21:9`), and `auto` for modes `frames` and `edit`.
- Reference files are made once from the samples: every sample's first three posters as images (ext `webp`, thumbnail = that poster's hash, size from the sample scaled to the poster) and every sample's preview MP4 as a video (thumbnail = its first poster, length and size from the sample). A generation's refs by mode: `refs` → 2 to 4 images (`image`), plus one `audio`-less set; `frames` → `start`, and `end` when the prompt contains "end frame"; `edit` → `source` (a video) and one `image`; `text` → none. Picks come from the seeded generator.
- "Progress proof": 60 videos one minute apart, all 9:16 at 480p (width 480, height 854); the newest 50 are running with progress `(k * 7) % 100`, the other 10 are done. No seeded row has a `client_key` or an outbox row.

- [ ] **Step 1: Write the failing tests**

```rust
// tests/seed.rs (add to seeds_the_expected_shape, with items = 200)
// report.projects == 8; "Progress proof" has 60 rows, 50 with state 1, every row 480x854
// every generation's params_json parses and holds v, model, mode, duration, aspect_ratio, resolution, sound
// a row with mode "refs" has 2..=4 refs of role "image" whose thumb files exist as posters in the store
// a row with mode "edit" has one "source" ref of kind "video" with duration_ms > 0
// SELECT COUNT(*) FROM outbox == 0 and no generation has a client_key
// the_same_seed_gives_the_same_rows still passes (extend it to compare the refs of the first 50 rows)
```

- [ ] **Step 2: Run and see it fail.** `cargo test -p takes-devtools` — FAIL.
- [ ] **Step 3: Implement.** Insert refs inside the existing 5,000-row transactions.
- [ ] **Step 4: Verify, then rebuild the development data.** `cargo test -p takes-devtools` — PASS. Then, from the repository root (PowerShell): `Remove-Item -Recurse -Force dev-data\store, dev-data\takes-dev.db*` and `cargo run --release -p takes-devtools --bin takes-seed -- --db dev-data/takes-dev.db --media dev-data/store --samples dev-data/samples/samples.json --items 50000`. Expected: `8 projects, 50297 generations, ...` (if `dev-data/samples` is missing, first run `node tools/sample-media/make.mjs --out dev-data/samples`).
- [ ] **Step 5: Commit.** `git commit -m "feat(devtools): seed real settings, references and the progress project"`

---

### Task 10: UI foundation

**Files:**
- Create: `app/src/styles/app.css`, `app/src/ui/Icon.tsx`, `app/src/ui/Pop.tsx`, `app/src/ui/Toast.tsx`, `app/src/lib/format.ts`, `app/src/lib/prefs.ts`, `app/src/state/ui.ts`
- Modify: `app/package.json` (exact versions: `"@base-ui/react": "1.9.0"`, dev `"@testing-library/user-event": "14.6.9"`), `app/src/styles/tokens.css`, `app/src/main.tsx`
- Test: `app/src/lib/format.test.ts`, `app/src/lib/prefs.test.ts`, `app/src/ui/Pop.test.tsx`

**Interfaces:**
- Produces:

```ts
// tokens.css gains: --pop-hi:#2e2e2e; --stage:#050505; --accent-line:#697d15; --glass:rgba(10,10,10,.62)
// app.css: the mockup's rules from "*{box-sizing:border-box}" to the end of "popovers and toast", unchanged in values, with --font left as tokens.css has it.
//          Not ported: the narrow-screen block (keep only the prefers-reduced-motion rule), `.note`, `.avatar`.
// ui/Icon.tsx
export type IconName = 'plus' | 'x' | 'chevRight' | 'chevDown' | 'search' | 'filter' | 'masonry' | 'list' | 'download' | 'reuse' | 'play' | 'pause' | 'sound' | 'mute'
  | 'at' | 'more' | 'image' | 'film' | 'music' | 'frames' | 'refs' | 'check' | 'alert' | 'folder' | 'clock' | 'arrowLeft' | 'sort';
export function Icon(props: { name: IconName }): JSX.Element;   // <svg class="i" viewBox="0 0 24 24" aria-hidden="true"> with the mockup's paths
// ui/Pop.tsx (Base UI inside; Esc and a press outside close; focus goes back to the trigger)
export function Pop(props: { trigger: React.ReactElement; label: string; side?: 'bottom-start' | 'bottom-end' | 'beside-composer';
  open?: boolean; onOpenChange?(open: boolean): void; children: React.ReactNode }): JSX.Element;   // popup: div.pop with aria-label; 8 px from the trigger
export function Opt(props: { on?: boolean; icon?: IconName; end?: React.ReactNode; onSelect(): void; children: React.ReactNode }): JSX.Element;   // button.opt, a check mark when `on`
export function Tog(props: { on: boolean; label: string; hint?: string; onChange(on: boolean): void }): JSX.Element;     // role="switch", class "tog"
export function Range(props: { label: string; min: number; max: number; step?: number; value: number; onChange(v: number): void }): JSX.Element;   // Base UI Slider, keyboard arrows work
export function Tip(props: { text: string; children: React.ReactElement }): JSX.Element;
// ui/Toast.tsx
export function Toast(): JSX.Element;   // div.toast role="status" showing useUi().toast; hidden when null
// state/ui.ts
export const useUi: UseBoundStore<StoreApi<{ toast: string | null; say(message: string): void /* clears itself after 2800 ms */;
  running: number; refreshRunning(): Promise<void>;
  refPreview: { src: string; label: string } | null; showRef(p: { src: string; label: string } | null): void }>>;
// lib/format.ts (times are unix seconds unless named Ms)
export function ago(t: number, nowMs: number): string;     // the mockup's ago(): 'just now', '12 min ago', '1 hour ago', '5 hours ago', 'yesterday', '9 days ago', then 'Nov 9'
export function clock(t: number): string;                  // '2:14 PM'
export function mmss(seconds: number): string;             // '0:10'
export function plural(n: number): string;                 // '1 video', '64 videos' (with thousands separators: '50,000 videos')
// lib/prefs.ts
export function loadPref<T>(key: string, fallback: T): T;  // localStorage 'takes.<key>', JSON; any error or a missing key gives the fallback
export function savePref(key: string, value: unknown): void;
```

- `side="beside-composer"` places the popup's left edge 8 px right of the element `#composer` and its top at the trigger's top (the mockup's `place==='right'`), kept inside the window.
- Read the installed package's type definitions for the Base UI part names before writing `Pop.tsx`; do not guess them from memory.

- [ ] **Step 1: Write the failing tests**

```ts
// format.test.ts
const now = Date.UTC(2026, 10, 12, 12, 0, 0);
const at = (minAgo: number) => Math.floor(now / 1000) - minAgo * 60;
test('ago follows the mockup', () => {
  expect(ago(at(0.5), now)).toBe('just now');
  expect(ago(at(59), now)).toBe('59 min ago');
  expect(ago(at(60), now)).toBe('1 hour ago');
  expect(ago(at(23 * 60), now)).toBe('23 hours ago');
  expect(ago(at(26 * 60), now)).toBe('yesterday');
  expect(ago(at(9 * 1440), now)).toBe('9 days ago');
  expect(ago(at(40 * 1440), now)).toMatch(/^[A-Z][a-z]{2} \d{1,2}$/);
});
test('small formats', () => {
  expect(mmss(10)).toBe('0:10'); expect(mmss(75.9)).toBe('1:15');
  expect(plural(1)).toBe('1 video'); expect(plural(50000)).toBe('50,000 videos');
});
// prefs.test.ts: savePref('view', { cols: 4 }) then loadPref('view', null) -> { cols: 4 }; broken JSON in localStorage -> the fallback; a throwing localStorage -> the fallback, no throw
```

```tsx
// Pop.test.tsx (user-event)
test('a popover opens, picks and closes with Escape', async () => {
  const picked = vi.fn();
  render(<Pop label="Sort by" trigger={<button>Sort</button>}><Opt on onSelect={picked}>Name</Opt><Tog on={false} label="Hide failed" onChange={() => {}} /></Pop>);
  expect(screen.queryByText('Name')).toBeNull();
  await userEvent.click(screen.getByText('Sort'));
  expect(screen.getByLabelText('Sort by')).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'Hide failed' }).getAttribute('aria-checked')).toBe('false');
  await userEvent.click(screen.getByText('Name'));
  expect(picked).toHaveBeenCalledTimes(1);
  await userEvent.keyboard('{Escape}');
  expect(screen.queryByText('Name')).toBeNull();
});
```

- [ ] **Step 2: Run and see them fail.** In `app/`: `npm install --save-exact @base-ui/react@1.9.0` and `npm install --save-dev --save-exact @testing-library/user-event@14.6.9`, then `npm test -- src/lib/format.test.ts src/lib/prefs.test.ts src/ui` — FAIL: modules missing.
- [ ] **Step 3: Implement.** Import `app.css` after `tokens.css` in `main.tsx`. `refreshRunning` calls `runningCount()`.
- [ ] **Step 4: Run and see them pass.** `npm test` and `npm run build` in `app/` — PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): primitives, icons, ported styles and small helpers"`

---

### Task 11: Projects page

**Files:**
- Create: `app/src/state/nav.ts`, `app/src/shell/Shell.tsx`, `app/src/projects/ProjectsPage.tsx`, `app/src/projects/ProjectCardView.tsx`, `app/src/projects/NamePop.tsx`
- Modify: `app/src/App.tsx`, `app/src/App.test.tsx`
- Test: `app/src/projects/ProjectsPage.test.tsx`, `app/src/state/nav.test.ts`

**Interfaces:**
- Consumes: `listProjects`, `projectCreate`, `projectRename`, `projectSetArchived`, `projectOpen` (Tasks 2, 7); `Pop`, `Opt`, `Icon`, `useUi`, `ago`, `plural`, `mediaUrl`.
- Produces:

```ts
// state/nav.ts
export const useNav: UseBoundStore<StoreApi<{ page: 'loading' | 'projects' | 'project'; projectId: number | null;
  start(): Promise<void>;                    // the most recently opened active project, else the projects page
  openProject(id: number): Promise<void>;    // projectOpen(id), then page 'project'
  showProjects(): void }>>;
// shell/Shell.tsx
export function Shell(props: { info: AppInfo }): JSX.Element;   // #app grid (class is-projects on the projects page), header.topbar with the brand (logo + APP_NAME, goes to Projects), <Toast/>
// projects/ProjectsPage.tsx
export function ProjectsPage(props: { info: AppInfo }): JSX.Element;
export function sortProjects(list: ProjectCard[], by: 'opened' | 'name' | 'size'): ProjectCard[];   // opened: opened_at desc; name: localeCompare; size: count desc
```

- The page is the mockup's `#projects` view: heading "Projects", Active / Archived, search "Search projects" (`#pSearch`), sort pill (`#pSort`: "Last opened", "Name", "Most videos"), "New project" (`#pNew`). A card (`article.pcard`, `.arch` when archived): up to four covers (`mediaUrl(info, 'poster', hex)`), "No videos yet" when none; the name; `"<plural(count)>, last one <ago(last_created_at)>"` or "No videos yet"; the badge "`<n>` generating" when `running > 0`; the menu button "More for `<name>`" with Rename and Archive (Restore under Archived). Clicking a card opens the project.
- `NamePop`: title "New project" / "Rename project", an input "Project name" (`maxLength` 60), Cancel, and "Create project" / "Save". Enter confirms. A refusal from the command (the sentences of Task 4) shows under the input and the popover stays open. A created project is opened at once.
- Toasts: "Archived. It is under Archived now." and "Restored to your active projects." Empty states: "No project matches that search.", "Nothing archived.", "No projects yet." with "Press New project to start one."
- Until Task 12, `Shell` shows the existing `ProofShell` for page `project` (it opens the most recently opened project, which is the one just chosen).

- [ ] **Step 1: Write the failing tests** (mock `../lib/ipc` with `vi.mock`; cards: A "Joint drops UGC" count 64 running 2 opened 300 last 9 minutes ago; B "Hair serum b-rolls" count 48 opened 200; C "Avatar tests" count 0 opened 100)

```tsx
test('cards show the count, the last activity and the running badge', async () => {
  render(<ProjectsPage info={info} />);
  expect(await screen.findByText('64 videos, last one 9 min ago')).toBeTruthy();
  expect(screen.getByText('2 generating')).toBeTruthy();
  expect(screen.getAllByText('No videos yet').length).toBeGreaterThan(0);
});
test('search, sort and the archived tab', async () => {
  // type "hair" -> only B; clear, pick "Name" in the sort menu -> order C, B, A; click "Archived" -> listProjects called with true and "Nothing archived." shown
});
test('a new project needs a name and opens when made', async () => {
  // open New project, press Enter on an empty input -> projectCreate not called
  // projectCreate rejects with "You already have a project with that name." -> that sentence is shown, the popover is still open
  // then it resolves with id 9 -> useNav.getState() is { page: 'project', projectId: 9 }
});
test('archive from the card menu', async () => {
  // "More for Joint drops UGC" -> Archive -> projectSetArchived(1, true), the card is gone, the toast store says "Archived. It is under Archived now."
});
// nav.test.ts: start() with projects -> page 'project' with the first card's id and projectOpen called; with none -> page 'projects'
// sortProjects: the three orders on A, B, C
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/projects src/state` — FAIL.
- [ ] **Step 3: Implement.** `App` renders `Bench` in bench mode, else `Shell`.
- [ ] **Step 4: Run and see them pass.** `npm test` in `app/` — PASS; update `App.test.tsx` to expect the projects page's "No projects yet." for an empty database.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): projects page"`

---

### Task 12: Project page shell and the live history store

**Files:**
- Create: `app/src/state/history.ts`, `app/src/state/view.ts`, `app/src/project/ProjectPage.tsx`, `app/src/project/TopBar.tsx`, `app/src/project/Splitter.tsx`, `app/src/project/fitPreview.ts`
- Modify: `app/src/shell/Shell.tsx`
- Delete: `app/src/shell/ProofShell.tsx`, `app/src/shell/ProofShell.test.tsx`
- Test: `app/src/state/history.test.ts`, `app/src/project/fitPreview.test.ts`, `app/src/project/TopBar.test.tsx`

**Interfaces:**
- Consumes: `tileIndex`, `tilesFor`, `rows`, `mergeTiles`, `positionOf`, `statusKind` (Tasks 2, 3); `onGensChanged` (Task 8); `Wall`, `Player`, `Prefetcher`; `useNav`, `useUi`.
- Produces:

```ts
// state/history.ts
export interface FilterState { q: string; date: 'any' | 'today' | 'd7' | 'd30'; hideFailed: boolean; downloaded: boolean }
export const NO_FILTER: FilterState;
export function filterCount(f: FilterState): number;
/** since = local midnight of today minus 0, 6 or 29 days (unix seconds), null for 'any'; query = q trimmed. */
export function toIpcFilter(f: FilterState, nowMs: number): Filter;
export const useHistory: UseBoundStore<StoreApi<{
  projectId: number | null; index: TileIndex | null; rev: number; listKey: string; filter: FilterState; selectedId: number | null; jumpTop: number;
  open(projectId: number): Promise<void>;            // resets the filter, loads the index, selects the first done video (else the first one)
  setFilter(patch: Partial<FilterState>): Promise<void>;   // reloads with a new listKey; keeps the selection when it is still listed
  clearFilter(): Promise<void>;
  select(id: number | null): void;
  refresh(ids: number[]): Promise<void>;             // tilesFor + mergeTiles; rev + 1; see the selection rule
  showNew(id: number): Promise<void>;                // after Generate: clears the filter if it would hide the video, refresh([id]), select(id), jumpTop + 1
}>>;
// state/view.ts
export const useView: UseBoundStore<StoreApi<{ layout: 'masonry' | 'list'; cols: number | null; split: boolean; previewW: number | null;
  set(patch: Partial<{ layout: 'masonry' | 'list'; cols: number | null; split: boolean; previewW: number | null }>): void }>>;   // loaded from and saved to prefs key 'view'; defaults masonry, null, true, null
export function autoCols(width: number): number;     // clamp(round(width / 240), 2, 7)
// project/fitPreview.ts
/** The mockup's fitInsp(): max(280, min(userW ?? round((appH - 16) * 9 / 16), appW - 32 - 320 - 16 - 380, round(appW * 0.46))). */
export function fitPreview(appW: number, appH: number, userW: number | null): number;
// project/ProjectPage.tsx
export function ProjectPage(props: { info: AppInfo; projectId: number }): JSX.Element;
```

- Layout: the mockup's `#app` grid. Columns `320px minmax(0,1fr) var(--insp-w)`, rows `40px minmax(0,1fr)`, gap 8 px, padding 8 px top and bottom and 16 px left and right; the preview spans both rows. This task fills the columns with: an empty `aside#composer.composer.panel` (Task 16), the history panel holding the `Wall` (header and menus come in Task 13), and the preview holding the phase 1 `Player` on the selected done video (Task 18 replaces it). `Splitter` is the mockup's `.split`: dragging sets `previewW`, a double-click sets it to null.
- `TopBar`: crumbs "Projects" (goes to the projects page) "/" and `#projSwitch` with the project's name, opening "Switch project" (active projects by last opened, each with its video count; the current one marked; then "All projects"); the pill "`<n>` generating" with the spinner when `useUi().running > 0` (all projects).
- Selection rule after a merge: when the selected id is no longer in the index, select the video now at its old position, or the last one, or nothing. The selection never changes otherwise.
- Events: `ProjectPage` subscribes with `onGensChanged`; ids for the open project are collected and passed to `refresh` once per animation frame; every event also calls `useUi().refreshRunning()` at most twice a second. A `refresh` or load that returns after the project or filter changed is dropped.
- Keyboard on this page (not while typing in an input, textarea or a menu): arrows move the selection (`neighbour` in masonry) and scroll it into view, warming the next proxy as `ProofShell` did; Space plays and pauses.

- [ ] **Step 1: Write the failing tests** (mock `../lib/ipc`; blobs built with `encodeTiles`)

```ts
// history.test.ts
test('opening selects the first finished video', async () => {
  tileIndexMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1 }), rec(4, 400, { status: 2 }), rec(3, 300, { status: 2 })]));
  await useHistory.getState().open(7);
  expect(useHistory.getState().selectedId).toBe(4);
});
test('progress refreshes in place and a new video replaces the index', async () => {
  const before = useHistory.getState().index;
  tilesForMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1, progress: 40 })]));
  await useHistory.getState().refresh([5]);
  expect(useHistory.getState().index).toBe(before); expect(useHistory.getState().rev).toBe(1);
  tilesForMock.mockResolvedValue(encodeTiles([rec(6, 600)]));
  await useHistory.getState().refresh([6]);
  expect(useHistory.getState().index).not.toBe(before);
  expect(useHistory.getState().selectedId).toBe(4);          // the selection stayed
  expect(useHistory.getState().listKey).toBe(keyBefore);      // so the wall keeps its anchor
});
test('a selected video that leaves hands the selection to its neighbour', async () => {
  // select(4); tilesFor returns an empty index for [4] -> selectedId is 3 (now at position 1)
});
test('a new video under a hiding filter clears the filter first', async () => {
  // setFilter({ downloaded: true }); showNew(9) -> tileIndex called again with downloaded_only false, selectedId 9, jumpTop went up by 1
});
test('a slow answer for another project is dropped', async () => { /* open(1) pending, open(2) resolves first, then 1 resolves: projectId 2 keeps its index */ });
test('date filters start at local midnight', () => {
  const now = new Date(2026, 10, 12, 15, 30).getTime();
  const midnight = new Date(2026, 10, 12).getTime() / 1000;
  expect(toIpcFilter({ ...NO_FILTER, date: 'today' }, now).since).toBe(midnight);
  expect(toIpcFilter({ ...NO_FILTER, date: 'd7' }, now).since).toBe(midnight - 6 * 86400);
  expect(toIpcFilter({ ...NO_FILTER, date: 'd30' }, now).since).toBe(midnight - 29 * 86400);
  expect(toIpcFilter({ ...NO_FILTER, q: '  dog ' }, now)).toEqual({ query: 'dog', since: null, hide_failed: false, downloaded_only: false });
  expect(filterCount({ q: ' ', date: 'd7', hideFailed: true, downloaded: false })).toBe(2);
});
// fitPreview.test.ts
test('the preview fits a 9:16 video and leaves the history 380 px', () => {
  expect(fitPreview(1600, 900, null)).toBe(497);
  expect(fitPreview(1100, 700, null)).toBe(352);
  expect(fitPreview(1600, 900, 900)).toBe(736);
  expect(fitPreview(1100, 700, 100)).toBe(280);
});
// TopBar.test.tsx: shows the project's name; "3 generating" when running is 3 and no pill at 0; the switcher lists active projects and "All projects" calls showProjects
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/state/history.test.ts src/project` — FAIL.
- [ ] **Step 3: Implement.** `Shell` renders `ProjectPage` for page `project`. Delete `ProofShell` and its test.
- [ ] **Step 4: Verify.** `npm test` and `npm run build` in `app/` — PASS. Run `npm run tauri dev -- -- --simulate --db ../dev-data/takes-dev.db --media ../dev-data/store` once: the last project opens, the wall scrolls, a click selects and plays, the splitter drags. Close the app.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): project page shell with a live history store"`

---

### Task 13: History header, Filter, View and the mockup's tiles

**Files:**
- Create: `app/src/history/HistoryPanel.tsx`, `app/src/history/FilterMenu.tsx`, `app/src/history/ViewMenu.tsx`
- Modify: `app/src/wall/Tile.tsx`, `app/src/wall/Wall.tsx`, `app/src/project/ProjectPage.tsx`, `app/src/bench/Bench.tsx` (only if a prop it passes changed)
- Test: `app/src/history/HistoryPanel.test.tsx`, `app/src/wall/Tile.test.tsx`

**Interfaces:**
- Consumes: `useHistory`, `useView`, `autoCols`, `filterCount`, `Pop`, `Opt`, `Tog`, `Range`, `Icon`, `statusKind`, `resolutionLabel`, `mmss`, `plural`, `dayLabel`.
- Produces:

```ts
export function HistoryPanel(props: { info: AppInfo }): JSX.Element;   // section.history: header, chips, then the Wall (or ListView from Task 14) or an empty state
export const FAIL_SHORT: readonly string[];                            // by reason byte: ['Failed', 'Refused', 'Timed out', 'Failed']
// Tile props gain: durationDs: number; resolution: number; reason: number
// Wall gains: onDayInView?(label: string): void   — called when the day of the first visible video changes (only when split is false)
```

- Header: "History", the count (`plural(index.count)`), then `#filterBtn` "Filter" with the number of active filters in the lime badge and `#viewBtn` "View".
- Filter menu: a search box "Search prompts" (applied 150 ms after the last key), "Date" with All time / Today / Last 7 days / Last 30 days (the chosen one checked), then switches "Hide failed" and "Downloaded". Chips under the header when any filter is on: "Search: `<q>`", the date's label, "Failed hidden", "Downloaded", each removing itself, then "Clear filters".
- View menu: "Layout" with Masonry and List; "Split by date" (masonry only); "Card size", a slider 2 to 7 whose value is `9 - cols` (right is larger). Until the slider is moved, columns follow the width (`autoCols`); the wall never uses more columns than `floor(width / 96)`, and never fewer than 2.
- Split by date off: one continuous wall and the mockup's `.daychip` over its top-left corner naming the day in view.
- Tile, as the mockup: running or queued → the ring at the progress with "`<n>`% Generating" (queued: "Queued", ring at 0) and the moving sheen (`.tile.run`); failed → the alert icon and `FAIL_SHORT[reason]` (`.tile.fail`); done → the poster over the ThumbHash and, on hover, the play glyph, the length (`mmss`, nothing when 0) and the quality label. Selected → `.sel`. No `<video>` and no text other than these.
- Empty states: with filters on "No videos match these filters." and a "Clear filters" link; otherwise "No videos in this project yet." and "Write a prompt on the left and press Generate. Your videos appear here."

- [ ] **Step 1: Write the failing tests**

```tsx
// Tile.test.tsx (replace the 'running and failed tiles say so' test)
test('tiles say their state as the mockup does', () => {
  const p = { i: 0, id: 1, x: 0, y: 0, w: 100, h: 178, thumb: '', poster: null, selected: false, onClick() {}, durationDs: 100, resolution: 1, reason: 0 };
  const { container, rerender } = render(<Tile {...p} status={1} progress={42} />);
  expect(screen.getByText('42%')).toBeTruthy(); expect(screen.getByText(/Generating/)).toBeTruthy();
  expect((container.querySelector('.ring') as HTMLElement).style.getPropertyValue('--p')).toBe('42');
  rerender(<Tile {...p} status={0} progress={0} />); expect(screen.getByText('Queued')).toBeTruthy();
  rerender(<Tile {...p} status={3} progress={0} reason={1} />); expect(screen.getByText('Refused')).toBeTruthy();
  rerender(<Tile {...p} status={3} progress={0} reason={2} />); expect(screen.getByText('Timed out')).toBeTruthy();
  rerender(<Tile {...p} status={2} progress={100} poster="http://m/poster/a.webp" />);
  expect(screen.getByText('0:10')).toBeTruthy(); expect(screen.getByText('720p')).toBeTruthy();
  expect(container.querySelector('video')).toBeNull();
});
```

```tsx
// HistoryPanel.test.tsx (the store is filled directly; ipc mocked)
test('the count, the filter badge and the chips', async () => {
  // index of 64 -> "64 videos"; setFilter({ hideFailed: true, date: 'd7' }) -> the badge shows 2, chips "Last 7 days" and "Failed hidden" and "Clear filters"
  // clicking the chip "Failed hidden" -> filter.hideFailed false; "Clear filters" -> NO_FILTER
});
test('searching waits for a pause in typing', async () => {
  // fake timers: type "dog" in "Search prompts" -> tileIndex not called yet; advance 150 ms -> called once with query "dog"
});
test('view choices are kept', async () => {
  // open View, choose List -> useView.layout 'list' and localStorage 'takes.view' holds it; "Split by date" is not shown in List
  // back to Masonry, set the Card size slider to 6 -> useView.cols === 3
});
test('empty states', () => { /* count 0 with a filter -> "No videos match these filters."; without -> "No videos in this project yet." */ });
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/history src/wall/Tile.test.tsx` — FAIL.
- [ ] **Step 3: Implement.** Keep `Tile`'s memo comparison complete (add the new props). The ring and percent come from props, so a progress patch re-renders only the tiles whose bytes changed.
- [ ] **Step 4: Run and see them pass.** `npm test` and `npm run build` in `app/` — PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(history): header, filter, view and the mockup's tiles"`

---

### Task 14: List layout

**Files:**
- Create: `app/src/history/listLayout.ts`, `app/src/history/ListView.tsx`, `app/src/lib/rowCache.ts`, `app/src/lib/record.ts`
- Modify: `app/src/history/HistoryPanel.tsx`, `app/src/state/history.ts` (drop cached rows on `refresh`), `app/src/project/ProjectPage.tsx` (arrow keys in List)
- Test: `app/src/history/listLayout.test.ts`, `app/src/history/ListView.test.tsx`, `app/src/lib/record.test.ts`

**Interfaces:**
- Consumes: `TileIndex`, `daySections`, `dayLabel`, `rows`, `refThumbUrl`, `clock`, `Icon`.
- Produces:

```ts
// listLayout.ts
export const ROW_HEIGHT: Record<number, number>;   // { 2: 150, 3: 128, 4: 108, 5: 92, 6: 76, 7: 60 } (thumbnail height by column count)
export const ROW_PAD = 16; export const ROW_GAP = 2; export const DAY_HEIGHT = 44;
export interface ListLayout { y: Float64Array; rowH: number; sectionStart: Uint32Array; sectionY: Float64Array; height: number }
export function layoutList(index: TileIndex, cols: number, tzOffsetMin: number): ListLayout;   // a day heading before each day's rows; each row is ROW_HEIGHT[cols] + ROW_PAD high, ROW_GAP apart
export function visibleRows(l: ListLayout, top: number, bottom: number): [number, number];     // first and one-past-last position, by binary search
// rowCache.ts: the newest 2,000 rows by id
export function cachedRow(id: number): Row | undefined;
export function loadRows(ids: number[]): Promise<void>;     // one rows() call for the ids not cached
export function dropRows(ids: number[]): void;
// record.ts
export interface Settings { duration: number | 'auto' | null; aspect_ratio: string | null; resolution: string | null; sound: boolean | null; mode: string }
export function readSettings(row: Row): Settings;           // from params_json; a missing or broken field is null; resolution falls back to the row's byte, duration to duration_ms
export function metaTags(row: Row, full: boolean): string[];   // ['480p', '10s', '9:16'] and, when full, 'Sound on' | 'No sound' and the mode label; 'Auto' for auto; unknown parts are left out
export const MODE_LABEL: Record<string, string>;            // refs 'From references', frames 'From frames', text 'Text only', edit 'Video edit'
export function refName(u: RefUse): string;                 // '@Image1' (ord + 1), '@Video2', '@Audio1', 'Start frame', 'End frame', 'Source video'
export function failText(row: Row): { short: string; long: string };
// ListView.tsx
export function ListView(props: { info: AppInfo; index: TileIndex; rev: number; listKey: string; cols: number; selectedId: number | null; onSelect(id: number): void }): JSX.Element;
```

- `failText`: `content_policy` + `real_person` → "Refused" / "A reference looks like a real person, so the model refused it. Swap that reference and try again."; other `content_policy` → "Refused" / "The model refused this prompt or one of its references. Change it and try again."; `timeout` → "Timed out" / "It took too long and was stopped. Reuse the prompt to try again."; anything else → "Failed" / "Something went wrong on the way. Reuse the prompt to try again."
- A row (`.row`, `.sel` when selected, keyed by id) as the mockup's `rowHTML`: thumbnail (poster, small ring, or alert icon), the prompt on two lines with `@` mentions marked, the tags of `metaTags(row, false)` plus the red tag `failText(row).short` when failed, up to five reference thumbnails (a music icon for audio), and at the right the time (`clock`) or the percent while running. Until its `Row` is loaded a row shows the thumbnail and the time only. Only rows within 600 px of the viewport are in the DOM; day headings as in the mockup. The scroll anchor is kept by id under the same `listKey` rule as the wall. Up and Down move the selection by one row.

- [ ] **Step 1: Write the failing tests**

```ts
// listLayout.test.ts
test('rows stack under day headings', () => {
  const ix = parseTileIndex(encodeTiles([rec(3, 86400 * 2 + 10), rec(2, 86400 * 2 + 5), rec(1, 86400 + 5)]));   // two days
  const l = layoutList(ix, 4, 0);
  expect(l.rowH).toBe(108 + 16);
  expect(Array.from(l.y)).toEqual([44, 44 + 126, 44 + 126 * 2 + 44]);
  expect(l.height).toBe(44 + 126 * 2 + 44 + 124);
  expect(visibleRows(l, 0, 100)).toEqual([0, 1]);
  expect(layoutList(parseTileIndex(encodeTiles([])), 4, 0).height).toBe(0);
});
// record.test.ts
test('settings survive old and broken JSON', () => {
  expect(readSettings(row({ params_json: '{"seed":3}', resolution: 1, duration_ms: 8000, mode: 'text' }))).toEqual({ duration: 8, aspect_ratio: null, resolution: '720p', sound: null, mode: 'text' });
  expect(readSettings(row({ params_json: 'not json', resolution: 0, duration_ms: 0, mode: 'refs' })).resolution).toBe('480p');
  expect(metaTags(row({ params_json: '{"duration":"auto","aspect_ratio":"auto","resolution":"480p","sound":false}', mode: 'edit' }), true)).toEqual(['480p', 'Auto', 'Auto', 'No sound', 'Video edit']);
  expect(refName({ role: 'image', ord: 1, file: anyFile })).toBe('@Image2'); expect(refName({ role: 'start', ord: 0, file: anyFile })).toBe('Start frame');
  expect(failText(row({ error_code: 'content_policy', error_reason: 'real_person' })).short).toBe('Refused');
  expect(failText(row({ error_code: 'weird', error_reason: null })).short).toBe('Failed');
});
```

```tsx
// ListView.test.tsx (rows mocked; jsdom: give the scroller a clientHeight of 800 through a stubbed getter)
test('a row shows the prompt, the settings, the references and the time', async () => {
  // row 5: prompt "@Image1 waves", params 480p / 10 / 9:16, two image refs and one audio ref
  // expect a <mark> with "@Image1", tags "480p" "10s" "9:16", two img.mini and one .mini.aud, and the clock text
});
test('rows() is asked once for the window, not per row', async () => { /* 500 items: rows called once with at most 30 ids */ });
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/history src/lib/record.test.ts` — FAIL.
- [ ] **Step 3: Implement.** `HistoryPanel` shows `ListView` when `useView().layout === 'list'`.
- [ ] **Step 4: Run and see them pass.** `npm test` and `npm run build` in `app/` — PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(history): list layout"`

---

### Task 15: Composer rules and state in TypeScript

**Files:**
- Create: `app/src/lib/manifest.ts`, `app/src/lib/mentions.ts`, `app/src/state/composer.ts`
- Test: `app/src/lib/manifest.test.ts`, `app/src/lib/mentions.test.ts`, `app/src/state/composer.test.ts`

**Interfaces:**
- Consumes: `models`, `refFiles`, `RefFile`, `Row`, `GenerateRequest` (ipc); `readSettings` (Task 14); `loadPref` / `savePref`; `fixtures/composer_cases_v1.json` (import it by relative path; `resolveJsonModule` is on in the Tauri template, check `tsconfig.json`).
- Produces:

```ts
// manifest.ts — interfaces Manifest, ModeDef, InputDef, ParamDef, Lock, ModelView mirror Task 5 field for field
export interface RefMeta { role: string; kind: string; duration_ms: number }
export interface RuleRequest { mode: string; prompt: string; params: Record<string, unknown>; refs: RefMeta[] }
export type RuleResult = { ok: { mode: string; params: Record<string, string | number | boolean> } } | { problem: { code: string; message: string } };
export function normalize(m: Manifest, caps: string[], req: RuleRequest): RuleResult;      // the same checks, order and sentences as the Rust normalize
export type ParamValue = string | number | boolean;
export interface Draft { tab: 'create' | 'edit'; mode: 'refs' | 'frames'; refs: RefFile[]; start: RefFile | null; end: RefFile | null; source: RefFile | null;
  prompt: string; params: Record<string, ParamValue> }
export function emptyDraft(m: Manifest): Draft;                 // tab create, mode refs, every param at its default
export function effectiveMode(d: Draft): 'text' | 'refs' | 'frames' | 'edit';   // edit tab -> edit; frames with a start frame -> frames; refs with at least one -> refs; else text
export interface Tagged { file: RefFile; role: 'image' | 'video' | 'audio'; tag: string }   // tag 'Image1', 'Video1', ...
export function tagged(d: Draft): Tagged[];                     // the refs the current tab uses (edit: images only), numbered per kind in order
export function picks(d: Draft): { role: string; file: RefFile }[];   // what the effective mode sends, in order: source | start, end | refs
export interface CellView { param: ParamDef; value: ParamValue; text: string; locked: boolean; lockHint: string | null }
export function cellViews(v: ModelView, d: Draft): { cells: CellView[]; more: CellView[]; moreText: string; prompt: CellView[] }
// text: '10s', 'Auto', '9:16', '480p'; a locked cell shows the lock's value; `more` holds only params whose `needs` is in caps; moreText 'Default' or '<n> on'
export function toRequest(v: ModelView, d: Draft, projectId: number): { req: GenerateRequest } | { problem: string };   // normalize first; problem = its sentence
// mentions.ts
export interface Part { text: string; kind: 'plain' | 'ok' | 'bad' }
export function highlight(text: string, tags: string[], words: string[]): Part[];   // '@Image1' ok when in tags; '@Image9' bad when 'Image' is one of words; other @words plain
export function atTrigger(text: string, caret: number): boolean;                     // the character before the caret is '@' at the start or after white space
export function insertMention(text: string, caret: number, tag: string, typed: boolean): { text: string; caret: number };   // the mockup's insertMention
export function renumber(text: string, word: string, removed: number): string;       // '@Image<n>' with n > removed becomes n - 1; '@Image<removed>' is left as it is
// state/composer.ts
export const useComposer: UseBoundStore<StoreApi<{
  model: ModelView | null; draft: Draft; flash: number;
  init(): Promise<void>;                              // models()[0]; then the saved draft (prefs key 'draft': ids only), its files via refFiles, missing ones dropped
  setTab(tab: 'create' | 'edit'): void; setMode(mode: 'refs' | 'frames'): void; setPrompt(text: string): void; setParam(id: string, value: ParamValue): void;
  addFiles(files: RefFile[], target: 'auto' | 'refs' | 'start' | 'end' | 'source'): string | null;   // null, or one sentence saying what was not taken
  removeRef(index: number): void;                     // index into draft.refs; renumbers the prompt's mentions of that kind
  clearSlot(slot: 'start' | 'end' | 'source'): void;
  updateFile(file: RefFile): void;                    // after a probe: replaces the file with the same id wherever it sits
  loadFrom(row: Row): void;                           // Reuse; flash + 1
}>>;
```

- `addFiles` routing. `start` / `end` / `source`: the first file of the right kind fills the slot (replacing what was there); a wrong kind → "A frame must be an image." / "The source must be a video.". `refs` and `auto` in References mode: each file is appended while its kind is under the manifest's `max`, else the `too_many` sentence. `auto` in Frames mode: images fill the start frame, then the end frame; with both set → "Both frames are set. Remove one first."; other kinds → "Frames take images only.". `auto` on the Edit tab: a video fills an empty source; images go to the references; anything else → "Edit video takes one source video and reference images.". Files after the first refusal are still tried; the first refusal's sentence is returned.
- `loadFrom`: tab and mode from `row.mode` (edit → edit tab; frames → frames; refs and text → refs); refs, start, end, source from `row.refs` by role; each setting that `readSettings` gives replaces the draft's (a null leaves it; a stored ratio of `auto` leaves it); the prompt is replaced.
- The draft is saved (debounced 300 ms) on every change.

- [ ] **Step 1: Write the failing tests**

```ts
// manifest.test.ts (model = { manifest: <the JSON of crates/core/manifests/seedance-2.5.json, imported>, caps: full })
test('every shared case holds', () => {
  expect(cases.length).toBe(16);
  for (const c of cases) {
    const r = normalize(model.manifest, c.caps, c.req);
    if (c.ok) expect(r, c.name).toEqual({ ok: c.ok }); else expect('problem' in r && r.problem.code, c.name).toBe(c.problem);
  }
});
test('the mode follows what is filled in', () => {
  const d = emptyDraft(model.manifest);
  expect(effectiveMode(d)).toBe('text');
  expect(effectiveMode({ ...d, refs: [img(1)] })).toBe('refs');
  expect(effectiveMode({ ...d, mode: 'frames', refs: [img(1)] })).toBe('text');          // frames mode without a start frame
  expect(effectiveMode({ ...d, mode: 'frames', start: img(2) })).toBe('frames');
  expect(effectiveMode({ ...d, tab: 'edit' })).toBe('edit');
});
test('cells come from the manifest and lock in frames and edit', () => {
  const d = emptyDraft(model.manifest);
  expect(cellViews(model, d).cells.map((c) => [c.param.label, c.text])).toEqual([['Duration', '10s'], ['Aspect ratio', '9:16'], ['Quality', '480p']]);
  const f = cellViews(model, { ...d, mode: 'frames', start: img(1) }).cells[1];
  expect([f.text, f.locked, f.lockHint]).toEqual(['Auto', true, 'Follows the frame or the source video']);
  expect(cellViews({ ...model, caps: [] }, d).more).toEqual([]);
  expect(cellViews(model, { ...d, params: { ...d.params, web_search: true } }).moreText).toBe('1 on');
  const extra = { ...model, manifest: { ...model.manifest, params: [...model.manifest.params, { id: 'style', label: 'Style', kind: 'enum', options: ['film', 'phone'], default: 'film', place: 'cell', presets: [] }] } };
  expect(cellViews(extra, emptyDraft(extra.manifest)).cells.at(-1)!.text).toBe('film');   // a new parameter needs no new screen code
});
test('tags and picks', () => {
  const d = { ...emptyDraft(model.manifest), refs: [img(1), vid(2), img(3), aud(4)] };
  expect(tagged(d).map((t) => t.tag)).toEqual(['Image1', 'Video1', 'Image2', 'Audio1']);
  expect(picks({ ...d, tab: 'edit', source: vid(9) }).map((p) => p.role)).toEqual(['source', 'image', 'image']);
  expect(toRequest(model, { ...d, prompt: '' }, 1)).toEqual({ problem: 'Write a prompt first.' });
});
// mentions.test.ts
test('mentions follow their files when one is removed', () => {
  expect(renumber('@Image1 holds @Image2 near @Image3 and @Video2', 'Image', 1)).toBe('@Image1 holds @Image1 near @Image2 and @Video2');
  expect(highlight('@Image1 and @Image4, mail @home', ['Image1', 'Image2'], ['Image', 'Video', 'Audio']).filter((p) => p.kind !== 'plain'))
    .toEqual([{ text: '@Image1', kind: 'ok' }, { text: '@Image4', kind: 'bad' }]);
});
test('typing and inserting', () => {
  expect(atTrigger('hello @', 7)).toBe(true); expect(atTrigger('a@', 2)).toBe(false); expect(atTrigger('@', 1)).toBe(true);
  expect(insertMention('hello @', 7, 'Image1', true)).toEqual({ text: 'hello @Image1 ', caret: 14 });
  expect(insertMention('hello', 5, 'Image1', false)).toEqual({ text: 'hello @Image1 ', caret: 14 });
});
// composer.test.ts
test('removing a reference keeps the other mentions on their files', () => {
  // refs [imgA, imgB], prompt "@Image1 hugs @Image2"; removeRef(0) -> refs [imgB], prompt "@Image1 hugs @Image1"; toRequest is ok
  // refs [imgA], prompt "@Image1 waves"; removeRef(0) -> prompt unchanged and toRequest gives "The prompt mentions @Image1, but there is no such reference."
});
test('files go where the mode expects them', () => {
  // References: 30 images then one more -> "That is the limit: 30 images per video."; Frames + auto: two images fill start then end, a third -> "Both frames are set. Remove one first."
  // Edit + auto: [video, image, audio] -> source set, one ref, returns "Edit video takes one source video and reference images."; target 'start' with a video -> "A frame must be an image."
});
test('reuse brings back what the row holds and keeps the rest', () => {
  // a frames row with start + end and params {duration:"auto",aspect_ratio:"auto",resolution:"720p",sound:false}: tab create, mode frames, both frames, duration 'auto', resolution '720p', sound false, ratio unchanged
  // a phase 1 row with params '{"seed":1}', mode "refs", no refs: prompt replaced, params unchanged apart from resolution and duration read from the row
});
test('the draft survives a restart and drops files that are gone', async () => { /* savePref then init() with refFiles resolving one of two ids */ });
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/lib/manifest.test.ts src/lib/mentions.test.ts src/state/composer.test.ts` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run and see them pass.** `npm test` in `app/` — PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(composer): rules, mentions and state"`

---

### Task 16: Composer controls and Generate

**Files:**
- Create: `app/src/composer/Composer.tsx`, `app/src/composer/ParamCells.tsx`, `app/src/composer/PromptBox.tsx`, `app/src/composer/useGenerate.ts`
- Modify: `app/src/project/ProjectPage.tsx`
- Test: `app/src/composer/Composer.test.tsx`

**Interfaces:**
- Consumes: `useComposer`, `cellViews`, `toRequest`, `highlight`, `tagged` (Task 15); `generate` (ipc); `useHistory().showNew`, `useUi`; `Pop`, `Opt`, `Tog`, `Range`, `Icon`.
- Produces:

```ts
export function Composer(props: { info: AppInfo; projectId: number }): JSX.Element;   // aside#composer.composer.panel; class `flash` for one second whenever useComposer().flash changes
export function useGenerate(projectId: number): () => Promise<void>;
// PromptBox renders textarea#prompt over div.mirror (mentions as <mark>, a bad one with class "bad" in the danger colour) and the foot row; Task 17 adds the mention popup to it
```

- Structure, top to bottom, as the mockup: tabs "Create video" / "Edit video"; the model card ("Model", the manifest's `name`, on a plain `--fill` card with the mockup's left-to-right dark gradient and no picture); the References / Frames switch (Create only); the source card (Edit only), the references card (References mode and Edit), the frames card (Frames mode) — empty placeholders with those class names until Task 17; the prompt card (label "Prompt", placeholder "Describe the shot. Type @ to use a reference."); the foot row with the "Reference" chip (`#mentionBtn`, Task 17) and one chip per `prompt`-placed boolean parameter ("Sound on" / "Sound off", `aria-pressed`); the cells; and the fixed foot with `#genBtn` "Generate" (`title="Ctrl + Enter"`).
- Cells are drawn from `cellViews`: one `.cell` per `cell`-placed parameter (small label, value, chevron), then a "More" cell (value `moreText`) only when `more` is not empty. A locked cell is `disabled` with `title` = the lock's hint. Popovers open beside the composer: `int_or_auto` → the slider `min`..`max` with the value at its right, the `presets` as chips (`auto` reads "Auto", numbers with the unit), and the hint; `enum` → one `Opt` per option (`auto` reads "Auto"; `aspect_ratio` options get the mockup's ratio glyph) that sets the value and closes; More → one `Tog` per parameter with its hint.
- `useGenerate`: `toRequest`; a problem → `useUi().say(problem)` and, for `prompt_empty`, focus on the prompt. Otherwise `generate(req)`; a `problem` in the answer is said the same way; an id → `useHistory().showNew(id)` and `useUi().refreshRunning()`; a rejected call → say "That could not be saved. Try again." The button is never disabled and never waits: each press starts its own call. The prompt and settings stay as they are.
- `ProjectPage` calls `useComposer().init()` once and runs `useGenerate` on Ctrl+Enter (and Cmd+Enter) wherever the focus is on this page.

- [ ] **Step 1: Write the failing tests** (ipc mocked; the model is the built-in manifest with full caps)

```tsx
test('the controls come from the manifest', async () => {
  render(<Composer info={info} projectId={1} />);
  expect(await screen.findByText('Seedance 2.5')).toBeTruthy();
  expect(screen.getAllByRole('button').filter((b) => b.classList.contains('cell')).map((b) => b.textContent)).toEqual(['Duration10s', 'Aspect ratio9:16', 'Quality480p', 'MoreDefault']);
  // with caps [] there is no More cell
});
test('frames and edit lock the ratio', async () => {
  // click "Frames" -> the Aspect ratio cell is disabled, reads "Auto", title "Follows the frame or the source video"; click "Edit video" -> the same, and the References / Frames switch is gone
});
test('choosing values', async () => {
  // Quality -> "720p" closes the popover and the cell reads 720p; Duration -> chip "Auto" -> the cell reads Auto; More -> "Web search" on -> the cell reads "1 on"; "Sound on" click -> "Sound off"
});
test('Generate says what is missing and never locks', async () => {
  // empty prompt -> the toast store says "Write a prompt first.", generate not called
  // prompt "A dog runs." and generate resolving after 1 s: click Generate twice and press Ctrl+Enter once -> generate called 3 times before any resolves, the button was never disabled
  // each resolved id -> useHistory.showNew called with it; a resolved { id: null, problem } -> its message is said
});
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/composer` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify.** `npm test` and `npm run build` — PASS. In `npm run tauri dev -- -- --simulate --db ../dev-data/takes-dev.db --media ../dev-data/store`: type a prompt, press Ctrl+Enter three times fast: three tiles appear at the top, count up and finish; "N generating" follows; a prompt with `#fail` ends as "Refused". Close the app.
- [ ] **Step 5: Commit.** `git commit -m "feat(composer): controls from the manifest and Generate"`

---

### Task 17: References: picker, drop, paste, slots and the mention popup

**Files:**
- Create: `app/src/composer/RefsCard.tsx`, `app/src/composer/Slots.tsx`, `app/src/composer/intake.ts`, `app/src/composer/probe.ts`
- Modify: `app/src/composer/Composer.tsx`, `app/src/composer/PromptBox.tsx`, `app/package.json` (`"@tauri-apps/plugin-dialog": "2.8.4"`, exact), `app/src-tauri/Cargo.toml` (`tauri-plugin-dialog = "=2.8.4"`), `app/src-tauri/src/lib.rs` (`.plugin(tauri_plugin_dialog::init())`), `app/src-tauri/capabilities/default.json` (`dialog:allow-open`, `core:webview:default` for drag and drop events if not already granted)
- Test: `app/src/composer/intake.test.ts`, `app/src/composer/probe.test.ts`, `app/src/composer/RefsCard.test.tsx`, `app/src/composer/PromptBox.test.tsx`

**Interfaces:**
- Consumes: `useComposer` (`addFiles`, `removeRef`, `clearSlot`, `updateFile`), `tagged`, `insertMention`, `atTrigger` (Task 15); `refAddPaths`, `refAddBytes`, `refSetProbe`, `refUrl`, `refThumbUrl` (Task 6); `useUi` (`say`, `showRef`).
- Produces:

```ts
// intake.ts
export type Target = 'auto' | 'refs' | 'start' | 'end' | 'source';
export const EXTENSIONS: Record<'image' | 'video' | 'audio', string[]>;    // png jpg jpeg webp | mp4 mov webm | mp3 wav m4a
export function pickFiles(kind: 'image' | 'video' | 'audio', multiple: boolean): Promise<string[]>;   // the dialog plugin's open() with that filter; [] when cancelled
export function takePaths(info: AppInfo, paths: string[], target: Target): Promise<void>;   // refAddPaths -> addFiles -> probes; says the first refusal (a file's own error first)
export function takePasted(info: AppInfo, files: File[], target: Target): Promise<void>;    // refAddBytes per file, then as takePaths
export function targetAt(el: Element | null): Target;       // the closest [data-drop] value, else 'auto'
// probe.ts
export interface Probe { width: number; height: number; duration_ms: number; thumb: Uint8Array | null }
export const PROBE_TIMEOUT_MS = 5000;
/** Loads the file in a media element that is never attached to the document (crossOrigin 'anonymous'). Video: size, length and one frame
 *  (at 0.1 s, drawn to a canvas at most 384 px on the long side, exported as WebP). Audio: the length. Any error or the timeout gives zeros and no thumbnail. */
export function probeMedia(url: string, kind: 'video' | 'audio'): Promise<Probe>;
```

- References card (References mode and the Edit tab), as the mockup: empty → the large button "Add references" / "Images, video or audio"; otherwise a 4-column grid, first the dashed add tile ("Add a reference"), then one tile per reference with its thumbnail (music icon for audio, the film icon for a video without a thumbnail), the play badge on videos, the tag (`Image1`…) and a remove button "Remove `<tag>`". The add button opens "Add a reference" with Image / Video / Audio, each showing "`<n>` of `<max>`" (on the Edit tab only Image); choosing one opens the file dialog (several files allowed). Clicking an image or video tile shows it in the preview: `useUi().showRef({ src, label: '@' + tag })` with the original for an image and the thumbnail for a video.
- Slots (`.slot`, `data-drop="start" | "end" | "source"`): empty → plus icon, the input's `label` and `hint`; click opens the dialog for one file. Filled → the thumbnail, the label as tag, and "Remove `<label>`".
- Drop: `getCurrentWebview().onDragDropEvent`; on `drop`, the element under the pointer (`document.elementFromPoint` with the position divided by `devicePixelRatio`) gives the target through `targetAt`; a drop outside `#composer` is ignored; while files hover over the composer it carries the class `dropping` (2 px accent outline). Paste: a `paste` event anywhere on the project page whose clipboard holds files goes to `takePasted(..., 'auto')`; pasted text in the prompt is left alone.
- After a video or audio file is added, `probeMedia(refUrl(info, file), kind)` runs and its result goes to `refSetProbe` and `updateFile`; a probe with zeros is not sent.
- Mention popup (in `PromptBox`): opens beside the composer when `atTrigger` is true after a key press, and from the "Reference" chip. It lists `tagged(draft)` with thumbnail and "@`<tag>`". While it is open from typing, Up and Down move the highlight, Enter or Tab inserts, Escape or any other key closes it. In Frames mode it shows "Frames use only the start and end frame. Switch to References to mention files in the prompt."; with no references "Add a reference first, then mention it in the prompt."

- [ ] **Step 1: Write the failing tests** (the dialog plugin, `@tauri-apps/api/webview` and ipc are mocked)

```ts
// intake.test.ts
test('a bad file does not sink the good ones', async () => {
  refAddPathsMock.mockResolvedValue([{ name: 'a.png', file: img(1), error: null }, { name: 'notes.txt', file: null, error: 'That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio.' }, { name: 'b.jpg', file: img(2), error: null }]);
  await takePaths(info, ['a.png', 'notes.txt', 'b.jpg'], 'auto');
  expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([1, 2]);
  expect(useUi.getState().toast).toMatch(/not supported/);
});
test('a dropped file goes to the slot under the pointer', () => {
  document.body.innerHTML = '<div id="composer"><div data-drop="end"><span id="x"></span></div><p id="y"></p></div>';
  expect(targetAt(document.getElementById('x'))).toBe('end'); expect(targetAt(document.getElementById('y'))).toBe('auto'); expect(targetAt(null)).toBe('auto');
});
test('a video is probed and its length is stored', async () => { /* takePaths with one video: probeMedia mocked to 720x1280, 8000 ms, a thumb -> refSetProbe(id, 720, 1280, 8000, [...]) and updateFile with the answer */ });
// probe.test.ts: a stubbed HTMLMediaElement that fires 'error' -> zeros and null; one that never fires -> zeros after PROBE_TIMEOUT_MS (fake timers); the element is never in document
```

```tsx
// RefsCard.test.tsx
test('the add menu counts and opens the right dialog', async () => {
  // two images in the draft: "Add a reference" -> the row "Image" shows "2 of 30"; click it -> open() called with multiple true and the image extensions
});
test('removing renumbers the tags', async () => { /* [img, vid, img] -> tags Image1 Video1 Image2; "Remove Image1" -> tags Video1 Image1 */ });
// PromptBox.test.tsx
test('typing @ offers the references and Enter inserts one', async () => {
  // draft with one image; type "hello @" -> the popup lists "@Image1"; press Enter -> the textarea holds "hello @Image1 "; a <mark> shows it in the mirror
  // in Frames mode the popup shows the Frames hint; with no references the "Add a reference first" hint; a mention with no file gets mark.bad
});
```

- [ ] **Step 2: Run and see them fail.** In `app/`: `npm install --save-exact @tauri-apps/plugin-dialog@2.8.4`, then `npm test -- src/composer` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Verify.** `npm test`, `npm run build`, `cargo check -p takes-app` — PASS. In `tauri dev` with `--simulate`: add two images with the picker, drop a third from Explorer onto the composer and one onto the End frame slot in Frames mode, paste a screenshot, add an MP4 (its tile gets a frame and the Edit tab accepts it as the source), remove the first image and watch the prompt's mentions follow.
- [ ] **Step 5: Commit.** `git commit -m "feat(composer): references by picker, drop and paste, slots and mentions"`

---

### Task 18: Preview panel: stage, record, Reuse and Download

**Files:**
- Create: `app/src/preview/PreviewPanel.tsx`, `app/src/preview/Stage.tsx`, `app/src/preview/RecordView.tsx`
- Modify: `app/src/player/Player.tsx` (optional `autoPlay` prop; the message stays), `app/src/project/ProjectPage.tsx`
- Test: `app/src/preview/PreviewPanel.test.tsx`

**Interfaces:**
- Consumes: `useHistory` (`selectedId`, `index`, `rev`, `refresh`), `cachedRow` / `loadRows` (Task 14), `readSettings`, `metaTags`, `refName`, `failText`, `MODE_LABEL` (Task 14), `useComposer().loadFrom` (Task 15), `download` (ipc), `useUi` (`refPreview`, `showRef`, `say`), `Player`, `mediaUrl`, `refUrl`, `refThumbUrl`, `highlight`, `dayLabel`, `clock`, `mmss`.
- Produces:

```ts
export function PreviewPanel(props: { info: AppInfo; playerRef: React.Ref<PlayerHandle> }): JSX.Element;   // aside.insp > div.i-scroll > Stage (full panel height) + RecordView
```

- The row of the selected video is loaded with `loadRows` and loaded again whenever a merge touches the selected id (so a video that finishes while selected switches from the ring to the player without a click).
- Stage, by state, as the mockup's `renderInsp`:
  - nothing selected: the film icon, "Nothing selected", "Pick a video from the history to watch it here."
  - queued or running: the large ring, "`<n>`% Generating" (queued: "Queued"), "You can send the next prompt while this one runs.", and the Reuse button only.
  - failed: the alert icon, `failText(row).short` and `.long`, and the Reuse button only.
  - done: the poster as a blurred backdrop (`img.amb`), the `Player` on the proxy (`object-fit: contain`; a 9:16 video fills a panel of the default width exactly), the two round buttons `#reuseBtn` ("Reuse prompt and settings") and `#dlBtn` ("Download", with the dot `.done` when downloaded), the centre play / pause button, and the bottom bar with "`0:03 / 0:10`", the "Details" button (scrolls the record into view) and the progress line. The video starts on selection, loops, and a click on the stage or Space toggles it. No other control sits on the video.
  - a reference preview (`useUi().refPreview`): the image over its blurred copy, the label chip (for example "@Image1") and one round button "Back to the video" (also Escape); selecting another video leaves it.
- Record (below, on scroll): "Prompt" with mentions marked; the tags of `metaTags(row, true)` plus the red short reason when failed; "References" with a 64 px thumbnail and `refName` each (images and videos open in the reference preview; audio shows the music icon and does nothing); then the lines: clock icon "`<dayLabel>`, `<clock>`"; for a done video, folder icon "Not in Drive yet"; when downloaded, download icon "Downloaded to `<download_path>`".
- Reuse: `useComposer().loadFrom(row)` and say "Prompt and settings are back in the composer." Download: `download(id)`; on success say "Saved to `<folder of the returned path>`" and `refresh([id])`; on failure say the returned sentence. A second press while the first runs is ignored.

- [ ] **Step 1: Write the failing tests** (ipc mocked; the history store filled directly)

```tsx
test('each state has its own stage', async () => {
  // no selection -> "Nothing selected"
  // a running row at 42 -> "42%" and "You can send the next prompt while this one runs."; #reuseBtn present, #dlBtn absent
  // a failed content_policy/real_person row -> "Refused" and the long sentence
  // a done row -> a <video> whose src ends with /proxy/<hash>.mp4, #reuseBtn and #dlBtn, and exactly two buttons inside .st-actions
});
test('a video that finishes while selected turns into the player', async () => {
  // selected running row; rows() next resolves the done row; useHistory.refresh([id]) -> a <video> is shown, the ring is gone
});
test('the record shows what was entered', async () => {
  // prompt with a <mark>, tags 720p / 8s / 16:9 / Sound on / From references, two reference buttons "@Image1" "@Image2", "Not in Drive yet"
  // clicking "@Image2" -> the label chip "@Image2" and "Back to the video"; that button returns to the video
});
test('reuse and download', async () => {
  // click #reuseBtn -> useComposer.draft.prompt is the row's prompt, the toast says "Prompt and settings are back in the composer."
  // download resolves "C:\\Temp\\Downloads\\Takes\\Clinic story\\2026-11-12_1432_9.mp4" -> toast "Saved to C:\\Temp\\Downloads\\Takes\\Clinic story", refresh called with [9]
  // download rejects "This video is not on this computer yet." -> that sentence is said
});
test('an old row with settings missing still shows and reuses', async () => { /* params_json '{"seed":1}': the tags show what the row has and Reuse does not throw */ });
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/preview` — FAIL.
- [ ] **Step 3: Implement.** `ProjectPage` replaces the bare `Player` with `PreviewPanel`, keeping the player ref for Space and the prefetcher. Count the `<video>` elements: the player, the prefetcher's one and the hover pool's two; nothing else is ever attached.
- [ ] **Step 4: Verify.** `npm test` and `npm run build` — PASS. In `tauri dev` with `--simulate`: select videos with the arrow keys, scroll the record, open a reference, press Reuse (the composer flashes and fills), press Download and find the file under `Downloads\Takes\<project>`.
- [ ] **Step 5: Commit.** `git commit -m "feat(preview): full-height stage, record, reuse and download"`

---

### Task 19: Bench on the new wall, and budget B7

**Files:**
- Modify: `app/src/bench/budgets.ts`, `app/src/bench/budgets.test.ts`, `app/src/bench/scenarios.ts`, `app/src/bench/Bench.tsx`, `tools/run-bench.mjs` (prints seven lines), `crates/client-db/src/requests.rs`, `crates/app-core/src/core.rs`, `app/src-tauri/src/lib.rs`, `app/src/lib/ipc.ts`, `README.md`
- Test: `app/src/bench/budgets.test.ts`, `crates/client-db/tests/requests.rs`

**Interfaces:**
- Consumes: `Wall` (`rev`, `listKey`), `mergeTiles`, `tilesFor`, the "Progress proof" project (Task 9).
- Produces:

```ts
// budgets.ts
export const BUDGETS = { /* the nine existing values, unchanged */ patchP95Ms: 20, patchOver50MsShare: 0.01, patchTiles: 50 } as const;
export interface Measured { /* as before, plus: */ patch: number[]; patchTiles: number; patchRemounted: boolean; patchScrollMoved: boolean }
export interface Verdict { id: 'B1' | 'B2' | 'B3' | 'B4' | 'B5' | 'B6' | 'B7'; pass: boolean; detail: string }   // evaluate returns seven; pickTransport needs all seven for 'scheme'
// scenarios.ts
export const PATCH_TICKS = 60; export const PATCH_EVERY_MS = 100; export const PATCH_COLS = 7;
```

```rust
impl Db { pub fn bump_running(&self, project_id: i64, step: u8) -> Result<Vec<i64>, DbError>; }   // progress = (progress + step) % 100 on the project's running rows; their ids
impl Core { pub fn bench_tick(&self, project_id: i64, step: u8) -> Result<Vec<i64>, String>; }     // the command `bench_tick` refuses outside bench mode
```

- B7 run, after the jumps and before the opens: load "Progress proof" into the bench wall at 7 columns, scroll position 0; remember the first rendered tile's element and `scrollTop`; then 60 times, 100 ms apart: `benchTick(projectId, 3)`, `tilesFor(projectId, noFilter, ids)`, `mergeTiles`, raise `rev`. Record every animation frame's time over the 6 s (`patch`), the smallest number of records a tick changed (`patchTiles`), whether the first tile's element was replaced (`patchRemounted`) and whether `scrollTop` changed (`patchScrollMoved`). Then load "Speed proof" again for the remaining steps.
- B7 passes when the p95 of `patch` is at most 20 ms, at most 1 % of frames are over 50 ms, `patchTiles >= 50`, and both flags are false.

- [ ] **Step 1: Write the failing tests**

```ts
// budgets.test.ts: extend `ok` with patch: Array(360).fill(16.7), patchTiles: 50, patchRemounted: false, patchScrollMoved: false
test('B7 passes clean and fails on each of its parts', () => {
  expect(evaluate(ok, 'scheme').map((v) => v.id)).toEqual(['B1', 'B2', 'B3', 'B4', 'B5', 'B6', 'B7']);
  expect(verdict(ok, 'B7')).toBe(true);
  expect(verdict({ ...ok, patch: Array(360).fill(21) }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patch: [...Array(350).fill(16.7), ...Array(10).fill(60)] }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchTiles: 49 }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchRemounted: true }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchScrollMoved: true }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patch: [] }, 'B7')).toBe(false);
  expect(pickTransport(ok)).toBe('scheme');
});
```

```rust
// requests.rs test: bump_running on a project with 3 running (progress 10, 50, 98), 1 done, step 3 -> returns the 3 ids, progress 13, 53, 1; the done row and other projects untouched
```

- [ ] **Step 2: Run and see them fail.** `npm test -- src/bench` and `cargo test -p takes-client-db` — FAIL.
- [ ] **Step 3: Implement.** Keep the six existing verdict rules and their wording unchanged.
- [ ] **Step 4: Verify.** `npm test`, `cargo test --workspace --exclude takes-app` — PASS. `npm run bench` in `app/` (do not touch the window): seven `PASS` lines and exit code 0. If B7 fails, read the report's `patch` samples before changing anything; the first things to check are a `Wall` re-layout on in-place merges and tiles re-rendering whose bytes did not change.
- [ ] **Step 5: Commit.** `git commit -m "feat(bench): progress patching budget B7 on the new wall"`

---

### Task 20: Walk-through, screenshots and results

**Files:**
- Create: `tools/walk/walk.mjs`, `tools/walk/lib.mjs`, `tools/walk/lib.test.mjs`, `tools/walk/shot.ps1`, `docs/phase2-results.md`, `docs/screens/phase2/*.png`
- Modify: `README.md`, `docs/plans/ROADMAP.md` (phase 2 row: add the plan's file name)

**Interfaces:**
- Consumes: the release app (`target/release/takes-app.exe`), `takes-seed`, the element ids and class names of Decision 1.
- Produces:

```js
// tools/walk/lib.mjs
export function cdpCall(ws, method, params);                 // one Chrome DevTools Protocol call over a WebSocket, resolved by message id
export function evalExpr(expression);                         // { method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }
export function waitFor(selector, timeoutMs = 10000);         // a JS expression that resolves true when the selector matches, false at the timeout
export function clickExpr(selector);                          // a JS expression that clicks the first match and returns whether one existed
export const STEPS;                                           // the list below: { name, run: [expressions], expect: selector, shot: file name | null }
```

- `walk.mjs` (run from the repository root): seeds a small data set if `dev-data/walk/takes.db` is missing (`takes-seed --db dev-data/walk/takes.db --media dev-data/walk/store --samples dev-data/samples/samples.json --items 300`); starts the app with `--simulate --db dev-data/walk/takes.db --media dev-data/walk/store --downloads dev-data/walk/downloads` and the environment variable `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223`; connects to the page listed at `http://127.0.0.1:9223/json`; runs `STEPS`; after each step with a `shot`, runs `shot.ps1`; prints one `PASS` or `FAIL` line per step; closes the app; exits 0 only when every step passed.
- `shot.ps1 -ProcessId <pid> -Out <png>`: finds that process's main window and saves it with `PrintWindow(hwnd, hdc, 2)` (the window's own content, including the web view). It never copies the screen: other windows hold private content. If the saved picture is black, save that step with the protocol's `Page.captureScreenshot` instead (the app's page only) and say so in the results.
- `STEPS`: (1) projects page: click the brand, expect `.pcard`, shot `01-projects.png`; (2) open "Joint drops UGC", expect `.tile`, shot `02-project.png`; (3) type a prompt into `#prompt`, click `#genBtn` three times, expect three `.tile.run` within 3 s and none left within 60 s, shot `03-generating.png` taken right after the clicks; (4) a prompt with `#fail`, expect a `.tile.fail`; (5) View → List, expect `.row`, shot `04-list.png`, then back to Masonry; (6) Filter → Hide failed, expect a chip "Failed hidden" and no `.tile.fail`, shot `05-filter.png` with the menu open, then clear; (7) select a done tile, click `#dlBtn`, expect one `.mp4` under `dev-data/walk/downloads/Takes/`; scroll `.i-scroll` to the record, shot `06-record.png`; (8) click `#reuseBtn`, expect `#prompt` to hold the selected video's prompt; (9) Edit video tab, expect the disabled Aspect ratio cell, shot `07-edit.png`.

- [ ] **Step 1: Write the failing test.** `tools/walk/lib.test.mjs` (Node's test runner): `evalExpr('1+1')` has the shape above; `waitFor('.tile')` and `clickExpr('#genBtn')` are strings that contain their selector JSON-encoded (a selector with a quote stays valid JavaScript: check with `new Function`); `STEPS` has nine entries with unique names and seven shots named `01` to `07`.
- [ ] **Step 2: Run and see it fail.** `node --test tools/walk/*.test.mjs` — FAIL: module not found.
- [ ] **Step 3: Implement** the three files (Node 24 has `WebSocket` and `fetch` built in; no packages).
- [ ] **Step 4: Run everything.** From the repository root: `cargo test --workspace --exclude takes-app`; in `app/`: `npm test`, `npm run build`, `npm run bench` (seven `PASS`); then `node tools/walk/walk.mjs` (nine `PASS`, seven PNG files in `docs/screens/phase2/`). Look at each PNG beside `design/mockup.html` opened at the same window size and fix what differs in layout, spacing, copy or colour before going on.
- [ ] **Step 5: Write `docs/phase2-results.md`:** the date and machine; the seven budgets of the new bench run in the table form of `docs/phase1-results.md`, with phase 1's numbers beside them; the walk-through's nine lines; the seven screenshots linked; what was decided in this plan's "Decisions" that the owner may want to overrule; what is still open (the run on an editor's laptop, hover by hand, anything the walk-through could not check). State plainly anything that failed or was not run. In `README.md` add the walk-through and simulator commands; in `ROADMAP.md` name this plan in the phase 2 row.
- [ ] **Step 6: Commit.** `git add tools/walk docs README.md bench/results && git commit -m "docs: phase 2 results, walk-through and screenshots"`
