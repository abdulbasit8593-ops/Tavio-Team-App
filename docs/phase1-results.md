# Phase 1 speed proofs: results

Measured on 2026-11-11 with `npm run bench` (from `app/`) on the development data: one project, "Speed proof", with 50,000 videos. The current run is `bench/results/2026-11-11_21-19-34.json`, made after the final review's fixes. Two earlier runs, `bench/results/2026-11-11_21-01-56.json` and `bench/results/2026-11-11_21-04-16.json`, are kept as history.

## Result in one line

All six budgets pass on the development computer, in all three runs, on both transports. No budget was changed and nothing had to be tuned. The spec asks for this proof on a mid-range laptop; that run is still open (see the end).

## The machine

| Item | Value |
|---|---|
| CPU threads | 16 |
| Memory | 16 GB |
| Screen | 2560x1600 |
| Window during the run | 1600x900 |
| Pixel ratio | 1 |
| Web view | Edge/Chrome 157 on Windows 10 |

This is the owner's development computer, not an editor's laptop.

## Budgets, current run, shipped transport (scheme)

| Budget | What it checks | Measured | Limit | Result |
|---|---|---|---|---|
| B1 | Scrolling fast through 50,000 videos: frame time | p95 6.2 ms, 0.00 % of frames over 50 ms (1651 frames) | p95 20 ms, under 1 % over 50 ms | PASS |
| B2 | Jumping far: tiles without a picture, poster time | 0 tiles without a placeholder, posters p95 25.9 ms (40 jumps) | 0 tiles, p95 300 ms | PASS |
| B3 | Opening the project: index and layout | index 70.7 ms, layout 8.1 ms (50,000 items) | 150 ms, 50 ms | PASS |
| B4 | Opening a video | p95 38.3 ms (36 opens) | 200 ms | PASS |
| B5 | Jumping inside a video (seek) | p95 59.2 ms (120 seeks) | 150 ms | PASS |
| B6 | Hover preview | p95 17.7 ms (60 hovers), at most 2 video elements at once, no video element left in a tile | p95 250 ms, at most 4 video elements | PASS |

(p95 means: 95 out of 100 attempts were at least this fast.)

## The two transports

The app ships with `scheme` (the app's own custom address). `loopback` (a small local web server inside the app) stays as the fallback. The spec names the custom scheme first, and its addresses stay the same across launches, so posters and videos the web view has cached are found again after a restart; the loopback address changes port and token every launch, and its server could run out of workers when video elements stopped reading (fixed now: one thread per request and 2 MiB per answer, but the scheme needs none of that).

| Run | Transport | Open p95 | Seek p95 | Hover p95 |
|---|---|---|---|---|
| 21-19-34 (current) | scheme (shipped) | 38.3 ms | 59.2 ms | 17.7 ms |
| 21-19-34 (current) | loopback | 29.9 ms | 79 ms | 23.5 ms |
| 21-04-16 (history) | scheme | 41.3 ms | 72.8 ms | 18 ms |
| 21-04-16 (history) | loopback | 30.2 ms | 66.9 ms | 21 ms |
| 21-01-56 (history) | scheme | 41.2 ms | 54.7 ms | 18 ms |
| 21-01-56 (history) | loopback | 29.9 ms | 72.5 ms | 22.2 ms |

Both transports are far inside the limits in every run, and the differences between them vary from run to run. The two earlier runs picked `loopback` under the old rule (more passing verdicts, then the lower open p95). The rule is now: `scheme` whenever it passes all six; otherwise the transport with more passing verdicts; on a tie, the lower open p95.

## What was changed

- `default_transport` in `app/src-tauri/src/lib.rs` is `scheme`. It was `loopback` for a short while after the first two runs.
- The loopback server answers every request on its own thread and caps every range answer at 2 MiB (`MEDIA_CHUNK` in `crates/media`, the same value the scheme uses).
- `bench_report` and `exit_app` refuse unless the app was started in bench mode.
- Nothing from the "if a budget fails" list was needed: the chunk size, `OVERSCAN` and the poster size are unchanged.

## Limits of these numbers

- Open times are warm-disk times. The development data is built from 14 sample clips (the run primed 13 proxy files), and the benchmark reads each one once before timing. A cold-disk open, where the file must first be read from the drive, was not measured.
- Posters were warm-disk too: 602 poster files stand behind the 50,000 tiles, so most poster loads hit files already read.
- B3 (index and layout) is a single sample per run, not a percentile.
- B4 times from setting the video source, not from the click. The real path adds one `rows` call and two renders before that.
- Hover was measured by calling the hover pool directly. Hover through the real mouse path was never tested.
- Hovers ran one at a time. The four-element cap was checked (never more than 2 video elements) but not stressed with many fast hovers.
- The numbers come from one fast computer (16 threads, 16 GB). A slower laptop will be slower.

## Requirements for later phases

- The server's ffmpeg step must keep a keyframe at least every second (`-g 30` at 30 fps). With longer gaps between keyframes the seek budget no longer holds.
- Commands become async, with a separate read connection to the database.
- Index updates key and select by video id and keep the scroll anchor.
- An unknown state must not empty the wall before the server sync has run.
- A Tile's `onError` must not hide a poster for good.

## Installer

`npm run tauri build` produced `target/release/bundle/nsis/Takes_0.1.0_x64-setup.exe`, 3.05 MiB (3,197,264 bytes). It was built but not installed on this computer, because installing changes the owner's system outside the project.

## Still open

1. Install the installer and start it. The window should open and show "No projects yet." The owner does this.
2. Hover a tile by hand in the installed app.
3. Run on an editor's laptop (the spec's mid-range laptop). Copy `target/release/takes-app.exe` and the `dev-data` folder to one editor's laptop, then run this there:

   `takes-app.exe --bench --db dev-data\takes-dev.db --media dev-data\store`

   Copy the report it writes back into `bench/results/`, and add that machine's numbers to this file.
