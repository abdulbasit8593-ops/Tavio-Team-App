# Takes — design (2026-11-11)

"Takes" is a working name (my call). It is a brand new project, separate from every earlier tool. Since 2026-11-14 the
app is called **Tavio Generator** wherever a person sees its name (decision 7 of
`plans/2026-11-14-manager-side.md`); "Takes" stays the repository's and the code's name.

Status: DRAFT, revision 2, for the owner's approval. Nothing is built. Clickable mockup: `../design/mockup.html`.

## 0. Revision 2: the owner's review (2026-11-11)

The owner rejected the first mockup. These are the owner's decisions; the sections below are updated to match.

- The app is for editors first and should look like Higgsfield's video page for now.
- No manager switch or manager screens in the app. Managers choose the model and provider elsewhere; the
  database still records everything so managers can look later.
- An editor sees only their own work.
- Pages: a projects page, then one project's page. No "All history" or "My history".
- History has Filter and View. Layouts: masonry and list (the Batches and Grid views are gone).
- The right-hand panel shows the video at the full height of the window. Its only buttons are Reuse and
  Download, as icons. The record is below, on scroll.
- Removed: ratings, pick / reject / redo, provider choice, every cost figure, the takes control (always one
  video per press), 1080p (only 480p and 720p).
- Colours and fonts were judged bad. The new look comes from Higgsfield's measured values and from public
  design skills (section 7a).

## 1. Intent

A team of video editors makes ad videos on Higgsfield, which is expensive. The same model (Seedance 2.5) is
cheaper through API resellers (Revana, Kie), but their web pages allow one video at a time and are slow.

Takes is an installable desktop app that is the team's own front end for those APIs:

- editors fire off many generations at once and scroll everything they ever made with no lag;
- every generation keeps exactly what was entered (prompt, every setting, reference files) and what it cost;
- everything is archived to the company's 30 TB Google Drive in folders any person can understand;
- managers decide which model and provider may be used and see what each person spent on which API;
- Claude Code can run whole projects through it while spending few tokens.

It will grow for years (more models, more providers, more features), so new models and providers must be
cheap to add.

## 2. Goals, non-goals, anti-goals

Goals (v1)
- Every Seedance 2.5 feature the two resellers expose (section 6), except what the owner left out of the
  editor app: 1080p, several takes per press, draft mode and MOV output.
- Many generations in flight at once, per editor and across the team.
- History that scrolls smoothly at 100,000+ items; preview that starts with no visible wait.
- A projects page and a project page; inside a project, prompt search, filters and a layout choice (masonry
  or list).
- Right-hand preview: the selected video at the full height of the window, its record below on scroll.
- Automatic Drive archive: video, prompt, settings, references.
- Two roles: editor and manager (plus admin = a manager who can also manage members and keys). The v1 app
  screens are for editors only; manager screens come later (section 7).
- Spend ledger per person, project, provider and model, recorded on the server from day one and never shown
  to editors; caps; provider keys never on laptops.
- A command-line tool and a Claude Code skill that drive everything.

Non-goals (v1)
- A video editor, captions, timelines.
- Image generation models (the provider layer allows them later).
- Client share links, comments threads, node canvases.
- Phone or web versions.
- Ratings, pick / reject / redo marks, a team-wide or all-projects history, a reference library and manager
  screens inside the editor app (removed by the owner on 2026-11-11).

Anti-goals (it has failed if)
- scrolling or preview stutters;
- a generation's inputs or cost can be lost or silently changed;
- an editor can see or copy a provider key;
- adding a model means rewriting screens;
- Claude needs long outputs or many calls for routine work.

## 3. The parts

```
 Editor laptop (Tauri 2 app)                  Team server (one small VPS)
 +------------------------------+             +-------------------------------------+
 | Web UI (React)               |   HTTPS     | API (Rust, axum): sign-in, roles,   |
 |   reads ONLY local SQLite    |<----------->|   policy, budgets, submit, changes  |
 | Rust core                    | changes +   | Postgres: truth, queue, ledger,     |
 |   local SQLite cache + FTS5  | live stream |   audit                             |
 |   media cache + media server |             | Workers: send to provider, poll,    |
 |   outbox (new requests)      |             |   download result, make poster +    |
 |   sign-in token in keychain  |             |   preview, upload to Drive,         |
 +------------------------------+             |   reconcile balances                |
 | `takes` CLI  <- Claude Code  |             | Media store: posters, previews,     |
 +------------------------------+             |   references (disk or object store) |
                                              +---------+---------------+-----------+
                                                        |               |
                                            Revana / Kie APIs     Google Drive (archive,
                                            (keys only here)      the 30 TB account)
```

Why a server: four requirements cannot be met without one — provider keys kept off laptops, shared live
history and spend, generations that finish and archive when a laptop is closed, and role checks that cannot be
bypassed. Expected cost is a small VPS (my estimate: $5–20 a month; not priced).

Why the laptop still feels instant: the UI never waits on the network. It reads a local SQLite copy of the
history and small local poster files. The server streams changes in.

## 4. Stack (my calls, from the research)

| Layer | Choice | Why |
|---|---|---|
| Desktop shell | Tauri 2 (Windows first; macOS later) | Owner's wish; small installer; Rust core |
| UI | React 19 + TypeScript + Vite | Largest stock of ready-made components |
| Components | shadcn/ui (Base UI) + Tailwind 4, cmdk, react-resizable-panels, dnd-kit, TanStack Table, shadcn charts | Reuse over building from scratch |
| History grid | Own row layout from stored sizes + TanStack Virtual | Exact heights, no measuring, exact scrollbar |
| Player | Native `<video>`, a pool of 2–4 elements | Never one player per tile |
| UI state | TanStack Query + Zustand | |
| Laptop data | SQLite (rusqlite, WAL, FTS5), keyset paging | |
| Media to UI | Own Rust media server (custom scheme, localhost fallback) with Range + cache headers | Tauri's built-in asset protocol is weak for video |
| Server | Rust (axum) + Postgres, Docker Compose, Caddy TLS | One language end to end; shared crates |
| Queue | Postgres table (`FOR UPDATE SKIP LOCKED`), per-provider throttles | |
| Media work | ffmpeg on the server: poster WebP, 360p H.264 hover preview, H.264 proxy, ThumbHash | Laptops only download small files |

Cargo workspace: `core` (types, model manifests; no IO), `providers` (one adapter per API), `server`,
`client-db`, `media`, `cli`, `src-tauri` (thin). `core` and `providers` have no Tauri types, so server, app
and CLI share them.

### Speed rules (hard requirements)

1. Grid tiles are a small poster `<img>` only. Never a `<video>` in a tile.
2. Each row carries a ThumbHash; it paints at once, so fast scrolling never shows blanks.
3. Width and height are stored per item; row layout is computed, not measured.
4. Posters are content-hashed files served with immutable caching.
5. Hover plays the 360p preview in a pooled player after ~100 ms; the poster stays until the first frame.
6. Opening an item plays the local H.264 proxy; neighbours are prefetched on arrow keys.
7. All MP4s are written with the index first (`+faststart`).
8. Three prototypes come before feature work: media server seek/first-frame time on Windows, a 50,000-item
   grid on a mid-range laptop, the hover pool. The plan must schedule these first.

## 5. Model and provider layer (how it grows)

- A **model manifest** is data: parameters (type, range, options, default, when visible), input kinds, rules
  between fields, and a price table per provider. The composer is drawn from the manifest.
- A **provider adapter** implements: `submit`, `poll`, `fetch_outputs`, `upload_reference`, `balance`,
  `estimate`, and maps the manifest's neutral field names to the provider's own names and defaults.
- New model on an existing provider = a manifest. New provider = one adapter + price rows.
- A model/provider pair cannot be switched on until it has a price (a missing price would escape budgets).

## 6. Seedance 2.5 — what the app exposes

Neutral field → Revana / Kie:

| App control | Values | Revana | Kie |
|---|---|---|---|
| Mode | Text · Frames · References · Edit video | by fields present | by fields present |
| Prompt | up to 20,480 chars (Kie limit) | `prompt` | `prompt` |
| Start frame | 1 image | `image_url` | `first_frame_url` |
| End frame | 1 image, needs a start frame | `end_image_url` | `last_frame_url` |
| Reference images | up to 30 | `image_urls` | `reference_image_urls` |
| Reference videos | up to 10, 30 s total | `video_urls` | `reference_video_urls` |
| Reference audio | up to 10, 30 s total | `audio_urls` | `reference_audio_urls` |
| Source video (edit) | one 4–30 s clip | `video_url` | reference video + prompt |
| Resolution | 480p · 720p in the app (both providers also sell 1080p; not offered in v1, owner's call) | `resolution` | `resolution` |
| Aspect ratio | adaptive, 9:16, 16:9, 1:1, 4:3, 3:4, 21:9 | `aspect_ratio` | `aspect_ratio` |
| Duration | 4–30 s, or Auto | `duration` (omit for edit) | `duration` (`-1` = auto) |
| Sound | on/off | `audio` (default off) | `generate_audio` (default on) |
| Takes | always 1 in the app: one press of Generate makes one video, and pressing again sends another while the first runs | 1 request | 1 request |
| Draft, then finalise at 1080p | Kie only; not in the editor app in v1 | — | `draft` + `seedance-2-5-draft` |
| Return last frame ("Save the last frame" under More) | Kie only | — | `return_last_frame` |
| MOV output | Kie only; not in the editor app in v1 | — | `output_format` |
| Web search (under More) | Kie only | — | `web_search` |
| Cost ceiling per job | Revana | `max_cost_usd` | — (server-side check) |

Rules the composer enforces: frames and references cannot be mixed; frames and edit lock the ratio to
adaptive; the app always sends sound explicitly (the two defaults differ). Editors do not choose the provider;
a manager's routing does. Options only one provider has appear under More only when the routed provider
supports them. References are mentioned in the prompt as `@Image1`, `@Video1`,
`@Audio1` in array order; spoken lines go in `{ }`.

Not exposed by either reseller for 2.5 (so not in v1): seed, fps, camera-fixed, watermark, negative prompt.

Prices used for estimates (USD per second, list prices fetched 2026-11-11; with video input in brackets):

| | 480p | 720p | 1080p |
|---|---|---|---|
| Revana | 0.09 (0.06) | 0.21 (0.15) | 0.52 (0.34) |
| Kie | 0.14 (0.085) | 0.315 (0.19) | 0.79 (0.475) |

These prices are a server-side setting for managers. Editors never see prices, estimates or spend anywhere in
the app (owner's call, 2026-11-11). The ledger records the provider's actual charge, not the estimate.

Provider behaviour the server must handle
- Kie returns HTTP 200 on errors (read `code`); deletes uploads after 24 h and results after 14 days; allows
  about 20 new tasks per 10 s; has no idempotency key; its callback signature does not cover the body, so the
  server re-reads the task before trusting it.
- Revana has real status codes, an `Idempotency-Key`, a free quote endpoint, no webhook on the main API
  (poll), failover to pricier routes (cap with `max_cost_usd`), and machine-readable refusals
  (`content_policy` + reason).
- So: the server keeps its own copy of every reference and re-uploads per run; downloads every result at once;
  a sweeper re-checks anything not archived.
- **Faces:** upstream refuses reference images/videos with real human faces, and AI-made realistic faces may be
  refused too. This must be tested on both providers with the team's real avatar references before the build
  is committed to (section 12).

## 7. Screens (revision 2: editors only)

The v1 app has two screens, both for editors, modelled on Higgsfield's video page. An editor sees only their
own work everywhere. These screens have no manager switch, no cost, no provider choice, no ratings and no
pick / reject / redo. The mockup (`../design/mockup.html`) shows both screens.

**Projects page**
- Every project is a card: a strip of its four latest videos, the name, how many videos it holds and when the
  last one was made, plus a badge while something in it is generating.
- Active / Archived switch, search by name, sort (last opened, name, most videos), New project.
- Card menu: Rename, Archive (Restore under Archived). Nothing is deleted.
- The app opens on the project used last. "Projects" in the top bar leads back here.

**Project page** (three regions across the full window width)

```
+--------------------------------------------+-----------+
| top bar: Projects / <project>   N running  |           |
+----------+---------------------------------+  Preview  |
| Composer | History          Filter   View  |  (full    |
|  320 px  |  wall of videos, newest first   |  height)  |
+----------+---------------------------------+-----------+
```

Composer (left, like Higgsfield's)
- Tabs: Create video, Edit video.
- Model card: Seedance 2.5 (one model at launch, so there is nothing to change yet).
- Create has two modes. References: up to 30 images, 10 videos and 10 audio clips, shown as thumbnails with
  their `@Image1`-style names. Frames: a start frame and an optional end frame. No references means text only.
- Edit: the source video, plus optional reference images.
- Prompt: typing `@` opens the list of references, and mentions are highlighted. Sound on/off sits under it.
- Four cells: Duration (4–30 s or Auto), Aspect ratio (Auto, 9:16, 16:9, 1:1, 3:4, 4:3, 21:9; locked to Auto
  for frames and edit), Quality (480p or 720p), More (Save the last frame, Web search; shown only when the
  provider a manager routed this model to supports them).
- Generate (Ctrl+Enter): one press makes one video. It never locks, so the next prompt can be sent while
  earlier ones run. The top bar shows how many are running.

History (centre)
- Only this project and only this editor, newest first.
- **View** follows Higgsfield's own View menu. Layout: Masonry (default; each tile keeps its video's own
  shape) or List (one row per video: thumbnail, prompt, settings, reference thumbnails, time). Split by date
  (on by default): one wall per day under a day heading; off gives one continuous wall with a chip naming the
  day in view. Card size: a slider from 2 to 7 columns (in List it sets the row height).
- **Filter** follows Higgsfield's Filter menu where it applies: search prompts (ours), Date (All time, Today,
  Last 7 days, Last 30 days), Hide failed, Downloaded. Active filters show as chips under the header with
  "Clear filters", and the button shows how many are on. A model checklist joins when there is more than one
  model. Left out: Liked (no ratings), Workspaces, a custom date range.
- A tile appears the moment Generate is pressed and shows progress. A failed one says why in plain words,
  for example "a reference looks like a real person".
- Hover shows length and quality, a click selects, and the arrow keys move the selection.

Preview (right)
- The selected video fills the whole height of the window. A 9:16 video fills the panel exactly; other shapes
  sit centred over a blurred copy of themselves. The panel's width follows the window height and can be dragged.
- Two icon buttons sit on the video and nothing else: **Reuse** (puts the prompt, settings and references back
  into the composer) and **Download**.
- A click or Space plays and pauses. Scrolling down shows the record: prompt, settings, references (click one
  to see it large), when it was made and where it is in Drive.
- It is also the image preview: clicking a reference in the composer shows it here.

Keyboard: arrows move, Space plays, Ctrl+Enter generates, Esc closes menus.

**Managers (not in these screens)**
Everything is still recorded on the server from day one (who made what, with which model and provider, and
what it cost), so managers can see it later. Until manager screens are designed, the model and provider
routing, prices, caps and the Drive connection are set on the server (a config file, or the CLI with a
manager token).

## 7a. Look and feel

Reference: Higgsfield's video page, measured from its live CSS on 2026-11-11. Page `#0F1113`, panel `#131517`,
fills white 5 %, borders white 10 %, text `#F7F7F8`, accent `#D1FE17` with `#14151A` text on it. Inter at
12–14 px and weight 500, 16 px / 600 on the Generate button. Radii 20 / 12 / 8 px, 8 px between panels,
composer 320 px wide.

A survey of other tools on the same day (Runway, Kling, Krea, Luma, Sora, Google Flow, Pika and Frame.io read
from their own CSS; Midjourney and Leonardo only from third-party extractions; Freepik not verified) found the
same pattern in the best-looking ones: a near-black neutral page, three or four surface steps a few percent
apart, 1 px low-contrast borders, one accent, one grotesk family at 12–14 px.

Ours keeps Higgsfield's structure, its lime and its font, on a grey scale built by the rules of public design
skills on GitHub (Anthropic frontend-design, impeccable, interface-design, ui-ux-pro-max, Vercel
web-interface-guidelines):

| Token | Hex | Use |
|---|---|---|
| page | `#0A0A0A` | window, history |
| panel | `#131313` | composer |
| fill, fill-hi | `#1C1C1C`, `#262626` | cards and controls; hover and selected |
| pop | `#222222` | menus |
| lines | `#1E1E1E`, `#2A2A2A`, `#3D3D3D` | soft, hairline, strong |
| text | `#EEEEEE`, `#AEAEAE`, `#8C8C8C` | primary, labels, meta (each at least 4.5:1 on its surface) |
| accent | `#D1FE17` (Higgsfield's lime), hover `#DCFF52`, text on it `#0A0A0A` | Generate, selection, focus, progress |
| accent-soft | `#2C3214` | `@mention` highlight |
| danger | `#FA6863` | failures |

Rules
- Greys carry no hue, so the chrome never tints the videos. Depth comes from lighter surfaces, not shadows.
- The accent is spent only on the primary action, selection, focus and progress.
- One font family everywhere (Inter, the font Higgsfield uses, weights 400–700): 12 px labels, 14 px text,
  values and menu rows, 16 px / 600 on Generate. No monospace, no all-caps labels.
- Radii: 20 px panels, 12 px cards, 8 px controls, 4 px video tiles. Motion only as feedback, under 200 ms.

## 8. Data (server, Postgres)

`users`, `projects`, `project_members`, `provider_accounts` (encrypted key), `model_policy`, `price_table`,
`ref_files` (hash, storage path, Drive id, w, h, kind), `batches`, `generations` (short id, key, batch, project,
user, actor human|agent, provider, model, mode, params JSON, prompt, state, provider task id, error code +
reason, timestamps, `seq`), `generation_refs` (role, order), `outputs` (kind original|proxy|preview|poster,
path, w, h, duration, thumbhash, Drive id, archived_at),
`usage_ledger`, `budgets`, `provider_balance_snapshots`, `audit_log`, `agent_tokens`.

- Every table has a rising `seq`; laptops pull `changes?after=<cursor>` and hold one live stream.
- States: queued → submitting → running → downloading → processing → archiving → done | failed | cancelled.
  The provider task id is saved the moment it is known; after a crash, running jobs resume polling and are
  never re-sent.
- Ledger rows are never edited: `hold` at submit (estimate), then `release` + `settle` at the provider's real
  charge, or `release` alone on failure. Caps are checked inside the submit transaction (settled + open holds).
  Hourly, provider balances are compared with the ledger; a mismatch writes a `drift` row and alerts managers.

## 9. Google Drive archive

- One connection: the 30 TB account is connected once by the owner; the refresh token stays encrypted on the
  server; scope `drive.file`; the server creates the archive root itself. Editors never sign in to Google.
  (On a personal account, files uploaded by editors' own accounts would count against the editors' storage.)
- Drive is the archive, not the player. The app plays local/proxy files.
- Layout:

```
Tavio Generator Archive/
  <Project name>/
    _index                      (Google Sheet: one row per generation: link, prompt, model, editor, created, id)
    _references/                <hash12>_<original name>     (each reference stored once per project)
    2026-11/
      2026-11-11/
        2026-11-11_1432_seedance25_sara_g8k3/
          g8k3.mp4
          g8k3_prompt.txt       (the prompt, readable in Drive preview)
          g8k3.json             (every setting, times, reference list with Drive links; no cost, my call,
                                 because editors can open Drive: cost and provider stay in the server ledger)
          references/           (shortcuts to the files in _references)
```

- Resumable uploads, checksum verified, retried with backoff; the app shows "archived" only after the check.
- The whole team shares Google's 750 GB/day upload limit; the server warns managers at 600 GB.
- Each video also gets the prompt in its Drive description and search text, so Drive search finds it.

## 10. Claude Code control

A CLI (`takes`) that talks to the same server API, plus one Claude Code skill. Nothing sits in Claude's
context until used. An MCP wrapper can be added later over the same operations.

Rules: short ids (`p12`, `b42`, `g8k3`) and the caller's own `key` per row; one-line or compact table replies;
`--json`/`--fields` only on request; lists paged (`--limit`, `--after`) with a total; files in and out as
paths; one-line errors that say the fix; `takes help <cmd>`.

| Command | Reply |
|---|---|
| `takes status` | `user=sara role=editor running=14 queued=86` (cost figures only with a manager token) |
| `takes models [id]` | models, or one model's parameters |
| `takes project new "<name>"` / `ls` | `p12` |
| `takes ref add <paths…>` | `r3a hero.png` (deduplicated by content) |
| `takes submit -p p12 -f shots.jsonl [--dry-run]` | `b42 n=240 est=$172.80 ok=238 rejected=2 -> rejected.tsv` |
| `takes wait b42 [--timeout 540]` | `b42 done=231 fail=7 running=2 spent=$166.32` |
| `takes ls -b b42 [--state fail]` | compact rows |
| `takes show g8k3` | one item in full |
| `takes sheet b42` | contact-sheet JPEG paths (about 12 videos × 3 frames each, labelled) |
| `takes retry b42 --failed [--set duration=6]` | `b43 n=7 est=$5.04` |
| `takes pull b42 --to <dir>` | `24 files -> <dir>` |
| `takes cost --by user\|project\|model --since 7d` | small table (manager token only) |
| `takes cancel <batch\|id>` | |

Manifest row: `{"key":"B012-a","prompt":"…","start":"frames/B012.png","duration":6,"ratio":"9:16"}`
with shared defaults in a header line; one row makes one video. `--dry-run` checks policy, budget and files
and returns only the rejected rows (plus the estimate for a manager token). Re-running a manifest never
double-spends (idempotent per batch + key). `est=` and `spent=` appear in replies only for a manager token.
Agent actions use a separate revocable token and are marked `actor=agent` in history, ledger and audit log.

## 11. Security

Sign-in to the Takes server (not to providers); tokens in the OS keychain; roles checked on every server
endpoint; provider keys and the Drive token encrypted on the server and never returned (managers see the last
4 characters); short-lived signed media URLs; append-only audit log; signed app updates.

## 12. Open — the owner's answers change the build

1. **Face test first.** Do Revana and Kie accept the team's avatar references on Seedance 2.5? If not, the
   first provider adapter may need to be a different supplier (the layer allows it).
2. **Drive account type:** personal Google account (assumed) or Workspace.
3. **Server:** OK to run one small VPS, and who holds its login.
4. **Sign-in for editors:** invite link + password (assumed), or Google sign-in.
5. **macOS:** needed at launch, or Windows only (assumed).
6. **Name:** "Takes" is a placeholder. Decided 2026-11-14: "Tavio Generator".

7. **Team size and volume:** how many people, and roughly how many clips a day. This sizes the server and
   its disk; the $5–20 figure is an estimate, not a limit.
8. **Who sees what:** answered on 2026-11-11: an editor sees only their own work, and no cost. Still open:
   may two editors share one project, each seeing only their own videos in it (assumed), or does every
   project belong to one editor?
9. **Review:** answered on 2026-11-11: no pick / reject / redo and no ratings.
10. **Projects page:** the owner's note ended mid-sentence ("make sure that the projects are listed with").
    The mockup lists each project with its four latest videos, its name, its video count and its last
    activity. Confirm or correct.
11. **Filter and View menus:** they are modelled on Higgsfield's shipped page code, read as text (the Chrome
    window that could be reached was signed out, so they were not seen open). A screenshot of both menus open
    would confirm them. Left out on purpose: Liked, Workspaces, a custom date range.
12. **More:** keep "Save the last frame" and "Web search" under More, or remove them too?
13. **Where managers work until their screens exist:** a server config file or the CLI (assumed), or a small
    manager page sooner?

## 12a. Calls I made after the reviewer's check (owner can overrule)

- **Real cost on Kie:** the task record carries `creditsConsumed`; the ledger settles on that (credits × the
  USD rate of the last top-up). Revana returns `cost_usd`.
- **What is stored where:** the server keeps posters, hover previews and H.264 proxies for everything, and
  each original until 30 days after its Drive upload is verified. Laptops hold posters for the whole synced
  history and fetch previews/proxies on demand into a size-capped cache (least recently used goes first).
  "Download" fetches the original through the server (from its disk, else from Drive) into a local project
  folder; "Reveal in folder" opens that file.
- **Fallback:** "Auto" resends to the next provider only on busy/unavailable errors, only within the per-job
  ceiling, and never when provider-only options were set. Content refusals and input errors are never resent;
  the editor decides.
- **Delete:** nothing is hard-deleted in v1. Editors can hide their own items; managers can archive projects.
  Drive files are never removed by the app. Every hide/archive is in the audit log.
- **Mockup:** it shows the intended layout and behaviour; where it and section 7 differ, section 7 rules.
  There is no reference library and there are no collections in v1; references are attached per video and
  come back with Reuse.
- **Calls in revision 2:** the app opens on the last project; the preview panel's width fits a 9:16 video at
  full height, never squeezes the history below 380 px, and can be dragged; below about 1040 px of window width
  the preview becomes an overlay; a failed video shows a plain reason; cost stays out of the Drive files; the
  greys are hue-free where Higgsfield's are slightly cool, while the lime and the font are Higgsfield's own
  (section 7a); the filter gets a prompt search that Higgsfield does not have.

## 13. Left to the builder

Exact schema columns and indexes; API routes; crate internals; the masonry layout and how it is virtualised; hosting details and
backups; installer and update channel; test strategy; phase split (suggested: prototypes → server + one
provider + history → composer complete → Drive → manager screens → CLI + skill → second provider).
