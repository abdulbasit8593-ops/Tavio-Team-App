# Phase 2 results: editor screens on local data

Checked on 2026-11-12 on the development computer (Windows 10, 16 threads, 16 GB, screen 2560x1600, app window 1600x900, pixel ratio 1, Edge/Chrome 157 web view). Everything runs on local data and the development simulator. Nothing here talks to a server.

## What was built

- Projects page: one card per project with covers, count, last video and a "generating" badge; search, sort, Active and Archived, New project, rename and archive.
- Project page: top bar with the project name, a running count and three panels (composer, history, preview) with draggable splitters.
- Composer: drawn from the model manifest. Create and Edit tabs, References and Frames modes, prompt with `@` mentions, Duration, Aspect ratio, Quality and More cells, and a Generate button (Ctrl+Enter works too). References come in by picker, drop or paste.
- History: the wall of tiles in masonry, plus a list layout. Filter (search, date, Hide failed, Downloaded) and View (layout, split by date, card size), with chips for active filters.
- Preview: full-height player, Reuse prompt and settings, Download, and the full record (prompt, settings, references, time, download path) below.
- Simulator: with `--simulate`, a request moves from queued to running to done on its own. `#fail` in the prompt makes it fail as refused; `#timeout` makes it fail as timed out.

## Speed proofs (bench)

Report: `bench/results/2026-11-12_04-41-04.json`. 50,000 videos in "Speed proof", picked transport `scheme` (the app's own address). All seven budgets pass.

| Budget | What it checks | Measured | Limit | Result | Phase 1 |
|---|---|---|---|---|---|
| B1 | Scrolling fast: frame time | p95 6.2 ms, 0.06 % of frames over 50 ms (1626 frames) | p95 20 ms, under 1 % | PASS | p95 6.2 ms |
| B2 | Jumping far: tiles without a picture, poster time | 0 tiles, posters p95 21.3 ms (40 jumps) | 0 tiles, p95 300 ms | PASS | 25.9 ms |
| B3 | Opening the project: index and layout | index 71.7 ms, layout 7.8 ms | 150 ms, 50 ms | PASS | 70.7 ms, 8.1 ms |
| B4 | Opening a video | p95 42.3 ms (36 opens) | 200 ms | PASS | 38.3 ms |
| B5 | Seeking inside a video | p95 72.3 ms (120 seeks) | 150 ms | PASS | 59.2 ms |
| B6 | Hover preview | p95 23.4 ms (60 hovers), at most 2 video elements | p95 250 ms, at most 4 | PASS | 17.7 ms |
| B7 | Fifty running videos moving on ten times a second for 6 s | frame p95 6.2 ms, 0.00 % over 50 ms (981 frames), 50 tiles changed per tick, no tile remounted, scroll did not move | p95 20 ms, under 1 % over 50 ms, at least 50 tiles per tick | PASS | new |

B7 note: it drives the history store's refresh directly. The path is `bench_tick`, then the store's merge (`tiles_for`, `mergeTiles`, `rev + 1`) that the change events use. The event hop from Rust to the page and the running count in the top bar are not part of the measurement. Each tick took 4 to 7 ms in the page (one 24 ms at the start).

The other transport, `loopback`, in the same run: open p95 39.4 ms, seek p95 72.7 ms, hover p95 23.8 ms. All seven budgets pass on it too. B1, B2 and B3 do not depend on the transport, so they are the same numbers.

The bench was not re-run in this task. These are the numbers from the run made at the end of the speed-proof task, on the same build (the only change since is this task's walk-through tools).

## Walk-through

`node tools/walk/walk.mjs` starts the built app with `--simulate` on a small data set (`dev-data/walk`, 300 videos in the speed project), a fresh web view profile and a debugging port, then clicks through the screens. Last run, all lines passed:

1. PASS projects page: the brand click shows the project cards.
2. PASS open "Joint drops UGC": tiles appear.
3. PASS three Generate clicks: three running tiles within 3 s, none left after about 10 s.
4. PASS a `#fail` prompt: a new failed tile appears.
5. PASS list view and back to masonry.
6. PASS Filter, Hide failed: the chip "Failed hidden" shows and no failed tile is left; cleared afterwards.
7. PASS Download a finished video: one `.mp4` landed under `dev-data/walk/downloads/Takes/` (the folder uses the app name).
8. PASS Reuse: the prompt box holds the selected video's prompt.
9. PASS Edit video tab: the Aspect ratio cell is disabled.
10. PASS close while a request is running (extra check): the window was closed with requests queued and running; the process ended after 0.3 s, the database passed `integrity_check`, and no row was half-written.

Also checked (`node tools/walk/native.mjs`, run twice): the Duration popover opens beside the composer, its left edge 8 px right of it and fully inside the window (`08-popover.png`). The native file picker opened from the Start slot, the file was entered into the dialog's own file name box and Open was pressed, and the Start slot showed the picture. PASS.

Screenshots are of the app window only, made with PrintWindow (no page-capture fallback was needed; none came out black). The screen was never copied. Layout, spacing and copy were compared with `design/mockup.html` at the same window size: three panels with the same proportions, same tabs, cells and Generate button. The screenshots use the synthetic test clips, so the pictures are colour bars, not people.

| File | What it shows |
|---|---|
| `docs/phase2-screens/01-projects.png` | Projects page |
| `docs/phase2-screens/02-project.png` | Project page, composer, history and preview |
| `docs/phase2-screens/03-generating.png` | Three requests running right after the clicks |
| `docs/phase2-screens/04-list.png` | List layout |
| `docs/phase2-screens/05-filter.png` | Filter menu open, "Failed hidden" chip |
| `docs/phase2-screens/06-record.png` | Preview scrolled to the record, after Download |
| `docs/phase2-screens/07-edit.png` | Edit video tab, Aspect ratio disabled |
| `docs/phase2-screens/08-popover.png` | Duration popover beside the composer |

## What failed or could not be checked

- Real file drag from Explorer onto the references card and onto the End slot: NOT checked, and the attempt failed. `tools/walk/native.mjs` starts a real OLE file drag (the same kind Explorer starts) from a small window of its own and releases it over the app's window. Both times the pointer was over the app, but the drop was refused (the drag ended with "no effect") and no file arrived. After the first refused drag the page also stopped answering the debugging port for a while. I did not find out whether the cause is the script's drag source (not Explorer) or the app's drop handling. This is open: please drop a file from Explorer onto both places by hand. Until then Task 17's unit tests are the only coverage of drop. Drop and paste intake still have no unit test of their own.
- Real generation: the simulator only reuses finished videos from the database. Nothing was generated by a real model. That needs phase 3's server and provider keys.
- Hover with a real mouse is still unchecked (see below).
- The speed proofs were run on the development computer, not an editor's laptop.

## Still open

1. Drop a real file from Explorer onto the references card and onto the End slot, by hand (see above).
2. Phase 1 items still open: run the bench on an editor's laptop (`takes-app.exe --bench --db dev-data\takes-dev.db --media dev-data\store`, copy the report back to `bench/results/`); install the installer and see "No projects yet."; hover a tile by hand in the installed app.
3. Real generation needs phase 3: the team server and the provider keys.
4. Deferred small items from the task reviews: a pasted `@` opens the mention popup; clicking a video tile without a thumbnail does nothing; a tile that is a button contains a button; the reference probe loads the whole file (use metadata only) and a probe timeout drops the known size and length.
