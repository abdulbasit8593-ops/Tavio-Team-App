# Tavio Generator, version 2: the build note

The owner approved the plan on 2026-11-23 and asked for **a working version, fast**: no new tests for now, only the
necessary code, each step shown when it works. The plan is in `<PLAN_DIR>` (`plan\PLAN.md`,
and `design\DECISIONS.md`, whose section D holds the owner's latest answers and wins over everything else).

Work happens on branch `v2` of this repository. Local commits only; never push.

## Rules for this pass

- No new tests and no test runs. `cargo check` (or `cargo build`) and `npm run build` must pass. If an old test stops
  compiling, leave it and list it in "Known gaps" below.
- Only the necessary code. Reuse what exists. No new abstractions for later.
- Secrets never go into commits, logs, error text or chat. Provider keys live only on the server, sealed.
- Nothing is ever hard-deleted. Removing hides; the record stays.
- An editor never receives a cost, a price, a provider name, an account or a key.
- The owner is not a programmer: every sentence the app shows is plain English.

## The look

The Astryx design system (`@astryxdesign/core`, by Meta), dark, with a theme of its own, **tavio**, made on the
theme Gothic (see "The frame: sidebar, look and tabs", just below: what it changes, and how to change it).
Conventions are in `app/AGENTS.md`: start pages from a template (`npx astryx build "<idea>"`,
`npx astryx template <name> <path>`), read props with `npx astryx component <Name>`, no raw `<div>`, style with
component props and token-backed Tailwind utilities. The old CSS (`app/src/styles`) and old screens go away as each
page is rebuilt.

## The frame: sidebar, look and tabs

Built on 2026-11-23 on branch `v2-frame`, from the owner's notes after looking at the app: the left menu, the look,
and tabs as in a browser. (Changed on 2026-11-24, see "The frame and the look, second round": the menu takes the
whole height, the tabs are to its right, the accents and the font are FlowPilot's, the icons are Google's.) Web view only: no Rust was touched. No test was written or run; `npx tsc --noEmit` passes.
The pictures are `docs/v2/shots/frame-01` to `frame-09`, all of the web view of the debug desktop app at its first
size (1600 by 900).

### What a person sees

1. **The left menu is closed at every start** (icons only), whatever it was the last time. Its button is the first
   thing in it, at the very top, where the logo and the name "Tavio Generator" were: three lines, large. It opens
   the menu, and the menu stays open (also from tab to tab) until the button is pressed again. The small control at
   the bottom is gone (`frame-01`, `frame-02`).
2. **The menu has more air.** Each item is taller, its icon is one step larger (20 instead of 16) and sits on the
   line of its words; Work, Manage and Account stand apart, with a line between them that can be seen.
3. **The page is darker and the frame a touch lighter.** The left menu and the row of tabs are one tone, the page
   beside them a darker one with a round corner, so the two are easy to tell apart. The thin lines (between the
   groups of the menu, under a page's header, between the rows of a table, around a card, between Make, the gallery
   and the viewer) are clearly there against the darker page (`frame-05`, `frame-07`).
4. **Tooltips** have more room left and right and smaller words (`frame-03`).
5. **No table header breaks into two lines** (Keys, People and its invites, History, Costs; Models and APIs and
   Production have no table). Each column got the width its header and its numbers need; at 1600 by 900 with the
   menu closed nothing in a header is cut and no table scrolls sideways (`frame-04`).
6. **Tabs, at the top of the window** (`frame-06`, `frame-09`). Each tab is its own place: its own page, its own open
   project, and its own Make form with what was typed and attached there. Working in one tab never changes another.
   - "+" opens a new tab on Projects. A tab's "x" closes it; closing the last one leaves one fresh tab.
   - A tab says its project's name, or its page's name, with the page's icon. A small turning mark shows on a tab
     while its project is making something; things go on being made whichever tab is open.
   - With many tabs they get narrower (240 down to 128 wide), then the row scrolls (the wheel moves it), and the
     open tab is always brought into view. "+" stays in the window.
   - The keys of a browser: Ctrl+T a new tab, Ctrl+W closes the open one, Ctrl+Tab and Ctrl+Shift+Tab the next and
     the one before (around the ends), a middle click on a tab closes it.
   - A project card has a right-click menu, "Open" and "Open in a new tab"; Ctrl + click and a middle click on a
     card open it in a new tab too (`frame-08`).
   - The tabs are there again at the next start, each with its form, per person on this computer.
   - The left menu, a page's own buttons and an AI agent's "show me" all move the tab that is open.

### The look is one theme

The theme is `tavio`, made with the theme editor on top of Gothic, dark only. Its settings are in
`app/themes/tavio/tavio.settings.json` (the editor owns it), the built copy the app loads is `app/src/themes/tavio/`
(`app/src/astryx-themes.ts` names it, `app/src/styles/globals.css` puts its stylesheet in the layer order). To change
the look, change the theme, never a page:

    npx astryx experimental theme editor how "<what you want>"     names the line
    npx astryx experimental theme editor set tavio <thing> <value> [--on <part>]
    npx astryx experimental theme editor show tavio --png          pictures of real components: look at them

(run in `app/`; the pictures and preview pages it writes into `app/themes/tavio/` are not kept in git).

| What | The setting | Before, after |
|---|---|---|
| the page | `--color-background-surface` | `#101314`, `#0b0d0e` (cards, quiet fills and menus follow it one step lighter) |
| the frame: left menu and tab row | `--color-background-body` | `#101314`, `#15191b` (the app shell paints its menus with it and the page with the surface) |
| the thin lines | `--color-border` | 10 percent of the light tone, 19 percent (`#e8f1f630`) |
| a menu item's height | `padding-block` on `side-nav-item` | 0, 10px |
| the space around a group of the menu | `padding-block` on `side-nav-section` | 4px, 12px |
| a tooltip's sides | `padding-inline` on `tooltip` | 12px |
| a tooltip's words | `font-size` on `tooltip` | the body size (14), the supporting size (13) |
| a table's header | `white-space` on `table-header-cell` | `nowrap` |

What the theme cannot reach, by the editor's own word, is set where the part is used: the size of the menu's icons
and of the menu button's three lines (`Frame.tsx`), and the width of a table's columns (`pixel()` on each page: Keys
"In use now" 124, People 96, the three spend columns 124; People "Made today" 128, "Made in all" 124, "Last active"
128, "This month" 124; History "References" 124; Costs "Paid generations" 168). The editor notes that tooltips and
toasts keep the base theme's light pill on the darker page: that is meant.

### Tabs: where they are and how they work

`app/src/v2/tabs.ts` (the tabs and what each keeps), `TabBar.tsx` (the row, the keys, the mark), `pages.ts` (each
page's name and icon, for the menu and the tabs), `Frame.tsx` (the row in the shell's top place, the menu),
`AppRoot.tsx` (whose tabs), `nav.ts`.

Only the open tab's page is on the screen. `useNav` is always the place of the open tab, so nothing that moved "the
app" before had to change. The stores a page reads are still one per app; what belongs to a tab is swapped when the
person leaves one tab and enters another.

| Follows the tab | Shared by all tabs |
|---|---|
| its page and its project | who is signed in |
| its Make form: the model, what is typed, attached and set, the line a manager's change left (the whole store of `state/composer.ts`) | the list of models the managers offer (a tab's form is fitted to it again when the tab is entered) |
| its project's gallery: the list is read for that project each time the tab is entered | the gallery's look: grid or list, tile size, group by day, the viewer's width |
| the gallery's filter, the picked item, and whether the viewer was open | toasts, the update line |
| the line "Shown by your agent": it shows in the tab the agent's page was opened in (since "The laptop design walked together"; before, every tab that showed such a page had it) | |
| the project the app core counts as open (`project_open`: its small pictures are fetched first) | everything that is being made: it goes on in the app core whichever tab is open |
| | whether the left menu is open |

What starts plain each time a tab is entered, because its page is drawn again: how far a page was scrolled, the
search box and the tab of the Projects page, the filters of History, Production, People, Costs and Library, an open
dialog. (A tab that shows a project page gets its gallery's filter, picked item and viewer back; the gallery itself
starts at the top.)

- **The Make form** is taken and put back whole, through the store's own `getState` and `setState`: every field
  that is not an action, never read inside. So whatever one form is made of follows the tab. After a form is put
  back, `modelsChanged()` fits it to what the managers offer now. A new tab starts empty: nothing typed, nothing
  attached, nothing put aside, with the model and the settings the person had (it is emptied with the store's own
  `loadFrom` and an item with nothing in it). The first tab of all takes what the one form held before there were
  tabs. The pages that start the form call `startForm()` (`ProjectPage.tsx`, `LibraryPage.tsx`) in place of
  `init()`.
- **Joined with the Make form's two sides** (branch `v2-make`, where one form is `model`, `draft` and `parked`):
  the tabs keep every data field of the store, so `parked` follows the tab with the rest, and a new tab starts with
  nothing parked. The two branches were read against each other, not run together. (Run together since, in the
  desktop app: "The laptop design walked together".)
- **Work that takes a while never lands in another tab's form.** A file that is still being read, an item that is
  fetched for "Use as a reference", "Use again": when the person went to another tab meanwhile, it is not added and
  a sentence says so (`openTab()` in `tabs.ts`; `composer/intake.ts`, `project/actions.ts`, `LibraryPage.tsx`).
  Generate's own answer no longer touches the gallery of another project (`composer/useGenerate.ts`).
- **Kept for the next start** in the web view's own storage, `takes.tabs.<the person's id>` (`takes.tabs.local`
  without a team server): the tabs, the open one, each tab's project name and its form. A form is only put back
  into a form of the same build (the names of its fields are compared), so after an update that changes the form
  the tabs come back and their forms start empty.
- **A change of tab waits** the few milliseconds the form takes to be read or fitted, so that answer never lands in
  another tab's form; keys pressed meanwhile act on the tabs as they are when they run.

### Choices made where the brief was silent

- **"Open in a new tab" opens that tab at once.** A browser opens it behind the open one; here the person asked for
  the project, the row may scroll, and nothing else would say that something happened.
- **A new tab keeps the model and its settings** of the tab the person came from, and empties the rest. "Empty" is
  what was typed and attached.
- **The menu button is three lines**, the sign most people know for a menu, in the large size; the menu's own small
  arrow at the bottom is gone, as asked.
- **The frame is lighter than the page**, not darker: the owner asked for a darker page, and the open tab takes the
  page's tone, so it reads as the top of the page it belongs to.
- **Tabs of one person are one list for this data folder**; a second window of the same person on the same data
  folder would overwrite it (there is one window today).
- **A tab whose project is gone** (a share taken back, the local data moved aside) stays in the row and shows the
  project page's own "could not be read"; it is not closed by itself.
- **Ctrl+T, Ctrl+W and Ctrl+Tab are taken everywhere**, also in a text field and under an open dialog, as in a
  browser.

### How it was seen to work

- **In a browser on sample data** (the page server on port 1438): every point above; the row with twelve tabs;
  closing every tab; the keys (as events made in the page, since a browser keeps these keys for itself); a filter
  set in one tab's gallery, still on after going to another tab and back, and not on in the other; a middle click
  on a card; an editor's frame (`?editor`).
- **In the debug desktop app** against a server of its own (database `takes_frame`, ports 8897 to 8899, the stand-in
  provider, a scratch data folder, its own `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`), driven through the
  DevTools Protocol with real mouse and key events. The app was built with
  `TAURI_CONFIG={"build":{"devUrl":"http://localhost:1438"}}` (and the same port in `devCsp`), and the window's
  address was read first: `http://localhost:1438/`. Seen: sign-in; the test key; two projects in two tabs, a prompt
  and a pasted picture left in each form, four switches back and forth (each tab had its own prompt and its own
  file); a new tab's form empty; a video sent in tab one, then tab two opened and a picture sent there while the
  video was still being made (the mark on tab one, then on both; tab one's item became ready while tab two was
  open); a tab closed with its "x"; Ctrl+T, Ctrl+W, Ctrl+Tab and Ctrl+Shift+Tab around both ends, a middle click;
  "Open in a new tab" and Ctrl + click on a card; the viewer open again on coming back to a tab; seventeen tabs
  (128 wide, the row scrolls, the window does not get wider); the app closed and opened: the three tabs, the open
  one, both forms (one on New video, one on New picture, each with its prompt and file) were back and the menu was
  closed; signed out and in again: the same tabs. Every table header was measured there too: one line, none cut.
- After that walk one thing changed in `tabs.ts` (a new tab's form also drops what was put aside, for the Make
  form's two sides); it was seen again in the browser on sample data only. (Seen in the desktop app since: "The
  laptop design walked together".)

### What is left

- **Closed** ("The laptop design walked together": each tab kept both sides as they were, and a new tab started with
  both empty): Not run together with the Make form's two sides (`v2-make`); see above. To try after the join: a prompt
  on the Video side and one on the Picture side in one tab, a second tab, and back: both sides of each tab as they
  were; a new tab: both sides empty.
- The tabs are not known to an AI agent: `ui_show` opens its page in the open tab, and there is no tool to open or
  list tabs.
- A tab cannot be dragged to another place in the row, and there is no "Close the other tabs".
- The icons of an open project and of the Projects page are both a folder (an open one and a closed one), hard to
  tell apart at this size.
- **Closed** ("The laptop design walked together": seen in the editor's window of the desktop app): An editor's
  frame (no Manage group, the same tabs) was looked at in the browser on sample data only; the walk in
  the desktop app was the owner's.
- `astryx doctor` was not run (it checks a built app; nothing was built for release).
- No old test was run. The first app's tests do not use the frame; a test that mocks `state/composer` and imports
  `composer/intake` now also loads `v2/tabs`.

## Version 1, in order

| # | Step | State |
|---|---|---|
| F1 | Astryx set up; app shell; Projects page (tabs "My projects" / "Shared with me", newest first, grouped by day) | page done (`app/src/v2`); the app core now sends `created_at`, `mine` and `owner_name` with each project (branch `v2-server`; see "F2 as built"); its covers show (seen in the desktop app, see "The first real run"); the sign-in and join screen is rebuilt (`app/src/v2/SignIn.tsx`), with Google sign-in (branch `v2-google`; see "Google sign-in as built") |
| S1 | Server: models as data, the managers' allowed settings, several keys per API with spread load | done (branch `v2-server`; see "S1 and S2 as built") |
| S2 | Server: managers see every project, prompt and reference picture; history never erased; compressed pictures | done (branch `v2-server`; see "S1 and S2 as built") |
| P1 | Server: Kling 4.0 and two picture models (Nano Banana 2.1, Seedream 5.5) beside Seedance 2.5, each on Kie and on Revana; a result can be a picture | done (branch `v2-p1`; see "P1 as built") |
| F2 | Manage pages: Models and APIs, Keys, People, Production, History, Costs | all six built (Models and APIs, Production, History and Costs on branch `v2-server`; see "F2 as built"); all six walked inside the desktop app against a server (see "The first real run") |
| F3 | Project page: Make (type of generation, only the managers' models and settings), the gallery | page done (`app/src/v2/project`) and walked inside the desktop app with all four models (see "The first real run"); Make reads `kind` and `only` from `models`; its form has a Video and a Picture side, a model's ways as buttons and a prompt box that can be dragged taller (branch `v2-make`; see "The Make form: pictures and videos apart, ways as buttons, the prompt box"); a picture is told from a video by its size byte (P1); Use as a reference downloads the item first, for want of a command that adds an item's file to the references |
| S3 | The agent door: `takes mcp` (every command, the manager settings too) | done (see "S3 as built"); the page follows `ui-show` (`app/src/v2/shown.ts`) and its filters reach History, Production, People and Costs; Connect Claude signs `takes` in and connects Claude Code in one click, and the installer carries `takes.exe` (see "Connect Claude in one click, and small fixes") |
| F4 | Sign-in (invite, password, Google), updates, request and upload to Drive, sharing | sharing a project is built (branch `v2-share`; see "Sharing as built"), its first cut without Drive, and walked inside the desktop app with three people (see "Walked in the desktop app"); sign in and join with Google are built and walked with a stand-in for Google (branch `v2-google`; see "Google sign-in as built"), the real Google not yet tried; an update deadline the owner sets is built (branch `v2-updates`; see "The update deadline and the Docs page as built"), walked up to the point where the updater is asked to install (no signed update exists here); a forgotten password is built (branch `v2-reset`; see "A forgotten password as built"): a manager's one-use reset link, and a person's own password in Settings, walked inside the desktop app; "request and upload to Drive" was replaced by the owner's design change of 2026-11-23: each person's own Google Drive with "Send to Drive" on a project is built (branch `v2-drive`; see "Each person's own Google Drive as built") and walked with a stand-in for Google, the real Google not yet tried; there is no "Ask for the media" |
| X1 | Google Flow through FlowPilot on the owner's laptop | waiting |
| L1 | Library: the team's b-roll library, with search; Save to the library | first cut built (branch `v2-library`; see "The Library as built") and walked inside the desktop app with two people |
| D1 | Docs: how-tos for people, and Claude's tools from the door's own table | built (branch `v2-updates`) and walked inside the desktop app as owner and as editor |
| T1 | The frame: the left menu closed at start, the darker look with clearer lines, tabs as in a browser | built (branch `v2-frame`; see "The frame: sidebar, look and tabs") and walked inside the desktop app |
| N1 | Needs you: everything that waits for this person's click, and the bell's count | first version built (branch `v2-needs`; see "Needs you as built") and walked inside the desktop app as owner and as editor |

All of the above is on `v2` since 2026-11-23 (146650d: the branches `v2-updates`, `v2-google` and `v2-library` joined; the
tool reference printed again from the joined table, 33 tools). After the join the test app of `tools/dev/try.mjs` was
started once and read through the DevTools Protocol: it opened signed in; Library ("0 in the library", read from the
server), Docs (how-tos and Claude's tools), Settings (the Updates part, "No deadline is set") and People ("Signs in with")
all showed; no Google button there, because the test server has no Google settings. Each piece was walked in the desktop
app on its own branch first, and then all together (see "The second wave walked together").

Joined later the same day: `v2-live` (b130c44: a manager's change reaches every app at once; a removed item can be put
back) and `v2-reset` (17ff37a: a forgotten password). The tool reference was printed again from the joined table (35
tools). Each was walked in the desktop app on its own branch; after the join the test app was started and read once
more (Projects, the gallery's "Removed by me" filter, Settings with "Change the password", Docs with "Forgot your
password", People, Library). The two were not walked together with the rest.

**The owner's design change of 2026-11-23 (making on the laptop; `docs/v2/LAPTOP.md` is its contract, with "As built"
parts).** Joined into `v2`: `v2-make` (a4ba2bf, the Make form), `v2-frame` (b7aafed, sidebar, look and tabs) and
`v2-laptop-app` (be3b243; it holds `v2-laptop-server`): the worker runs in the app, the server keeps records, keys and
small pictures. After the join (2026-11-23, 22:49) the test app of `tools/dev/try.mjs` was started on the joined code
and driven through the DevTools Protocol: the owner's tabs were back, a video and a picture were made from the new Make
form (1 %, 7 %, ready, 11 seconds each), their full files landed in `dev-data\try\owner\downloads\Tavio Generator\First
try\` (`..._g102.mp4`, `..._g103.jpg`), the server's media folder got only two posters of about 7 KB, and the viewer
said "Show in folder" and "Full file: On this laptop". The three pieces were each walked on their own branch; this
start is the only time they ran together. Still to come: phase 2 of the contract (each person's own Google Drive with
"Send to Drive"; `takes` and Claude's door making through the app).

**Phase 2, joined into `v2` on 2026-11-23 and 24:** `v2-door` (c9ab7dc: `takes` and Claude's making tools go through the
open app; the tool reference is 35 tools), `v2-drive` (1342734: each person's own Google Drive, "Send to Drive"),
`tools/dev/try.mjs` reads the owner's own Google client from `dev-data\try\google.txt` (c51e20d: two lines, "Client ID:"
and "Client secret:"; with both filled in, the test app's Google sign-in and Drive use the real Google), and
`v2-walk5` (d7dcd45: the six pieces walked together in the desktop app with two people; seven small fixes; see "The
laptop design walked together"), `v2-small` (e9ca123: nine small fixes the walk left open; see "Small fixes after
the walk"), and `v2-needs` (49b54dc: the page "Needs you", the bell's count and "Give up on it"; see "Needs you as
built"). No page is a placeholder any more (`pages/Soon.tsx` is still in the tree, unused). After the last join the
pages were type-checked in the main checkout (`npx tsc --noEmit`) and `cargo check --workspace` passed on the joined
code of the main checkout, with `CARGO_TARGET_DIR` set to a worktree's `target`: the main checkout's own `target` was
not written, because the owner's test app was open from it. The two branches were each walked on their own; they were
not walked together after the join. One sentence was added after the join: the question "Give up on this take?" says
"The API already has this request and may still charge for it" for a take that was already sent (`GiveUp.tsx`).
Waiting on the owner: X1 (Google Flow), the first real paid test, the real Google (its console steps), an installer of
version 2, and the team server on Lightsail.

**The owner's list of 2026-11-24, after they tried the joined app.** Screen changes: no browser key may work in the
app, the app's frame must not bounce, every heading at the left, reference files shown at once and never cut to
another shape, the @ mention with its small picture (a click removes it, hovering shows it), icon-only buttons where
they named them, a lock on each setting. Two rules "implemented this way and only this way": Google Drive is ONE
company account that the owner connects once (no team member ever signs in to Google; the per-person Drive was a
misreading), and an API key is never readable on a laptop (a key guard on Cloudflare). Both designs were explained
and approved ("Yes, build both"). Joined so far: `v2-locks` (7d273b3: "A lock on each setting"; only the web view
changed), `v2-window` (0f27f90: "The window: no browser keys, no bounce, and the headers") and `v2-refs` (7281b15:
"References are shown at once, and the mention shows what it is"; it had merged `v2` into itself first, so it was
walked as joined). After each join: `npx tsc --noEmit` in the main checkout and `cargo check --workspace` on the
joined code with `CARGO_TARGET_DIR` on a worktree's `target` (the owner's test server runs from the main one). The
owner's Claude plan hit its usage limit on 2026-11-24 and stopped the builders in the middle; they were resumed one
at a time. `v2-company-drive` followed (98c19d7: "One company Google Drive as built"; it had merged `v2` first; the
Settings page's heading is at the left with it), and last `v2-guard` (df62ec2: "The key guard as built"; it had
merged `v2` first). With that all five pieces of the list are joined. After the last join the local guard was started
once on a spare port from the main checkout (`/health`, a sealed key that is rubbish: 401, no headers: 400) and
`tools/dev/try.mjs status` was read; `try.mjs` itself was not started (it is the owner's test app), so the owner's
next start is the first run of the tool's guard part. One number was changed after the join: a reference video for a
Kie key may be 99 MB (it was 200 MB), because it goes up through the guard, whose service takes 100 MB in one request
(f3a529c). Open from these joins: a file over a key's limits (Revana: pictures 30 MB, videos 50 MB, sound 15 MB; Kie:
30, 99, 15) is taken in by the form and refused when Generate is pressed: the tile should say so at once. Not tried
with the real Google yet: connecting the company account, and an upload link taken without a token
(`TAKES_DRIVE_UPLOAD_BEARER=1` is the switch if it is not). The guard is on Cloudflare since 2026-11-24, on the
owner's OK ("Yes, put it there"): see "The guard on Cloudflare, as put there". No real API was called through it
yet. An app from before the guard gets no work from a server with it: both are updated together.

Later, not in version 1: voice, music, captions, the CapCut edit; marking and notes to Claude; Notion.

## S1. Models as data (the contract)

Migration `0018_models.sql`:

- `models (id text PK, label text, kind text, manifest jsonb, enabled boolean DEFAULT true, allowed jsonb DEFAULT
  '{}', updated_by uuid, updated_at timestamptz)`. `manifest` has the JSON shape of
  `takes_core::manifest::ModelManifest`. `kind` is the type of generation: `video` or `image` for now. `allowed` is
  the managers' limit: `{"<parameter id>": [allowed values]}`; a parameter that is absent allows everything.
- At start the server inserts every `builtin_models()` entry that is missing (it never overwrites a row).

Behaviour:

- `GET /v1/models` (everyone): enabled models that have a route, each parameter's options cut down to `allowed`, and
  a default that is no longer allowed replaced by the first allowed value. Still no provider, account or price.
- Creating a generation (the HTTP route, batches and the CLI path): a value outside `allowed` is refused with 422
  `setting_not_allowed`, "This setting is not available."; a disabled model with the existing `no_route`.
- Routing spreads the load: of the accounts a model may use (policy row on, account on, priced), a person's own key
  still comes first; otherwise the account with the fewest generations in flight wins, ties by priority. Fallback
  keeps walking the same list.
- Manager routes (manager or admin; every change written to `audit_log` with who and human or agent):
  - `GET /v1/manage/models`: every model with `enabled`, `allowed`, its manifest, and its routes
    `[{account_id, provider, label, enabled, priority, in_flight}]`.
  - `PATCH /v1/manage/models/{id}`: `{enabled?, allowed?, label?}`.
  - `PUT /v1/manage/models/{id}/routes`: `{routes: [{account_id, enabled}]}` in order; replaces the model's
    `model_policy` rows (priority = position). An account of a provider with no price row for the model is refused
    in plain words.
- App core and Tauri: `manage_models`, `manage_patch_model`, `manage_set_routes` pass these on (managers only), with
  types in `app/src/lib/manage.ts`.
- CLI: `takes models` prints what `GET /v1/models` gives; `takes manage models`, `takes manage model <id> --allow
  resolution=480 --enable|--disable`, `takes manage routes <id> <account label>...` call the manager routes with the
  agent token (for Claude).

## S2. Managers see everything; nothing is erased (the contract)

Migration `0019_oversight.sql`:

- `generations.removed_at timestamptz`, `generations.removed_by uuid`: an editor's "remove" hides the row from the
  editor's own lists (change feed included) and nothing else. No row is ever deleted.
- `ref_files.preview_path text`, `preview_bytes int`: a compressed picture of every reference (a JPEG at most 1024
  px on the long side, quality about 80; for a video its first frame), made when the reference is uploaded.

Routes (manager or admin):

- `GET /v1/manage/projects?owner=&q=`: every project with its owner `{id, name}`, members, `created_at`, counts by
  state, last activity, up to four cover posters.
- `GET /v1/manage/history?project=&user=&model=&state=&removed=&q=&before=&limit=`: generations of everyone, newest
  first: who, human or agent, project, model, provider and account label, prompt, params, references
  `[{role, name, ref_id}]`, state, error, cost, `removed_at`, poster. Failed and removed rows are included by
  default. A page of 100 with a `next` cursor.
- `GET /v1/refs/{id}/preview`: the compressed picture, for the owner of the reference and for managers.
- Posters and previews of any generation are readable by managers.
- `POST /v1/generations/{id}/remove` (the owner of the row): sets `removed_at`. An audit line is written.

App core and Tauri: `manage_projects`, `manage_history`, `generation_remove`, and manager access to posters and
reference previews through the existing media scheme.

## S1 and S2 as built

Built on branch `v2-server` (2026-11-23), checked with `cargo check --workspace` and by hand on a scratch database
with the stand-in provider: both migrations apply, every new route answers, four requests in a row went to two keys
in turn, a busy key handed its request to the other one once and never back, the pictures of references are made,
and a removed video left the editor's lists while the row stayed. No test was written or run.

Where the contract was silent, the simplest choice was taken:

- **What editors get (`GET /v1/models`).** `manifest.name` is the managers' label, `manifest.kind` is `video` or
  `image`, and a limited setting carries `only` (the allowed values, for every kind of setting) besides its cut-down
  `options` (a list) or `presets`, `min` and `max` (a number). The rules checker refuses a value outside `only`.
- **The limit and a mode's fixed setting.** A setting a mode fixes (the aspect ratio of a start frame is always
  `auto`) is not checked against the limit: the mode's value wins.
- **Spread load.** "In flight" counts what a key has in hand for every model: queued for it, being sent, being made
  (states 0, 1 and 5). Fallback offers a request to the keys of the list it has not been on yet, in the same order
  (own key, fewest in hand, priority), so it also moves on from the last key in the list.
- **`PUT .../routes` erases nothing.** The named keys become the list in order; a key the list no longer names stays
  in the model's list, switched off, after them. Each route also says `account_enabled` (the key's own switch).
- **Remove.** It hides the row from the editor's `GET /v1/changes`, `GET /v1/generations`, the video count of
  `GET /v1/projects` and a batch's retry; reading it by id, its files and its cost are untouched, and a video still in
  the making is made all the same. The app hides its own row with a flag (local migration `0008_removed.sql`).
- **A reference's picture.** `GET /v1/refs/{id}/preview` takes the reference's id or its content hash. A reference
  uploaded before S2 gets its picture the first time someone asks. In the app it is
  `<media base>/refpreview/<hash>.jpg` (the `media` scheme fetches it from the server once).
- **What managers read of others.** Posters, previews and proxies (`GET /v1/media/...`) and the pictures of
  references. An original stays with its owner.
- **History.** The answer is `{total, rows, next}`: `total` counts every generation that matches the filters, and
  `next` (the id of the page's last row) goes back as `before`. `cost_usd` is what the ledger settled; `error_detail`
  holds the provider's own words of a failure; `refs` also carry `hash` and `kind`.
- **The app core passes the managers' answers on as the server wrote them**; their shapes are typed in
  `app/src/lib/manageModels.ts` and `app/src/lib/oversight.ts` (two new files; of `app/src` they use only the
  `invoke` of `lib/invoke.ts`). The sample data of the browser preview answers the six new commands since F2
  (`lib/devManage.ts`).
- **The command line.** `takes manage model <id> --allow resolution=480` reads `480` as `480p` (the only option that
  starts with it); `--allow resolution=` lifts that limit; `takes manage routes <id>` without labels shows the list.

## S3 as built

Built on branch `v2-mcp` (2026-11-23, from `v2-server`), checked with `cargo check --workspace` (and `--tests`: every
old test still compiles) and by hand on a scratch database with the stand-in provider: `takes mcp` was driven with
JSON-RPC lines on its stdin as an owner, as an invited editor and with nobody signed in. All 27 tools answered; every
line on stdout was a protocol message; every answer's text equalled its `structuredContent`. The door of `ui_show`
was checked without the desktop app, with the app core alone. No test was written or run. The contract is
`docs/v2/MCP.md`; the tools as built are in `docs/agent/TOOLS.md`. `v2-server` moved on meanwhile (F2) and was merged
in afterwards; the merged code passes `cargo check --workspace` and went through one more short run of the same kind
(thirteen tools, as the owner).

What is where:

- `crates/cli/src/mcp/`: `mod.rs` (the stdio loop), `table.rs` (the one table; `tools/list`, `help` and
  `--print-tools` are made from it), `answer.rs` (the rules of every answer, the input check), `read.rs`, `change.rs`,
  `managers.rs`, `screen.rs` (the tools).
- `crates/app-core/src/door.rs` (`POST /ui/show`, the door's file, the `ui-show` event) and `claude.rs` (Connect
  Claude); `app/src-tauri/src/claude.rs` (the three commands); `crates/media/src/loopback.rs` (the loopback server
  hands a `POST` to its owner).
- The server got no migration and no new route. Two routes answer more when asked: `GET /v1/projects?full=true`
  (each project also with `created_at`, `mine`, `owner`, `members`, `counts`) and `GET /v1/generations?q=&full=true`
  (words in the prompt; each row also with `prompt`, `params`, `refs`, `actor`). Without the flags both answer exactly
  as before.

Where the contract was silent, the simplest choice was taken:

- **No MCP library.** The official Rust one needs an async runtime; the command line has none. The loop is written by
  hand with `serde_json`: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`; anything else
  is "Method not found". It speaks 2024-11-05, 2025-03-26, 2025-06-18 and 2025-11-25: a client that asks for one of
  them gets it, any other gets the newest. A tool call runs on a thread of its own (a wait does not hold up the calls
  behind it), and every call that started is finished before the program ends.
- **An editor's list is shorter.** `tools/list` leaves the managers' tools out when the stored sign-in is an editor's
  (16 tools instead of 27). The role is the one kept at `takes login`; the briefing brings it up to date for the next
  session. A manager's tool called anyway is refused by the server.
- **Lists.** A page ends at 100 rows or where the rows pass 16,000 characters (the rest of the 20,000 is for what
  stands around them), and always holds at least one whole row. `next` is the server's own cursor where the server
  pages (generations: the short id of the last row; history: its id) and the place of the next row where it does not
  (projects, models, keys, people, spend). `cursor` takes it back.
- **Money.** A tool for everyone never answers money, not even to a manager: `generate`, `retry_failed` and
  `jobs_wait` do not pass the server's estimate or a batch's spend on. A manager's agent reads money in the briefing
  (the team's spend, as the contract says), `manage_spend`, `manage_history`, `manage_keys_list` and
  `manage_people_list`.
- **Whose generations.** `items_list` and `item_get` are the signed-in person's own (what their own lists show), each
  marked `sent_by` human or agent. A manager reads everyone's with `manage_history`. `items_list` also takes a batch.
- **Projects.** `projects_list` without `scope` is mine and shared together, newest first by the day they were made.
  `project_get` on someone else's project works for a manager (it then counts everyone's videos).
- **`generate`.** One call is one batch of at most 50 requests, sent through the step `takes submit` uses, so the
  same rules and refusals apply. A call without `batch` gets a new name and always sends; with a `batch` of the
  agent's own the same call again sends nothing twice. Keys are `r1`, `r2`, ... when left out. References are files on
  this computer, by full path; `refs_add` only puts files up early.
- **`manage_model_set`** changes only the settings it names (the others keep their limits), `null` or an empty list
  lifts a limit, and a value may be the start of an option when only one fits (480 is 480p), as on the command line.
  It does not rename a model. `manage_person_set` does not change a role. `manage_key_set` does not rename a key.
- **`manage_invite`** answers the message with the person's invite link. It is the one answer that carries a link
  only its person should get; the contract asks for it.
- **Names in answers.** Times are UTC text (`2026-11-23T10:15:02Z`). In the managers' answers a provider is `api` and
  an account is a `key` (its label, its last four characters; never the key).
- **Errors.** `message` is the server's own sentence and `code` its own code; `next` is written here per code. Our own
  codes: `not_signed_in`, `bad_input`, `refused`, `no_project`, `project_name_twice`, `name_twice`, `no_models`,
  `offline`, `internal`. A refused request of `generate` is a row of `rejected`, not an error of the call.
- **`ui_show`.** See "How `ui_show` reaches the app" in the contract for the file, the request and the event. A
  manager's page is refused when the person signed in to the app is not a manager. The agent's project becomes the
  app's own project (`project.id` is the local id). `ui_show` without a project needs no sign-in of `takes`.
- **Connect Claude.** `claude_connect` takes an older connection of the same name out first, then adds ours for the
  Windows user (`--scope user`). `claude` is looked for on the PATH (`claude.exe`, `claude.cmd`, `claude.bat`) and in
  `~/.local/bin`.

## P1 as built

Built on branch `v2-p1` (2026-11-23), from `v2-server`. The facts about the two providers are in
`docs/v2/providers.md` (read on 2026-11-23; no provider was called, then or now). Checked with
`cargo check --workspace` and by hand on two scratch databases with the stand-in provider: migration `0020` applies;
a database that knew Seedance 2.5 only got the three new models, their prices and their lists of keys at the next
start; each of the four models went through on the Kie shape and on the Revana shape (text, references, a start and
end frame, a picture from text, a picture edit); a quote above the list price raised the hold and the request went
through; a request the provider would charge more for than its quote said moved to the next key after three tries,
and with one key failed as `over_ceiling` with nothing charged; two keys added through the Keys route served all four
models. No test was written or run.

### What can be sent

| Model | Kie | Revana |
|---|---|---|
| Seedance 2.5 (video) | text, references, frames, edit (as before) | the same; an edit now says `task: video_edit` |
| Kling 4.0 (video; 3 to 30 s; 720p, 1080p) | text and references (pictures and videos) as `kling-4.0/reference-to-video`; a start (and end) frame as `kling-4.0/keyframe-to-video` | text, reference pictures, a start and end frame as `kling-4.0`. No reference videos, no 3:4 or 4:3 |
| Nano Banana 2.1 (picture; 1K, 2K, 4K) | `nano-banana-2-1`; pictures to edit in `image_input` | `nano-banana-2.1`; pictures in `image_urls` |
| Seedream 5.5 (picture; 1K, 1.5K, 2K) | `seedream/5-5-text-to-image`, or with pictures `seedream/5-5-image-to-image` | `seedream-5.5`; pictures in `image_urls` |

- The adapters build the request for the model the job names (`crates/providers/src/kie.rs`, `revana.rs`: one
  builder per model). A model they do not know is refused before anything is sent.
- What a model has on one provider only (`caps`: the last frame and the web search of Seedance 2.5 on Kie) and the
  length held for "auto" are asked per model.
- **A provider says before anything is uploaded what it cannot make** (`Provider::refuses`, one plain sentence that
  never names the provider; the server answers 422 `not_accepted` with it). Kie, Seedance 2.5: a reference video must
  be MP4 or MOV, 2 to 30 s and about 480p to 720p in size; a reference sound MP3 or WAV, 2 to 30 s; a reference
  picture 300 to 6000 pixels a side and at most 2.5 times as wide as high (or as high as wide). Kie, Kling 4.0: a
  picture up to 10 MB, a reference picture from 300 pixels a side. Kie, Seedream 5.5: a prompt of at least 5
  characters, a picture up to 10 MB. Revana, Kling 4.0: no reference videos, no 3:4 or 4:3.
- **A request goes to the first key of the model's list that can make it** (the person's own key, then the fewest in
  hand, then the place in the list, as in S1). So a Kling request with a reference video goes to a Kie key also when
  a Revana key is first. When no key can make it, the answer is the first refusal that says why.
- Kie's answer codes 408 (no result in time) and 429, 455 wait and try again; 433 (a key over its own limit) waits for
  the key like "no credit". Revana's 422 `model_not_available` waits and moves on like "busy", not "invalid input".

### A picture row (what the app receives)

A picture is a generation row like a video. What differs:

- `duration_ms` is 0 and `has_audio` is false, always. (A video asked with an "auto" length also has `duration_ms` 0
  until it is done, so do not tell a picture by its duration alone.)
- `resolution` (the size byte, also in the tile index) is 10 for 1K, 11 for 1.5K, 12 for 2K, 13 for 4K. 0, 1 and 2 are
  still 480p, 720p and 1080p. **A row whose size byte is 10 to 13 is a picture.** Its model's `manifest.kind` is
  `image` (`GET /v1/models`, the `models` command).
- `width` and `height`: the size of the tile while it is made, then the picture's own size.
- `poster`: the tile's picture, as for a video (WebP, long side 480): `<media base>/poster/<hash>.webp`.
- `preview`: the picture to look at, a WebP whose long side is at most 2048 px (a smaller picture keeps its size). It
  is **not** a hover video: its address is `<media base>/picture/<hash>.webp` (on the server
  `GET /v1/media/picture/<hash>`). `proxy` is null.
- The tile index keeps its format. A picture's record has `durationDs` 0, the size byte above, and the flags `poster`
  and `preview` (no `proxy`).
- The original is the file the provider made (a PNG, JPEG or WebP). `GET /v1/generations/{id}/original` answers it
  with its own `Content-Type` and file name; the app's Download saves it as `.png`, `.jpg` or `.webp`; `takes pull`
  names it so too (the compact rows of `GET /v1/generations` carry `ext`).
- In the managers' history (`GET /v1/manage/history`) `preview` is the same hash, and the Drive archive stores a
  picture under `<short id>.<its type>`.
- On the server the three files are `outputs` rows of kind `original`, `poster` and `picture` (new). The local store
  keeps pictures in its cache of previews and proxies (20 GB, least recently used first).

For the composer: a picture model has the modes `text` and `refs` (role `image`, up to 10 pictures, no `@` names),
the settings `aspect_ratio` and `resolution` (labelled "Size"), no duration and no sound. Kling 4.0 names references
`@image_1` and `@video_1` in the prompt. The rules checker says "picture" where it said "video" for a model of kind
`image` (`This model cannot make that kind of picture.`, `That is the limit: 10 images for one picture.`); the web
view's own copy (`app/src/lib/manifest.ts`) does not yet.

New words an editor's row or answer can carry: the refusal `not_accepted` (422, with the sentence to show), and the
failure codes `over_ceiling` (the provider would charge more than was held; see below) and `over_limit` (a higher
quote would pass a spending limit). None of them holds a figure or a provider's name.

### Prices and the hold

- `price_table` got a column `unit`: `per_second` (video: USD per second of output by size, and per second of input
  video) or `per_image` (picture: USD per picture by size, and per input picture; empty: input pictures cost
  nothing). `takes-server price set` takes `--per-image` and `--input-image` for a picture model.
- The list prices are in `crates/server/src/http/keys.rs` (`LIST_PRICES`), from `docs/v2/providers.md` section 10.3:

  | Provider | Model | Price by size | Input price by size |
  |---|---|---|---|
  | revana | seedance-2.5 | 480p 0.09, 720p 0.21 per second | 480p 0.059 (was 0.06), 720p 0.15 |
  | kie | seedance-2.5 | 480p 0.14, 720p 0.315 | 480p 0.085, 720p 0.19 |
  | revana | kling-4.0 | 720p 0.135, 1080p 0.20 | 720p 0.08, 1080p 0.12 |
  | kie | kling-4.0 | 720p 0.1425, 1080p 0.2125 | 720p 0.085, 1080p 0.1275 |
  | revana | nano-banana-2.1 | 1K 0.03, 2K 0.03, 4K 0.04 per picture | none |
  | kie | nano-banana-2.1 | 1K 0.02, 2K 0.03, 4K 0.045 | none |
  | revana | seedream-5.5 | 1K 0.02, 1.5K 0.02, 2K 0.055 | none |
  | kie | seedream-5.5 | 1K 0.018, 1.5K 0.018, 2K 0.0315 | 0.0072 for each input picture |

- They are put in three places: when a key is added in the app (`POST /v1/admin/keys`: the provider gets the list
  price of every model it has none for, and the key joins every model's list); at server start, for a database from
  before P1 (a provider that already has a price gets the list prices it lacks; a built-in model with no list of keys
  takes the list of Seedance 2.5); and in the dev stack (`tools/dev/lib.mjs`). A price or a list that is there is never
  changed. Each one added is an audit row.
- **Not confirmed** (`docs/v2/providers.md` says so; check them on the providers' pages before real money runs):
  - Kie's charge for each input picture of a Seedream 5.5 edit. The rate is not published; 0.0072 is worked out from
    two figures on Kie's pages.
  - Revana's Seedream 5.5 at 2K: its price list says 0.055, its routes list 0.06.
  - Revana's price with input video for Kling 4.0 (0.08, 0.12): how it counts input seconds is not stated. The row is
    not used today (Revana's Kling takes no reference videos here).
  - What Revana adds for "some inputs" (a Seedance 2.5 first frame is its example): no figure is published. The free
    quote covers it (next point).
  - Every figure is a list price read once, on 2026-11-23. Kie's real price is about 10 % lower with a large top-up
    (the key's dollars per credit decides).
- The hold at submit is the list price: a picture by its size and its input pictures; a video by its billed seconds,
  with each provider's own way of counting input video (`Provider::billed_input_seconds`): Kie bills Kling 4.0 with
  input video for twice the output (or input plus output when the input is longer), Revana counts a Seedance 2.5
  reference clip as at least two thirds of the output.
- **Revana's free quote sets the hold before a request is sent.** Just before the first send the worker asks for the
  quote; when it is above the hold, the hold is raised to it (the old hold released as `requoted`, the limits checked
  again) and that is the ceiling sent as `max_cost_usd`. If the higher hold would pass a spending limit the request
  fails as `over_limit`. Kie has no quote: its list hold stays.
- A `max_cost_exceeded` from Revana is never read as "busy" any more. At the send the request is queued again (the
  next try asks for the quote again); after three such answers (`TAKES_FALLBACK_AFTER`) it goes to the next key when
  one can make it; at its last try it fails as `over_ceiling`, with nothing charged. A generation Revana ends that way
  is offered to the next key too.
- The settled cost is what the provider reports, as before (`cost_usd`; Kie's `creditsConsumed` times the key's
  dollars per credit).

### Choices made where the brief was silent

- **A picture's "preview" is a new kind of stored file, `picture`,** and it travels in the row's `preview` field. No
  new field on the wire, no local migration, the tile index unchanged; the price is that the address is
  `picture/<hash>.webp`, not `preview/<hash>.mp4`.
- **The row itself says what its results are.** The worker marks a finished job's files as pictures when the row asked
  for a picture size, whatever the provider's answer called them. A picture must be a PNG, JPEG or WebP by its first
  bytes (else the row fails as unreadable) and is kept under that type.
- **One picture per request** (`num_images: 1`); a second one a provider sends is not kept. The picture's file format
  is the provider's own default.
- **Seedream 5.5 has no "auto" shape** (Kie's text to picture must name one); Nano Banana 2.1 has, and on Revana
  "auto" is sent as no shape at all. Kling 4.0's "auto" is left out on both.
- **The models are listed in the built-in order** (Seedance 2.5, Kling 4.0, Nano Banana 2.1, Seedream 5.5), so a
  request or a manifest that names no model still gets Seedance 2.5.
- **A request for a model without a key no longer holds up the app's other requests** (`crates/app-core/src/drain.rs`):
  with four models a `no_route` for one of them must not stop the rest.
- **A database that already has Revana's Seedance 2.5 price keeps 0.06** for 480p input video (a hair above the list;
  the quote corrects the hold anyway). `takes-server price set` changes it.
- **Kling 4.0 pictures are held to 10 MB on Kie**, the figure of Kie's own form: its API page gives none.
- **The stand-in** plays the four models under each shape's own names, refuses a field a model does not have (as both
  real providers do), answers a picture model with a JPEG (a sample's first picture), charges Kie's list prices
  under Kie's names of the three new models, makes a prompt with `#dear` cost half as much again (to see the quote
  raise a hold), and with `#surprise` only at the send (to see a `max_cost_exceeded`). `node tools/dev/stack.mjs up`
  on a new database prices and routes all four models.

What is not done, and the old tests that no longer compile, are under "Known gaps" at the end.

## F1. The Projects page

- Two tabs: **My projects** (I created it) and **Shared with me** (I am a member, someone else created it).
- Newest first by the day the project was created; a heading per day: Today, Yesterday, then the date.
- Needs `created_at` and the creator's name on each project card from the app core (`list_projects`).
- In a browser (no Tauri) the UI runs on small fake data (`app/src/lib/dev.ts`), so pages can be looked at quickly.

## F2 as built

Built on branch `v2-server` (2026-11-23), on top of S1 and S2: the four manager pages that waited for them, one
more command (`manage_spend`), and the three facts the Projects page needed. Checked with `npx tsc --noEmit`,
`cargo check --workspace` and by looking at every page in a browser at 1440 by 900 on sample data (also empty and
with a server that does not answer); the two project queries the server changed, and the four period starts the
Costs page asks for, were run by hand on a scratch Postgres with the server's migrations. No test was written or
run, and nothing was tried inside the desktop app against a real server.

The pages (`app/src/v2/pages`, mounted in `Frame.tsx`; editors never reach them):

- **Models and APIs** (`ModelsPage.tsx`; `manage_models`, `manage_patch_model`, `manage_set_routes`, and
  `manage_keys` for the APIs that have a key). Models under their type of generation (Video, Pictures). Per model:
  the switch "Available to the team"; "Allowed settings", the values of every setting that has a list as
  checkboxes, with the result in words ("Editors can only make 480p."); "API and keys", one API for the model, then
  that API's keys each on a switch with what runs on them now and how the load is spread. Every change saves at
  once and says so in a toast; a refusal shows the server's sentence, and the page reads the truth again.
- **Production** (`ProductionPage.tsx`; `manage_projects`). Every project of every editor, newest first under the
  day it was made, with owner, counts (made, being made, failed, removed) and covers; a filter by person and a
  search. A click opens History on that project.
- **History** (`HistoryPage.tsx`; `manage_history`). A row per generation: picture, who (with "AI agent"), project,
  model, API and key, prompt, settings in a few words, references, state (the reason of a failure, "Removed by
  the editor"), cost, when. Filters by person, project, model and state, a search of the prompts, "Show removed",
  and "Load more" (`next`). A click on a row opens a side panel with everything; a reference opens large.
- **Costs** (`CostsPage.tsx`; `manage_spend`). The total on top, then one table grouped by person, project, model,
  API, or person or AI agent, for today, 7 days, this month or all time.

Where the brief was silent, the simplest choice was taken:

- **One API per model, on the page.** The server keeps a list of keys per model, of any API. The page calls "the
  API of a model" the API of the first key that is on in that list (of the first key in the list when none is on).
  Picking another API sends that API's keys, all on, as the new list; the server keeps the old ones in the list,
  switched off. When keys of two APIs are on (set from the command line), the page says so, and the next change
  made here leaves one API.
- **Changes go one after the other.** Each click is saved at once, but the page sends a model's changes in turn and
  builds each from what the server answered last, so two quick clicks never undo each other.
- **Allowed values.** The checkboxes are an enum's options, On and Off, or a number setting's quick choices
  (`settingChoices`). All of them ticked is sent as "no limit", so a number setting is then free inside its range
  again, not held to the quick choices. The last tick of a setting cannot be taken away. A value allowed from the
  command line that is not a quick choice gets a checkbox of its own.
- **`manage_spend`** (app core and Tauri, managers only) passes `GET /v1/admin/cost` on, the route `takes cost`
  reads. Argument: `query: {by?, since?}`; `by` is `user`, `project`, `model`, `provider` or `actor`, `since` is
  `today`, `month`, a span such as `7d`, or a date. Answer, as the server wrote it: `{by, since_at, rows: [{key,
  name, videos, spent_usd}], total_usd, videos, held_usd}`. The page's "7 days" is the last 168 hours and its "All
  time" asks since 2000-01-01. Types in `app/src/lib/spend.ts`.
- **History starts with removed ones shown** ("Show removed" is on): the page is the full record. Its filters are
  the server's; Production filters in the page, because its route sends every project at once.
- **Other people's media.** Posters, videos (the proxy) and the pictures of references come through the `media`
  scheme, which fetches them from the server the first time (`oversightBits.tsx`).
- **The browser preview.** `lib/devManage.ts` holds the sample answers (`lib/dev.ts` hands it every command it does
  not know). A flat picture stands in for each poster and reference, and no video plays. `?empty` and `?broken` in
  the address show the empty and the failed states.

The three project facts, from the server to the card:

- `GET /v1/changes` and the answers of `POST /v1/projects` and `PATCH /v1/projects/{id}` carry `created_by` (the
  maker's id) and `owner_name` in each project (`takes_core::wire::ProjectView`; both empty from an older server).
- The app keeps them in `projects.created_by` and `projects.owner_name` of its local database (migration
  `0010_project_owner.sql`); an empty value leaves what is stored.
- `list_projects` (and the card `project_create` answers) fills `created_at` (the local row's time, in Unix
  milliseconds), `mine` (no maker stored, or the maker is the signed-in person, whose id is in the account the
  database is bound to) and `owner_name`.

## The first real run

Done on 2026-11-23 on branch `v2`, after `v2-p1` was merged in (P1 is part of what was run). Until then every page
had only been looked at in a browser on sample data.

How it was run: the debug `takes-app.exe` (its pages come from the page server on port 1420) against a local
`takes-server` on a scratch database with the stand-in provider, no key and no model route to begin with, as on a new
server. Two app windows, each with its own data folder and web view profile: the owner (made with `takes-server admin
create`) and an editor who joined with an invite. The windows were driven through the DevTools Protocol with real
mouse and keyboard events, and every picture is of the web view only, at the app's first size (1600 by 900). `takes`
had its own settings folder and keychain service (`TAKES_CONFIG_DIR`, `TAKES_KEYCHAIN_SERVICE`). No real provider
was called. No test was written or run; `npx tsc --noEmit` and `cargo check --workspace` pass. The pictures are
`docs/v2/shots/real-01` to `real-25`.

### What works in the real app

1. **Sign-in and projects.** The owner signs in on the new screen (a wrong password says "The email or the password
   is not right." and empties the field; the app stays signed in over a restart). A new project shows under Today in
   My projects, with its cover once something is made (`real-01`, `real-02`).
2. **Keys and models.** Manage > Keys adds a Revana and a Kie key (both made at the stand-in), with balance and
   spend (`real-03`). Models and APIs lists the four models under Video and Pictures; Quality of Seedance 2.5 was
   limited to 480p; its API was changed to Kie and back, and its key switched off and on. Every change is saved at
   once and said in a toast (`real-04`, `real-19`).
3. **Make, gallery, viewer.** The Make form shows Quality as 480p only, with "Your managers allow only this one."
   (`real-05`). A sent video appears as a tile, waits, shows its percent, and becomes ready with its picture
   (`real-06`). The video plays under the pointer, the viewer opens and plays it, and Download saves
   `<downloads>\Tavio Generator\<project>\<date>_<time>_<id>.mp4` and offers Show in folder (`real-07`).
4. **People.** Invite gives the message with the link (`real-08`), an invite can be taken back, and the second window
   joins with the link, is greeted by name and sets a password (`real-09`). The editor has no Manage pages, sees only
   the allowed settings, and makes videos and pictures in a project of their own (`real-10`, `real-24`). No money,
   key or API word is on the editor's pages or in the editor's local database.
5. **Oversight.** Production shows both people's projects with owner, counts and covers (`real-11`). History shows
   everyone's generations with prompt, settings, references, state and cost; a row opens a panel that plays another
   person's video (`real-12`, `real-13`). Costs shows the spend by person, project, model, API and by person or AI
   agent, for all four periods (`real-14`); People shows each person's count and spend (`real-16`). An item the
   editor removed stays in History, marked "Removed by the editor" (`real-15`, `real-12`).
6. **Settings.** The account, Sign out, the version and the Connect Claude part with its line (`real-17`). The
   Connect Claude and Disconnect buttons were not pressed in this run: they change the Claude Code settings of this
   computer. (Pressed since, with a stand-in for the `claude` program: "The second wave walked together".)
7. **The agent door.** `takes mcp` on stdin: `initialize`, `tools/list` (27 tools), `briefing` and
   `manage_models_get` answered, each answer's text equal to its `structuredContent`. `ui_show` with page `costs`
   opened Costs in the running app with "Shown by your agent" (`real-18`).
8. **P1 in the app.** Make offers New picture with Nano Banana 2.1 and Seedream 5.5, and New video with Seedance 2.5
   and Kling 4.0. A picture, a picture from a reference picture, and two Kling 4.0 videos (one with a reference named
   in the prompt) were made. A picture's tile has no play mark and nothing plays under the pointer; the viewer shows
   the picture itself; Download saves a `.jpg` (`real-20` to `real-23`). A request the stand-in refuses (`#refuse`,
   `#fail` in the prompt) shows as a failed tile with the reason in a sentence, and costs nothing.

### What was broken and is fixed

- **A manager's change did not reach the manager's own Make form.** The app read the list of models at sign-in and
  then every ten minutes, so an owner who added the first key opened a project and read "No model is switched on
  yet" (under it: "They appear here at once"). The app core now reads the list again right after add key, key on or
  off, a model's switch or limits, and its list of keys (`Host::models_changed`).
- **An editor could not remove anything.** The command was there (`generation_remove`), but no page offered it. A
  tile's right-click menu and the viewer's More menu have "Remove from my gallery" (team server only).
- **A picture was treated as a video** (P1 had not touched the web view). Its tile had a play mark and no size;
  hovering asked for `preview/<hash>.mp4`, which is not there; the viewer and the History panel showed only the small
  poster. Now a size byte of 10 to 13 marks a picture (`isPictureSize`, labels 1K, 1.5K, 2K, 4K), the picture to look
  at is `picture/<hash>.webp` (`mediaUrl(info, 'picture', hash)`), and the viewer says Size where a video says
  Quality. The web view's copy of the rules says "picture" for a picture model.
- **References had the wrong names for the new models.** Every reference was `@Image1`, `@Video1`, `@Audio1`. The
  names now come from the model's manifest: Kling 4.0 says `@image_1`, and a picture model names nothing, so its
  reference is "Image 1" and "Mention a reference" is not offered. The viewer marks a stored prompt the same way.
- **"Shown by your agent" pushed the page down** and made the window scroll: it is in the shell's own banner place
  now. `ui_show`'s filters were read by no page: Costs takes `group_by` and `since`.
- **The video under the pointer lay over its neighbours** after a click opened the viewer (the gallery gets narrower,
  the video kept the old tile's place and size): it stops when the gallery is laid out again.
- **History showed a failure's reason as the server's code word** ("Failed real_person"; the sample data had
  sentences there). It now says "Refused: a reference looks like a real person", "It took too long and was stopped"
  and so on (`failWords` in `HistoryPage.tsx`); what the API itself said stays in the row's panel (`real-25`).
- Small things: the viewer opens wide enough for its three buttons in one row (400 instead of 380); the page names
  an empty icon, so the web view no longer asks for `/favicon.ico` at every start; Models and APIs no longer says a
  second API's key was "set outside this page".

### For whoever runs the app next

- **A test build needs `--data <folder>` (or `TAKES_DATA`), and now refuses to start without it.** Before, a start
  with no flags used the installed app's own data folder (`%LOCALAPPDATA%\com.tavio.generator`), opened the account
  signed in there and brought its local database to this build's level (9); the installed 0.1.0 knows level 7 and
  refuses a higher one. `takes-app.exe --help` did exactly that at the start of this run (it printed nothing and
  opened the app). What was changed and how to take it back is in `dev-data\owner-app-backup-2026-11-23` (not in
  git); the owner decides whether it is taken back. Since then (`config::start_refusal`, called first in `run()`): a
  debug build, and any build run out of `target`, stops with one sentence when it has no data folder of its own or
  meets a flag it does not know; `--help` prints the flags and stops (every build). Tried: `--help`, no flags and an
  unknown flag stop with exit code 2 and open nothing.
- A start with `--data` now gets its own web view profile too (`<data>\webview`, unless
  `WEBVIEW2_USER_DATA_FOLDER` is set); before, it shared the installed app's. Give each window a server address of
  its own when the sandbox may be in use (this run used 8797 to 8799).
- Under the page server only: when a changed file is swapped in, the web view can forget who is signed in and show
  the sign-in screen while the app core is still signed in. Reloading the page brings it back. A built app has no
  such swap.

## Try it yourself

One command opens the current version 2 app on this computer, with fake, free videos, apart from everything real.
Run it in a terminal in this folder:

    node tools/dev/try.mjs                  start (the same as: node tools/dev/try.mjs start)
    node tools/dev/try.mjs stop             stop it
    node tools/dev/try.mjs status           what is running
    node tools/dev/try.mjs window editor    a second window, as another person

- **What start does.** It builds what changed (a few seconds when nothing did, some minutes after a big change),
  starts the project's own database program (Postgres) when it is not running, starts a team server of its own
  (`http://127.0.0.1:8797`, database `takes_try`) and the stand-in that makes the fake videos (ports 8798 and 8799),
  and opens the app in a new window named Tavio Generator. Then it prints what to do next.
- **The first time.** Sign in with the email and the password it prints (also kept in `dev-data\try\sign-in.txt`;
  the server address is already filled in). Add the test key: Manage > Keys > Add key, API Revana, any label, and
  the key `standin-key` (the stand-in takes only this one). Then Projects > New project, open it, write a prompt,
  Generate. The video counts up for some seconds and becomes a clip of coloured stripes.
- **Later.** Start again: you are still signed in and your test projects are there.
- **Nothing real is used.** No provider is ever called: a key added in this app goes to the stand-in. The installed
  app and its data, the real server, the sandbox (`tools/dev/sandbox.mjs`: ports 8787 to 8789, database
  `takes_sandbox`) and your own `takes` sign-in are not touched. A download made in the test app lands in
  `dev-data\try\<window>\downloads`, not in your Downloads folder.
- **Where its data lives.** In `dev-data\try` (never in git): `owner`, and one folder for each other window (that
  person's app data), `server` (the test server's files), `logs`, `sign-in.txt` and `pids.json` (what is running).
  The projects themselves are in the database `takes_try`. The tool never deletes anything.
- **How to stop.** `node tools/dev/try.mjs stop` closes the test windows and stops the programs this tool started,
  each by its process number and only while it is still the program that was started. What it did not start is left
  alone: a page server that was already running on port 1420 (the test app loads its pages there; when none runs,
  start runs one and stop stops it), and a Postgres that was already running or that something else is using at
  that moment. Stop says which it left.
- **A second person.** `window editor` opens another window with a data folder of its own; it shows the sign-in
  screen. In the owner's window make an invite (Manage > People > Invite) and paste its link in the new window
  under "Join with an invite link".
- **Seen on 2026-11-23** (pictures `docs/v2/shots/try-01` to `try-04`): the first start and the sign-in, the test
  key, a project with two videos that counted up and became ready, a download into the test folder, stop and start
  again (still signed in, the project there), a second window on its own data folder, and stop: the windows, the
  server and the stand-in were gone, checked by process number. Postgres was stopped the first time and left
  running later, when another program was using it. The tool's own page server was tried on a spare port, because
  one was already running on 1420, and its first start once more, as finished, on a scratch database (taken away
  again). What the check made in `takes_try` is still there: the owner account, the test key and the project
  `First try`.
- **For whoever builds next.** The test data is opened by every later build. When a build can no longer open it (a
  server migration changed after it was applied: start says so; or the local database numbering under "Known
  gaps"), move the database `takes_try` or the folder `dev-data\try\<window>\accounts` aside. The tool makes them
  again, and an app folder reads everything from the server again.

## Sharing as built

Built on branch `v2-share` (2026-11-23, from `v2` at e08cdc0): the first cut of "Sharing a project with another
editor" (plan section 8), without Google Drive. Checked with `cargo check --workspace` and `npx tsc --noEmit`; the
server side for real on a scratch database with the stand-in provider and three test people (40 checks over HTTP,
then 13 through `takes mcp`); the local database's side with a scratch program outside the repository; the pages in a
browser on sample data (`docs/v2/shots/share-01` to `share-10`). Walked inside the desktop app afterwards, with three
people in three windows: see "Walked in the desktop app" below. No test was written or run.

### What a person can do

1. On a project's page, **Share** (in the header) opens a dialog: pick a person of the team by name, choose "Can
   edit" or "Can view", press Share. The dialog lists who has the project (its maker first, each with who shared it);
   each person's access can be changed in place and taken back. Every change is saved at once and said in a toast.
   Only the project's maker, a manager or the owner sees these controls; another member sees the list only
   ("People").
2. The project appears on the other person's **Shared with me** tab at their next sync (the server wakes their app;
   seconds), with the maker's name, and opens like any project: every take of everyone in it, with its small
   picture, playing, and Download.
3. **Can edit** makes things in the project like in an own one. A take is its maker's: cost, history and "who made
   it" stay per person, and the viewer says "Made by <name>" on a take that is not the viewer's own. **Can view**
   cannot make: the Make form gives way to "You can view this project ... Ask <maker> to let you edit it.", and the
   app core and the server refuse a request all the same.
4. **Take back** removes the project from the other person's lists (an open project page goes back to Projects with
   "This project is no longer shared with you."). Nothing is erased: the takes they made stay in the project and in
   the managers' history, and the membership row is kept.
5. A person's own card says "Shared with N people"; a shared one says "Shared by <name>" (", to look at" for view).

### How a person who is added later gets the older takes

The change feed (`GET /v1/changes`) hands out rows above a cursor, and a project's older generations keep their old
numbers, below the new member's cursor. So:

- The feed now holds **every generation of every project the caller is in** (whoever made it), not only the
  caller's own, and each project's view carries `joined`: a number from the same sequence, taken when the share was
  made (0 for the maker).
- The app stores `joined` with the project. When a page that was asked above 0 brings a project whose `joined` is
  not the stored one, the app sets its cursor back to 0 in the same local transaction and pulls again from the
  start (`Db::apply_changes`, `Applied.restart`; `SyncEngine::pull_once` goes on at once). The pages from 0 hold the
  whole project; rows already on the computer are written again, which changes nothing. It happens once per share
  (a change of access keeps the number; sharing again after a take-back makes a new one).
- Nothing is written on the server for this, no row gets a new number, pages stay 500 rows, and a pull that is cut
  off goes on where it was.

The price: the new member's app reads its own rows again too, once per share. Simpler than a second feed for one
project; a project-only catch-up can replace it later without changing the server's answer.

### The server

Migration `0021_sharing.sql`:

- `project_members.access` (`edit` or `view`; the maker's row is `edit`), `added_by`, `joined_seq`.
- `project_members_past`: a share that was taken back. The member's row moves there as it was, with who took it back
  and when, and gets a `seq`, so the feed can say "gone".
- The member triggers also fire on a change of access; `notify_owner()` now wakes the stream of every member of a
  generation's project, so a shared project follows live; an index `generations (project_id, seq)` for the feed.

Routes:

- `GET /v1/team` (everyone): `{people: [{id, name}]}`, every active person but the caller, by name. **This is all
  an editor gets of the team**: no email, no role, no spend, no key. `GET /v1/admin/people` stays managers only.
- `GET /v1/projects/{id}/members` (the people in the project, and managers; the id or the short id): `{project:
  {id, short, name}, owner: {id, name}, can_share, access, members: [{id, name, access, owner, added_at,
  added_by}]}`. `access` is the caller's own (`null` for a manager who is not in it); `added_by` is a name.
- `PUT /v1/projects/{id}/members/{user}` with `{access: "edit" | "view"}` (the maker, a manager or an admin): shares,
  or changes the access; the same again changes nothing. Answers like the `GET`.
- `DELETE /v1/projects/{id}/members/{user}` (the same people): takes the share back; a share that is not there
  changes nothing. Answers like the `GET`.
- Refusals: someone who is neither in the project nor a manager gets 404 (a project's existence is not told); a
  member who is not the maker 403 `not_yours_to_share` ("Only <maker> or a manager can share this project."); the
  maker as the person 422 `is_owner`; a switched-off person 422 `person_off`; an unknown one 404 `no_person`.
- `POST /v1/generations` and `POST /v1/batches` in a project shared "can view": 403 `view_only`, "You can look at
  this project, but not make things in it. Ask <maker> to let you edit it."
- Audit rows, each naming who did it (and human or agent): `project_shared`, `project_share_changed` (with `from`),
  `project_unshared`; the subject is the project, the detail the person's id and name and the access.
- `GET /v1/changes`: generations of every project the caller is in; each `ProjectView` also has `access`, `joined`
  and `shared_with`; each `GenerationView` has `made_by` and `made_by_name`; the answer has `gone` (ids of projects
  that are no longer shared with the caller). A share, a change and a take-back give the project a new `seq`, so
  every member's card is sent again.
- Media: a member reads the posters, previews, playable copies, pictures and reference pictures of every generation
  in the project (`GET /v1/media/...`, `GET /v1/refs/...`), and its original (`GET /v1/generations/{id}/original`,
  `.../last-frame`). A manager who is not in the project still gets no original.
- `GET /v1/projects?full=true` also says `access` (the caller's own), and each member has `access`.
- A project's name must be free among the projects **the person made** (a shared project may have the same name,
  and a new project is never taken for it). The local check follows.

### The app core and the commands

- Local migration `0011_sharing.sql`, the tenth entry of the list (level 10): `projects.access`, `joined`,
  `shared_with`, `gone`; `generations.made_by`, `made_by_name`. A project that is "gone" leaves every list; its rows
  stay.
- `list_projects` cards also carry `access` (`edit` or `view`) and `shared_with`; `rows` also carry `mine` and
  `made_by_name`. `running_count` counts the person's own.
- `generate` in a project shared "can view" answers the problem `view_only` with the sentence above.
- Commands (Tauri and `Host`; types in `app/src/lib/sharing.ts`): `project_sharing(id)` (the `GET`, plus `people`
  from `GET /v1/team` for someone who may share), `project_share(id, user, access)`, `project_unshare(id, user)`.
  `id` is the app's own project id. They pass the server's answers and sentences on.

### Claude's door

`project_share` (`project`, `person`: a name or an id, `access`: edit when left out) and `project_unshare`
(`project`, `person`) are in the one table, for everyone, with the server's rights; both answer who has the project
now. `project_get` and `projects_list` list each member's access and the person's own. `docs/agent/TOOLS.md` was
printed again (29 tools).

### Choices made where the brief was silent

- **The original of another person's take is given to a member.** The server already keeps every original (it
  fetches it from the provider itself) and the app's Download asks the server for it, so Download and "Use as a
  reference" work on a teammate's take as they are. No button had to say "the file is on <name>'s laptop": that
  would not be true in this build. If originals should stay with their maker, it is one condition in
  `crates/server/src/http/media.rs` (and the button then needs the sentence).
- **Taking back moves the membership row** to `project_members_past` instead of marking it, so every existing "is
  this person in the project" query stayed as it was.
- **A take its maker removed** leaves the feed for every member (it stays in the managers' history).
- **Only the maker removes or cancels a take.** On another person's take the app says "Only <name> can remove this
  item." and the viewer does not offer it.
- **A member cannot leave by themselves**, and cannot rename the project (as before).
- **A manager who is not in a project** can share it and read who has it, but still opens it through Production and
  History, not on the Projects page.
- **`GET /v1/team`** lists managers and the owner too (a project can be shared with them), by name only.
- **The browser preview**: project 1 is shared with two people, "Studio Hair Serum launch" is shared with the viewer
  to edit (three of four takes are its maker's), "CAM 340" to look at; `?editor` shows the app as an editor.

### Seen working

- Server (scratch database `takes_share`, ports 8807 to 8809, the stand-in only; dropped afterwards): before the
  share the second person's feed had only their own project and take; after it their next pull brought the project
  with the maker's name, "view" and a `joined` number and none of the three older takes; a pull from 0 (in pages of
  2) brought all three, marked as the maker's, and no row twice; no cost, price, provider or key word in anything
  pulled. Poster, preview, playable copy and original read as the member; the original refused to a manager outside
  the project. "Can view" refused at `POST /v1/generations` and `POST /v1/batches`; an editor outside the project
  got 404 on sharing it, on reading its members and on its files; a member who is not the maker 403 on sharing, on
  giving themselves edit and on taking back. After "can edit" the member made a take: it, and its row in the cost
  book, are theirs, and the maker's feed shows it as theirs. After the take-back: `gone` in the next pull, nothing
  of the project in a pull from 0, its files closed, generating refused, the take still in the managers' history,
  the membership row in `project_members_past`. Shared again: a new `joined`. Five audit rows, each with who.
- `takes mcp` (each call its own session, `TAKES_SERVER` and `TAKES_TOKEN`): `project_get` with the members'
  access, `project_unshare` and `project_share` by name, the same call twice, an unknown name, a member's refused
  share and take-back, a "view" member's refused `generate`, the owner role's change.
- Local database (a scratch program on `takes-client-db`): the cursor goes back to 0 exactly when a shared project
  with a new `joined` arrives above 0; the pull from 0 fills the project; a change of access does not restart; a
  take-back hides the project and deletes nothing; sharing again restarts; a new computer does not restart.

### Walked in the desktop app

Done on 2026-11-23 on `v2` after the merge (c727a3c), the way of "The first real run": the debug `takes-app.exe`
(pages from the page server on port 1420) against a local `takes-server` on a scratch database (`takes_walk2`, ports
8827 to 8829, the stand-in only; dropped afterwards). Three windows, each with its own data folder, web view profile
and downloads folder: the owner (Olivia Owner), an editor who joined with an invite (Eddie Editor) and, for the last
checks, a second invited editor (Vera Viewer). The windows were driven through the DevTools Protocol with real mouse
and keyboard events; every picture is of the web view only, at 1600 by 900 (`docs/v2/shots/realshare-01` to
`realshare-12`). The web views ran with `CalculateNativeWinOcclusion` switched off, so a window that another one
covered kept drawing, as it does on its own person's screen. `takes` had its own settings folder and keychain name.
No real provider was called. No test was written or run.

**What works.** The times are from the press in one window to the change in the other, with both windows open and
nothing restarted or reloaded.

1. The owner signs in, adds the stand-in key and makes a project with two videos and a picture.
2. The owner invites an editor, who joins in the second window. The editor's Shared with me tab says "Nothing is
   shared with you yet".
3. Share, the editor, "Can edit" (`realshare-01`): the project is on the editor's Shared with me tab about 0.2
   seconds later, with "3 items" and "Shared by Olivia Owner" (`realshare-02`). It opens with the three older takes
   and their small pictures (`realshare-03`). Another person's files come through the app's `media` scheme like
   one's own: `poster/<hash>.webp` on the tiles, `preview/<hash>.mp4` under the pointer, `proxy/<hash>.mp4` in the
   viewer, `picture/<hash>.webp` for a picture, and the small picture of a reference. The viewer says "Made by Olivia
   Owner". Download saved `<editor's downloads>\Tavio Generator\Spring serum ad\2026-11-23_0457_g101.mp4` (a
   picture as `.jpg`) and offered Show in folder (`realshare-04`). Use as a reference put the video into the Make
   form as `@Video1` (`realshare-05`).
4. The editor made a video with that reference. The owner's open gallery showed the new tile about 0.5 seconds
   after the press, counting up, then ready with its picture; the owner's header said "1 item is being made". The
   owner's viewer says "Made by Eddie Editor" and shows the editor's reference (`realshare-06`). History has the row
   under Eddie Editor (`realshare-07`) and Costs counts one paid generation for Eddie Editor. The other way round
   too: a picture the owner made was in the editor's open gallery 0.2 seconds later.
5. "Can view": 0.2 seconds later, without a reload, the editor's open project page shows the view-only line in the
   place of the Make form and "Can view" beside the name (`realshare-08`). The app core answers a `generate` for it
   with "You can look at this project, but not make things in it. Ask Olivia Owner to let you edit it." and makes
   nothing. Back to "Can edit", the form is back as fast. A person who can only view still plays and downloads.
6. Take back: the editor's open page went back to Projects about 0.3 seconds later with "This project is no longer
   shared with you." (`realshare-09`), and the project was on neither tab. The owner's project kept all four items,
   and History kept the editor's take.
7. Shared again: back on the editor's tab after 0.2 seconds, with its cover and every take, the editor's own
   included.
8. The editor's own project, shared with the owner, was under the owner's Shared with me 0.2 seconds later, as
   "Shared by Eddie Editor" (`realshare-11`). In the owner's project the editor's People dialog only lists who has
   it, with "Only Olivia Owner or a manager can share this project or take it back." (`realshare-10`).
9. Cards: "Shared with 1 person" and "Shared with 2 people" on an own project, "Shared by Olivia Owner" and "Shared
   by Olivia Owner, to look at" on a shared one. Production still shows both projects, each with its maker "and 1
   more" (`realshare-12`).
10. `takes mcp` as the owner: `project_get` listed the members with their access; `project_share` with `view`,
    `project_unshare` (by the short id) and `project_share` again each showed in the editor's open Projects page
    within 0.2 seconds (", to look at", gone, back); an unknown name was refused with a sentence.

Also seen: the editor's app closed and opened again (still signed in, both projects there, the shared one whole);
"Only Olivia Owner can remove this item." when the editor tries to remove the owner's take. **Nothing an editor
should not see was found**: no cost, price, API, provider or key on the editor's pages, in what the pages get from
the app core (a member: name and access; a person to pick: name) or in the editor's local database.

**What was broken and is fixed.**

- **A project's card did not follow its items while the Projects page was open.** A project that had just been
  shared showed a folder in the place of its cover until the page was left and opened again: the small pictures of
  another person's takes arrive a moment after the project, and the page read its cards again only when the
  projects themselves changed. A card's count and "being made" stood still the same way while a teammate made
  something. `ProjectsPage.tsx` now reads the cards again when items change, at most every two seconds. Seen after
  the fix: a new member's card got its cover by itself two seconds after it appeared, and a card went to "2 items ·
  1 being made" and back while a teammate's video was made.

**Still open** (small; none stops the work):

- Closed after the walk (aba9e9d): in a project a person can only view, "Use as a reference" and "Use the prompt
  and settings again" are still in the menus, but they now answer "You can only look at this project, so it has no
  Make form to use this in." and fill nothing (`useLookOnly` in `actions.ts`). Seen in the desktop app since, both
  lines of a tile's menu ("The second wave walked together").
- A tile's right-click menu still offers "Remove from my gallery" on another person's take; it now answers the
  sentence above at once, without asking first (`askRemove`). (The tile is not told who made the take.)
- A manager who is a member of someone else's project reads "Shared with 1" on its button when they are the one.
- Closed since (08cd6c6): the toast after a download lay over the viewer's Download and Use as a reference buttons,
  at the window's first size, until it went or was closed. Toasts now come up beside the open viewer.
- Closed since (bd7248e): in the New project dialog the title had the keyboard focus, not the Name field, so a
  person had to click the field before typing.
- Not walked: a take its maker removes while others have the project open (the gap of S2 below), a request queued
  while offline, the first sign-in on a new computer of a person who already has shared projects, a renamed person.

## Connect Claude in one click, and small fixes

Joined into `v2` on 2026-11-23 (07d537c, through branch `v2-join`) together with sharing. After the join the test app
of `tools/dev/try.mjs` was started once and read through the DevTools Protocol, with no click on Connect Claude: it
opened signed in with its project, the project page had Share and Generate, Settings showed the part below, and the
line carried the test app's three settings (`-e "TAKES_DATA=…\dev-data\try\owner"`, `-e "TAKES_CONFIG_DIR=…\owner\takes"`,
`-e "TAKES_KEYCHAIN_SERVICE=takes-try"`; see `docs/v2/MCP.md`, "An app that is not the installed one"). The button
itself was pressed with such settings later, with a stand-in for the `claude` program: the stand-in got the line's
own words, and `takes mcp` started with the three settings answered as the person ("The second wave walked
together"). The owner's own click with the real `claude` is still to come.

Built on branch `v2-polish` (2026-11-23, from `v2` at e08cdc0). Checked with `cargo check --workspace` and
`npx tsc --noEmit`, and by hand in the debug desktop app against a team server of its own (database `takes_polish`,
the stand-in provider, an owner made with `takes-server admin create`), driven through the DevTools Protocol with
real clicks; the window was checked to show this branch's own page server. No test was written or run. The pictures
are `docs/v2/shots/polish-01` to `polish-10`.

### What was built

- **Connect Claude does everything in one click.** The button signs `takes` in as the person who is signed in to
  the app, on the same server, and then runs the line. The app core makes an agent token with the app's own sign-in
  (`POST /v1/agent-tokens`, named `claude-code <computer>`), keeps it where `takes agent-token new` keeps it (the
  Windows keychain) and writes `takes`' settings file; every tool of `takes mcp` then answers at once, as that
  person, marked as an agent. Disconnect signs `takes` out as `takes logout` does (the token is revoked on the
  server) and runs `claude mcp remove`. The contract, and exactly what is written where, is in `docs/v2/MCP.md`
  ("Connecting Claude").
- **One code for `takes`' sign-in.** Where the sign-in is kept moved from `crates/cli/src/creds.rs` to
  `crates/app-core/src/takes_signin.rs` (the settings file, the keychain entries, `TAKES_CONFIG_DIR`,
  `TAKES_KEYCHAIN_SERVICE`, and the steps of a sign-out). `takes` uses it from there, and so does the button, so
  the two cannot drift. `takes logout` and Disconnect are the same function.
- **Settings** says: "Connect Claude adds this app to Claude Code and signs Claude in as you, in one click, so it
  can start working at once. Disconnect takes both back." Above the buttons one line says how it stands: "Claude is
  signed in on this laptop as <name>." or "Claude is not signed in on this laptop yet."
- **The installer carries `takes.exe`.** `tools/release/release.mjs build` now builds `takes-cli` first and names
  `takes.exe` as a bundled file in the config it merges for that one build (`bundle.resources`), so the installer
  puts it in the install folder next to `takes-app.exe` and the uninstaller takes it away. It is not in
  `tauri.conf.json`: a bundled file must exist whenever the app is compiled, also for a plain `cargo check`.
- **`ui_show`'s filters reach the pages.** History reads `person`, `project`, `model`, `state`, `text` and
  `show_removed`; Production `person` and `text`; People `person` and `text` (the page got a search box); Costs also
  `min_usd` ("Only people with $300.00 or more are shown: 2 of 5." with "Show all"). The keys are in
  `docs/v2/MCP.md` ("The filters each page reads") and in the `ui_show` tool's own description, so `tools/list`,
  `help` and `docs/agent/TOOLS.md` carry them.
- **Remove asks first.** "Remove from my gallery" (a tile's right-click menu and the viewer's More menu) opens one
  question: "Remove this from your gallery?" / "It stays in the team's history." with Remove and Cancel.
- **Right words for pictures.** A failed picture says "This picture could not be made." (and "The picture took too
  long and was stopped. Try again.", "This picture was cancelled."); a download of a picture that fails says "Could
  not save this picture.", and the app core's own sentences say "picture" too ("Only finished pictures can be
  downloaded.", "The picture could not be saved: ...").
- **A page that breaks does not leave an empty window.** The page area is inside an error boundary
  (`app/src/v2/PageBoundary.tsx`): the menu stays, and the area says "This page hit a problem." with "Reload the
  page". Every page has a boundary of its own, so picking another page always works.
- **The toast warning is gone.** The app is inside Astryx's `LayerProvider` (`app/src/main.tsx`), which is where
  `useToast` looks for its place; the first toast no longer warns "No LayerProvider found".

### Choices made where the brief was silent

- **Only an agent token, not a second sign-in.** The app does not know the password, and handing its own session to
  `takes` would let `takes logout` sign the app out. So `takes` holds the agent token alone. `takes agent-token new`
  in a terminal then says it needs the person's own sign-in; nothing else needs one.
- **What `takes` held before.** The same person on the same server: a `takes login` of their own stays, and the agent
  token made on this computer before is revoked (one per computer, as `takes agent-token new` has it; a second press
  of the button leaves one live token). Someone else, or another server: signed out first, as `takes logout` does.
- **Sign-in first, then the line.** When the server cannot be reached the button changes nothing in Claude Code
  either. When the `claude` program is not found (or does not finish), Claude is signed in all the same and the
  sentence says to run the line; the Connect button is therefore live whenever `takes.exe` is there.
- **Disconnect signs `takes` out whoever signed it in**, also a `takes login` made by hand.
- **The line carries no variables.** `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE` are read by the app exactly as
  `takes` reads them (the same code); the line Claude Code keeps is the contract's, unchanged.
- **Making a token is never sent twice** (a second try after a lost connection would leave a token nobody holds): it
  goes out once, on a new connection.
- **An agent's filters start from a plain page**, are taken once for each showing, and always land in the page's own
  boxes, where the person sees and clears them. `min_usd` has no box: its line and "Show all" are its control.
  History's `show_removed` is `false` or `true`; "only the removed ones" is not offered by the page.
- **"Reload the page" draws the page again**; it does not restart the whole window.
- **`takes mcp` says how to sign in with the button first** ("open Tavio Generator, go to Settings and press Connect
  Claude"), the terminal second.

### How it was seen to work

- **Connect Claude.** The debug app was started in an environment where the real `claude` cannot be reached (its
  PATH held only a stand-in `claude.cmd` that writes its arguments into a file, and Windows' own folders; its user
  folder was a scratch one), with a `TAKES_CONFIG_DIR` and a `TAKES_KEYCHAIN_SERVICE` of its own. One real click on
  Connect Claude: the toast said "Claude Code is connected and signed in as you. Open a new Claude Code session to
  use it.", the stand-in was called with `mcp remove --scope user tavio-generator` and then `mcp add --scope user
  tavio-generator -- "<folder>\takes.exe" mcp`, the settings file held the server, the person and the token's id,
  and `takes mcp`, started with the same two variables and no `takes login`, answered `briefing` as that person,
  recorded as an agent (27 tools). A second click left one live token on the server (the first revoked). Disconnect:
  `mcp remove` again, both tokens revoked on the server, the settings file and the keychain entry gone, and
  `briefing` answered "Nobody is signed in to takes on this computer." with the new advice. The real `claude mcp
  add` was never run, and nothing under `~/.claude` was touched.
- **The installer.** Without any secret: the release script's own steps for `takes` (build, copy, the merged config)
  and then the same `tauri build` the script runs, without the updater's signature. It made
  `Tavio Generator_0.1.0_x64-setup.exe` (7.18 MiB); its installer script has `File /a "/oname=takes.exe"` right after
  the app's own program, into the install folder, and `Delete "$INSTDIR\takes.exe"` in the uninstaller. **Not
  checked:** `release.mjs build` as a whole (it reads the updater's signing key, which was not touched), and an
  install (the installer was never run: it would replace the installed app). The test installer was deleted.
- **The filters.** Four `ui_show` calls through `takes mcp` at the running app: History opened with all six set
  (`polish-04`), Costs with "Only models with $0.10 or more are shown: 1 of 2." (`polish-05`), Production with the
  person and the search set, People with "1 of 2 people match" for a person named by email.
- **Remove**: the question from a tile's menu and from the viewer's More menu; Cancel kept the tile, Remove took it
  out and the server kept the row, marked removed (`polish-09`). **A failed picture** in the viewer: "This picture
  could not be made. Try again." (`polish-08`). **A page that breaks**: Costs was made to throw for a moment; the
  page area said so, the menu worked, and the page came back after the fix (`polish-10`). **The warning**: no line
  about `LayerProvider` in the console after the first toasts.

### What is left

- Closed in the join: the tile's own tooltip said "video" for a failed picture ("This video could not be made. Try
  again." under the pointer). `Tile.tsx` now has the one line (`isPictureSize(p.resolution) ?
  failLongPicture(p.reason) : failLong(p.reason)`). Not seen with a reason whose sentence names the kind: the
  stand-in's refusal reads "A reference looks like a real person. Use a different picture and try again." for both.
- Closed since (019e4e0): the header's "1 item is being made" stayed a moment after the tile was ready (it read the
  project's card at most every two seconds). It now reads the card at once when an item starts or stops being made.
- **An update while Claude Code is open.** The installer checks that the app itself is closed, not `takes.exe`. A
  Claude Code session keeps `takes.exe` running, so an update may stop at "cannot write takes.exe" until the person
  closes Claude Code and presses Retry (Ignore keeps the old `takes.exe`). An installer hook that stops `takes.exe`
  first would close this; it was not written because it cannot be tried without installing.
- **`takes.exe` in the installer is not code signed by anything checked here** (no certificate is set up; whether
  the bundler signs a bundled program once one is, was not tried).
- Connect Claude was pressed with a stand-in `claude`, never with the real one; the installed app was not seen.
- The page shows whether Claude is signed in (what the app can know), not whether Claude Code still has the
  connection (only the `claude` program knows).
- The old tests were not run. `takes logout` prints what it printed before (its steps now live in the app core); a
  test that pins the "how to sign in" sentence of `takes mcp`, or the old sentences of `claude_connect`, will fail
  until it is brought up to date. `cargo check --workspace --tests` was not run either.
- An editor still cannot bring a removed item back.

## The update deadline and the Docs page as built

Built on branch `v2-updates` (2026-11-23, from `v2` at 17bf356). Checked with `cargo check --workspace` and
`npx tsc --noEmit`, in a browser on sample data, and by hand in the debug desktop app against a team server of its
own (database `takes_updates`, port 8857, an owner made with `takes-server admin create` and an editor who joined
with an invite, each window with its own data folder), driven through the DevTools Protocol with real clicks; both
windows were checked to show this branch's own page server (port 1435). No test was written or run. The pictures are
`docs/v2/shots/updates-03` to `updates-10` and `docs-01` to `docs-06`.

### An update that cannot be put off (the plan's point 4)

- **The owner sets a deadline for a version**: "everyone must be on version X or newer by a day and a time".
  Settings has a part **Updates** for the owner only, under "This app": the newest version on the team server, the
  deadline if one is set with who set it, a date and time field, "Set the deadline" / "Change the deadline" and
  "Clear the deadline" (`app/src/v2/pages/UpdatesPart.tsx`). Claude has the same as one tool,
  `manage_update_deadline` (for managers and the owner, risk `change`; a manager can read, only the owner sets).
- **Before the deadline** every app on an older version shows one line in the frame's banner place that cannot be
  closed: "Update by Mon 30 Nov, 18:00. Your work is saved." with "Restart and update now". In the last hour it
  counts down ("... 40 minutes left."), in the last five minutes with seconds ("... 3:32 left."). An agent's "Shown
  by your agent" line shows under it; both can show at once. An open app learns of a new deadline within half a
  minute, without a restart (it asks the server every 30 seconds).
- **When the deadline passes**, an app that is still open on the older version is covered by one page: "This
  version is too old to go on" / "The app restarts to update to version X. Your work is saved, and what you were
  sending goes out after the update." By itself it gets the new version when it is not downloaded yet (showing
  "Looking for the new version", "Getting the new version: 42%"), lets the commands that are running finish (up to
  30 seconds), and asks the updater to install; on Windows the installer then closes the app and opens the new one.
  When it cannot, the page stays, says why in one sentence and offers "Try again": the server cannot be reached; the
  new version is not on the server yet; it could not be downloaded; its file did not pass the check that it is
  ours. The page also has "Sign out" and, for the owner, "Clear the deadline".
- **From the deadline on the server refuses the older version.** Every request names its version in the header
  `X-Takes-Version` (the app and `takes` did not say their version before; `takes` only in its `User-Agent`). After
  the deadline a request with an older version, or with none (an old `takes`, a script), gets **426** with
  `{"error": {"code": "upgrade_required", "message": "This version is too old to go on: open Tavio Generator and let
  it update to version 0.2.0 or newer.", "min_version": "0.2.0", "deadline": <ms>}}`. `takes` prints that sentence;
  the agent door answers it with what to do. A request the app had queued is kept and goes out after the update
  (`drain.rs` treats 426 like a busy server).

### Routes, commands and shapes

- `GET /v1/app/deadline` (no token): `{newest, min_version, deadline, now}`. `newest` is the version in the
  releases folder's `latest.json` (null without one), `min_version` and `deadline` are null when no deadline is set,
  `now` is the server's clock; times are Unix milliseconds. The app counts down against the server's clock.
- `GET /v1/manage/update-deadline` (managers and the owner): the same with `set_by` (a name) and `set_at`.
- `PUT /v1/manage/update-deadline` (the owner only; anyone else 403 `owner_only`) with `{version?, deadline}`:
  `deadline` is Unix milliseconds or an RFC 3339 time. Refused: 409 `no_version` (the server offers none), 422
  `version_not_offered` (above the newest offered), 422 `bad_version`, 422 `bad_deadline` (not a time, or not still
  to come). `DELETE` clears. Both answer what `GET` answers.
- The server keeps it in `update_deadlines` (migration `0024_update_deadline.sql`): every set and every clear is a
  new row (a clear has no version), the newest row holds, nothing is erased. Audit rows `update_deadline_set` and
  `update_deadline_cleared` name who did it (marked `agent` when Claude did).
- The refusal is one layer in front of every route (`updates::gate`); the deadline is held in memory
  (`AppState.deadline`) and replaced by the two routes.
- Tauri commands: `update_deadline`, `update_deadline_manage`, `update_deadline_set {version, deadline}`,
  `update_deadline_clear` (each answers the server's JSON), `update_now` (the update that cannot be put off; the
  event `update-progress` carries `{step: "checking" | "downloading" | "saving" | "installing", done, total}`), and
  `claude_tools`. The web view's side is `app/src/v2/updateDeadline.tsx` and `app/src/lib/updates.ts`.

### The Docs page

- **For people**: thirteen short how-to pages of numbered steps (fourteen since ffb9801: the team's library, and the
  sign-in page got its Google part) (sign in and join; make a video or a picture;
  references; download; share; remove; connect Claude; update the app; for managers: invite people, keys, models and
  allowed settings, Production, History and Costs; for the owner: set an update deadline). An editor is not shown
  the managers' pages. A list of the pages on the left, a search box over titles and text. Every sentence is data in
  one file, `app/src/v2/docs/howTo.ts`: when a page of the app changes, its how-to is changed there.
- **For Claude**: "Claude's tools", read from the one table of the door. The command `claude_tools` runs the
  `takes` program beside the app (`takes mcp --print-tools --json`, new: the table as `{tools: [{name, title, about,
  for, risk, input}]}`), so the page cannot drift from the door. An editor's app takes the managers' tools out
  before the list reaches the web view.
- `ui_show` with page `docs` reads the filter `topic` (a how-to's id, or words of its title; `tools` for Claude's
  tools). It is in the tool's description and in `docs/v2/MCP.md`.

### Choices made where the brief was silent

- **Only a version the server offers can get a deadline**, and the version is the newest offered unless one is
  named. A deadline for a version nobody can download would lock the whole team out.
- **What an old app still gets after the deadline**: the update check, the update files and the deadline
  (`/v1/app/...`), sign-in and joining with an invite (a signed-out app cannot ask for its update; since dfeec48
  the Google ways too: `/v1/sign-in-ways`, `/v1/sessions/google/start`, `/v1/sessions/google`,
  `/v1/invites/accept/google`), sign-out,
  `/v1/health`, the owner's own deadline route (so a deadline that locks everyone out can be cleared from an old
  app, also by Claude), and the pages a browser opens (the home page, an invite's page, `/download`).
- **Clearing is a new row**, not an erased one. A deadline must be still to come when it is set.
- **The deadline is read every 30 seconds** by each open app, not pushed.
- **"What is being saved"** is every command of the web view that is running (a download being copied, a
  reference being added, a request being written). The outbox is not waited for: what it has not sent stays queued.
- **The line's button** also gets the new version first when it is not downloaded yet, with its progress in the line.
- **An editor's Docs** has no manager how-tos and no manager tools.

### How it was seen to work (the debug app, two windows)

- The owner's Settings showed "Updates" with the newest version 0.2.0 (a releases folder of the walk's own); the
  editor's Settings has no such part, and the server answered the editor's own try 403 `owner_only`.
- A deadline set 40 minutes ahead: both windows showed "Update by today, 06:28: 40 minutes left. Your work is
  saved." after 10 seconds, without a restart (`updates-03`); a deadline 3 hours ahead showed "Update by today,
  08:53." after 28 seconds (`updates-04`). "Change the deadline" was pressed in Settings. The last minutes counted
  "3:32 left" then "3:30 left" (`updates-06`).
- The line's button before the deadline, with no update file on the server: "The new version is not on the team
  server yet. Tell the owner, then try again." in the line (`updates-05`).
- When the deadline passed, both windows showed the page by themselves, tried the update and stayed with the same
  sentence and "Try again" (`updates-07`, `updates-08`). With an update file whose signature is not ours, "Try
  again" downloaded it and said "The file of the new version did not pass the check that it is ours, so it was not
  installed. Tell the owner." (`updates-09`).
- The server's refusal: `GET /v1/models` as version 0.1.0 and with no version: 426 `upgrade_required`; as 0.2.0:
  200; the deadline itself could still be read. `takes status` (its own `TAKES_CONFIG_DIR` and
  `TAKES_KEYCHAIN_SERVICE`, signed in through `TAKES_SERVER` and `TAKES_TOKEN`): "error: This version is too old to
  go on: open Tavio Generator and let it update to version 0.2.0 or newer. (upgrade_required)".
- The owner pressed "Clear the deadline" on the page: both windows were back at work after 6 seconds, the server
  answered version 0.1.0 again (`updates-10`). Cleared again from Settings: the line left both windows within half
  a minute.
- Docs as the owner: all thirteen how-tos and Claude's tools with the twelve manager tools (`docs-01`, `docs-03`);
  the search "take back" left five pages and showed "Share a project" (`docs-02`), "zzzz" said "Nothing matches".
  As the editor: no manager page and no `manage_` tool (`docs-04`). `ui_show` with `topic` opened "Share a
  project", "Connect Claude", "Set an update deadline" and Claude's tools, with "Shown by your agent" under the
  update line (`docs-05`, `docs-06`).

### What is left, and what was not checked

- **The install and the restart were not seen.** No signed update exists here and no installer was built or run.
  The walk went as far as the app asking the updater for the new version and checking the file's signature (it was
  refused, as it must be); the step after that, `Update::install`, is the same call "Restart and update now" has
  always made. The download's progress was only seen on sample data in a browser (on this computer the 6 MB file
  came down at once).
- On this branch **`ui_show` with a topic was sent to the app's own door directly** (the same request the tool
  sends), not through `takes mcp`; the tool `manage_update_deadline` was not called; and the date and time field
  was not typed into (the deadline was set through the server's route as the owner, and "Change the deadline" was
  pressed with the field as the page filled it). All three were done since, in "The second wave walked together":
  `ui_show` with a topic through `takes mcp`, the tool read, set (`by: 2h`) and cleared a deadline, and the owner
  picked the day in the calendar and typed the time.
- **Not built, as the brief says**: a new version going to a few laptops first, pausing a rollout, and the small
  separate updates for website knowledge.
- A signed-out app does not show the line or the page (it asks for the deadline only while someone is signed in).
- An app that was closed over the deadline opens, shows the page and updates from there; the old "installs at the
  next start" step was not changed.
- A release build asks for updates only every 6 hours until the line's button or the deadline's page asks at once.
- No old test was run. Tests that will fail until they are brought up to date: the server's list of tables
  (`update_deadlines`) and of routes (four new), the count of tools at the door (30 now), the reference
  `docs/agent/TOOLS.md` if a test pins it, and a test that builds `AppState` by hand (the new field `deadline`).
- Two files of the walk held this computer's user folder in a path the Settings page prints, so their pictures
  (the owner's and the editor's Settings before a deadline) were not kept.

## Google sign-in as built

Built on branch `v2-google` (2026-11-23, from `v2` at 17bf356). Checked with `cargo check --workspace` and
`npx tsc --noEmit`; the screens in a browser on sample data; the server's routes by hand against a stand-in for
Google; and the whole way inside the debug desktop app (its window was checked to show this branch's own page server
on port 1433) against a team server of its own (database `takes_google`, port 8837; dropped afterwards), with two
windows, each on its own data folder. **The real Google was never called and nobody's real browser was opened**: a
stand-in played Google (`tools/dev/fake-google.mjs`, port 8838) and a small program played the browser
(`TAKES_BROWSER`). No test was written or run. The pictures are `docs/v2/shots/google-01` to `google-10`.

### What a person can do

1. **Sign in with Google.** When the server offers it, the sign-in screen has "Continue with Google" under the
   password form (`google-01`). A press opens the person's own browser at Google's sign-in page; the app says "Finish
   in your browser" and waits, with a Cancel button (`google-02`). When Google is done, the browser tab says "You are
   signed in. You can close this tab and go back to Tavio Generator.", and the app is signed in and stays so over a
   restart (`google-04`). A Google address nobody signs in with is refused in the app and in the tab with one
   sentence: "Nobody on this team signs in with <address>. Pick another Google account, or ask a manager for an
   invite." (`google-03`).
2. **Join with Google.** On the join screen, once an invite link is pasted, "Join with Google" stands under the
   password way, with "Use the Google account of <the invite's address>. You then need no password." (`google-05`).
   The Google address must be the invite's own (the case of the letters does not matter). Another address is refused
   with "This invite is for <invite's address>, but you signed in to Google as <Google address>. Sign in to Google
   as <invite's address>, or ask your manager to change the invite." (`google-06`); the invite stays open, and the
   manager sees the try on the People page, under the open invite: "Someone tried to join with another Google
   address: <address>" (`google-07`). A person who joins with Google has no password (`google-08`).
3. **People page.** A column "Signs in with" says "Google", "password" or "Google or password" for each person
   (`google-09`).
4. **A server without the Google settings** offers no Google sign-in: the app asks the server, shows no Google
   button, and everything is as before (`google-10`).

(Built since, on branch `v2-reset`: "A forgotten password as built". The paragraph below is how it was before.)

**A password for someone who joined with Google: nothing gives one today.** There is no reset by a manager, no
"forgot my password" and no command on the server that sets a password for a person who already has an account (only
`takes-server admin create` and joining with an invite ever set one). The account can hold both (the owner's does:
"Google or password"); the way to add or change a password is still to be built (the plan: a manager sends a one-use
reset link). Until then a person with Google only signs in with Google only, and the password form answers them "The
email or the password is not right." `takes login` in a terminal still asks for a password, so such a person connects
Claude with the Connect Claude button, which needs none.

### How it works

The standard way for a desktop app (authorization code with PKCE and a loopback redirect):

1. The app starts listening on `http://127.0.0.1:<a free port>/` for one answer, and makes two random values: `state`,
   and a verifier whose SHA-256 is the "code challenge" (`crates/app-core/src/google.rs`).
2. It asks the server for the address to open (`POST /v1/sessions/google/start`). The server holds the Google client;
   the app never has its secret.
3. The app opens that address in the person's default browser. The person signs in at Google. Google always shows its
   account chooser; when joining, it starts with the invite's address.
4. Google sends the browser back to the app's loopback address with a one-use code and the `state`. The app takes the
   answer only when `state` is its own (anything else gets a small page and the wait goes on), then stops listening.
5. The app sends the code and the verifier to the server. The server swaps them at Google (with the client's secret)
   for Google's ID token and checks it: signed (RS256) with one of Google's published keys, issued by Google
   (`https://accounts.google.com`), made for this server's client, not run out, and `email_verified` true. Then it
   finds the active person with that address (any case) and starts a session exactly as the password sign-in does.
6. The browser tab was kept waiting meanwhile and now hears how it ended, so it says the truth: "You are signed in",
   or the one sentence why not. The app never sees a Google password or a Google token; the server reads the ID
   token once and keeps none. The only thing asked of Google is who the person is (`openid email profile`).

### The server

Migration `0022_google_signin.sql`: `users.google_sub` (Google's own id of the Google account that last signed in
as this person; empty for someone who never signed in with Google). `users.password_hash` was always allowed to be
empty: a person who joined with Google has none.

Routes, all without a sign-in, like the password sign-in (`crates/server/src/http/google.rs`):

- `GET /v1/sign-in-ways` -> `{password: true, google: true|false}`.
- `POST /v1/sessions/google/start` `{redirect_uri, state, code_challenge, login_hint?}` -> `{url}`. `redirect_uri`
  must be `http://127.0.0.1:<port>/` and nothing else; `code_challenge` is the SHA-256 of the app's verifier
  (base64url). The address carries `prompt=select_account`.
- `POST /v1/sessions/google` `{code, code_verifier, redirect_uri, device}` -> `{token, user}`, as `POST /v1/sessions`.
- `POST /v1/invites/accept/google` `{token, code, code_verifier, redirect_uri, device, name?}` -> `{token, user}`,
  as `POST /v1/invites/accept`. `token` is the invite's. The account's name is the invite's, else `name`, else the
  name Google gives.
- Refusals: 404 `google_off` (no Google settings), 422 `bad_request` (a start that is not well formed), 401
  `google_refused` ("Google did not confirm this sign-in. Try again.": Google refused the code, or its ID token failed
  a check; the log line says which, never with a code or a token), 503 `google_unreachable`, 403 `no_account` (an
  address nobody has, and a person who is switched off: one sentence for both; it tells the owner of that Google
  address about their own address only), 403 `wrong_google_address` (names both addresses), 410 `invite_invalid`,
  429 `locked`.
- Tries are counted on the network address like wrong passwords (30 in 15 minutes lock it): a refused code, an
  address nobody has, an invite that does not work and a wrong Google address each count; a success and "Google
  could not be reached" do not. The invite is looked at before Google is asked.
- Audit rows: `sign_in` and `invite_accepted` carry `"way": "google"`; `sign_in_failed` with the Google address as
  its subject; `invite_wrong_google` (subject: the invite's address; detail: the invite, the Google address, the
  invite's name).
- `GET /v1/admin/people`: each person has `signs_in_with` (`google`, `password`, `google_or_password`), each open
  invite `wrong_google` (the newest refused Google address, or null).
- Google's signing keys are read once and kept in memory for an hour; a key id that is not in the list reads them
  again, at most once a minute.
- The privacy page (`GET /privacy`) says what the Google sign-in asks for and keeps.

### The app core and the commands

- `Gate` (`crates/app-core/src/remote.rs`) got `sign_in_ways`, `google_start`, `google_sign_in`, `google_join`.
- Commands (Tauri, `app/src-tauri/src/google.rs`; in the web view `app/src/lib/ipc.ts`):
  - `sign_in_ways(place)` -> `{google}`. `place` is a server address or an invite link. No answer means `false`.
  - `google_sign_in(server)` -> the session state, as `sign_in`. It waits up to ten minutes for the browser.
  - `google_join(link, name)` -> the session state, as `accept_invite`. `name` may be empty.
  - `google_cancel()`: stops the wait; the waiting command then rejects with "Google sign-in was cancelled."
- The app opens only an `https` address (or `http` on this computer, for the stand-in): the address comes from the
  server and is handed to Windows.
- **`TAKES_BROWSER`** (the app's environment): a program to run in the browser's place, for checks. The program,
  then `|` and each of its own arguments; the address is added last (`node.exe|C:\check\browser.mjs`). Without it
  the person's default browser opens (`rundll32 url.dll,FileProtocolHandler <address>`).

### The settings (the server's environment)

| Setting | What it is | When it is not set |
|---|---|---|
| `TAKES_GOOGLE_SIGNIN_CLIENT_ID` | The Client ID of the sign-in's Google client (type "Desktop app") | No Google sign-in: no button in the app |
| `TAKES_GOOGLE_SIGNIN_CLIENT_SECRET` | That client's secret. Never logged, never sent to the app | The same (set both or neither: with one alone the server refuses to start) |
| `TAKES_GOOGLE_SIGNIN_AUTH_URL` | Where the browser is sent | `https://accounts.google.com/o/oauth2/v2/auth` |
| `TAKES_GOOGLE_SIGNIN_TOKEN_URL` | Where the server swaps the code | `https://oauth2.googleapis.com/token` |
| `TAKES_GOOGLE_SIGNIN_KEYS_URL` | Where Google's signing keys are read | `https://www.googleapis.com/oauth2/v3/certs` |

The last three are only ever set for a check with the stand-in (an `http` address is taken only with `TAKES_DEV=1`).
This is **not** the Drive archive's client (`TAKES_GOOGLE_CLIENT_ID`): that one is of the type "TVs and Limited
Input devices", which cannot open a browser sign-in. The two live side by side in the same Google project.

### What the owner does in Google's console

Written from Google's own pages; not done here, and the console's words move now and then.

1. Open `https://console.cloud.google.com` and pick the project the Drive archive already uses (the one whose
   sign-in screen is named Tavio Generator). One project for both, so people see one app name.
2. In the menu: **Google Auth Platform** (older name: "APIs & Services > OAuth consent screen"), then **Clients**,
   then **Create client**.
3. Application type: **Desktop app**. Name: `Tavio Generator sign-in`. Press Create. (Not "Web application", and not
   "TVs and Limited Input devices": that is the Drive archive's client, which stays as it is.)
4. **Redirect address: there is none to type.** For a Desktop app client Google itself allows the address the app
   listens on (`http://127.0.0.1:<a free port>/`, a new port each time). If the form asks for "Authorised redirect
   URIs", the wrong type was picked.
5. Google now shows two values: the **Client ID** (it ends in `.apps.googleusercontent.com`) and the **Client
   secret**. Copy both now (the secret may not be shown again later; "Download JSON" keeps both).
6. On the server, in the file that holds its other `TAKES_...` lines, add two lines and restart the server:
   `TAKES_GOOGLE_SIGNIN_CLIENT_ID=<the Client ID>` and `TAKES_GOOGLE_SIGNIN_CLIENT_SECRET=<the Client secret>`.
   Nowhere else: not in the app, not in a chat, not in git.
7. **Data access** (the permissions): the sign-in needs only the three basic ones, `openid`, `.../auth/userinfo.email`
   and `.../auth/userinfo.profile` ("see your name and email address"). Add them if the page lists none. They need
   no review by Google.
8. **Audience**: who gets past Google's page.
   - **Testing** (as it is now): only the Google addresses listed under **Test users** (at most 100) can sign in;
     anyone else sees Google's "Access blocked". Good for the first tries: add your own address and the team's.
   - **In production** (the **Publish app** button): any Google account gets past Google's page. That lets nobody
     new into Tavio Generator: the server still lets in only an address that has an account or an invite. Publishing
     wants the home page and the privacy policy on the **Branding** page (the server has both: `/` and `/privacy`);
     Google may ask to check the name and logo. By Google's rules for an app in Testing, the Drive archive's
     connection also runs out every 7 days; publishing ends that too.
   - If every address of the team is in one Google Workspace, **Internal** is the third choice: only that
     Workspace's people, no test list and no publishing.
9. Try it: open the app. With the server's address in the form, "Continue with Google" shows. Sign in with a Google
   address that has an account (or join with an invite made for that address).

### Trying it without Google

    node tools/dev/fake-google.mjs --port 8838

and start the server with `TAKES_DEV=1`, `TAKES_GOOGLE_SIGNIN_CLIENT_ID=fake-google-client`,
`TAKES_GOOGLE_SIGNIN_CLIENT_SECRET=fake-google-secret` and the three addresses `http://127.0.0.1:8838/authorize`,
`/token` and `/certs`. The stand-in sends the browser straight back with a code for a chosen address
(`GET /as?email=<address>` picks who signs in from now on; without a choice it shows a small page that asks), signs
its ID tokens with a key made new at every start, and can get one thing wrong on purpose (`&fault=bad_signature`,
`unknown_key`, `wrong_iss`, `wrong_aud`, `expired`, `unverified`). `tools/dev/try.mjs` does not start it yet: the
owner's test app has no Google button.

### Choices made where the brief was silent

- **The server builds the address the browser opens**, so the Google client stays on the server and the app needs
  no setting of its own.
- **A person is found by their address, as the brief says.** Google's own id of the account is kept; when the same
  address later comes with another Google account behind it, the sign-in goes through and its audit row says
  `google_account_changed`. Nothing refuses it.
- **The tab is told how it really ended**, not "you can close this tab" at once: the browser's request is held for
  the second the server needs.
- **A wrong Google address leaves the invite open** and is shown on the invite until it is used or taken back.
  "Change the invite" is still: take it back and make a new one.
- **The Google buttons stand under the password way**, behind an "or": the button appears a moment after the server's
  address (or the invite link) is whole, and nothing above it moves when it does.
- **The wait is ten minutes**, one sign-in at a time (a second press stops the first). Cancel is silent.
- **An invite without a name** takes the name the person typed, else the name Google gives.
- **The stand-in for Google is a Node tool, not part of `takes-standin`**: Node can make a signing key at start, so
  no key is kept in the repository.
- **`ring` checks the signature** (already in the lock file for the app's TLS; added to the server's own list).
- Not done: the window does not come to the front by itself after the sign-in (the tab says to go back).

### Seen working

- **The server's routes against the stand-in** (a script that plays the app): the owner signs in with the address
  in other letters; the same code a second time is refused; a token signed by someone else, one that names a key
  Google does not list, one from another issuer, one for another app, one that has run out and one whose address is
  not verified are each refused (401 `google_refused`), each with its own reason in the server's log; a wrong PKCE
  verifier is refused; a redirect address that is not the app's is refused at the start. An invite without a name:
  the wrong address is refused with both named, the right one (in other letters) joins and gets Google's name, the
  invite cannot be used twice, a token that is no invite is refused. A person with Google only who tries the
  password way gets "The email or the password is not right."
- **In the desktop app** (two windows, real clicks through the DevTools Protocol): the sign-in screen with the
  button; an unknown address refused in the app and in the tab; the owner signed in with Google (the account was
  made with a password by `takes-server admin create`) and still signed in after the app was closed and opened;
  an invite made on the People page; the second window joined: first with another Google address (refused, both
  named; the audit row `invite_wrong_google` is there and the owner's People page shows the address under the
  invite), then with the invite's own (joined, no password in the database); People says "Google" and "Google or
  password"; the editor signed out and in again with Google; Cancel during the wait went back to the form and a late
  browser found nothing listening; the server started again without the Google settings: `google: false`, no button
  on either screen after a reload, the Google routes answer `google_off`, and the owner signed in with the password.
  Each tab's page was kept by the browser's stand-in and read: "You are signed in" / "Tavio Generator could not sign
  you in" with the sentence.

### What is left

- **Nothing was tried with the real Google**: the steps in Google's console, Google's own page and account chooser,
  and its real keys and tokens. The real browser was never opened either (a rule of this work), so the line that
  opens it (`rundll32 url.dll,FileProtocolHandler`) compiled but never ran. The first real sign-in is the owner's.
- No way yet to give a password to a person who has none, or to reset one (see above).
- `takes login` has no Google way.
- The test app of `tools/dev/try.mjs` has no Google button (its server has no Google settings and the stand-in is
  not started there).
- The pictures of the join screen show the invite link as dots: the link's text was hidden for the picture, because
  it carries the invite's token.
- The Slack parts of the plan's People page ("same address as Slack", photos) are later.
- Old tests were not run. Every old test still compiles but the four of P1 (three test helpers got the two new
  fields of a person and an open invite). These will fail until brought up to date: the server's list of tables and
  columns (`users.google_sub`), a test that counts or lists the routes, one that pins the privacy page's words or
  date, and one that compares the whole JSON of a person or an open invite.

## The Library as built

Built on branch `v2-library` (2026-11-23, from `v2` at 17bf356): the first cut of the team's b-roll library ("Library.
The team's b-roll library, with search", plan section 4). Checked with `cargo check --workspace` and
`npx tsc --noEmit`; the page in a browser on sample data; then walked inside the debug desktop app with two people in
two windows (see "Walked in the desktop app" below). No test was written or run.

### What a person can do

1. **Save to the library.** On a finished take of one's own, in a tile's right-click menu and in the viewer's More
   menu: "Save to the library". A small dialog asks for a name (optional; it says that the prompt and the maker's
   name are searched anyway, and that nothing is copied or moved). The take's viewer then says "Library: In the
   team's library as "<name>"", and both menus offer "Take out of the library" in its place. A manager and the owner
   get the same on any take they have open in a project; an editor on another person's take reads "Only <name> or a
   manager can save this to the library."
2. **The Library page** (the menu's Library item): every clip and picture in the team's library on the same wall as a
   project's gallery, the newest save first, playing under the pointer, with its blurred placeholder until the small
   picture has come. Above it a search box ("Search names, prompts and people"), All / Videos / Pictures, a model
   filter, and how many there are or match. The wall reads the next 120 clips when the scroll comes near its end.
3. **A click opens the clip beside the wall**: its name, the buttons Download and Use as a reference, a More menu
   (Copy the prompt, View large, and for the maker and managers Change the name), for the maker and managers "Take out
   of the library", then the clip itself (a video plays; a picture opens large), its prompt, and who made it, when,
   who saved it, when, the type, the model and the settings. A right-click on a tile offers Download, Use as a
   reference, Copy the prompt and (maker and managers) Take out of the library.
4. **Download** saves the clip's own file to `<downloads>\Tavio Generator\Library\<name>_<short id>.mp4` (a picture
   as `.jpg`, `.png` or `.webp`; a clip without a name as `clip_<short id>`) and offers Show in folder.
5. **Use as a reference** saves the file the same way and puts it into the references of the Make form. The Make
   form is one form for every project, so the clip is there in whichever project is opened next; the toast says so
   and offers "Open the last project" when one was open in this run.
6. **Take out of the library** asks first ("It leaves the Library for everyone on the team. Nothing is erased ...").
   The clip leaves everyone's Library; the take stays in its project and in the managers' history.
7. **Everyone on the team sees the library**, also clips whose project was never shared with them.

### What an editor gets of a library clip, and what not

- **Gets:** the name, the prompt, video or picture, the model's id and the managers' name for it, the mode and the
  settings it was sent with, its size and length, who made it and when, who saved it and when, and whether they may
  take it out. Through the `media` scheme: its small picture, the hover preview, the playable copy, a picture's own
  picture, and (Download, Use as a reference) the original.
- **Never gets:** a cost, a price, an API or provider name, an account or a key; the project it came from (no id, no
  name); the references it was made with; the request's error or history. The takes of that project that are not in
  the library stay closed, and so does everything else of the project.
- When a clip is taken out, its files are closed to the people outside its project again, from that moment. What an
  app already fetched stays in that computer's media cache until the cache trims it (it is found only by its hash).

### The server

Migration `0023_library.sql`: the table `library (id bigserial, generation_id, name, saved_by, saved_at, removed_at,
removed_by, seq)`. A take is in the library at most once at a time (a partial unique index); taking out marks the
row, and saving the same take again adds a new row, so the record of every save stays. `seq` comes from `change_seq`
on every insert and change, and every insert and change wakes every app's stream (`notify_all`).

Routes (`crates/server/src/http/library.rs`):

- `GET /v1/library?q=&kind=&model=&before=&limit=` (everyone): `{total, rows, next, models}`, the newest save first,
  a page of 120 (`limit` up to 500). `q`: words (at most 8), each found in the clip's name, its prompt or its maker's
  name; `kind`: `video` or `picture` (a picture is told by its size byte); `model`: a model's id or name. `next` is
  the number of the page's last clip and goes back as `before`. `models` lists the models that have a clip in the
  library, `{id, name, kind}`. A row: `{id (the take's), n (the clip's number), short, name, prompt, kind, model,
  model_name, mode, params, width, height, duration_ms, resolution, has_audio, made_by: {id, name}, made_at,
  saved_by: {id, name}, saved_at, poster, preview, proxy, thumbhash, mine, can_remove}`.
- `GET /v1/library/rev` (everyone): `{rev}`, the library's change number (the highest `seq`).
- `GET /v1/library/marks` (everyone): `{marks: [{id, name}]}`: which of the takes the caller can open in a project
  (their own, and those of the projects they are in) are in the library.
- `PUT /v1/library/{id}` with `{name}` (the take's maker, a manager or an admin; the take's id or short id): saves a
  finished take, or renames its clip; the same again changes nothing. Answers `{clip}`. Refusals: 409 `not_ready`
  ("Only a finished take can be saved to the library."), 422 `name_too_long` (120 characters), 403 `not_yours`
  ("Only <maker>, who made it, or a manager can save this to the library.") for someone who can see the take, 404 for
  anyone else.
- `DELETE /v1/library/{id}` (the same people): takes the clip out; one that is not in changes nothing. Answers
  `{id, short, in_library: false}`.
- Audit rows, each naming who did it (and human or agent): `library_saved`, `library_renamed` (with `from`),
  `library_removed`; the subject is the take, the detail the clip's number, name and maker.
- Media (`media.rs`): the outputs of a take that is in the library (`GET /v1/media/{poster|preview|proxy|picture}/..`)
  and its original (`GET /v1/generations/{id}/original`) are handed to every signed-in person. Nothing else changed:
  a reference's picture and the last frame stay with the project's people.

### The app core and the commands

- No local migration. A clip of another person is not written to this computer's database: the page reads the list
  from the server, and the pictures and videos come through the `media` scheme, which fetches a file the first time
  it is shown and keeps it in the cache (`fetch.rs`, as for the managers' pages).
- Each sync round reads `GET /v1/library/rev` once (`SyncEngine::library_once`). When the number moved, the web view
  gets the event `library-changed` (no payload); the app's own save or take-out sends it at once.
- Commands (Tauri and `Host`, `crates/app-core/src/library.rs`; types in `app/src/lib/library.ts`):
  `library_list(query: {q?, kind?, model?, before?, limit?})`; `library_marks()` -> `{marks: [{id, name}]}` with the
  app's own item ids; `library_save(id? | generation?, name)` -> `{clip}`; `library_remove(id? | generation?)`;
  `library_download(generation, short, name, picture)` -> the saved path; `library_show_in_folder(generation)`.
  `id` is the app's own item id, `generation` the take's id on the server (what a clip carries).
- The gallery's wall (`Wall.tsx`) got two optional props, `previewOf` (the hover clip's stored name for items that
  are not the app's own rows) and `onNearEnd`; the Library gives it a tile index made from the clips
  (`clipsIndex`). `Tile.tsx`, `media.ts` and the hover pool are used as they are.

### Claude's door

`library_search` (`text`, `kind`, `model`, `cursor`, `limit`), `library_save` (`id`, `name`) and `library_remove`
(`id`) are in the one table, for everyone, with the server's rights. `ui_show` with page `library` sets `text`, `kind`
and `model`; the keys are in its description and in `docs/v2/MCP.md`. `docs/agent/TOOLS.md` was printed again (32
tools).

### Choices made where the brief was silent

- **"Use as a reference" goes into the one Make form.** The app keeps one draft of the Make form for every project,
  so there was nothing to choose between "the next project" and "the last one": the clip waits in the form and is
  there in whichever project is opened next. As in a project, the clip's file is saved to the downloads folder first
  (the form takes files of this computer).
- **The newest first is the newest save**, not the newest take, and the wall's day mark is the day it was saved.
- **Search:** every word must be found (in the name, the prompt or the maker's name), in any order. The person who
  saved a clip is not searched.
- **No project and no references in a clip.** The brief's "or anything else of the project it came from" was read
  strictly: a clip does not say which project it is from (not to managers either, who have History for that), and
  the references of a take are not shown or handed out.
- **A take its maker removed from their own gallery stays in the library** until it is taken out there (the maker
  and managers can do that from the Library page).
- **An editor saves only their own takes**, also in a project that was shared with them to edit.
- **The name:** at most 120 characters, spaces tidied, may be empty. A clip without a name is titled "Video" or
  "Picture". The maker and managers can change it later.
- **How an app learns of a change:** one more small request per sync round (`/v1/library/rev`) instead of a new field
  in the change feed, so the feed and its old tests stayed as they were.
- **Which of one's takes are in the library** is asked of the server (`/v1/library/marks`) when a project page opens
  and when the library changes, not stored locally. Tiles carry no mark; the viewer and the menus do.
- **Managers in History:** the History panel got no Save button. A manager saves a take from a project they are in,
  from the command line door (`library_save` with the short id History shows), or takes any clip out on the Library
  page.
- **The viewer's buttons are above the clip** on the Library page: under a tall 9:16 clip they were out of sight at
  the window's first size.
- **The browser preview** (`lib/devLibrary.ts`): 56 sample clips of four people and four models; `?editor` shows it
  as an editor (Take out only on one's own), `?empty` and `?broken` the empty and the failed state. Saving a sample
  item of a project puts it into the sample library.

### Walked in the desktop app

Done on 2026-11-23, the way of "The first real run": the debug `takes-app.exe`, built with
`TAURI_CONFIG={"build":{"devUrl":"http://localhost:1434"}}` and checked through the DevTools Protocol to show this
branch's own page server (both windows: `http://localhost:1434/`), against a local `takes-server` on a scratch
database (`takes_library`, ports 8847 to 8849, the stand-in only; dropped afterwards). Two windows, each with its own
data folder, web view profile and downloads folder: the owner (Olivia Owner) and an editor who joined with an invite
(Eddie Editor). Sign-in, the key, the invite and the first takes were set up through the app core's own commands;
everything of the library was done with real mouse and keyboard events. The pictures are of the web view only, at
1600 by 900 (`docs/v2/shots/library-01` to `library-14`). `takes` had its own settings folder and keychain name. No
real provider was called.

1. The owner's Library says "Nothing is in the library yet" with what to do (`library-01`).
2. The editor right-clicks a video in their project, "Save to the library", names it "Dog scratching ear"
   (`library-02`). It was in the owner's open Library **0.15 seconds** after the press, with no restart or reload.
3. The editor saves a picture from the viewer's More menu: in the owner's Library 0.17 seconds later
   (`library-04`). The editor's viewer says "In the team's library as "Amber dropper bottle"" (`library-03`), and the
   tile's menu offers "Take out of the library".
4. Search in the owner's Library: "scratching" (a word of the name) 1 match, "amber glass" (words of the prompt) 1
   match, "Eddie" (the maker) 2 matches (`library-05`), "giraffe" 0 matches with "Nothing in the library matches".
   Pictures only: 1 (`library-05b`); videos only: 2.
5. The editor's video plays under the owner's pointer 0.13 to 0.32 seconds after the pointer comes
   (`preview/<hash>.mp4` through the `media` scheme; `library-06`).
6. The viewer shows the name, the prompt, Seedance 2.5 and the settings, "Made by Eddie Editor" and "Saved by Eddie
   Editor" (`library-07`).
7. Download, by the owner, who is not in the editor's project (a manager outside a project gets no original
   otherwise): `<owner's downloads>\Tavio Generator\Library\Dog scratching ear_g101.mp4`, and the picture as
   `Amber dropper bottle_g102.jpg` (`library-08`). Use as a reference: the toast (`library-09`), and the Make form of
   the project opened next holds the clip as a video reference (`library-10`).
8. **The other way round, an editor and another person's take:** the owner saved an own video; the editor, whose only
   project is their own, found it in the Library, it played under the pointer after 0.23 seconds and in the viewer,
   which says "Made by Olivia Owner" and offers no "Take out of the library" (`library-11`). Download saved
   `Castor oil pack, top view_g100.mp4` into the editor's downloads, and Use as a reference put it into the editor's
   Make form.
9. What the editor's app received of the library has these fields only: `id`, `n`, `short`, `name`, `prompt`, `kind`,
   `model`, `model_name`, `mode`, `params` (`aspect_ratio`, `duration`, `resolution`, `sound`, `v`), `width`, `height`,
   `duration_ms`, `resolution`, `has_audio`, `made_by`, `made_at`, `saved_by`, `saved_at`, `poster`, `preview`,
   `proxy`, `thumbhash`, `mine`, `can_remove`. No cost, price, API, provider, account, key or project word is in that
   answer, on the editor's Library page, or in the editor's local database and settings files.
10. The editor takes their video out from the Library viewer (the question, `library-12`): the owner's open Library
    went from 3 to 2 clips 0.13 seconds after the press, and the editor's too. The owner (a manager) takes the
    editor's picture out from a tile's right-click menu: gone from the editor's open Library 0.13 seconds later
    (`library-13`).
11. Nothing was erased: History still has all three generations, the editor's project still has both takes, and
    the `library` table keeps its three rows, two of them marked taken out.
12. Audit: `library_saved` by Eddie Editor (twice) and by Olivia Owner, `library_removed` by Eddie Editor and by
    Olivia Owner, each with the clip's name.
13. `takes mcp` (`TAKES_SERVER` and `TAKES_TOKEN`): `tools/list` has the three tools (32 in all); the owner's
    `library_save` of the editor's take by its short id answered the clip (saved by Olivia Owner, made by Eddie
    Editor); the editor's `library_remove` and `library_save` on the owner's take were refused with "Only Olivia
    Owner, who made it, or a manager can ..."; the editor's answers hold no cost, price, provider, account or
    project word. `ui_show` with `{page: "library", filters: {text: "labrador", kind: "video"}}` opened the owner's
    Library with "labrador" in the search box, 1 match and "Shown by your agent" (`library-14`).

**What was broken and is fixed:** on the Library page the viewer's Download and Use as a reference buttons were
below a tall clip, out of sight at the window's first size (the page's header is higher than a project's). They are
above the clip now.

### What is left

- Not built, on purpose: tags and Claude's notes per clip, folders or collections, approving a clip before it
  enters the library.
- Not walked: paging (the walk had three clips; the sample data has 56, one page), the model filter in the desktop
  app, "Change the name", a save made by an agent token (the audit row then says `agent`; the door was tried with a
  session), the Library while offline, a second manager, thousands of clips.
- A tile in a project's gallery does not show that it is in the library (the viewer and the menus do).
- "Use as a reference" and Download put a file into the downloads folder each time, as they do in a project.
- The marks of a project page are read again at every change of the library, whoever made it.
- The list's `total` and its rows are two reads: a save that lands between them shows one clip more than `total` says
  until the next read.
- Search is a plain "contains" on three texts. With many thousands of clips it will want an index (`pg_trgm`).
- The History page's Details and the list view of a gallery have no library line.
- No old test was run. Tests that will fail until they are brought up to date: the server's list of tables and
  routes (`library`, five routes), the count of tools at the door (32), a test that expects another person's poster,
  preview or original to be refused when that take is in the library, and a test that counts the calls of a sync
  round (one more, `GET /v1/library/rev`). `cargo check --workspace --tests` was not run.

## The second wave walked together

Done on 2026-11-23 on `v2` (from ca2a3b0). Google sign-in, the Library, the update deadline and the Docs page had
each been walked on its own branch only; sharing and Connect Claude were joined a little earlier. This is the first
time they were used together in the desktop app. The way of "The first real run": the debug `takes-app.exe` (pages
from the page server on port 1420, which was running already and was left alone) against a `takes-server` of the
walk's own (database `takes_walk3`, port 8867; dropped afterwards), the stand-in provider (8868, 8869), the stand-in
for Google (`tools/dev/fake-google.mjs`, 8870), a program in the browser's place (`TAKES_BROWSER`), and a releases
folder of the walk's own that offers version 0.2.0 and holds no file to install. Two windows, each with its own data
folder, web view profile, downloads folder, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`: the owner (Olivia Owner,
made with `takes-server admin create`) and an editor who joined with Google (Eddie Editor). The windows were driven
through the DevTools Protocol with real mouse and keyboard events; the app core's commands were called directly only
to read (where a point below says so). Every picture is of the web view only, at 1600 by 900
(`docs/v2/shots/together-01` to `together-13`). The real Google, a real provider, the real `claude` program and
anyone's browser were never used. No test was written or run; `cargo check --workspace` and `npx tsc --noEmit` pass.
The times are from the press in one window to the change in the other, nothing restarted or reloaded in between.

### What works

1. **Google.** The owner signs in with "Continue with Google" (the Google address in other letters). A Google
   address nobody has is refused in the app and in the tab: "Nobody on this team signs in with
   someone.else@gmail.test. Pick another Google account, or ask a manager for an invite." (`together-01`). The owner
   invites the editor by email on People (a first invite was taken back with "Take back" and made again). The
   editor's "Join with Google" with another Google address: "This invite is for eddie.editor@walk.test, but you
   signed in to Google as eddie.private@gmail.test. Sign in to Google as eddie.editor@walk.test, or ask your manager
   to change the invite." (`together-02`, the link as dots), and the owner's People page shows the try under the
   invite; with the invite's own address the editor is in. People says "Google" for the editor and "Google or
   password" for the owner (`together-03`). The editor signed out and in again with Google twice more.
2. **Make and share.** The stand-in key, a project with two videos and a picture. Share, the editor, "Can edit": on
   the editor's "Shared with me" tab 0.4 seconds after the press ("3 items", "Shared by Olivia Owner"), its cover two
   seconds later (`together-04`). The editor made a video in it with the owner's take as a reference. "Can view":
   the editor's open project is view-only 0.4 seconds later, and "Use as a reference" and "Use the prompt and
   settings again" in a tile's menu both answer "You can only look at this project, so it has no Make form to use
   this in."; "Can edit" brings the form back as fast.
3. **Library.** The editor saves their own take from the tile's menu, and later again from the viewer's More menu:
   in the owner's open Library by itself (0.2 seconds after the press, timed on the second save). The owner's search
   finds it by a word of its name ("shake"), a
   word of its prompt ("turquoise"), the maker ("Eddie") and two words in any order; "giraffe": 0 matches. It plays
   under the owner's pointer. The viewer says "Made by Eddie Editor" and "Saved by Eddie Editor" (`together-06`).
   Download by the owner saved `<owner's downloads>\Tavio Generator\Library\Labrador shake_g103.mp4`; "Use as a
   reference" said "Added to the references of the Make form. It is there in the next project you open.", and the
   Make form of the project opened next held it as `@Video1`. The editor takes it out from the Library viewer (the
   question first): gone from the owner's open Library 0.3 seconds later; the owner, a manager, takes it out from a
   tile's right-click menu: gone from the editor's open Library 0.3 seconds later. The `library` table kept all
   three saves, one still in. **Nothing an editor should not see was found**: the editor's pages (Projects, a
   project with its viewer, Library with its viewer, Needs you, Settings, every page of Docs) show no cost, price,
   API name or key (Claude's tools use such words in general sentences only: see "Still open"); what the editor's
   web view is handed of a clip has the fields listed under "The Library as
   built" and no other; the managers' commands answer the editor "Only managers can do this."; the editor's local
   database and settings file hold none of those words.
4. **Docs.** The owner: fourteen how-tos and Claude's tools (33); "take back" leaves five pages, "google" one,
   "zzzz" says "Nothing matches". The editor: nine how-tos, no manager page, and Claude's tools with 21 tools, each
   for everyone (`together-07`, `together-08`).
5. **Connect Claude, with a stand-in for `claude`.** The owner's window had a stand-in `claude.cmd` first on its
   PATH (it only writes its arguments into a file), nothing else with a `claude` on that PATH, and a scratch user
   folder. Before any press: the folders `find_claude` looks in were listed in order, the first file found that way
   was the stand-in, and `claude_connect_line` said `claude_found` true, and false while the stand-in was put aside
   for a moment. One press on Connect Claude: "Claude Code is connected and signed in as you. Open a new Claude
   Code session to use it.", Settings says "Claude is signed in on this laptop as Olivia Owner." (`together-09`),
   and the stand-in was called twice, with `mcp remove --scope user tavio-generator` and then with the page's own
   line, word for word: `mcp add --scope user tavio-generator -e "TAKES_DATA=...\owner" -e
   "TAKES_CONFIG_DIR=...\owner\takes" -e "TAKES_KEYCHAIN_SERVICE=takes-walk3-owner" -- "...\takes.exe" mcp`. Then
   `takes mcp`, started with exactly these three settings: 33 tools; `briefing` answers as the owner, as an agent;
   `library_search` finds the editor's clip by a prompt word; `ui_show` with page `library` and `text` opened the
   owner's Library 0.1 seconds later with the word in the search box, "1 match" and "Shown by your agent"
   (`together-10`); with page `docs` and the topic `library` it opened "The team's library" under the same line
   (two more topics were answered `shown`; which page they opened was not read). Disconnect: "Claude Code is disconnected and signed out.", the stand-in was called with `mcp
   remove --scope user tavio-generator`, the settings folder of `takes` was empty, and `briefing` answered "Nobody
   is signed in to takes on this computer." with what to do. On the server both agent tokens of the walk are
   revoked.
6. **Update deadline.** In Settings the owner picked today in the calendar, typed the time (three minutes ahead)
   and pressed "Set the deadline". The owner's window showed the line at once, the editor's 15 seconds later:
   "Update by today, 06:41: 2:44 left. Your work is saved." An agent's page while the line shows: both lines, one
   under the other, and nothing scrolls (`together-11`). The line's button before the deadline: "The new version is
   not on the team server yet. Tell the owner, then try again." The countdown ran to "0:05 left"; half a second
   after the deadline both windows showed "This version is too old to go on" by themselves (`together-12`), with
   "Clear the deadline" for the owner only. `takes status`: "error: This version is too old to go on: open Tavio
   Generator and let it update to version 0.2.0 or newer. (upgrade_required)", and `briefing` the same with what to
   do. The owner pressed "Clear the deadline" on the page: back at work at once, the editor 27 seconds later;
   `takes` answered again. Afterwards the editor signed out and in with Google. Claude's own tool
   (`manage_update_deadline` through `takes mcp`, as the owner) read, set (`by: 2h`) and cleared a deadline: the
   line came to both windows and left them within half a minute each time, and the audit rows say `agent`.
7. **What only shows together.** Both lines fit in the frame's banner place. The menu: Projects, Library, Needs
   you, Docs, Settings for everyone, and the six Manage pages for the owner. Every command a page calls is
   registered in the app, and `docs/agent/TOOLS.md` is what the door prints. No page of the owner shows a code-like
   word, and none makes the window scroll at 1600 by 900. The audit trail of the walk names every step with who did
   it (`sign_in` and `invite_accepted` with `way: google`, `invite_wrong_google`, `library_saved`,
   `library_removed`, `agent_token_created` and `_revoked`, `update_deadline_set` and `_cleared`).

### What was broken and is fixed

- **After a deadline had passed, nobody could sign in with Google on an old app** (dfeec48). The deadline and
  Google sign-in were built side by side: the server let an old app through for the password sign-in only, so a
  signed-out app's sign-in screen had no Google button, and a person who joined with Google (no password) could not
  get to their update at all. The four Google routes are let through like the password ones. Seen after the fix:
  the button is there with the deadline passed (`together-13`), the sign-in works, and the app shows the update
  page by itself.
- **Docs described neither Google sign-in nor the Library** (ffb9801): the how-tos were written before the two were
  joined. "Sign in, or join with an invite" got the part "With Google, without a password", and there is a new page
  "The team's library" (save, find and use, take out); `ui_show`'s topic `library` opens it.
- **Typing did not go into a dialog's first field** (bd7248e). In New project (and Rename the project, Invite a
  person, Replace the key, Save to the library) the title had the keyboard focus. The design system's dialog gives
  its first focus to the field that asks for it, but its header takes the focus for the title whenever it mounts
  into an open dialog, and under the page server React mounts everything twice. `useFirstFocus`
  (`app/src/v2/firstFocus.ts`) asks for the field once more after the opening. A built app mounts once and did
  not have this.
- **On the join screen a pasted link went nowhere** (9a987e9): the focus stayed on the button, because the join
  form reused the sign-in form's first field. The join form has its own key now.
- **The toast after a download lay over the viewer's buttons** (08cd6c6) for eight seconds at the window's first
  size. While a project page's viewer is open the toasts keep the viewer's width from the window's right edge
  (`LayerProvider`'s `toast.inset`, set through `useToastPlace`): they come up over the gallery's corner
  (`together-05`), and "Use as a reference" was pressed while the toast showed.
- **The header's "1 item is being made" stayed after the tile was ready** (019e4e0): 0.9 and 1.6 seconds in the
  walk, 25 milliseconds after the fix. The header reads the project's card at once when the gallery's own list says
  an item started or stopped being made.

### Still open

- People and Settings name the owner's role "Admin" (the server's word); every sentence of the app says "the
  owner". One word in `roleName` (`app/src/lib/manage.ts`); two old tests pin "Admin". Left for the owner to say.
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): A picture model with a video
  in its references (a video from the Library or from "Use as a reference", then the type of generation changed to a
  picture): Generate answers "That file cannot be used here." and sends nothing. It does not say which file, or that
  taking it out of the references is the way on. (It now names the file and what the model takes.)
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): An editor who joined before
  the first key was added read "No model is switched on yet ... Ask one to switch a model on." in a shared project
  for the first ten minutes; then the form came by itself (the ten-minute read of the model list under "Known
  gaps"). (0.24 seconds in the walk.)
- A toast still lies over what is in a page's bottom right corner for five seconds: seen on Settings scrolled to
  its end ("Set the deadline" and "Clear the deadline" under the toast of Connect Claude). In a window so small
  that the viewer takes the gallery's place, it is over the viewer's buttons as before.
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): The toast after a download
  still names the whole folder, on five lines (the design system asks for a few words). (It names the file.)
- A deadline set by Claude reaches the owner's own window at its next half-minute read (19 seconds in the walk);
  set in Settings it shows at once.
- With the deadline passed, Connect Claude and Disconnect on an old app cannot reach the server (not tried): a
  Disconnect then signs `takes` out on this computer and cannot revoke its token on the server.
- An editor's "Claude's tools" has no manager tool, but the words of `ui_show` name the managers' pages and their
  filters, and one sentence names `manage_history`. No figure, API name or key is in them.
- Not walked: the real Google and the real `claude`; a signed update and the restart; the Library's paging, model
  filter and "Change the name"; a second manager; anything offline.
- No old test was run. One that counts the how-to pages (14 now) or expects `/v1/sign-in-ways` to be refused after
  a deadline will fail until it is brought up to date.

### For whoever walks next

- A window started with a scratch user folder (`USERPROFILE`) needs `AppData\Local` inside it, or the app stops at
  start with "unknown path".
- The button named "Open <project>" on a project card is one pixel large: a real click goes on the card.
- The stand-in's `#fail` refuses with "A reference looks like a real person", also when there is no reference.

## Changes that reach every app at once, and putting a removed item back

Built on branch `v2-live` (2026-11-23, from `v2` at 8fe8fa8). Checked with `cargo check --workspace` and
`npx tsc --noEmit`; the pages in a browser on sample data; then walked inside the debug desktop app (see "Walked in the
desktop app" below). No test was written or run.

### What a person sees

1. **What a manager sets is in every editor's app within a second.** A model switched on or off, a setting allowed or
   not, a model's API or keys, the first key: every signed-in app hears of it by itself, without a restart. In an
   editor's open Make form a model that was switched off leaves the Model list (the form moves to another model that
   makes the same thing), a new model appears, and a setting that is no longer allowed leaves its choices. When the
   form held a value it can no longer have, the value moves to an allowed one and one quiet line under the Model
   picker says "Your managers changed what can be picked here." It goes when the person next picks a setting or a
   model. The prompt and the files stay. A request already sent is not touched.
2. **A removed item can be put back.** The gallery's Filter has "Removed by me" (with a team server): the gallery
   then lists the person's own removed items of this project, dimmed, each marked "Removed" ("2 items removed by
   you"). A right-click offers "Put back in my gallery" (and the prompt can still be copied or used again); the
   viewer of a removed item says "You removed this from your gallery" and its first button is "Put back in my
   gallery". Putting back makes it an ordinary item again. The toast after a remove says where the item went and has
   a "Put back" button for a few seconds.
3. **Both ways follow live.** An item its maker removes leaves the other open windows of that person and the open
   galleries of the other members of a shared project; put back, it returns there. Nothing is restarted or reloaded.
4. **Two sentences.** A picture model with a video among its references answers "<file name> is a video. This model
   takes pictures only." (and names the kinds a way of making does take, for any model). The toast after a download
   says "Saved as <file name>" with "Show in folder"; the whole folder is still in the viewer under "Saved to".

### How an app learns of a manager's change (the choice, and why)

A number the app asks for each sync round, the Library's way, not a word on the stream:

- `GET /v1/models/rev` (everyone) -> `{rev}`: 16 hex characters made from the very list `GET /v1/models` would answer
  the caller at that moment (its SHA-256). The same list gives the same mark; anything that changes what the person is
  offered gives another. It cannot miss a cause, because it is not made from the causes: a manager's switch, a limit,
  a new name, another API or key behind a model, a price that appears, the person's own key, a change made with
  `takes-server` on the server itself. It says nothing of the list.
- Each sync round reads the mark first (`SyncEngine::models_once`), and reads the list again only when the mark is
  another one than the list in hand was read under (or when the list is due anyway: at start, after an offline round,
  after `no_route`, every ten minutes). Mark before list, so a change that lands between the two is caught by the
  next round. The list is stored as before; when the stored text really changed, the web view gets `models-changed`.
- So that the round comes at once, migration `0026_live_changes.sql` wakes every app's stream when `models`,
  `model_policy`, `price_table`, a key's switch or key (`provider_accounts.enabled`, `rev`, `provider`, `options`) or
  a person's own key (`users.provider_account_id`) is written. The wake says only "something changed", as every wake
  does. Without a wake (a server without the triggers) the mark is still read at the next round, 30 seconds at most.
- Why not a word on the stream: a word can be missed (a stream that was down for a second, an app that was offline),
  and then needs its own repair; a number that is asked for is right after any gap. An older server answers 404 for
  the mark: the app then keeps the old ten-minute rule.
- The cost: one small request more per round and app, and on the server the five small reads the list itself takes.

### The server

Migration `0026_live_changes.sql`: the wake triggers above; a `seq` trigger and a notify trigger on
`generations.removed_at` (a remove and a put-back give the row a new number and wake its maker and the other members of
its project); and every row that was removed before the migration gets a new number once, so every app hears of it.

- `POST /v1/generations/{id}/restore` (the row's maker; the id or the short id) -> `{id, short, removed_at: null,
  seq}`. Clears `removed_at` and `removed_by`. One that is not removed answers the same and writes nothing. Audit
  `generation_restored`, naming who did it (and human or agent), with who had removed it and when. Someone else's row:
  404, as for remove.
- `POST /v1/generations/{id}/remove` also answers `seq` now.
- `GET /v1/changes` has two more lists, on the same sequence and paging as the others: `removed` (the caller's own
  removed generations, as whole rows) and `hidden` (the ids alone of other people's generations that their maker
  removed, in the projects the caller is in). A removed row is not among `generations`; one that was put back is.
- `GET /v1/generations?removed=true` lists the caller's removed rows instead of the ones in their gallery; every row
  says `removed`.
- Nothing else changed: what the other members and the Library get of a removed item is as before (it is out of the
  other members' feed; a take that is in the Library stays there until it is taken out there, as "The Library as
  built" says).

### The app core and the commands

- No local migration: the column `generations.removed` (0008) now follows the server. A row among `generations` that
  is a later version than the stored one is in the gallery; a row among `removed` is this person's own removed one; an
  id among `hidden` is hidden. The answer of remove and restore carries the row's new `seq`, which is stored, so an
  older page of the feed cannot undo what the person just did (`Db::set_removed`, `Db::apply_changes`).
- `Filter` (of `tile_index` and `tiles_for`) has `removed_only`: the person's own removed items of the project
  instead of the gallery. `Row` has `removed`.
- Commands (Tauri and `Host`): `generation_restore(id)` beside `generation_remove(id)` (the app's own item id; both
  then send `gens-changed` with `resync` and `projects-changed`). Events: `models-changed` (no payload).
- The web view: `onModelsChanged` (`lib/events.ts`), `useComposer.modelsChanged()` and `notice` (`state/composer.ts`),
  `FilterState.removed` (`state/history.ts`), `restoreItem` (`project/actions.ts`), `unusableFile` and `toRequest`
  (`lib/manifest.ts`; the shared rules checker `normalize` and its sentence are as they were), `fileOf`
  (`lib/videoActions.ts`). `Wall` and `Tile` got an optional `mark`.
- The browser preview: `generation_remove`, `generation_restore` and the filter work on the sample data; `devModels()`
  in the console plays a manager's change (see the top of `lib/devProject.ts`).

### Claude's door

`item_restore` (`id`) beside `item_remove`, for everyone, with the server's rights; `items_list` takes `removed`
(true: the removed ones) and every item says `removed`. `docs/agent/TOOLS.md` was printed again (34 tools).

### Choices made where the brief was silent

- **The form's model was switched off:** it moves to the first offered model that makes the same thing (a video or a
  picture), else to the first one, and says the same quiet line. With no model left it shows "No model is switched on
  yet".
- **The line is under the Model picker**, not beside the setting: there it is seen without scrolling (Quality is at
  the foot of the form at the window's first size).
- **A choice the form did not hold** that is taken away leaves silently: nothing of the person's changed.
- **"Removed by me" is one more switch in the Filter**, so it works together with search and the dates. In a shared
  project it lists only the person's own removed items; another member's removed item is hidden and theirs to put back.
- **Download and "Use as a reference" are not offered on a removed item**: put it back first. Its prompt can be
  copied or used again.
- **A removed item of the maker is sent to the maker's apps as a whole row**, so "Removed by me" is the same on every
  computer of that person, also one that signs in later.
- **The toast after a remove** has "Put back" (the first way back, for a slip of the hand).
- **Old tests** that build a page of changes by hand got the two new fields (six lines in five test files), so they
  still compile.

### Walked in the desktop app

Done on 2026-11-23, the way of "The first real run": the debug `takes-app.exe`, built with
`TAURI_CONFIG={"build":{"devUrl":"http://localhost:1437"}}` and read through the DevTools Protocol to show this
branch's own page server (all three windows: `http://localhost:1437`), against a `takes-server` of the walk's own
(database `takes_livemodels`, port 8887; dropped afterwards) and the stand-in provider (8888, 8889). The owner (Olivia
Owner, made with `takes-server admin create`), an editor who joined with an invite (Eddie Editor), and a second window
of the editor with its own data folder. Sign-in, the invite, the projects, the owner's changes of keys and models and
the form's 720p were set through the app's own commands and stores (what the buttons call); remove, the question,
"Removed by me", put back, Download, "Use as a reference" and Generate were real mouse clicks. Each time runs from the
owner's (or the acting person's) press to the change on the other page, nothing restarted or reloaded. Pictures of
the web view only, 1600 by 900: `docs/v2/shots/live-01` to `live-11`. No real provider was called.

| Step | Seen on the other page after |
|---|---|
| The editor has a project open and reads "No model is switched on yet" (`live-01`); the owner adds the first key: the Make form appears with all four models (`live-02`) | 0.24 s |
| The editor's form holds 720p of Seedance 2.5; the owner allows 480p only: the form is on 480p, Quality offers 480p only, and the line is there (`live-03`) | 0.20 s |
| The owner switches Kling 4.0 off: it leaves the editor's list (`live-04`) | 0.17 s |
| The owner switches Kling 4.0 on: it is back | 0.18 s |
| The owner adds a key of the second API: the editor's list does not change (no model runs on it yet). The owner moves Seedance 2.5 to the second API: the editor's list is read again (the model's two extra switches, which that API has, appear) | 0.17 s |
| The editor removes their video (the question first, `live-05`): gone from their own gallery, and from their second window | 0.13 s, 0.22 s |
| "Removed by me" in both windows: 1 item, marked "Removed", "1 item removed by you"; the viewer's banner and button (`live-06`), the menu (`live-07`) | |
| The editor puts it back from the menu: it leaves "Removed by me", and is back in the gallery of the second window (`live-08`) | 0.13 s, 0.17 s |
| A shared project (the owner's, shared "can edit", open in the editor's window, `live-09`): the owner removes their video: gone from the editor's gallery. The editor's own "Removed by me" there lists nothing | 0.20 s |
| The owner puts it back: in the editor's gallery again | under 0.7 s (the clock started at the right-click, half a second before the press) |

Also seen: the audit rows `generation_removed` and `generation_restored`, each with who did it; both generations
still on the server, none marked removed at the end. The toast after a download: "Saved as 2026-11-23_0718_g101.mp4"
with "Show in folder" (`live-10`). A video among the references of Nano Banana 2.1: "2026-11-23_0718_g101.mp4 is a
video. This model takes pictures only." (`live-11`). **Nothing an editor should not see:** the list the editor's app
holds after the move to the second API has no word of an API, a price or a key; neither have the editor's pages
(Projects, Library, Needs you, Docs, Settings) nor the editor's local database and settings files (searched for the
two API names, the stand-in, a price, a cost, a provider, a key, a balance). `takes mcp` as the editor, one call at a
time: 34 tools; `item_remove`, `items_list` with `removed` (the item, marked removed), `item_restore`, `items_list`
(the item again); `item_restore` on the owner's take is refused as not found.

**Found in the walk and fixed:** a removed item's day mark under "Removed by me" was wrong ("Wed, Apr 18" for an item
of today) in a window that had heard of the removal from the server. The time of such a row was stored in
milliseconds; `to_local_times` now turns it into seconds like every other row. Seen after the fix, with the app
built again: an item removed elsewhere (the door's route) left the editor's open gallery after 0.20 seconds and stands
under "Removed by me" with "Today" (`live-06` was taken again then); the viewer's "Put back in my gallery" button took
it back in 0.15 seconds.

### What is left

- Not walked: the owner's changes pressed on the Models and Keys pages themselves (their commands were called); a
  model renamed; the person's own key; a change made with `takes-server` on the server; an app that was offline
  while the change was made; the list view's "Removed" tag; many removed items (paging); `item_restore` by an agent
  token (the audit row then says `agent`).
- The door runs the calls of one session side by side when they arrive together: a remove and a restore of the same
  item sent in one breath can cross. One call at a time is right. (As before; seen in the walk.)
- The mark is made from the list, so the server reads the list once per sync round and app. With hundreds of apps
  it will want a stored number instead.
- A model whose keys are on two APIs with different extras can change its mark with the load (the key with the
  fewest requests in hand answers). The owner's rule is one API per model.
- An older app on this server does not know the two new lists: it keeps showing an item removed elsewhere until its
  data is read afresh, as before.
- No old test was run. Tests that will fail until they are brought up to date: the server's list of routes
  (`/v1/models/rev`, `/v1/generations/{id}/restore`) and of triggers; the count of tools at the door (34); a test
  that counts the calls of a sync round (one more, `GET /v1/models/rev`) or expects a removed row to keep its `seq`;
  `videoActions.test.ts` ("Saved to <folder>"); a test that expects "That file cannot be used here." from the Make
  form's `toRequest`; one that counts the steps of the how-to "Remove an item".

## A forgotten password as built

Built on branch `v2-reset` (2026-11-23, from `v2` at 8fe8fa8): the plan's "Forgotten password: a manager sends a
one-use reset link" (section 10), and a password for a person who has none because they joined with Google. Checked
with `cargo check --workspace` and `npx tsc --noEmit`; the screens in a browser on sample data; and the whole way
inside the debug desktop app (both windows were read through the DevTools Protocol to show this branch's own page
server, `http://localhost:1436/`) against a team server of its own (database `takes_reset`, port 8877; dropped
afterwards), two windows, each with its own data folder, web view profile, `TAKES_CONFIG_DIR` and
`TAKES_KEYCHAIN_SERVICE`. Real clicks and keys; the app core was asked directly only where a point below says so. No
provider, no Google and no `claude` program was used. No test was written or run. The pictures are
`docs/v2/shots/reset-01` to `reset-15` (a link's secret is shown as dots: the field's text was changed for the picture
only).

### What a person can do

1. **A manager or the owner sends a reset link.** On People, a person's menu has "Send a reset link" (`reset-01`). A
   small dialog first says what the link does (`reset-02`); "Make the link" then shows the message to copy and send,
   as an invite does: "Hello <name>, here is your link to set a new password for Tavio Generator. Open Tavio
   Generator. On the sign-in screen press "I have a reset link" and paste this link: <link> The link works once,
   within 24 hours." (`reset-03`). The link is shown this once and kept nowhere. A manager can make one for an editor;
   the owner for anyone; nobody for themselves there (the menu has no such line on one's own row, on a manager's or
   the owner's row for a manager, or for a person who is switched off).
2. **The open link shows on the person's row**: "Reset link open, 24 h left" under their email (`reset-04`), and the
   menu gets "Take the reset link back" (`reset-09`: "The reset link of <name> no longer works."). Making a new link
   ends the older one, and the dialog says so before ("The reset link that is open now, until <day and time>, stops
   working.", `reset-08`).
3. **The person sets a new password.** The sign-in screen has "I have a reset link" (`reset-05`). The reset form asks
   for the link and the new password twice; once a whole link is pasted it says whose password it sets ("Hello,
   <name>. Choose a new password for <email> on <server>.", `reset-06`). "Set the password" signs the person in. A
   used, old or taken-back link is refused as soon as it is pasted, and again when the form is sent: "This reset link
   does not work any more. Ask a manager for a new one." (`reset-07`, `reset-10`). Two passwords that differ and a
   password under 10 characters are said in a sentence and use nothing up.
4. **Using a reset link ends every other sign-in of the person**: their sessions on other computers (the server ends such an app's live stream within
   15 seconds and refuses its next call, as when a person is switched off), a `takes` in a terminal, and their agent
   tokens (Claude). Why the tokens too: see the choices below.
5. **A signed-in person sets or changes their own password** in Settings > Your account, in one row "Password"
   (`reset-12`, `reset-14`). With a password: "Change the password" asks for the current one and the new one twice
   (`reset-13`); a wrong current one says "The current password is not right." Without one (they sign in with
   Google): "Set a password" asks only for the new one twice (`reset-15`), and from then on `takes login` in a
   terminal works for them too.
6. **Claude** has `manage_reset_link` (managers and the owner, risk `outward`): it makes the link and answers the
   message to send. `manage_people_list` says `reset_link_open_until` for each person.
7. **The owner who forgot their own password** (nobody in the app can make the owner's link): on the server,
   `takes-server user reset-link --email <address>` prints a link.
8. **A person who opens the link in a browser** reads a small page: "Hello <name>, set your new password in Tavio
   Generator. Open Tavio Generator. On the sign-in screen press "I have a reset link" and paste this page's
   address.", with a button that copies the address. Looking at the page uses nothing up.
9. **Docs** has "Forgot your password" (for everyone; `ui_show` topic `forgot-password`), and the managers' "Invite
   people" has one more line about "Send a reset link".

### The server

Migration `0025_password_resets.sql`: `password_resets (id uuid PK, token_hash bytea UNIQUE, user_id, created_by,
created_at, expires_at, used_at, revoked_at)`. Only the SHA-256 of the link's secret is kept, as an invite's; the link
is `<public address>/reset/<secret>`. A link that was used keeps `used_at`; one taken back, or ended by a newer link,
keeps `revoked_at`; nothing is erased. A person has at most one open link.

Routes (`crates/server/src/http/resets.rs`; the page is in `pages.rs`):

- `POST /v1/admin/people/{id}/reset-link` (managers and the owner) -> 201 `{id, reset_url, expires_at, message,
  person: {id, name, email}}`. 403 `forbidden` ("Only the owner can make a reset link for a manager or for the
  owner."), 409 `not_yourself` ("You change your own password in Settings, under Your account."), 409 `switched_off`,
  404 `not_found`.
- `DELETE /v1/admin/reset-links/{id}` -> 204. A manager takes back an editor's link only (403). One already used, run
  out or taken back answers 204 and changes nothing.
- `GET /v1/admin/people`: each person has `reset_link`: `{id, created_at, expires_at}` or null (never the link).
- `GET /v1/reset-links/{token}` (no sign-in) -> `{name, email, server_name}`; 404 `reset_not_found` for a link that
  does not work.
- `POST /v1/reset-links/use` (no sign-in) `{token, password, device}` -> `{token, user}`, as `POST /v1/sessions`. 410
  `reset_invalid`; 422 `weak_password` (under 10 characters; the link stays good); 429 `locked`. Tries are counted on
  the network address like wrong passwords (the same counter and the same lock): only a link that does not work
  counts. The
  link is looked at before the password is hashed. In one transaction: the link is used up, the password set, every
  session and agent token of the person ended; then the person's count of wrong passwords is cleared and a new
  session is made.
- `GET /v1/me/password` -> `{has_password}`. `PUT /v1/me/password` `{current?, password}` -> `{has_password: true,
  sessions_ended}`. 403 `wrong_password` (a wrong current password counts like a wrong password at sign-in, 429
  `locked`), 422 `weak_password`, 403 `not_for_agents` (a call made with an agent token never sets a password).
- `GET /reset/{token}`: the link's own page (404 with one sentence for a link that does not work).
- After an update deadline has passed, an old app still gets `/v1/reset-links/...` (as it gets the sign-in and the
  invite routes), so a person who forgot their password can still get to their update.
- Audit rows, each naming who did it: `reset_link_created` (the manager, or `agent`; detail: the person, the link's
  id, how many older links it ended; no person for the server's command), `reset_link_revoked`, `reset_link_used`
  (the person; whether they had a password, how many sessions and agent tokens ended), `reset_link_failed` (the
  network, as a short hash), `password_set`, `password_changed`, `password_change_failed`. Never a link or a password.
- `takes-server user reset-link --email <address>`: prints a link (audit `reset_link_created`, no person).

### The app core and the commands

- `crates/app-core/src/password.rs`; `Remote` got `make_reset_link`, `cancel_reset_link`, `my_password`,
  `set_my_password`; `Gate` got `reset_info`, `use_reset`; `parse_reset_link` beside `parse_invite_link`. A person of
  `manage_people` has `reset_link`.
- Commands (Tauri, `app/src-tauri/src/password.rs`; in the web view `app/src/lib/password.ts`):
  - `manage_reset_link(id)` -> `{id, reset_url, expires_at, message, person}`; `manage_cancel_reset_link(id)`.
  - `reset_info(link)` -> `{kind: "found", reset: {name, email, server_name}}`, `{kind: "refused", message}` or
    `{kind: "unknown"}` (no answer), as `invite_info`.
  - `use_reset_link(link, password)` -> the session state, as `sign_in`.
  - `my_password()` -> `{has_password}`; `set_my_password(current, password)` -> `{has_password, sessions_ended}`
    (`current` is null for a person without a password).
- Sample data (a plain browser): on People, Hira Qureshi has an open reset link; `?signedout` with a link that has
  `/reset/sample` in it is a found link and `/reset/old` a refused one; `?nopassword` shows Settings as a person
  without a password.

### Choices made where the brief was silent

- **Using a reset link ends the person's agent tokens too**, not only their sessions. A reset is what a team does
  when a password is lost or may be known to someone else, and whoever had the old password could have made an
  agent token with it (`takes login`, `takes agent-token new`); a token that outlived the reset would keep that
  person in. Switching a person off ends both in the same way. The price: the person presses Connect Claude again.
- **Changing the password in Settings** ends the person's sessions on other computers, not this one, and no agent
  token (the person is signed in and knows the old password; Claude on this laptop goes on). **Setting a first
  password** ends nothing: nothing was lost, a way in was added.
- **A link works for 24 hours**, as the brief says, and for a person who is switched on only: none can be made for
  a person who is switched off, and switching a person off makes their open link useless.
- **A manager makes links for editors only**; the owner for anyone, other owners too. The same rule holds for taking
  one back. The owner's own way back in is the server's command.
- **The person's row says how long the link still works** ("24 h left"), not the moment it ends: a link ends at the
  same time of day it was made, which read as "ends now", and the day and time did not fit the column.
- **The link is looked up when it is pasted**, as an invite is, so the person reads whose password they are about to
  set and a dead link is refused before they type.
- **The dialog on People explains first and makes the link on a second press**, because making a link ends the one
  before.
- **The link has its own page in a browser** (people click links in Slack), which only says where to paste it.
- **A wrong current password in Settings is counted like a wrong password at sign-in** (the same counters), so a
  session that fell into the wrong hands cannot be used to guess the password.
- **An agent token cannot set or change its person's password**, and no tool does it.
- **`manage_reset_link` only makes a link.** Taking one back is done in the app (as with invites).
- The old tests' two helpers that build a person got the new field (`reset_link: None`), nothing else.

### Walked in the desktop app

Two windows: the owner (Olivia Owner, made with `takes-server admin create`) and an editor (Eddie Editor, joined with
an invite and a password); later a manager (Mona Manager, invited with `takes-server invite`) in the second window.

- **The owner makes a reset link for the editor: seen.** Menu, dialog, message, "The message is copied. Send it to
  Eddie Editor.", and the row says "Reset link open, 24 h left". The owner's own menu has only "Change key".
- **The editor, signed out, sets a new password with it and is signed in: seen.** The form greeted "Hello, Eddie
  Editor"; two passwords that differed and one of six characters were refused with their sentences, and the same
  link then worked.
- **Their other sign-ins ended: seen.** Before the reset the editor had two `takes` sign-ins (two settings folders)
  and an agent token. After it both `takes` said "The sign-in has ended or the token was revoked.", and the audit
  row says 2 sessions and 1 agent token ended.
- **The old password no longer works: seen** (`takes login`: "The email or the password is not right."); the new one
  signs in.
- **The link cannot be used twice: seen**, in the app (refused when pasted and when sent) and asked of the server
  (404 on the look-up and on the link's page).
- **A taken-back link is refused: seen**, and so is a link ended by a newer one (the owner made a second and a third
  link, took the third back; both were refused in the app; `POST /v1/reset-links/use` with the taken-back one: 410
  `reset_invalid`). A fourth link then worked, and its page in a browser answered 200 with the hello.
- **A manager cannot make one for the owner: seen.** The manager's menu for the owner has no "Send a reset link"
  (`reset-11`), and the app core asked directly answered "Only the owner can make a reset link for a manager or for
  the owner.", and for the manager's own row "You change your own password in Settings, under Your account." The
  manager made one for the editor and took it back.
- **The editor sets and changes a password in Settings: seen**, with one step that was not the real thing: there was
  no stand-in for Google in this walk, so the editor was made a person without a password by a line of SQL in the
  walk's own database (`password_hash` empty, `google_sub` set). Change: a wrong current password was refused; the
  right one answered "Your password is changed. Your other computers were signed out.", a `takes` signed in elsewhere
  was ended, the old password was refused and the new one signed in. Set: the row said "You have no password: you
  sign in with Google...", `takes login` was refused, the dialog asked for no current password, "Your password is
  set. You can now sign in with your email and this password too.", and `takes login` worked.
- **`manage_reset_link` through `takes mcp`: seen.** As the owner's agent: 34 tools, the link for the editor with the
  message, `not_yourself` for the owner's own name, `not_found` with the names that exist, `bad_input` without a
  person; the link showed on the owner's People page and in `manage_people_list`; its audit row says `agent`. As a
  manager's agent: `forbidden` with the sentence for the owner. As an editor's agent: 21 tools, the tool not listed,
  and a call answered `forbidden`.
- The audit trail of the walk has a row for every make, take-back and use, each with the person who did it, and the
  seven links of the walk were kept as 32 bytes of hash each.

### What is left

- **A person with Google only was not walked through Google**: the join with Google and then "Set a password" (the
  SQL line above stood in for the join).
- After a reset, Settings still says "Claude is signed in on this laptop" (it reads what `takes` keeps on this
  computer) until Connect Claude is pressed again; Claude's next call says the sign-in has ended.
- An app on another computer that was signed in when the link was used: its lock was not watched in a window (the
  walk had two windows; the ended sessions were seen with `takes` and in the database).
- The reset form's sentence about a too-short password stays under the form until it is sent again (the join form
  does the same).
- The row's "24 h left" is read when the page is read; it does not tick.
- A manager's menu still offers "Switch off" for the owner (the server refuses it); it was there before.
- `takes-server user reset-link` compiled and was not run. The lock after 30 wrong links, a link that ran out after
  24 hours, a second owner, and the update deadline with a reset link were not tried.
- No old test was run. These will fail until brought up to date: the server's list of tables (`password_resets`), a
  test that counts or lists the routes (7 more), one that compares the whole JSON of a person (`reset_link`), the
  count of how-to pages (15) and of tools at the door (34).

## The Make form: pictures and videos apart, ways as buttons, the prompt box

Built on branch `v2-make` (2026-11-23, from `v2` at 04eb6de), after the owner looked at the Make form of a project
and asked for three changes. Only the web view changed (no Rust, no server, no command). Checked with
`npx tsc --noEmit`, by looking at every state in a browser on sample data (a page server of its own), and then walked
in the debug desktop app against a server of its own with the stand-in provider, with real mouse and keyboard events
through the DevTools Protocol; the window was checked to show this branch's pages. No test was written or run. The
pictures are `docs/v2/shots/make-01` to `make-16` (the web view only, 1600 by 900).

### What a person sees

1. **Video and Picture, beside the heading.** On the right of "Make" stand two big buttons with an icon each,
   Video and Picture; one is on (`make-01`, `make-02`). They take the place of the "Type of generation" list. The
   form under them is the same form, drawn for the side that is on: a video model's ways, length, sound and quality;
   a picture model's size and shape. **Each side keeps its own form**: the model, the way, the text, the files and
   the settings of one side are there again when the person comes back to it, also after the app was closed
   (`make-14`). A side with no model the managers switched on is shown, off, with one line under the heading: "No
   picture model is switched on yet. You can switch one on under Models and APIs." (an editor reads "A manager can
   switch one on."; `make-16`). With no model at all both are off, over the old "No model is switched on yet".
2. **A model's ways of making, as buttons.** Under the model, below "How to make it", stands one button for each
   way the chosen model offers, each with its own edge; one is on, marked with the accent's edge (`make-03` to
   `make-06`). A press on the one that is on leaves it on. A model with one way shows it as the one button, on.
   Picking a way changes the form under it as before: the two frame slots, or the video to edit with its
   reference pictures. The files of each way stay where they are while another way is on.
3. **The prompt box.**
   - **@ opens the list of everything attached, where the caret is** (`make-08`). Each row has a small picture (a
     video's first frame; a sound clip has a sound icon), the name the model uses for the file and the file's own
     name. Up and Down move, Enter or Tab puts the reference in, typing narrows the list by the name or the file
     name (`make-09`), Escape closes it, a click picks. "Mention a reference" types the @ at the caret and opens
     the same list; when it is closed without a pick, that @ is taken out again. With nothing attached the list
     says so and has an Add button for each kind of file the way takes (`make-07`); the file that is added shows
     in the list at once. On "Start and end frame" the list says in one line that only the two frames are used.
   - **The list works for a picture model too** (`make-12`). A picture model names no file with an @ (P1), so its
     list shows "Image 1" and puts those plain words into the prompt, not painted as a mention. Before, a picture
     model had no list and no button.
   - **Taller, and it can be dragged** (`make-11`). The box starts at 264 pixels (it was 192). The handle is the
     grip under its bottom edge; dragging it makes the box between 120 and 720 pixels tall, and the arrow keys do
     the same when the handle has the focus. The height is kept on this computer (`localStorage`,
     `takes.promptHeight`, through `lib/prefs.ts`, which never throws) and is the same for every project.

Everything the owner did not mention is as before: the managers' allowed settings and the locked control with "Your
managers allow only this one." (`Settings.tsx` is untouched), the line "Your managers changed what can be picked
here.", the limits of references per model, the model's own names for references (`@Image1`, Kling's `@image_1`),
the look-only project, Ctrl+Enter, dropping and pasting files, Use again and Use as a reference.

### How a way is named for each model

The ways are read from the model's manifest (`waysOf`, `wayName` in `app/src/lib/manifest.ts`), not from a list in
the form:

| The manifest has | The button says |
|---|---|
| the mode `text` or `refs` | "Prompt and references" when `refs` takes files, else "Prompt only" |
| the mode `frames` | "Start and end frame" when the model has an end frame, else "Start frame" |
| the mode `edit` | "Edit a video" (a picture model with such a mode would say "Edit a picture") |

| Model | Its ways today |
|---|---|
| Seedance 2.5 | Prompt and references; Start and end frame; Edit a video |
| Kling 4.0 | Prompt and references; Start and end frame |
| Nano Banana 2.1 | Prompt and references (the one button, on) |
| Seedream 5.5 | Prompt and references (the one button, on) |

What the managers allow: they switch a whole model on or off and limit the values of its settings (`allowed` is a
list of values for each setting). There is no way to allow or forbid a way of making, so every way of a model that
is on is offered. An API may still refuse a request of one way (Kling 4.0 with a reference video on an API that
takes none): that comes back at Generate as the sentence it always was.

### Where it is

- `app/src/state/composer.ts`: the store holds the form that is shown (`model`, `draft`) and, new, `parked`: the
  other side's form (`{ side, model, draft }`, its model by id). `pickSide(side)` puts the shown form aside and
  brings the other one back (a new one the first time, on that side's first model); `pickWay(way)` sets the way.
  `pickModel`, `loadFrom` (Use again) and `modelsChanged` turn the form to the other side the same way when they
  land on a model of the other side, so the form that was shown is never overwritten by an item of the other
  kind. The saved draft (`takes.draft`) keeps both sides; a draft saved before this change is read as its model's
  side. `updateFile` also reaches a file in the parked form.
- **For whoever keeps a form apart (tabs):** one Make form is exactly the three fields named in
  `FORM_KEYS = ['model', 'draft', 'parked']`, all plain data. `model` says the side that is shown
  (`sideOf(model.manifest)`), `draft` holds the way (`tab`, `mode`), the text, the files and the settings, `parked`
  the other side's form. Save and put back all three; the rest of the store (`models`, `loaded`, `loadError`,
  `flash`, `notice`) belongs to the app. The height of the prompt box is not part of a form.
- `app/src/lib/manifest.ts`: `Side`, `sideOf`, `Way`, `waysOf`, `wayOf`, `wayName`. `app/src/lib/mentions.ts`:
  `mentionQuery`, `replaceMention` (the old `atTrigger` and `insertMention` stay for the first composer).
- `app/src/v2/project/MakePanel.tsx`: the heading with the two sides (`SegmentedControl`), the model, the ways
  (`ToggleButtonGroup`, vertical: the names are too long to stand side by side in the panel). `PromptBox.tsx`: the
  list is `usePopover` hung on a mark at the '@' (the `Popover` component only hangs on a button), read from the
  mirror that paints the text; the handle is `useResizable` and `ResizeHandle`. `References.tsx`: `refKinds` and
  `addLabel` are shared with the list's Add buttons.
- `app/src/v2/project/project.css` (the page's own stylesheet, not the theme): the edge of the way buttons, the
  taller side buttons with bigger icons, the grip of the handle and the mark. The first three are rules on the
  design system's own classes inside `.pj-ways`, `.pj-sides` and `.pj-grow`, because the theme files were being
  changed on another branch at the same time; they belong in the theme once it is free.

### Choices made where the brief was silent

- **The buttons carry a word beside the icon** ("Video", "Picture"): an icon alone leaves a new person guessing.
- **A way is not remembered per model.** A model that does not have the way the form is on moves to one it has
  (the old rule, `fitted`).
- **When the managers switch off the last model of the side that is shown**, the form turns to the other side
  with "Your managers changed what can be picked here."; the form that was shown is kept and comes back with its
  side.
- **Letters behind the @ that fit nothing hide the list** (it comes back when they fit again), so Enter is a new
  line there. The list opens only when an @ is typed at the start of a word, as before.
- **Use as a reference and a clip from the Library go into the side that is shown.** A video put into the
  picture side is refused at Generate with the sentence that names the file, as before.

### Walked in the desktop app

The debug `takes-app.exe` of this branch (built with `TAURI_CONFIG` naming this branch's page server, port 1439;
the window's address was read through the DevTools Protocol), against `takes-server` on the database `takes_make`
(ports 8907 to 8909, the stand-in provider, all four models routed), as the owner, in a project of its own. The
system's file dialog cannot be driven through the DevTools Protocol, so files reached the form by a paste on the
page (the same path as a copied picture); the Add buttons were pressed on sample data only.

- Video to Picture and back, twice: each side kept its text. After sign-out, closing the window, opening it and
  signing in again: both sides had their model, way, text and files, and the box its height (384).
- Each model with each of its ways: Seedance 2.5 (three), Kling 4.0 (two), Nano Banana 2.1 and Seedream 5.5 (one
  each); the form under the buttons changed with the way.
- Two pictures and a video attached; @ typed: the list at the caret with the three small pictures; one picked with
  Down, Up and Enter, one by typing "bot" and a click, one from "Mention a reference"; Escape; the button and then
  Escape left nothing behind.
- The box dragged from 264 to 384 pixels.
- Made, each one seen to arrive in the gallery (`make-13`): a video from references, a video from a start and an
  end frame, an edit of a video (with a reference picture named in the prompt), a picture from a reference.
- "Use the prompt and settings again" on a video while the Picture side was on: the form turned to Video with that
  item's way, text and files, and the Picture side had kept its own (`make-15`); and the other way round.
- The two picture models switched off under Models and APIs: the Picture side was shown off with its line, and a
  click on it did nothing; switched on again: the side and its text were back.

### What is left

- The Add buttons' file dialog and dropping files from Explorer were not tried in the desktop app (pasting was).
- **Closed** ("The laptop design walked together": all three were seen in the editor's window of the desktop app, each
  as a manager's change that came while the form was open): An editor's window was not opened: the editor's line for a
  side that is off was seen on sample data only. The locked setting and the managers' line were seen on sample data
  only (their code is unchanged).
- The look of the way buttons, the side buttons and the handle's grip is in `project.css` (see above); move it to
  the theme when the theme files are free.
- A way's button says nothing more than its name. If the owner wants a line of help under the chosen way ("a
  start frame, and an end frame if you add one"), the old sentences are in the history of `MakePanel.tsx`.
- `astryx doctor` was not run (it checks a built app; nothing was built for release).
- No old test was run. `app/src/state/composer.test.ts` and the first composer's tests still compile; a test that
  compares the whole saved draft will need the new fields (`side`, `parked`).

## Making on the laptop: the server side as built

Built on branch `v2-laptop-server` (2026-11-23, from `v2` at 3f88e03), against the contract `docs/v2/LAPTOP.md` (its
shapes were corrected in place where the build needed more; its last part, "As built: server", lists what changed).
The app side is built on `v2-laptop-app` at the same time. Checked with `cargo check --workspace` at every commit and
for real, without the app: a scratch database (`takes_laptop_s`), the server on port 8917, the stand-in on 8918 and
8919, two test people, and a small program outside the repository that plays a laptop (it talks to the server over
HTTP and to the stand-in with the real adapters of `takes-providers`, built from the route and the key the claim
hands out). No test was written or run. Database, programs and files of the check are gone again.

### What the server does now, and no longer does

- **It keeps the records, the keys and small pictures.** A request is taken in as before (the same checks, the route
  and the hold), with the device it came from. The queue, the ledger, routing, fallback, budgets, sharing, the
  Library and the change feed are as they were.
- **It makes nothing.** It sends no request to a provider for a generation, fetches no result, runs no ffmpeg and
  keeps no full file. The app on the maker's laptop does that work and tells the server each step.
- **It still decides everything.** Which key a row goes to, the in-flight limits, the holds and settlements, what an
  error means, when the next key is tried, what a failure is called: `crates/server/src/work.rs`, a port of the old
  worker's decisions (`on_error`, `ops_trouble`, `ops_wait`, `server_trouble`, the arms of `poll` and `download`) over
  the same `queue`, `ledger`, `routing` and `fallback` functions.

### The routes (`crates/server/src/http/work.rs`; the types are in `crates/core/src/wire.rs`)

Every `work` call carries `X-Takes-Device`; every write also the lease (`X-Takes-Lease`, or `lease` in a JSON body or
the query). A write is taken only from the row's own maker, on the device the request came from, under the lease of
this claim; anything else is 409 `lease_lost`. A row that is not the caller's is 404; an agent token gets 403
`app_only`; a write that does not fit the row's state 409 `wrong_step` (with `state`). Every write renews the lease.

| Route | Body | Answer |
|---|---|---|
| `POST /v1/work/claim` | `{holding?: [ids]}` | 204, or the `Work`: `{id, lease, lease_s, state, attempt, model, mode, prompt, params, refs: [{role, hash, ext, name, kind, bytes, upload?: {id, valid_until}}], task_id, files: [{kind, url}], route: {account, provider, base_url, upload_base, key, options, local_ok}, max_cost_usd, poll_s, fetch_max: {video_bytes, image_bytes}}` |
| `POST /v1/work/{id}/renew` | none | `{ok}` |
| `POST /v1/work/{id}/uploaded` | `{hash, upload: {id, valid_until?}}` | `{ok}` |
| `POST /v1/work/{id}/quote` | `{usd}` (null: no price) | `{ok, state: 5, max_cost_usd}`, or `{next: failed}` (`over_limit`) |
| `POST /v1/work/{id}/task` | `{task_id}` | `{ok}` |
| `POST /v1/work/{id}/progress` | `{percent?, queued?}` | `{ok}`, or `{next: failed}` (`timeout`) |
| `POST /v1/work/{id}/succeeded` | `{files: [{kind, url}], cost_usd?}` | `{ok, files}` |
| `POST /v1/work/{id}/downloaded` | none | `{ok}` |
| `PUT /v1/work/{id}/poster` | the WebP (at most 512 KiB) | `{ok, hash}` |
| `POST /v1/work/{id}/finished` | `{bytes, ext, width, height, duration_ms, has_audio, poster_hash, thumbhash?, extras?, last_frame?, hash?}` | `{ok}` |
| `POST /v1/work/{id}/error` | `{step, kind, status?, retry_after_s?, limit?, code?, reason?, message?}` | `{next: wait, seconds, state, attempt}`, `{next: drop, seconds}`, `{next: reroute, route, refs, max_cost_usd, state, attempt}` or `{next: failed, error_code, error_reason}` |
| `PUT /v1/refs/{hash}` | `{name, ext?, kind, bytes, width?, height?, duration_ms?}` | 201 (new) or 200 (known) |
| `PUT /v1/refs/{hash}/preview` | the WebP (at most 512 KiB) | 204 |

Changed routes: `POST /v1/generations`, `POST /v1/batches` and `POST /v1/batches/{id}/retry` need `X-Takes-Device`
(else 422 `no_device`, the contract's sentence; `takes` and Claude's `generate` send none, so that is what they
answer until phase 2). `GET /v1/refs/{hash}` is gone (404). `POST /v1/refs/{hash}/claim` answers 204 when the server
knows the file's facts. `GET /v1/refs/{id}/preview` answers the laptop's WebP (an older reference's JPEG or
thumbnail), by its own `Content-Type`; nothing is made on demand any more. `GET /v1/generations/{id}/original` and
`.../last-frame` answer 404 for a take made on a laptop. `GET /v1/admin/people`: each person has `keys_handed`
(`[{key_id, label, last_at, times}]`, the last 30 days). New fields: `GenerationView.waiting` and
`GenerationView.file` (`{where, device, ext, bytes}`); `waiting`, `file` and `device` on a row of the managers'
history; `file` on a Library clip; `waiting` and `file` on a compact row of `GET /v1/generations` (whose `original`
is now true only when the server itself can hand the file over).

Migration `0027_laptop_work.sql`: `generations.device`, `claim_state`, `waiting_since` (with a `seq` and a notify
trigger); `outputs.place` (`laptop` or `drive`), `device`, `ext`; an index for a laptop's claim and one for the audit
rows of the hand-outs. Nothing is changed or removed.

### How each rule is kept

- **The claim** is `queue::claim`'s own statement, given a person and a device (`queue::claim_for`): rows that were
  started first, then the oldest; a queued row waits while its key has `max_in_flight` rows in hand. Then the checks
  the old worker made before anything left the server (`work::start`): the key can be opened; a row that may have
  been sent (state 5) on a provider without an idempotency key fails as `submit_unknown`; a switched-off key hands
  the row to the next key or lets it wait; the key's submit throttle has room. The server's own claim (`queue::claim`)
  now sees only rows without a device.
- **Never sent twice.** `quote` marks the row as being sent (state 5) before the laptop sends the create, and `task`
  saves the task id. `generations.claim_state` keeps what the old worker's claim knew: the state the try in hand began
  in, so "an earlier create may have reached the provider" (`worker::may_be_sent`) means what it meant.
- **The lease.** A laptop keeps its row from the first upload to `finished` (120 s, renewed by every write). The
  queue's writes got a twin that leaves the lease in place (`save_task_with`, `running_with`, `succeeded_with`,
  `downloaded_with`, `put_back`, `reroute_with`, `finished_at`); the old names give the row back, as before.
- **Errors.** A wait of up to 30 seconds keeps the row with the laptop (`wait`); a longer one gives it back (`drop`),
  not to be handed out before the wait is over. A move to the next key keeps the lease and answers the new key
  (`reroute`).
- **Money.** The hold is placed when the request is taken in, raised by `quote` (`queue::rehold`), settled by
  `succeeded` (`queue::succeeded`), released by a failure or a cancel (`queue::fail`, `cancel_by_owner`). A charge the
  laptop reports is settled at no less than the price table's figure for what was asked (`work::list_price`, the list
  price without the key's margin); when it was below, an audit row `settle_below_list` keeps both figures.
- **The key.** `Providers::open_for_laptop` (beside `build`, the only place a key is opened), called only by
  `work::hand_out` for a claim's and a reroute's answer, which first writes the audit row `key_handed_out` (who, which
  key and its label, which generation, the device, why). The key is in no log line, no error and no other answer;
  `WorkRoute`'s `Debug` hides it. `local_ok` is true only when the server runs in development mode and that key's
  address is on this computer.
- **Waiting for the laptop.** A small loop (`work::watch`) marks a row that has been ready to be taken for
  `TAKES_LAPTOP_WAIT_SECS` (default 600) with no laptop holding it; the claim clears the mark. Both give the row a new
  `seq` and wake the streams of everyone who sees it. An app reads `waiting` on the row.
- **Outputs.** `finished` writes the poster (the WebP the laptop sent, in the media folder under its own hash, as a
  poster always was) and the original as an output with `place = 'laptop'`, the maker's device, the file's type and
  size, an empty path and no file; extra result files and a last frame likewise when the laptop says it kept them.
- **References.** The facts are the laptop's word. The first word about a file stays: only the person who first told
  of a file can tell again; anyone else who names its hash is given the use of it. The small picture is kept where
  posters are and is both the reference's `thumb` and what `GET /v1/refs/{id}/preview` answers.

### Choices made where the contract was silent

- **`quote` before every first create, also without a price** (see above): the one extra call a laptop makes.
- **`holding` in the claim**, so an app that starts again does not wait two minutes for the leases it left behind.
- **Four rows per laptop is checked on the server too.**
- **Old takes keep working.** A take from before this change has its files in the server's media folder: its
  original, preview and playable copy are still served (the brief's "old rows that have files keep working"), and its
  view says `file.where = "server"`. Only a take made on a laptop answers 404. If the owner wants the old files closed
  too, it is one condition in `media.rs`.
- **A cancel is as it was:** a row that was not sent yet (state 0), also while a laptop holds it; the laptop's next
  write is then 409. A row that is being sent or made is not cancelled.
- **A person who is switched off:** their unsent rows are cancelled, now also the ones their laptop holds (it is
  signed out with them). Rows already at a provider stay as they are until the person is switched on again.
- **A reference's small picture is a WebP** (the app's own thumbnail), not the server's old JPEG; the same file serves
  as the thumbnail.
- **The device id is told to the people who see the take** (in `file.device`): an app needs it to know "the file is
  on this laptop". It is a random id, no secret.
- **The floor under a reported charge is the list price as the price table has it.** So a provider that really
  charges less than the table says (a discount, an "auto" length that came out shorter) is recorded at the table's
  figure, not at its own. Seen in the check: the stand-in's second key reported 0.90 where the table says 1.40, and
  1.40 was settled. The audit row `settle_below_list` keeps both figures. That is the rule as the owner gave it
  ("never below the price table's figure for what was asked"); keeping the table's prices true matters more now.
- **Balances** of the keys are still read by the server (the Keys page, once an hour): that is the keys' business,
  not making.
- **The test tools.** `stack.mjs`, `sandbox.mjs` and `try.mjs` passed the server no ffmpeg and no worker setting to
  begin with; the sandbox no longer asks the stack for the Drive archive. `--job-ms` stays: it is the stand-in's own
  setting. The stand-in is unchanged.

### What is switched off (the code is still in the tree)

- `worker::run` is not started (`Running::start_workers` starts the balance loop and the waiting watch only).
- `mediaproc` is called by nothing; `serve` no longer asks for ffmpeg (`mediaproc::check_tools`). The server was
  started with `TAKES_FFMPEG` and `TAKES_FFPROBE` pointing at nothing.
- The Drive archive: its workers and planner are not started, and `AppState.drive` is always `None`, so no Google
  client is built and no stored sign-in is read. The `takes-server drive` commands and the tables are untouched. An
  old take whose server copy was removed after its archive upload can no longer be fetched through the server (503).
- Nothing was deleted from a database or a disk.

### Seen working (the laptop player on a new database, 41 checks, all passed)

| Check | Seen |
|---|---|
| A request without a device | `POST /v1/generations`, `POST /v1/batches` and the claim: 422 `no_device` with the contract's sentence |
| An agent token cannot claim | 403 `app_only` |
| A video, end to end | facts and small picture of a reference; request; claim; the reference sent to the stand-in by the adapter and told (`uploaded`); `quote`; create; `task`; polls with `progress`; `succeeded`; download; `downloaded`; poster; `finished`. State 2, `file` = laptop and the device, no preview, no proxy |
| A picture, end to end | the same with Nano Banana 2.1; the small picture made from the downloaded JPEG |
| The other person | the teammate's change feed and the manager's History show the record, the poster (`GET /v1/media/poster` 200) and `file.where = laptop` with the maker's name; an editor's view has no cost, price, provider, account or key in it |
| A second device, another person | their claims answer 204; a write from the other device with the right lease 409 |
| The same reference again | the claim carried the provider's copy; nothing was sent again |
| A closed laptop | while the lease is live a plain claim answers 204; `{"holding": []}` hands the row out again in state 1 with the same task id; one create in all. The same after 125 s without a renew, with a plain claim |
| A busy key | two `wait 1 s`, then `reroute` to the second key (three busy answers, `TAKES_FALLBACK_AFTER`); made there |
| A refused key | noted on the key ("key refused" in the Keys list); `reroute` with another key text (after the ops wait, set to seconds for the check) |
| A key without credit | `reroute` at once; when the second has none either, `drop 60`; the row is not handed out before |
| A refusal | `{next: failed}` with `content_policy` / `copyright`; state 3; nothing charged; the hold released |
| A cancel | the laptop's next write: 409 `lease_lost`; state 4; the hold released |
| Money | the ledger rows: hold 0.90 at the request, released and settled at 0.90; `#dear`: the 0.90 hold released as `requoted`, a hold of 1.35, settled at 1.35; a move to the second key: released as `rerouted`, a hold of 1.40 there; a refusal and a cancel: released, nothing settled; a reported 0.0001 settled at 0.90 with the audit row; no hold left open at the end; Costs shows the sums per person |
| Waiting for the laptop | `waiting` false, then true after the wait (6 s for the check), then false once that laptop claimed; a new `seq` each time |
| The media folder | only `poster/` files (takes and reference pictures) |
| The hand-outs | one audit row `key_handed_out` per claim and reroute (who, key id and label, generation, device, why); People lists them per person; the key's text is in no audit row, no answer to an editor and not in the server's log |
| No ffmpeg | the server started with ffmpeg set to a program that does not exist |

### What is left

- **Phase 2**: `takes` and Claude's door through the app (built since: "Claude makes through the app, as built");
  each person's own Google Drive (not built).
- **Old tests.** None was run. These helper files build a `GenerationView` by hand and no longer compile (it has two
  new fields, `waiting` and `file`): `crates/app-core/tests/common/mod.rs`, `crates/client-db/tests/common/mod.rs`,
  `crates/core/tests/wire.rs`; with them every test target of `takes-app-core` and `takes-client-db` and `wire` of
  `takes-core`. Not from this change (they failed before): `takes-providers` `kie` and `revana`, `takes-server`
  `balance` and `overview` (P1), `takes-e2e`, and the targets that build a `Filter` without `removed_only`. Every other
  test target of `takes-server` still compiles. Tests that will fail until they are brought up to date: every test
  that waits for the server's worker to make a video (it is not started) or steps it by hand on a row without a
  device, that sends a request without `X-Takes-Device`, that uploads a reference file or reads it back, that expects
  a reference's JPEG picture or its making on demand, the lists of routes, tables, columns and triggers, the start
  line of `serve`, the refusal to start without ffmpeg, and `tools/dev/sandbox.test.mjs` if it pins `--drive`.
- **A row whose laptop never comes back** stays in the making (with its hold) and says `waiting`. Nobody else can
  finish it; a manager's "give up on this one" is not built. The same for the sent rows of a person who was switched
  off.
- **The facts of a reference are not checked** (the server has no file): its size, kind and length are the laptop's
  word, and the list price of a request with input video is worked out from them.
- **Old references and old takes** keep their files on the server's disk. Nothing uses the full reference files any
  more; nothing removes them.
- **Closed** ("Claude makes through the app, as built"): **`takes`** still uploads reference files and pulls
  originals the old way; both are refused now (phase 2).
- **A provider's own time-out** is only decided when the laptop asks (`progress`): a row whose laptop is away does not
  time out by itself.
- Not tried: a real provider; the app itself (the other branch); many laptops at once; a laptop whose clock is wrong
  (the server's clock decides everything here); `finished` with extras or a last frame.

## Making on the laptop: the app side as built

Built on branch `v2-laptop-app` (2026-11-23, from `v2` at 3f88e03), against the contract `docs/v2/LAPTOP.md`. The
server side (`v2-laptop-server`) was built at the same time and is merged in here at its last commit, e54ba64; where
its "As built: server" differs from the first contract, the app follows it. Checked with `cargo check --workspace`
and `npx tsc --noEmit -p tsconfig.json`, and walked for real in the debug desktop app (below). No test was written or
run.

### What the app does now, and no longer does

- **The laptop makes what it sent.** The app core asks the team server for its own rows (four at once at most), and
  for each one it sends the references to the provider, asks the price, sends the request, asks how it is doing,
  fetches the result into the project's folder, makes the small picture, and tells the server each step. After an
  error it tells the server what the provider said and does what the server answers: wait, another key, failed, or
  give the row back.
- **The full file is on the laptop and nowhere else.** A take lands in `<files folder>\Tavio Generator\<project>\
  <date>_<time>_<short id>.<ext>`, the folder and the name Download used. The viewer and the play under the pointer
  read that file. Download on such an item is "Show in folder".
- **Another person's take is a still picture** with where the full file is: "On <name>'s laptop". Nothing plays
  under the pointer and there is no player for it; Download and "Use as a reference" say "The file is on <name>'s
  laptop." A take of one's own that another laptop made says "On another laptop of yours".
- **A reference stays on the laptop.** The server is told its facts (name, kind, size) and its small picture; the
  full file goes from the laptop to the provider when the request is made.
- **No more:** the app does not fetch a reference's full file from the server, does not upload one, and asks for no
  preview or playable copy of a take made on a laptop (there is none). A take from before this change, whose files
  the server still has, plays and downloads as it always did.

### Where it is

| What | Where |
|---|---|
| The device id | `crates/app-core/src/host.rs` (`device_id`: 32 hex characters, made once, kept under `device` in `<data>\settings.json`); `remote.rs` (`Gate::connect_from`, `HttpRemote::from_device`: the header `X-Takes-Device` on every signed-in request) |
| The laptop's worker | `crates/app-core/src/work.rs` (`Worker`, on a small runtime of its own; `takes-providers` is linked into the app core) |
| The calls to the server | `remote.rs`: `work_claim(holding)`, `work_tell(id, lease, step, body)`, `work_poster(id, lease, webp)`, `put_ref_facts`, `put_ref_preview`. Gone: `put_ref` and `ref_file` |
| The small picture and a video's sound | `crates/app-core/src/poster.rs` (`picture_poster`, `check_poster`, `mp4_has_audio`) |
| An item's own file for the web view | `crates/app-core/src/scheme.rs` (`answer_scheme_of`: `<scheme base>/own/<local id>.<ext>`, with ranges, 2 MiB a piece, never cached) |
| References as facts | `crates/app-core/src/drain.rs` (`upload`), `generate.rs` (a reference whose file is not here is refused), `fetch.rs` (no reference file comes from the server) |
| Download and Show in folder | `crates/app-core/src/download.rs` (a take made on a laptop: its own file, or the sentence that says where it is) |
| Finding one's own files again | `crates/app-core/src/sync.rs` (`find_own_files`, `after_round`), `core.rs` (`Core::device`, `Core::rows`) |
| A library clip this laptop made | `crates/app-core/src/library.rs` (`mark_own_files`) |
| The local database | `crates/client-db/migrations/0012_laptop_files.sql` (the eleventh entry of the list: it brings level 11): `generations.file_where`, `file_device`, `waiting`; `src/laptop.rs`; `rows.rs` (`own_file`, `file_gone`, `file_where`, `waiting`); `tiles.rs` (a row with an own file has the preview and proxy marks; the new mark `FLAG_WAITING`, 32, in `crates/core/src/tile.rs`); `sync.rs` (the view's `file` and `waiting`) |
| The commands | `app/src-tauri/src/lib.rs`: `posters_wanted`, `poster_made`, `poster_failed`; the event `poster-wanted`; the `media` scheme; the worker is stopped at exit |
| The web view | `app/src/v2/laptop/posters.ts` (mounted by one line in `AppRoot.tsx`), `lib/ipc.ts`, `v2/project/media.ts` (`ownSrc`, `onLaptop`, `fileIsOn`, `FILE_GONE`), `Viewer.tsx`, `Player.tsx` (`note`), `Wall.tsx`, `Tile.tsx`, `Gallery.tsx`, `actions.ts`, `ProjectPage.tsx`; `v2/pages/HistoryPage.tsx` and `LibraryPage.tsx` (only the lines that say whose laptop), `lib/oversight.ts` (`historyOnLaptop`), `lib/library.ts` (`clipOnLaptop`), `lib/tileIndex.ts`, `lib/devProject.ts` (sample data) |

### Commands, events and shapes

- `posters_wanted()` -> `[{id, file}]`: the takes this laptop made whose small picture is still to be drawn. `id`
  is the item's local id, `file` its own file as the `media` scheme names it (`own/<id>.mp4`; a picture's
  `own/<id>.jpg`, `.png` or `.webp`).
- The event `poster-wanted` with the same `{id, file}`, when a take has just landed.
- `poster_made`: the body is the WebP's bytes; the headers `x-id`, `x-width`, `x-height`, `x-duration-ms` carry
  the item and what the web view measured (a video's frame is taken at one tenth of its length; a picture has length
  0). The app core checks the picture (a WebP of at most 200 KB that can be read), keeps it in its store, sends it
  and finishes the item.
- `poster_failed({id, why})`: the web view could not read the file. A video (after three tries): the server is told
  `unreadable`. A picture: the app core makes the small picture itself.
- `rows`: a row has four new fields. `own_file` (`own/<id>.<ext>`: this laptop has the full file), `file_gone` (it is
  no longer where it was saved), `file_where` (`laptop`, `server`, `drive`, as the server says it) and `waiting` (it
  waits for its maker's laptop).
- `library_list`: a clip this laptop made also has `own_file` and `local_id` (for Show in folder).
- `download(id)`: for a take made on a laptop it answers the path of the own file, or the sentence "The file is on
  <name>'s laptop." / "The file is on another laptop of yours." / "This file was moved or deleted. It is no longer in
  the project's folder on this computer."
- `generate`: `{id: null, problem: {code: "ref_not_here", message}}` when a reference's full file is not on this
  laptop.
- The `media` scheme: `<scheme base>/own/<local id>.<ext>` (`mp4`, `png`, `jpg`, `webp`) is the file the row is
  marked downloaded with. The web view names the item, never a path.

### How each rule is kept

- **The claim.** `POST /v1/work/claim` with `{"holding": [the rows in hand]}` whenever a place is free: when the
  worker starts (sign-in, start of the app), after every round of the sync loop that went well (a request was sent,
  the stream woke it), after each of its own steps, and every 5 seconds while this person has takes in the making
  (every 30 otherwise).
- **The steps** are `worker.rs`'s, in `work.rs`: `submit` (references the provider does not hold, each told with
  `uploaded`; `quote` just before a first create, also without a price; the create with the generation's id as the
  idempotency key and the ceiling the server answered; `task`), `poll` (`progress` every 5 seconds with the
  provider's own percent; `succeeded`), `download` (`fetch_outputs` into a work folder inside the project's folder,
  then a rename; the local row is marked downloaded with the path at once; `downloaded`), `process` (the small
  picture, `poster`, `finished` with the file's size, type, width, height, length, sound, the poster's hash, its
  ThumbHash, how many extra files were kept, whether a last frame was kept, and the file's own hash).
- **Errors.** Every provider error goes to `error` as it is (`step`, `kind`, and the error's own fields); the answer
  decides: `wait` (sleep, go on from the state the server names), `reroute` (the old key and adapter are dropped, a
  new adapter is built from the new route, the row starts again), `failed` and `drop` (the row's work ends). A write
  that does not fit (`wrong_step`) goes on from the state the server names. A write the server does not answer is
  tried again, 1, 2, 4 ... 30 seconds apart.
- **The lease** is renewed every third of its length; 409 `lease_lost` on any write drops the row's work where it is.
- **After a restart** the first claim names no row in hand, so the server hands this device's rows out again at
  once, each with its state and task id: a row that was sent is asked about, one that finished is fetched, one whose
  file is here gets its small picture. Nothing is sent twice (the server marks a row as being sent at `quote`).
- **The key** is read straight from the claim's answer into `work::Route`, whose key is a `Secret`: a type that
  cannot be printed or copied and wipes its bytes when dropped. It goes into the provider's adapter and stays beside
  it only to take the key's text out of any error text before that leaves the worker. Both are dropped when the row's
  work ends, at a reroute, when the lease is lost, at sign-out (`SyncHandle::stop`) and at exit (`Host::stop_work`).
  The worker writes no log line. The local database gets only where a take's file is and its small picture; the web
  view gets `{id, file}`.

### Choices made where the contract was silent

- **The app core reads the claim into its own types** (`work::Claim`, `Route`, `Answer`), not `wire::Work`: the same
  JSON, but the key never sits in a type that can be cloned or written out.
- **`X-Takes-Device` goes with every signed-in request**, not only the ones that make something: one place to set it.
- **The server's records move the gallery.** The worker writes no progress into the local rows: the server wakes the
  app's stream after every step and the rows follow as they always did. Only two local facts are written at once:
  the file's path and the small picture.
- **The file's name uses the time the take was asked for, in this computer's time zone.** A second result video is
  `<name>_2.mp4`, a last frame `<name>_last.jpg`, as Download named it.
- **A video's sound** is read from the file itself (an MP4 with a `soun` track); the web view cannot tell.
- **A picture's small picture is drawn by the web view first, like a video's frame** (a departure from the
  contract, which says the app core makes it). The `image` crate can write WebP only without loss, and for a
  photograph that comes out larger than the photograph: 150 KB for a photograph-like test picture whose own JPEG is
  96 KB. The web view draws the same picture at 18 KB. So the worker asks the web view (`poster-wanted` with
  `own/<id>.jpg`) and waits 8 seconds; when no window answers, or it cannot read the file, the app core makes the
  small picture itself (`poster::picture_poster`: without loss, long side 512; above 200 KB with fewer colour steps,
  then smaller, 384, 256, 160, until it fits). A picture never waits for a window. Both ways were seen.
- **The web view tries a video three times** (20 seconds each); then the item fails as "cannot be read". A window
  that hands nothing in for 10 minutes: the row is given back and claimed again.
- **A reference must be on this laptop to be used.** Generate refuses one whose file is elsewhere with "One of the
  references is not on this laptop: its file is on the laptop it was added on. Add the file here and send again."
- **The app finds its own files again.** When the local database is new (the account's folder was moved aside), the
  server still says "this take's file is on this device": the app looks where it saves takes and marks the row. A
  file that is not there is said to be moved or deleted.
- **"On another laptop of yours"** for a take of one's own that another of the person's laptops made.
- **A take that waits for its laptop** says so: the tile reads "Waiting for its laptop", the viewer and Manage >
  History "Waiting for <name>'s laptop. It goes on when the app is open there."
- **History and the Library** go by the row's `file.where`; a row without it counts as "on a laptop" when it is done
  and has no playable copy.
- **The play mark on a tile** is shown only where something plays (an own file, or an older take's copy).
- **Two apps of one person on one computer** share one saved sign-in in the Windows keychain (it is named by the
  server and the person). On two computers that cannot happen.

### Walked in the desktop app

The debug `takes-app.exe` (built with its pages on port 1440, checked through the DevTools Protocol), a server built
from the merged branch (database `takes_laptop_a`, port 8927), the stand-in on 8928 and 8929, three windows on their
own data folders: the owner, an editor who joined with an invite, and a second app of the owner. Real mouse and
keyboard events. Pictures: `docs/v2/shots/laptop-01` to `laptop-13`.

| | Seen |
|---|---|
| a | A video from a prompt, a picture, a picture from a reference picture, a video with a reference picture, a video with a reference picture and a reference video, a video from a start and an end frame: each appeared, counted up (1 %, 7 %), became ready with its small picture, and its file was in the project's folder (`2026-11-23_1754_g101.mp4` ... `g106.mp4`, two `.jpg`). The videos play under the pointer and in the viewer from `own/<id>.mp4`; a picture shows from `own/<id>.jpg`. The viewer says "Show in folder", "Full file: On this laptop" (`laptop-01` to `03`) |
| b | Since the merged server started, its media folder got only `poster/` files. While a video was made, the only program connected to the stand-in's ports was `takes-app` (read from Windows' list of connections); the server never was. The stand-in itself writes no log of requests |
| c | The app was stopped while a `#slow` video was running: the row stayed running with its task id. After the app was opened again it went on (33 %, 46 %, 72 %) and finished: the same task id, attempt 0, one hold and one settlement, two hand-outs of the key in the audit log, the file in the folder. Also with no page in the window when the small picture was due, and the app stopped there: the row waited in processing and was finished at the next start |
| d | `#fail`: "Failed: refused. A reference looks like a real person. Use a different picture and try again." `#refuse`: "The request was refused. Change the prompt or the files and try again." `#late-busy`: "This video could not be made. Try again." Each: the hold released, nothing settled (`laptop-04`). `#busy`: waited and was made. With a second key on the list: two busy answers, then the row moved to the second key and was made there. `#nocredit` on both keys: moved once, then given back for a minute ("Waiting") |
| e | Four `#slow` videos filled the laptop's four places; the fifth said "Waiting" and was cancelled from its menu: "Cancelled", never sent, the hold released (`laptop-05`) |
| f | The editor, in the project the owner shared: the owner's takes as still pictures, "On Omar Owner's laptop"; nothing under the pointer, no player; Download and "Use as a reference" say "The file is on Omar Owner's laptop." (`laptop-06`). The Library: the same for the owner's clip (`laptop-07`); the owner's own clip plays from its file (`laptop-08`). The owner's History shows the editor's take with its still picture, "On Sana Editor's laptop" and "Cost $0.90"; Production lists the project with both people (`laptop-09`, `laptop-10`) |
| g | The key's text is in no file of the three data folders (the local database, `settings.json`, the web view's profile) and in no log; searched again after the windows were closed. In the editor's local database and settings there is no API name, no address of the provider, no cost. The API names are in the editor's web view cache only inside the app's own page code (the label function of the manager pages), which every window is served |
| h | Two apps of the owner, both open: a request sent from the first was handed its key and made by the first only, one sent from the second by the second only (the device on the row and in the audit log; the file in that app's folder only). The other app shows it as "On another laptop of yours" (`laptop-11`) |

Also seen: a take from before the change (made by the old server on this database on purpose) still plays from the
server's copies and keeps "Download". A 25 MB file in place of a take's own file: first picture after 65 ms, a jump to
80 % after 229 ms. A file moved away: "This file was moved or deleted. It is no longer in the project's folder on this
computer." in the viewer, from "Show in folder" and from "Use as a reference" (`laptop-12`). The local database made
new: the takes found their files again. The editor's app stopped while it made a video: the owner's tile said
"Waiting for its laptop" and the viewer "Waiting for Sana Editor's laptop" (`laptop-13`, with the server's wait set
to 8 seconds); the editor's app, opened again, finished it. A 27 MB video from the stand-in landed whole, played under
the pointer and in the viewer, and its small picture was 22 KB. The team server stopped for 25 seconds while a video was
made: the app said "Offline", and went on and finished once the server was back (the same task id). The editor signed
out while a video was made and signed in again: it went on from where it was and finished.

### Old tests

None was run. These test targets do not compile (`cargo check --workspace --tests`): every one of `takes-app-core`
(`cancel`, `core`, `download`, `fetch`, `generate`, `host`, `intake`, `manage`, `manage_http`, `remote`, `sim`,
`sync`) and of `takes-client-db` (`drive`, `pool`, `projects`, `requests`, `schema`, `short_id`, `sync`, `tiles`):
their helper builds a `GenerationView` by hand (the server's two new fields), and from this branch a test `Remote`
still has `put_ref` and `ref_file` and a `Row` lacks the new fields. As before: `takes-core` `wire`, `takes-e2e`
`loop`, `manage`, `providers`, `takes-providers` `kie`, `revana`, `takes-server` `balance`, `overview`. Tests that
will fail when they are brought up to date: the local database's level (11 now); a downloaded row's tile marks (it
now has the preview and proxy marks too); a reference file that is uploaded or fetched from the server; Download of a
take made on a laptop; a request whose reference file is not in the store; the list of commands. The web view's
tests were not run; `tsc` passes over them.

### What is left

- **Phase 2** is built since: `takes` and Claude's door through the app ("Claude makes through the app, as built"),
  and each person's own Google Drive ("Each person's own Google Drive as built").
- A tile does not say whose laptop the file is on (the viewer does).
- After the local database is made new, the Make form can still hold references of the old one; Generate then says
  "That file is not in the library." until they are taken out of the form.
- A project that is renamed keeps its old folder; new takes go to a folder with the new name.
- The worker writes nothing down for a person to read when a write to the server keeps failing; it tries again.
- Not tried: a real provider; a key of the Kie shape (no idempotency key); a real photograph (the test picture was
  made to be like one); a result with a second video or a last frame; a laptop that is offline for longer than its lease (two minutes).

## Claude makes through the app, as built

Built on branch `v2-door` (2026-11-23, from `v2` at bc61a51): phase 2, first point, of `docs/v2/LAPTOP.md`. Since
making moved to the laptop the team server refused every request that did not come from an app, so `takes` and
Claude's tools could make nothing. Now they make through the open app. The contract is `docs/v2/MCP.md`, "How the
making tools reach the app" (the door's calls, their shapes, the sentences). Checked with `cargo check --workspace`
and `npx tsc --noEmit -p tsconfig.json`, and walked for real in the debug desktop app (below). No test was written or
run.

### What Claude and `takes` can do now

- **`generate`, `refs_add`, `retry_failed`, `cancel` and `pull`** (and `takes submit`, `takes ref add`, `takes
  retry`, `takes cancel`, `takes pull`) ask the app that runs on this computer, through its local door, and the app
  sends what is asked as its own: with its own sign-in and its device. So this laptop makes it, the file lands in the
  project's folder here, and the person sees it appear in the open project within a second, like an item made by
  hand. Nothing switches the person's tab or project, and nothing opens a dialog.
- **With the app closed, signed out, or signed in as someone else** they answer one plain sentence and send nothing:
  "Tavio Generator is not open on this laptop. Open it and sign in, then send this again: making happens in the app.
  Nothing was sent." (`app_closed`), "Nobody is signed in to Tavio Generator on this laptop. ..." (`app_signed_out`),
  "Tavio Generator on this laptop is signed in as <name>, and takes is signed in as <name>. ..."
  (`app_other_person`). The command line prints the same sentence as its one error line and exits 1.
- **`pull` downloads nothing.** It copies the finished files that are on this laptop into the folder asked for, or,
  with no folder, says where each file is; of a file on another laptop it says whose ("The file is on Olga Owner's
  laptop."). The files in the project's folder are only read.
- **It is recorded as the AI agent's work**, as agent work always was: History says "AI agent", Costs counts it under
  "AI agents", and what the person makes by hand in the same app stays theirs.
- The reading tools (`briefing`, `items_list`, `item_get`, `jobs_wait`, the library and the managers' tools) go to
  the team server as before and work with the app closed. `item_get` now also says where the full file is
  (`full_file`) and whether the item waits for its laptop.

### Where it is

| What | Where |
|---|---|
| The door's making calls | `crates/app-core/src/door_work.rs` (`who`, `refs`, `generate`, `retry`, `cancel`, `files`); `door.rs` hands `POST /work/<what>` to it after the secret is checked |
| A body that is read after the secret | `crates/media/src/loopback.rs`: the `POST` handler gets the body unread (`post_body`); a making call may be 32 MiB, a page to show stays at 64 KiB |
| The app's call for the agent | `crates/app-core/src/remote.rs`: `Remote::agent_call` (the app's own sign-in and device, `X-Takes-Actor: agent`) |
| A reference's facts for any caller | `crates/app-core/src/drain.rs`: `tell_ref` (what the outbox's `upload` did, now also for the door) |
| The length of a video or sound reference | the event `ref-probe-wanted` (`Event::RefProbe`), `app/src/v2/laptop/refProbes.ts` (one line in `AppRoot.tsx`), the command `ref_set_probe` as before |
| The account a call works on | `crates/app-core/src/host.rs`: `Host::account_core` |
| The server's mark | `crates/core/src/wire.rs` (`ACTOR_HEADER`, `ACTOR_AGENT`), `crates/server/src/auth.rs` (`Auth.for_agent`, `Auth::actor`, `audit_by`), `http/generations.rs` (the audit row) |
| `takes`' side of the door | `crates/cli/src/door.rs` (`AppDoor::open`, `AppDoor::call`, `DoorError`) |
| The tools and the commands | `crates/cli/src/mcp/change.rs`, `mcp/answer.rs` (`Api::door`, `Api::app_said`), `mcp/table.rs` (the words), `submit.rs` (`send_rows`), `cmd.rs` (`ref_add`, `retry`, `cancel_on`, `pull`), `files.rs` (the copies of a pull) |
| The words for people | `app/src/v2/docs/howTo.ts` ("Connect Claude"), `docs/agent/TOOLS.md` (printed again), `skills/takes/SKILL.md` |

### How each rule is kept

- **Sent by the app as its own.** The door does not pass a request on: the app core builds the call and sends it
  with the sign-in it holds and its device id (`X-Takes-Device`, as on everything it sends). The rows are then this
  person's and this device's, so the laptop's worker claims them like the rows of a press on Generate. `takes` never
  hands its own token to the app, and the app's sign-in never leaves the app.
- **Whose work it is.** The server told an agent's request from a person's by the sign-in: an agent token is
  `actor = agent`. The app sends both now, with the person's own sign-in, so a request that came in through the door
  carries `X-Takes-Actor: agent`, and `Auth::actor` answers `agent` for it. Everything downstream is unchanged: the
  generation, its batch, its ledger rows (hold, release, settle) and its audit rows say `agent`. An audit row of such
  a call says `through_app: true` where an agent token's row names the token. The mark is read from a person's own
  sign-in only (an agent token is an agent anyway), and it changes nothing but the mark.
- **No more rights than the person.** Each call is the person's own on the server, so the server's own checks hold:
  a project shared to look at only (`view_only`), a setting the managers did not allow, a spending limit, an item
  that is not theirs (404). The door has six fixed calls and no way to name another route.
- **The caller is the app's person.** `takes` reads who is signed in to the app (`who`), asks the team server who
  it is itself (`GET /v1/me`, with its own sign-in, so an ended sign-in is found), and stops with the sentence when
  the two differ. The door checks again by itself: every making call names the caller (`as`: server and person's
  id), and another person's call is 409 `app_other_person`.
- **Nothing an editor may not see.** The door passes the server's own answer on, and the server says an estimate to
  a manager only. `takes mcp` passes an estimate to nobody, as before. `files` answers paths of this laptop and the
  app's own sentences. `who` says the app's own person.
- **Live, and nothing switched.** After `generate`, `retry` and `cancel` the app core wakes its sync loop
  (`Host::kick`): the rows come down the change feed, the open gallery gets them as `gens-changed`, and the worker
  asks for them. No `ui-show` is sent: only the `ui_show` tool changes what the window shows.
- **Never twice.** A batch is found again by its name and its rows by their keys, on the server, as before. A call
  that the app has to send twice (a reset connection) sends nothing twice.
- **The originals are not touched.** A pull reads the project's file and writes a copy through `<name>.part`.

### Choices made where the brief was silent

- **A mark on the app's own request, not the agent's token through the app.** The other way to keep
  `actor = agent` was to let `takes` hand its token to the app and have the app send with it. Then a token would
  travel to another program, and the app would send as someone else than itself. The contract says the app sends
  "as the app's own", so it does, and says "for my agent" with one header. The server changes in one place.
- **Everything through the door is the agent's**, also when `takes` holds only a person's own `takes login` (which
  the server used to record as the person's): the door is for agents and their tools, and one rule is easier to
  read in History than two. What a person makes by hand in the app is the person's.
- **The audit row of such work does not name the agent token** (the app does not hold it): it says `through_app`.
- **Who the caller is, is asked of the team server by `takes`, and told to the door**, not proved to it. The door
  answers only to its secret, which only this Windows user can read; a program that can read that file can read the
  person's saved sign-ins too. The check is there so that one person's Claude never sends through another person's
  app (two people on one computer, a test window).
- **Two small calls before each making tool** (`who` at the door, then `GET /v1/me` at the server): a few
  milliseconds, and the tool stops there before anything else is asked. With the app closed the answer takes about 2 seconds (Windows takes that long
  to say that nothing listens on the old port).
- **`dry_run` still puts the reference files into the app** and tells the server their facts: the server checks a
  request against the facts of its files. It costs nothing and sends nothing.
- **A video or sound reference added by an agent** gets its length from the web view, as a dropped file does. The
  app core waits up to 7 seconds for it; a file nobody can read counts as length 0, as in the Make form.
- **`pull`** takes `to` as optional now. With a folder its answer has what it had (`saved`, `already_there`,
  `failed`, `not_ready`, `index`, `files`) and `on_this_laptop` (a count) and `no_file_here` (`[{short, why}]`);
  with no folder it has `where` (`[{id, short, key, file}]`) in place of `index` and `files`. A failed or cancelled
  item is under `no_file_here` ("It failed, so there is no file."), one still being made under `not_ready`.
  `takes pull <batch>` without `--to` prints one line per file.
- **`refs_add`** answers `in_the_app` and `added_now` where it said `on_the_server` and `uploaded_now`: nothing is
  uploaded any more.
- **`pull` knows what the app knows:** the person's own items and those of the projects shared with them. A library
  clip from a project the person never had is "not in the app on this laptop".
- **An older take whose file the server still has** is fetched into the project's folder by the app's own Download
  when a pull asks for it, and then copied like any other.
- **`takes` no longer uploads or hashes anything**: `hash_all`, `ensure_on_server`, `Client::claim` and
  `Client::put_file` are gone from `crates/cli`.

### Walked in the desktop app

The debug `takes-app.exe` (built with its pages on port 1442; the window's address was read through the DevTools
Protocol before anything else), a server of the walk's own (database `takes_door`, port 8947; dropped afterwards),
the stand-in on 8948 and 8949, two windows on their own data folders, web view profiles, `TAKES_CONFIG_DIR` and
`TAKES_KEYCHAIN_SERVICE`: the owner (Olga Owner, made with `takes-server admin create`) and an editor who joined with
an invite (Eddie Editor). Real mouse and keyboard events. `takes` was signed in the way Connect Claude does it,
with a stand-in for the `claude` program first on the window's PATH (with the stand-in put aside for a moment,
`claude_connect_line` said `claude_found` false; the press called it with `mcp remove` and then the line with the
three `-e`). Then `takes mcp` was started with exactly those three settings and spoken to in JSON-RPC, as an agent
would; every answer's text equalled its `structuredContent`. Pictures: `docs/v2/shots/door-01` to `door-10`.

| | Seen |
|---|---|
| a | `generate` with `dry_run`: 2 would be new, 2 refused with their keys (a setting the model does not have, a file that is not there), nothing sent. For real: a video from a prompt, a picture, and a video with a reference put in by `refs_add` (batch `b10`), answered in 0.4 seconds. One second later the open gallery showed all three ("3 items are being made", `door-02`), then ready (`door-03`). Their files were in the project's folder (`..._g100.mp4`, `_g101.jpg`, `_g102.mp4`); the server's media folder got only small pictures. `jobs_wait`: 3 done. `item_get`: `state: done`, `sent_by: agent`, `full_file: {where: laptop}`. Later a video with a video reference and a picture reference: `refs_add` took the video in 0.2 seconds and the server knew its length (5 s, 720 by 1280, read by the web view). While an agent-sent video was made, the only program connected to the stand-in was `takes-app` |
| b | The server's rows: `actor = agent` on every door-sent generation, its batch, its ledger rows and its audit rows (`through_app`); `human` on the one made by hand in the same app. History shows "AI agent" on the agent's rows and not on the other (`door-06`). Costs, "Person or AI agent": AI agents 75 %, 8 paid, $2.73; People 25 %, 1 paid, $0.90 (`door-07`) |
| c | A `#fail` prompt failed ("content_policy", "real_person"); `retry_failed` with `dry_run`: 1 would be new; for real, with `duration` 6: a new batch (`b11 retry ...`), in the gallery at once. Four `#slow` videos filled the laptop's places, two waited (`door-04`): `cancel` of one waiting item answered `cancelled`; of a running one, `not_cancellable` with "This video is already being made."; of the batch, `cancelled: 1, still_being_made: 4` (`door-05`). `pull` into a folder: `video-prompt.mp4`, `picture.jpg`, `video-ref.mp4` and the index; again: 3 already there, nothing copied. `pull` with no folder: where each file is, a failed and a running one under their own lists, an unknown id "not in the app on this laptop". The originals were where they had been |
| d | The app signed out: all five making tools answered "Nobody is signed in to Tavio Generator on this laptop. ..." and the number of generations on the server stayed the same; `jobs_wait` and `item_get` still answered. The app closed: "Tavio Generator is not open on this laptop. ..." after 2 seconds; `ui_show` answered `shown: false` |
| e | The editor's agent (22 tools, no manager tool): a video and a picture with a reference in the editor's own project, made by the editor's window into the editor's own folder (`door-08`). In the owner's project, shared to look at only: "You can look at this project, but not make things in it. Ask Olga Owner to let you edit it." A manager's tool called anyway: "You are not allowed to do that." `pull` of the owner's take: "The file is on Olga Owner's laptop." Nine of the editor agent's answers (briefing, models, items, one item, pull, projects, library, references, a dry run) held no cost, price, API name, account or key. The owner's `takes` pointed at the editor's app, and the other way round: "Tavio Generator on this laptop is signed in as Eddie Editor, and takes is signed in as Olga Owner. ..." The door spoken to without `takes`: a wrong secret 401; another person as the caller, or none, 409; the editor in the view-only project, the server's own refusal |
| f | The command line with the same settings: `takes submit --dry-run` and `takes submit` of a manifest with a file relative to it (`b16 n=4 ... ok=3 rejected=1`, the refused row in the `.rejected.tsv`), `takes ref add`, `takes wait`, `takes retry --failed` (dry and real), `takes cancel` ("This video is already over."), `takes pull --to` (2 files; again: 2 already there) and `takes pull` with no folder (one line per file). With the app signed out, and closed: each of the five printed the one sentence as `error: ...` and ended with 1; `takes status` and `takes ls` answered |

Also seen: the agent made a project (`project_create`) and a picture in it while the person's window showed another
project: the file landed in the new project's folder, and the window stayed where it was, one tab, the same gallery
(`door-10` shows the new project in the list afterwards). The Docs page "Connect Claude" has the new sentences
(`door-09`). After Disconnect every tool said "Nobody is signed in to takes on this computer." At the end both
people were signed out in the app, `takes` was signed out (both agent tokens revoked on the server), and no Windows
credential entry of the walk was left.

### Old tests

None was run. `cargo check -p takes-cli --tests` still compiles every test target of `takes-cli`; of `takes-server`,
`overview` does not compile, as before this change. Tests that will fail until they are brought up to date: every
test of `takes submit`, `takes ref add`, `takes retry`, `takes cancel` and `takes pull`, and of the tools `generate`,
`refs_add`, `retry_failed`, `cancel` and `pull`, that runs `takes` against a test server without an app (they need a
door now); any that pins the words of these tools, `pull` needing `to`, the fields `on_the_server` and
`uploaded_now`, or the number of how-tos of `help` (9 now).

### What is left

- **Closed** ("Small fixes after the walk": it asks the open app where each file is, through the door's `files`
  call, and cuts its frames from the files on this laptop): **`takes sheet`** reads the server's playable copies,
  and a take made on a laptop has none: it finds nothing to draw. It could read the files through the door's `files`
  call.
- **`retry_failed` of a batch that another laptop sent:** the new rows are this laptop's, and a reference file that
  is only on the other laptop is then missing here. The item fails; nothing says so before it is sent.
- **A forced update** (`updates::force`) waits for the app's running commands, not for a call that is in the door.
- **Closed** ("Small fixes after the walk"): **"In Drive"** is not said by `pull` (each person's own Google Drive is
  another branch). Still so after the join: see "Still open" under "The laptop design walked together".
- **Closed** ("Small fixes after the walk": it ends with "full file: on the laptop that made it ..., and in Google
  Drive: <link>  the server keeps: its small picture"): **`takes show`** still ends with "files on the server: ..."
  (words from before; `item_get` says where the full file is).
- The stand-in's `calls.txt` showed the line of each window; the real `claude` program was never run.
- Not tried: a real provider; more than 200 rows in one `takes submit` (the parts go to the door one after the
  other); a reference of 200 MB (the app reads it into memory, as for a dropped file); the door while the app
  updates; `TAKES_TOKEN` in the environment in place of a saved sign-in.

## Each person's own Google Drive as built

**Replaced on 2026-11-24 by "One company Google Drive as built" (below): each person's own Drive was a misreading of
the owner. Nobody but the owner signs in to Google for Drive now, and what this part says of Settings, the keychain
entry and the routes no longer holds. It stays here as the record of what was built first.**

Built on branch `v2-drive` (2026-11-23, from `v2` at bc61a51), for phase 2 of `docs/v2/LAPTOP.md`. The owner's
words: "the Google drive will also be handled individually by the users not by the server", and of the button: "An
editor can also press 'Send to Drive' without being asked. Yes i really like this one please use this one." There is
no "ask for the media" flow. Checked with `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json`; the
screens in a browser on sample data (page server on port 1441); and walked for real in the debug desktop app (its
window was checked through the DevTools Protocol to show `http://localhost:1441/`) against a server of its own
(database `takes_drive`, port 8937; dropped afterwards), the stand-in provider on 8938 and 8939, and a stand-in for
Google and Google Drive on 8940, with two windows on their own data folders. **The real Google was never called and
nobody's real browser was opened.** No test was written or run. The pictures are `docs/v2/shots/drive-01` to
`drive-16`.

### What a person can do

1. **Connect their own Google Drive** (Settings, the part "Google Drive", `drive-01`, `drive-02`). "Connect Google
   Drive" opens the person's own browser at Google; the app says "Finish in your browser" with a Cancel button; when
   Google is done the tab says "Google Drive is connected" and names the account, and Settings says "Connected to the
   Google Drive of <address>" with a Disconnect button. The laptop stays connected over a restart. Disconnect forgets
   the sign-in on this laptop and touches nothing in the Drive (`drive-15`). On a team whose server has no Google
   client the part says one line: "Google Drive is not set up for this team yet." (`drive-16`).
2. **Send to Drive** (a button at the top of a project that has full files of this person on this laptop). A press
   first says how many files and how big, "4 files, 5.9 MB" (`drive-03`), how many Drive already has, and names any
   file that was moved or deleted (`drive-07`). "Send 4 files" starts it: one line, "Sending 2 of 4 · 33%", in the
   window and at the top of the project, with Stop beside it (`drive-04`). The files go into the folder `Tavio
   Generator/<project name>` in the person's own Drive, under the names they have on the laptop. When it is done the
   window says how many files are in the Drive and names the skipped ones (`drive-10`).
3. **The folder.** The window shows the folder's link, "Copy the link", "Open the Drive folder", the switch "Anyone
   with the link can open the folder" (off to begin with; on sets that on the folder in Drive, off takes it back) and
   the line "This folder is in your own Google Drive. Other people can open it only when you share it with them in
   Drive, or when the switch above is on." (`drive-05`, `drive-11`). "Open the Drive folder" is also at the top of
   the project, for everyone in it (with several people's folders it is a short list that says whose each is), and
   under a project on Manage > Production.
4. **Where a full file is, for everyone.** The maker reads "Full file: On this laptop · In Drive" (`drive-13`).
   Another person (a teammate in a shared project, the Library) sees the take's still picture with "In Drive" and
   the button "Open in Drive" (`drive-12`); a manager's History says "On <name>'s laptop · In Drive" with the same
   button (`drive-14`). The button opens the person's own browser at the file. Download and "Use as a reference" on
   another person's take still say whose laptop the file is on; when it is in Drive their message has "Open in
   Drive" too.

### How it works

- **Connect** is the standard way for a desktop app, as the Google sign-in (`google.rs`): the app listens on
  `http://127.0.0.1:<a free port>/`, makes a `state` and a PKCE verifier, opens the browser, and takes the one
  answer whose `state` is its own. The difference: **the laptop swaps the code itself.** It asks the team server
  for the Google client (`GET /v1/drive/client`: the id, the secret and Google's addresses), builds the address
  itself (scope `https://www.googleapis.com/auth/drive.file` and nothing else, `access_type=offline`,
  `prompt=consent select_account`), swaps the code at Google with the verifier, checks that the Drive permission was
  really given (a person can untick it on Google's page), and asks Drive whose account it is (`about`).
- **Where the sign-in lives.** Google's refresh token and the Google address are one entry in the Windows keychain,
  per person and server: `drive|<server>|<person's id>`, beside the session's own entry. The access token and the
  client's secret are in the app core's memory only (a type that cannot be printed and wipes its bytes). None of
  them is in a file, the local database, a log, an error sentence or anything the web view gets. The team server
  never sees a Drive sign-in. Signing out of the app keeps the entry (the person is still connected at the next
  sign-in); Disconnect removes it. When Google says the sign-in is over (`invalid_grant`), the entry is removed and
  the send says "Google ended this laptop's Drive sign-in. Connect Google Drive again in Settings."
- **A send** is written into the local database first (`drive_sends`: one row per project; `drive_files`: one row
  per take), then one thread (`takes-drive`) works it: the folder, then file by file. So it goes on by itself after
  the app was closed and opened (`Host` starts it again at the start and at sign-in), and Stop is a mark the thread
  reads between pieces.
- **The folder** is found again by the id of last time (kept in the local database), else by its name (`Tavio
  Generator` at the top of the Drive, then the project's name inside it), else made. With `drive.file` the app sees
  only what it made itself, so a folder of the person's own with the same name is never touched.
- **A file** goes up as a resumable upload in pieces of 4 MiB. Drive's address of the upload and how many bytes
  Drive has confirmed are kept in the local database after every piece. After a restart, and after every break in
  the connection, the app asks Drive how far the upload is and goes on from there; with no connection it waits (1,
  2, 4 ... 30 seconds) and tries again for as long as the send runs. An upload Drive no longer knows (they last a
  week) starts again. Before a new upload the app looks whether the folder already holds a file of that name and
  size, and takes it as sent.
- **Not sent twice.** A take whose record on the server says "in Drive" is not a candidate; neither is one Drive has
  whole that the server has not been told yet (it is told, not sent).
- **The server is told small things:** after each file `PUT /v1/generations/{id}/drive` (Drive's id and the link),
  and the folder with `PUT /v1/projects/{id}/drive`. Both give the row a new `seq` and wake the streams, so every
  app that sees the take or the project shows it within seconds.
- **Open in Drive** hands a link to the person's browser (`TAKES_BROWSER` in a check). Only a link to Google Drive
  is opened (`https://drive.google.com/...`, `https://docs.google.com/...`; `http` on this computer for the
  stand-in), and the server takes no other link from an app in the first place.

### The server

Migration `0028_own_drive.sql` (adds, changes nothing): `outputs.own_drive_id`, `own_drive_link`, `own_drive_at` (on
the `original` output); `generations.own_drive_at` and `projects.own_drive_at` (each with a `seq` and a notify
trigger); the table `own_drive_folders (project_id, user_id, folder_id, link, anyone, updated_at)`. The old
archive's own columns and tables (`outputs.drive_id`, `archived_at`, `drive_accounts` ...) are not touched and its
code stays switched off.

Routes (`crates/server/src/http/own_drive.rs`), all for a signed-in app (an agent's token gets 403 `app_only`):

- `GET /v1/drive/client` -> `{client_id, client_secret, auth_url, token_url, api_url}`: the sign-in's own Google
  client (`TAKES_GOOGLE_SIGNIN_CLIENT_ID` and `_SECRET`; one Google client for both) and where Google is. 404
  `drive_off`, "Google Drive is not set up for this team yet.", when none is set.
- `PUT /v1/generations/{id}/drive` `{id, link}` -> `{ok: true}`: only the take's maker, only a finished take that
  has a full file (404, 409 `not_finished`, 409 `no_file`, 422 `bad_request` for an id or a link that is not
  Drive's). Audit `own_drive_file`.
- `PUT /v1/projects/{id}/drive` `{folder_id, link, anyone}` -> the project's view: any member, of their own folder.
  Audit `own_drive_folder`.

New fields (`crates/core/src/wire.rs`): `FileAt.drive` (the link; left out when the file is not in Drive; `where`
stays `laptop`, because the file is still there too), on every view of a take: the change feed, a manager's
history row, a Library clip. `ProjectView.drive`: `[{by, by_name, link, anyone}]`, one for each person who sent
files of the project; the same list on a project of `GET /v1/manage/projects`. An editor gets a link and a name
here, never a cost, a price, an API name, an account or a key.

The addresses Google is reached at are the server's settings, so an app needs none of its own:
`TAKES_GOOGLE_SIGNIN_AUTH_URL` and `_TOKEN_URL` (as for the sign-in) and `TAKES_GOOGLE_API_URL` (Drive's API and
upload address, default `https://www.googleapis.com`). They are only ever set for a check with the stand-in (`http`
is taken only with `TAKES_DEV=1`).

### The app core, the commands and the web view

- `crates/app-core/src/drive.rs`: connect, the keychain entry, the sender thread, the Drive calls (`ureq`), the
  share switch, opening a link. `host.rs` got `Host::drive_parts` (what that file needs of the open account), the
  event `Event::Drive`, and one line at the start and at sign-in that lets a running send go on. `remote.rs` got
  `drive_client`, `drive_file`, `drive_folder`. `google.rs`: five helpers became visible inside the crate.
- The local database, migration `0013_own_drive.sql` (the twelfth entry: level 12): `generations.drive_link`,
  `projects.drive` (the server's list as JSON), `drive_sends`, `drive_files`; `crates/client-db/src/own_drive.rs`.
  A row has `drive_link`, a project card `drive: [{by_name, mine, link, anyone}]`.
- Commands (`app/src-tauri/src/drive.rs`): `drive_status` -> `{set_up, connected, email}`; `drive_connect` (waits
  up to ten minutes; `drive_cancel` stops the wait); `drive_disconnect`; `drive_plan(id)` -> `{files, bytes,
  in_drive, gone: [names]}`; `drive_send(id)`, `drive_stop(id)`, `drive_progress(id)`, `drive_share(id, anyone)`
  -> `{project_id, state, total, done, bytes_total, bytes_sent, current, skipped, error, note, folder_link,
  anyone}` (`state`: `none`, `sending`, `stopped`, `done`, `failed`); `drive_open(link)`. The event
  `drive-changed` carries the same shape as it goes. `id` is the project's local id; no command takes or gives a
  path, a token or the client's secret.
- The web view: `app/src/lib/drive.ts`; `v2/pages/DrivePart.tsx` (the Settings part, a component of its own, one
  line in `SettingsPage.tsx`); `v2/project/SendToDrive.tsx` (the buttons of the project's header and the window);
  the lines that say where a file is in `Viewer.tsx`, `media.ts` (`fileWhere`), `HistoryPage.tsx`,
  `LibraryPage.tsx`, `ProductionPage.tsx`, `lib/oversight.ts`, `lib/library.ts`; the toasts of Download and "Use as
  a reference" (`lib/videoActions.ts`, `project/actions.ts`, `LibraryPage.tsx`). The how-to "Send a project to
  Google Drive" is in `v2/docs/howTo.ts`.
- Sample data for a plain browser: `app/src/lib/devDrive.ts` (a send that counts up by itself; `?nodrive` a team
  without it, `?drivenew` a person who has not connected yet), and "In Drive" on some sample takes, history rows,
  library clips and projects.

### What the owner does in Google's console

Written from Google's own pages; not done here, and the console's words move now and then. It builds on the steps
of "Google sign-in as built": the same project and the same Desktop client.

1. Open `https://console.cloud.google.com` and pick the project whose sign-in screen is named Tavio Generator.
2. **Use the same client as for the Google sign-in.** If it is there already (Google Auth Platform > Clients, type
   "Desktop app", named `Tavio Generator sign-in`) there is nothing to make. If not, make it as steps 2 to 6 of
   "Google sign-in as built" say, and put its two values on the server (`TAKES_GOOGLE_SIGNIN_CLIENT_ID` and
   `TAKES_GOOGLE_SIGNIN_CLIENT_SECRET`), then restart the server. Nothing new goes on the server for Drive.
3. **Switch the Google Drive API on.** In the menu: APIs & Services > Library. Search for "Google Drive API", open
   it and press Enable. (Without this, every send fails with Google's "Drive API has not been used in project".)
4. **Add the Drive permission.** Google Auth Platform > Data access > Add or remove scopes. Tick
   `.../auth/drive.file` ("See, edit, create, and delete only the specific Google Drive files you use with this
   app") and press Update, then Save. It is one of Google's "non-sensitive" permissions: it needs no review by
   Google. Add no other Drive permission: the app asks for this one only.
5. **Audience: Testing or published.**
   - **Testing** (as it is now): only the Google addresses listed under Test users (at most 100) can connect a
     Drive; anyone else sees Google's "Access blocked". And by Google's rules for an app in Testing a connection
     runs out after 7 days: the person then presses Connect Google Drive again. Good for the first tries.
   - **In production** (the Publish app button): any Google account can connect its own Drive, and a connection
     no longer runs out. It lets nobody new into Tavio Generator. Publishing wants the home page and the privacy
     policy on the Branding page (the server has both: `/` and `/privacy`).
   - **Internal**, if every address of the team is in one Google Workspace: only that Workspace's people, no test
     list and no publishing.
6. Try it: in the app, Settings > Google Drive > Connect Google Drive, with a Google account that is on the test
   list. Then open a project with a finished take and press Send to Drive. The folder `Tavio Generator` appears at
   the top of that account's Drive.

The privacy page (`GET /privacy`) says what happens now (each person's own Drive, `drive.file`, the sign-in kept on
the person's laptop): it was rewritten on 2026-11-24 ("Small fixes after the walk"). It described the old team
archive until then.

### Trying it without Google

    node tools/dev/fake-google.mjs --port 8940 --drive <a folder>

and start the server with `TAKES_DEV=1`, the sign-in's two client settings and three addresses (see "Google
sign-in as built", "Trying it without Google") and `TAKES_GOOGLE_API_URL=http://127.0.0.1:8940`. The stand-in now
also plays Google Drive: the token swap and its renewal, `about`, the folder search and creation, the upload in
pieces with "how far is it", the permission call, and a small page for each file's and folder's link. With
`--drive` every file is kept as `<folder>/<Google address>/Tavio Generator/<project>/<file name>`. For checks:
`/drive/state` (everything in every Drive), `/drive/slow?ms=N`, `/drive/break?pieces=N`, `/drive/expire`,
`/drive/revoke?email=..`, `/drive/full?on=1`. `tools/dev/try.mjs` does not start it yet: the owner's test app says
"Google Drive is not set up for this team yet."

### Choices made where the brief was silent

- **The file's record keeps `where: "laptop"` and gains `drive`** (the link), in place of `where: "drive"`: the file
  is in both places, and the maker's app still needs the device to know "it is on this laptop".
- **A send goes on by itself after a restart.** The person pressed the button for it; Stop ends it. What was
  stopped is kept, and the next press goes on from there.
- **One send at a time per laptop**, a project after the other; one file at a time.
- **Only a take's main file is sent**, not a second result video or a last frame beside it.
- **Send to Drive sends the person's own takes.** In a shared project each person sends theirs into their own
  Drive, so a project can have several folders; the header's button then lists whose each is.
- **The folder is remembered by its id**, so a renamed project keeps its folder (under the old name). A person who
  connects another Google account gets a new folder there; what was sent to the first account stays "in Drive" and
  is not sent again.
- **"Anyone with the link" can be switched off again** (the permission is taken back; nothing is deleted).
- **Disconnect does not end the grant at Google.** It forgets the sign-in on this laptop only, so the person's
  other laptop stays connected. A person ends the app's access for good on Google's own page
  (`myaccount.google.com/permissions`).
- **Sign-out keeps the Drive sign-in** in the keychain (per person), Disconnect removes it.
- **The app asks the server for the Google client each time it needs it** (connect, the start of a send, the
  switch) and keeps it in memory only for that.
- **For another person the take reads "In Drive"**, not whose laptop it is also on (History, a manager's page, says
  both).
- **The old line "Drive: Not in Drive yet"** (the team archive's) is gone from the viewer; a take that is in the old
  archive says "Team archive".
- **Sample rows in a plain browser** now say "On this laptop" for the person's own finished takes.
- For the walk, the owner's key, the editor's invite and the share of the project were made with calls to the
  walk's own server, not through the pages (those pages were walked before); everything of Drive went through the
  windows with real mouse and keyboard events.

### Walked in the desktop app

| | Seen |
|---|---|
| Connect | Settings > Connect Google Drive: the browser stand-in was handed Google's address with `scope=.../auth/drive.file`, a PKCE challenge and the app's loopback address; the tab said "Google Drive is connected ... the Drive of omar.owner@gmail.test"; Settings said the same (`drive-01`, `drive-02`). The keychain had the entry `drive|http://127.0.0.1:8937|<id>` |
| Three videos and a picture | made by the app on the stand-in provider; four files in the project's folder, 5,926,214 bytes |
| Send to Drive | the window said "4 files, 5.9 MB" (`drive-03`); "Sending 2 of 4 · 33%" in the window and in the header, with Stop (`drive-04`); then "4 files are in your Drive" and the folder's part (`drive-05`). The stand-in's folder held `omar.owner@gmail.test/Tavio Generator/Drive walk/2026-11-23_2328_g100.mp4` and the three others under their laptop names; two were compared byte for byte. The server had each take's Drive id and link and the folder's link |
| Pressed again | "Every full file of yours in this project is in your Drive. There is nothing to send.", no Send button; the stand-in started no upload (`drive-06`) |
| More takes | three more videos; one was replaced by a 25 MB file, one moved out of the folder. The window: "2 files, 28 MB", "4 files of this project are already in your Drive and are not sent again", and the moved file named (`drive-07`). Only the two went |
| Closed in the middle | the app's process was stopped while the 25 MB file was at 8,388,608 of 26,214,400 bytes (`drive-08`). Opened again: without a press the header said "Sending 1 of 2 · 89%" (`drive-09`), and it finished. The stand-in's log has one start of that upload, and its file is byte for byte the laptop's |
| A moved file | skipped, and named before the send and after it (`drive-10`). Moved back later, it was the "1 file" of the next send |
| A break in the connection | the stand-in cut two pieces in the middle on purpose: the file arrived whole in one upload |
| The editor | in the project the owner shared: "Open the Drive folder" at the top; an owner's take that is in Drive: its still picture, "In Drive", "Open in Drive", and the press handed the editor's browser stand-in the file's link (`drive-12`). A take that was not sent: "On Omar Owner's laptop" |
| The owner | the viewer: "Full file: On this laptop · In Drive" (`drive-13`); Manage > History: "On your laptop · In Drive", and "Open in Drive" handed the browser stand-in the link (`drive-14`) |
| Anyone with the link | the switch on: the folder in the stand-in said so, and the server's record (`drive-11`) |
| Disconnect | Settings said "No Google Drive is connected on this laptop."; the keychain entry was gone; nothing was called at the stand-in (`drive-15`). Connected again afterwards: the same folder was found, no second one was made |
| The sign-in is nowhere else | the stand-in's refresh tokens, its access tokens' prefix and the client's secret were looked for (as text and as UTF-16) in every file of both data folders (the local databases, `settings.json`, the web view profiles), the server's folder and the logs: 1,880 files, 275 MB, none found |
| No Google client | the server started without it: `GET /v1/drive/client` 404 `drive_off`; Settings: "Google Drive is not set up for this team yet." (`drive-16`); the project had no Send to Drive button |
| At the end | both people signed out in the app, the windows closed, every program of the walk stopped by its process number, the database dropped; no keychain entry of the walk's server was left. Seven uploads were started in all, for seven files; two folders were made in all |

### What is left

- **Nothing was tried with the real Google**: the console steps, Google's consent page, real tokens, the real Drive
  (its limits, its errors, a 1 GB video, a folder the person deleted or moved in Drive). The line that opens the
  real browser never ran here. The first real connect is the owner's.
- **A file the person deleted in Drive** still reads "In Drive" in the app, with a link that no longer works; it is
  not sent again by itself. Nothing checks Drive later.
- **A long time without a connection** was not walked (only pieces cut in the middle): the code waits and tries
  again, and says "Waiting for the connection. It goes on by itself."; that line was not seen in the app. (Seen
  since, with the team server away for a moment and Google there: "Small fixes after the walk".)
- **Google ending a sign-in** (`invalid_grant`) and a full Drive were not walked; the stand-in can play each of
  them. Stop pressed in the middle was not walked here either; it was since ("The laptop design walked together").
- **Closed** ("The laptop design walked together": both were walked in the desktop app, and Production's cards were
  set right): The Library and Production were looked at on sample data only; in the desktop app the walk covered
  Settings, the project, the viewer and History.
- **Closed** ("Small fixes after the walk": a tile whose full file is not on this laptop has a small mark, a cloud
  when it is in its maker's Drive): No tile mark for "In Drive" (the viewer says it). Still so: no "Send to Drive"
  for Claude's tools, none by itself after a take is made, and no fetching of another person's file from Drive
  inside the app (they open it in the browser); these were set aside on purpose.
- `tools/dev/try.mjs` does not start the Google stand-in, so the owner's test app has no Drive to connect.
- **Closed** ("Small fixes after the walk"): The privacy page still speaks of the old archive (see the console
  steps).
- **Old tests.** None was run. `FileAt` and `ProjectView` have a new field each, `Row` and `ProjectCard` too, and
  `Event` a new kind: the test helpers that build these by hand (already not compiling, see above) need them. Tests
  that will fail when brought up to date: the local database's level (12 now), the server's lists of routes, tables
  and columns, and anything that compares the whole JSON of a take's `file` or of a project.

## The laptop design walked together

Done on 2026-11-24 on branch `v2-walk5` (from `v2` at c51e20d). Six pieces had been built on six branches and joined
by hand: the frame (the closed menu, the darker look, tabs), the Make form (Video and Picture, ways as buttons, the @
list, the prompt box), making on the laptop (the server side and the app side), Claude and `takes` making through the
open app, and each person's own Google Drive. Each had been walked on its own branch only. This is the first time
they were used together in the desktop app.

The way of the walks before: the debug `takes-app.exe`, built with its pages on a page server of the walk's own
(port 1443; each window's address was read first through the DevTools Protocol: `http://localhost:1443/`), against a
`takes-server` of the walk's own (database `takes_walk5`, port 8957; dropped afterwards), the stand-in provider (8958,
8959), the stand-in for Google and Google Drive (`tools/dev/fake-google.mjs`, 8960), a program in the browser's place
(`TAKES_BROWSER`), a releases folder of the walk's own that offers version 0.2.0 and holds no file to install, and a
stand-in for the `claude` program (a `claude.cmd` that only writes its arguments into a file). Two windows: the owner
(Olivia Owner, made with `takes-server admin create`) and an editor who joined with an invite (Eddie Editor), each with
its own data folder, web view profile, downloads folder, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`, a short
`PATH` and a scratch user folder. The windows were driven with real mouse and keyboard events; the app core's
commands were called directly only to read (where a point says so). The real Google, a real provider, the real
`claude` program and anyone's browser were never used. No test was written or run; `cargo check --workspace` and
`npx tsc --noEmit -p tsconfig.json` pass. The pictures are `docs/v2/shots/all-01` to `all-17`, of the web view only,
at 1600 by 900. The videos in them are the stand-in's coloured stripes, and a Drive link in them is the stand-in's
own address. The times are from the press in one window to the change in the other, nothing restarted or reloaded in
between.

### What works

1. **The frame.** The owner signs in: the left menu is closed with its button at the top, the tab row is above the
   page. The stand-in key is added under Manage > Keys. Two projects are made and opened in two tabs (`all-01`).
   Nothing makes the window scroll, also with the update line and the agent's line both showing above the tabs
   (`all-16`: the page keeps its Generate button at the bottom). The editor's window has the same frame and tabs and
   no Manage group (`all-14`); a second tab was opened there, and a tab closed with Ctrl+W.
2. **The Make form with making on the laptop.** In tab one, on the Video side: a video from a prompt, one from a
   start and an end frame, one edit of a video (each file pasted on the page), then two pictures and a video
   attached, @ typed, and the three picked from the list with its small pictures: with Enter, by typing "bot", and
   with the arrow keys (`all-02`). In tab two, on the Picture side: a picture, and a picture from a reference ("Image
   1" in the list). The video with its references and the first picture were sent one after the other, so both were
   made at once: both tabs' marks turned, each gallery showed only its own (`all-03`). Each file landed in its
   project's folder (`...\Tavio Generator\Dog joints ad\2026-11-23_2352_g100.mp4` and so on; the two pictures as
   `.jpg` in `Summer pictures`). The server's media folder got only small pictures: eight files, 224 KB, the largest
   58 KB, for 23 generations. An own video plays under the pointer and in the viewer from `own/<id>.mp4`, and the
   viewer says "Show in folder" (`all-04`). Half-written prompts: one was left on each side of each tab, then every
   tab and every side was opened again: all four were as left, each with its own attached files. A new tab starts
   with both sides empty.
3. **Two people.** The owner invites the editor under People; the editor pastes the link, is greeted by name, sets a
   password and is in. Share, "Can edit": on the editor's "Shared with me" tab 0.5 seconds after the press. The editor
   sees the owner's takes as still pictures, nothing plays under the pointer, and the viewer says "On Olivia Owner's
   laptop" (`all-05`). The editor makes a video there: in the owner's open gallery 0.5 seconds after the editor's
   press, its file in the editor's own folder, and the owner reads "On Eddie Editor's laptop". The owner saves a take
   to the Library: it is in the editor's open Library by itself, and the editor finds it by two words of its name in
   any order and by the maker's name ("giraffe": 0 matches). Later the editor saves a take of their own, and the owner
   sees it as a still picture with "In Drive" and "Open in Drive". The owner removes a take (the question first),
   finds it under Filter > "Removed by me" marked "Removed", and "Put back in my gallery" brings it back (`all-07`).
4. **Drive.** Both people connect their own Google Drive in Settings (the browser stand-in is handed Google's address
   with the scope `drive.file`; `all-08`). The owner presses Send to Drive in project one: "4 files, 7.9 MB", then
   "4 files are in your Drive". Pressed again: "There is nothing to send", no Send button, and the stand-in started
   no upload. Later, with four more takes: "4 files, 7.9 MB" and "4 files of this project are already in your Drive
   and are not sent again" (`all-09`); "Sending 2 of 4 · 25%" in the window and at the top of the project, with Stop
   (`all-10`). **Stop** pressed at "3 of 4": "The last send was stopped. This one goes on from where it stopped.",
   and the next press sent the one file Drive did not have yet. The editor reads "In Drive" and "Open in Drive" on
   the owner's takes in the shared project and in the Library (`all-06`); the press hands the editor's browser
   stand-in the file's link. Download and "Use as a reference" there say "The file is on Olivia Owner's laptop."
   with "Open in Drive". The editor sends their own take too; the owner's "Open the Drive folder" is then a list of
   two, "Your folder in Google Drive" and "Eddie Editor's folder in Google Drive". The owner's History says "On your
   laptop · In Drive" with "Open in Drive" (`all-13`), and Production has "In Drive, Open the Drive folder" under
   the project (`all-17`). In all, 15 uploads were started for 15 files; nothing went twice.
5. **Claude through the app.** Before any press, the folders the app looks in for `claude` were listed in order: the
   only hit was the stand-in, `claude_connect_line` said `claude_found` true, and false while the stand-in was put
   aside for a moment. One press on Connect Claude: "Claude Code is connected and signed in as you.", and the
   stand-in was called with `mcp remove --scope user tavio-generator` and then with the page's own line (the three
   `-e`). Then `takes mcp`, started with exactly those three settings: 35 tools. `generate` of a video into project
   two, while the window showed project one in another tab: answered in 0.07 seconds; the window stayed where it
   was, the mark on project two's tab turned within a second (`all-11`), and when that tab was opened the video was
   in its gallery and its file in project two's folder. History marks it "AI agent". `ui_show` with page `history`
   and a project: History opened in the open tab with the filter set and "Shown by your agent" (`all-12`). `pull`
   with no folder says where the file is; with a folder it copies `waves.mp4` and the list, and a second pull copies
   nothing. Of the editor's take it says "The file is on Eddie Editor's laptop." With the app closed: `generate` and
   `pull` answer "Tavio Generator is not open on this laptop. Open it and sign in, then send this again: making
   happens in the app. Nothing was sent." after 2 seconds, nothing new is on the server, `ui_show` answers `shown:
   false` with its reason, and `item_get` still answers. Disconnect: the stand-in was called with `mcp remove`, the
   settings folder of `takes` was empty, the agent's token is revoked on the server.
6. **A manager's change, live.** The editor's Make form was open on Seedance 2.5 at 720p. The owner took the tick of
   720p away under Models and APIs: the editor's form stood at 480p 0.2 seconds later, with "Your managers changed
   what can be picked here." under the model (`all-14`); the control is locked and says "Your managers allow only
   this one." under the pointer. With both picture models switched off, the editor's Picture side went off with "No
   picture model is switched on yet. A manager can switch one on."; switched on again, it was back.
7. **Close and open.** Twice. First the owner's window was closed like a click on its X while a `#slow` video was
   at 38 % and a send said "Sending 1 of 3". Opened again: still signed in, both tabs there, the open one with its
   half-written prompt, and without a press "Sending 2 of 3" in the project's header; the video was fetched and
   finished. Then harder: with a video of two and a half minutes, the app's process was stopped at once. Opened
   again while the video was still being made: after 1.5 seconds the tab's mark turned, the tile said "1 % Being
   made" and went on to ready, and the header said "Sending 2 of 3 · 33%" (`all-15`). Both times the server's
   record says: sent once (`generation_submitted` once, attempt 0), the key handed out twice, one hold and one
   settlement; and the file that was going up at the stop is in Drive once, byte for byte the laptop's.
8. **What only shows together.**
   - Every command a page calls is registered in the app (90 names), and every event a page listens for is sent by
     the app core.
   - **Nothing an editor should not see was found.** The editor's pages (Projects, the shared project with every
     tile's viewer and menu and its People list, Library with its viewer, Needs you, Settings, all twelve pages of
     Docs) show no cost, price, API name or key; Claude's tools use such words in general sentences only (see "The
     second wave walked together"). What the editor's web view is handed (project cards, rows, library clips,
     models) holds none of them; the managers' commands answer "Only managers can do this."; the editor's local
     database and settings file hold no API name, no address of the provider and no cost.
   - **The key and the sign-ins are in no file.** After the windows were closed, the key's text, both Drive refresh
     tokens, an access token's prefix, the Google client's secret, both passwords and the server's master key were
     looked for, as text and as UTF-16, in every file of both data folders (the local databases, the settings, the
     web view profiles), both scratch user folders, the server's folder and the logs: 2,235 files, 314 MB, none
     found. The settings file of `takes` keeps the agent token's id and short id, never the token.
   - Failures read as sentences on the tile, in the viewer and in History: `#fail`, `#refuse`, `#error`, `#garbage`,
     `#inside` and `#late-busy` were sent through the agent's `generate` (one sentence was a code word: see below).
   - The owner's pages: no code-like word, no table header cut or on two lines, no page that makes the window
     scroll at 1600 by 900.
   - Sign-out, then "Continue with Google" as the owner: the tabs were back, the Drive still connected, Claude still
     signed in.

### What was broken and is fixed

- **"Shown by your agent" on every project page** (605b8af). After an agent showed one project page, every project
  page said "Shown by your agent. Your AI agent opened this page for you.": in every tab, and also on a project the
  person opened by hand, until the line was closed. The line asked only what kind of page was open, which was enough
  before there were tabs. A showing now remembers the tab it was opened in: the line shows in that tab, on that
  page, and for a project page on that project. (`app/src/v2/shown.ts`, `Frame.tsx`.)
- **Where another person's file is was below the window's edge** (c4dbd2b). In a project, the viewer of another
  person's take had its note ("On Olivia Owner's laptop", or "In Drive" with "Open in Drive") under the still
  picture. On its own branch the note of an upright video just fitted into the window (`laptop-06`); since the tab
  row took its place at the top, it was cut off at 1600 by 900, and an editor saw a picture with no word about why
  it does not play. The note is the first thing in the viewer now (`all-05`), as in the Library's viewer. Seen
  again in a short second run of the same kind (the same ports, a new database, dropped again), also with "In
  Drive".
- **Production's cards ended at two heights** (cd1e4d5). A project that was sent to Drive has "In Drive, Open the
  Drive folder" under its card, and the grid stretched every other card of the row to the card plus that line.
  Production had been looked at on sample data only.
- **History showed "busy" and "unknown"** (240d621) under "Failed": the server's reason words for a take the API
  stayed too busy to make, and for one whose sending could not be told. Both have a sentence now ("The API was too
  busy to make it"). What the API itself said stays in the row's panel.
- **After a second send the window said "2 files are in your Drive"** (7dda426) above "Every full file of yours in
  this project is in your Drive", with eight files there: it counted what the last send took. It now says the
  project's count.
- **History said "start frame"** (c5f6890) for a take made from a start and an end frame, the Make form's "Start and
  end frame". It says "start and end frame" and "From a start and an end frame" when the take had both.
- **"Set by Olivia Owner on today, 00:16."** (24d8db0) in Settings > Updates reads "Set by Olivia Owner today,
  00:16."

### Still open

- **Closed** ("Small fixes after the walk": `item_get` says `in_drive` and gives `drive_link`, and `pull`'s sentence
  goes on with "It is also in Eddie Editor's Google Drive: <link>"): **An agent is not told that a file is in
  Drive.** `item_get`'s `full_file` says `laptop`, and `pull` says only "The file is on Eddie Editor's laptop." of a
  file that is also in that person's Drive.
- **Closed** ("Small fixes after the walk": a result is `<name>.part` until it could be read, and one that cannot be
  read is taken away): **A result that cannot be read stays in the project's folder.** `#garbage` left an 18-byte
  `..._g10c.mp4` beside the good files, though the take failed. Nothing sends it to Drive (only finished takes are
  sent).
- **Closed** ("Small fixes after the walk": the Library's message has the button too): "Use as a reference" on
  another person's clip in the Library says "The file is on Eddie Editor's laptop." with no "Open in Drive" in the
  message (the note above it has the button). In a project both messages have it.
- **Closed** ("Small fixes after the walk": a file that is whole in Drive is told to the server also after Stop,
  and is never counted as one to send): After Stop, the button says "Send 2 files again" and the window "2 files",
  when one of the two is whole in Drive already and is only told to the server: one upload was started.
- **Closed** ("Small fixes after the walk": the line says "Sending file 2 of 3 · 36 KB of 5.9 MB"): The line of a
  send counts bytes, so with a small picture first it reads "Sending 2 of 3 · 1%".
- `ui_show`, and a click in the left menu, change the page of the tab that is open: a project's tab becomes History
  or Settings, and the project is one click back (the back arrow, or its card). The tabs are still not known to an
  agent.
- The door's file `agent-door.json` stays in the data folder after the app is closed (its port is closed then).
- **Closed** ("Needs you as built"): "Needs you" still says "This page is being built". (It lists what waits for
  the person's click now, and the bell counts it.)
- Not walked: the real Google, the real `claude`, a real provider; the Add buttons' file dialog and files dropped
  from Explorer (files were pasted); Connect Claude in the editor's window; a signed update and its restart;
  Google ending a Drive sign-in, a full Drive; a second manager; a laptop that is offline for long.
- No old test was run.

### For whoever walks next

- The invite's message holds two links, the download and then the invite: the second one is pasted on the join
  screen.
- The app's own sign-in and its Drive sign-in are in the Windows keychain under "Tavio Generator", named by the
  server and the person; `TAKES_KEYCHAIN_SERVICE` names only the sign-in of `takes`. The walk had five entries (two
  sessions, two Drive sign-ins, the agent's token); Disconnect (Drive, twice, and Claude) and Sign out in both
  windows took all five away, and none had to be removed by hand.
- A window with a short `PATH` (the stand-in's folder and Windows' own) and a scratch `USERPROFILE`, `LOCALAPPDATA`
  and `APPDATA` starts and works; with the stand-in put aside nothing named `claude` can be found from it.
- Under the page server only: after a changed file that is not a page (`shown.ts`) was swapped in, the old page code
  still heard the agent's `ui_show` and the new one did not. Reloading the page set it right.
- The stand-in's `#slow` takes ten times `--job-ms`; the Drive stand-in's `/drive/slow?ms=N` makes each piece take
  that long, which is what gives a send a progress to look at.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1443 until it is built again.

## Small fixes after the walk

Done on 2026-11-24 on branch `v2-small` (from `v2` at d7dcd45), one commit for each fix: nine small things the walk
above left open, or that the owner saw in its pictures. Checked with `cargo check --workspace` and `npx tsc --noEmit
-p tsconfig.json`, and each one seen once for real: in the debug `takes-app.exe` (its pages on port 1442; both
windows read `http://localhost:1442/` through the DevTools Protocol, 1600 by 900) and in the built `takes`, against a
server of the check's own (database `takes_small`, port 8977; dropped afterwards), the stand-in provider (8978,
8979), the stand-in for Google and Drive (8980) and a program in the browser's place. Two people, the owner (Olivia
Owner) and an editor (Eddie Editor), each window with its own data folder, web view profile, scratch user folder,
`TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`. The windows were driven with real mouse and key events; the key,
the invite, the share and the two saves to the Library were calls to the check's own server, and the takes were
sent with `takes submit` through the open apps. The real Google, a real provider, the real `claude` and anyone's
browser were never used. No test was written or run. Pictures: `docs/v2/shots/small-01` to `small-03`.

| | What changed | Where | Seen |
|---|---|---|---|
| A | **An agent is told where the full file is, Drive included.** `item_get`'s `full_file` has `in_drive` (true or false) and, when true, `drive_link`. `pull` says of a file that is not here and is in its maker's Drive: "The file is on Eddie Editor's laptop. It is also in Eddie Editor's Google Drive: <link>" ("your Google Drive" for the person's own file on another laptop, or one that was moved). `takes show` ends with where the files are in place of "files on the server". The tool reference is printed again; `docs/v2/MCP.md` says the same | `crates/app-core/src/door_work.rs` (`with_drive`), `crates/cli/src/mcp/read.rs` (`full_file`), `cmd.rs` (`files_line`), `mcp/table.rs`, `docs/agent/TOOLS.md` | Seen: `item_get` of the owner's take in Drive; `pull` of the editor's take before and after the editor sent it; the owner's own moved file; `takes show` of a finished and of a failed take |
| B | **`takes sheet` draws from the files on this laptop.** It asks the open app where each finished file of the batch is (the door's `files` call, as `pull` does) and cuts three frames of each video from its own file; a picture is on the sheet once. An item whose file is not on this laptop is left out, and one line says how many. With the app closed or signed out it says so in one sentence, like `pull`. It still needs ffmpeg | `crates/cli/src/sheet.rs`, `cmd.rs` (`sheet`); `Client::download` is gone | Seen: a sheet of three videos, a sheet of two videos and a picture, one file moved aside ("1 not on the sheets: ..."), the app signed out and closed |
| C | **A result that cannot be read does not stay in the project's folder.** A fetched result is `<date>_<time>_<short id>.<type>.part` in the project's folder (the app's own temporary file; the row is not marked downloaded, so nothing shows or plays it). When its small picture could be drawn it gets its real name, with what was kept beside it. When it cannot be read, the `.part` file is taken away and the take fails as before. The row names the `.part` file meanwhile, so an app that was closed goes on with it | `crates/app-core/src/work.rs` (`keep_files`, `process`, `accept_parts`, `discard_parts`), `scheme.rs`, `crates/client-db/src/requests.rs` (`set_unchecked`, `clear_downloaded`), `laptop.rs`; `docs/v2/LAPTOP.md`, "As built: app", point 7 | Seen: every good take got its real name; `#garbage` as a video (its `.part` was there while it was checked, then gone) and as a picture (nothing landed); the app's process stopped while a result was a `.part`, and the window closed while a `#slow` video was at 13 %: both finished after the next start, under their real names |
| D | **Send to Drive counts what still has to be sent, and its line reads true.** Once Drive has a whole file, the team server is told also when Stop was pressed meanwhile; a file Drive has whole is never counted as one to send; and the open window reads the count again when a file arrives. The line says "Sending file 2 of 4 · 36 KB of 5.9 MB". When a whole file could not be told (the team server away), the window says "1 file is in your Drive, but the last send ended before your team was told. Press Finish: nothing is sent again." | `crates/app-core/src/drive.rs` (`try_send`, `drive_plan`: `to_tell`), `crates/client-db/src/own_drive.rs` (`DriveTake.whole`), `app/src/lib/drive.ts` (`sendLine`), `app/src/v2/project/SendToDrive.tsx` | Seen: a small picture first ("file 2 of 4 · 36 KB of 5.9 MB", in the window and at the top of the project); Stop while the second of three was on its way: "1 file, 2.0 MB", "Send 1 file again", "11 files of this project are already in your Drive"; the Finish case with the check's server stopped for a moment (one upload for the one file: 12 files in the stand-in's Drive before, 13 after Finish, no upload left open); a sign-out while a file was on its way: the file arrived, the send stayed as it was and went on by itself at the next sign-in ("18 files are in your Drive", none twice) |
| E | **The Library's "Use as a reference" offers Open in Drive.** Its message on another person's clip that is in Drive has the button, like Download's and like both in a project | `app/src/v2/pages/LibraryPage.tsx` (`sayElsewhere`) | Seen: the message and its button; the press handed the browser's stand-in the file's link |
| F | **Production's Drive row is inside the card, at its foot**, and the cards of one row are one height | `app/src/v2/pages/ProductionPage.tsx` | Seen, `small-01`: three cards of 358 px, one with the row; the button opens its list and the page stays, a click on the card opens History |
| G | **History shows the whole API line, and money reads "$0.45".** The "Model and API" column is 176 wide and its second line may take two lines. Money is written without tabular numbers (in this font they put a gap on each side of the point): History's Cost and, for the same gap, Costs, Keys and People | `app/src/v2/pages/HistoryPage.tsx`, `CostsPage.tsx`, `KeysPage.tsx`, `PeoplePage.tsx` | Seen, `small-02`: "Revana · Stand-in main" on one line, "Revana · Second key for the editors team" on two, "$0.45"; every header 41 px high (one line), nothing scrolls sideways at 1600 by 900 with the menu closed. Costs, Keys and People looked at |
| H | **A tile says where its full file is when it is not on this laptop.** A small quiet mark in the corner of a finished tile: a cloud when its maker sent it to their Drive, a screen when it is only on that laptop; under the pointer "In Olivia Owner's Google Drive" or "On Olivia Owner's laptop". No mark on the person's own files here. The Library's tiles say the same | `crates/core/src/tile.rs` (`FLAG_ELSEWHERE`, `FLAG_IN_DRIVE`), `crates/client-db/src/tiles.rs`, `app/src/v2/project/Tile.tsx`, `Wall.tsx` (`whereOf`), `media.ts` (`tileWhere`), `project.css`, `lib/library.ts` (`clipWhere`) | Seen, `small-03`: the editor's gallery with all three kinds; the words read from each mark; two tiles changed from the screen to the cloud by themselves when the owner sent them; the Library. The tooltip itself is Windows' own and is in no picture |
| I | **The privacy page says what is so now.** Rewritten only where it was no longer true: the server keeps records and small pictures, the full files are on the laptop that made them; each person connects their own Drive on their own laptop; `drive.file`; the sign-in stays in Windows' own password store and never goes to the server, which keeps only the links; the app never deletes anything in a Drive; how to disconnect; what stays when a person leaves; what an editor sees. The home page's sentence about the archive too. Nothing was published | `crates/server/src/http/pages.rs` | Seen as the check's server gave it (`GET /privacy`, `GET /`) |

Choices made where the brief was silent:

- **`takes sheet` goes through the app, not the server's small pictures.** A sheet is three frames of each video
  (start, middle, end), and only the full file has them; the small picture is one frame. So the sheet shows what this
  laptop has, which for an agent's own batch is everything it made here.
- **A result's check is the one the app already made**: drawing its small picture (a video in the web view, a
  picture there or in the app core). Nothing new reads the file. With no window open a video waits as `.part`, as
  it waited before under its real name.
- **The team server is told of a whole file also after Stop.** Stop means "send no more"; a file Drive already has is
  in the Drive either way, and saying so is one small call. Without it every Stop left one file to "send again".
- **Finish**, for the one case that is left (the server could not be reached at that moment): the window does not
  call it a file to send.
- **The same gap in three more tables** (Costs, Keys, People) was taken out with History's.
- **The Library's tiles have the mark too**: they are the same tile, and most of what an editor sees there is
  another person's.
- **The privacy page's line on what editors see** said "only their own videos"; since sharing and the Library that
  was no longer true, so it was set right with the rest.

What is left:

- The mark's words for "another laptop of yours" and for a moved file were not seen (the two-people check has no
  second laptop of one person). The Finish case was seen with the team server away, not with a real loss of the
  network.
- `takes sheet` and the two-line API cell were seen with the stand-in's clips only; a batch of more than 12 items
  (several sheets) was not drawn.
- The History table now needs a window about 1460 wide with the menu open (it was about 1430).
- **Old tests.** None was run. No test target stopped compiling because of these fixes (`cargo check --workspace
  --tests --keep-going`: the same targets fail as before). These will fail until they are brought up to date:
  `crates/cli/tests/cli.rs` where it pins "files on the server: none yet" and where it runs `takes sheet` without an
  app; a tile test that expects no new flag on another person's finished take (64 and 128 are used now); a
  local-database test that expects a row's file only when it is marked downloaded; anything that pins "Sending 2 of
  4 · 33%" or the fields of `drive_plan` (`to_tell` is new).

## Needs you as built

Built on 2026-11-24 on branch `v2-needs` (from `v2` at d7dcd45): the last page that said "This page is being built".
The plan's line: "Needs you: everything that waits for this person's click." This is a first version, made from what
the app already knows, for the owner to look at and say what else belongs on it. No test was written or run;
`cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures are `docs/v2/shots/needs-01` to
`needs-16`, of the web view only, at 1600 by 900.

### What a person sees

A list of rows, the most urgent first. Each row is one plain sentence (and one quiet line under it) with **one main
button** that does the thing or opens the place where it is done. With nothing waiting: "Nothing needs you right now."
(`needs-01`). The bell in the left menu shows how many rows there are, only when above zero: at the end of the item
in the open menu (`needs-05`), and on the bell itself in the closed menu (`needs-04`), which is how the menu starts.

For everyone:

| What waits | The row | Its button |
|---|---|---|
| The update deadline, while this app is older than it asks for | "This app must be on version 0.2.0 or newer by Fri 27 Nov, 01:18." | **Update now**: gets the new version when it is not here yet, installs it, restarts. What it is doing, or why it stopped, is the row's second line (`needs-03`) |
| Own takes that failed in the last 7 days and are not removed, one row per project | "3 takes failed in Dog joints ad." and "The newest: The request was refused. Change the prompt or the files and try again." | **Open the project**. The quiet **Hide** puts the row away until another take fails in that project |
| Own requests that wait and do not go on by themselves, one row per project and reason | "1 request in Cat food ad waits for the connection." (this laptop cannot reach the team server, or the server has a problem; `needs-08`), "... waits: its model is switched off." (`needs-09`), "... waits for the laptop it was sent from." (`needs-10`) | **Open the project** |
| A send to the person's own Google Drive that stopped or failed | "The send of Dog joints ad to your Google Drive stopped at 2 of 3 files." (`needs-04`) | **Go on**: what the send window's own button does. **Hide** puts it away until the send changes |
| The Drive sign-in is gone while a send waits for it | "Google Drive needs you to connect again." with "The send of Dog joints ad stopped at 2 of 3 files." (`needs-06`) | **Open Settings** |

For managers and the owner only:

| What waits | The row | Its button |
|---|---|---|
| A key with a fault (the Keys page's "Fault": "key refused", "no credit") | "The API refused the key Revana spare. Replace the key, or switch it off." | **Open Keys** |
| The team has no key at all | "The team has no key yet, so nobody can make anything." (`needs-02`) | **Open Keys** |
| A model that is switched on and has no key that is on (the Models page's "No key is on, so editors do not see this model.") | "Nobody can use Kling 4.0: no key is on for it." | **Open Models and APIs** |
| A take that is still "being made" on a laptop that has not answered for 12 hours | "Eddie Editor's take in Cat food ad has been being made since today, 01:39." and "Their laptop has not answered for 2 minutes." (`needs-11`; the walk's server counted 90 seconds) | **Give up on it** |

**Give up on it** asks first and says what happens (`needs-13`): "It is marked failed: "The laptop that was making it
did not come back." The money set aside for it is released. If that laptop comes back, it is told to drop the take."
(for a take the API had already made: "The API had already made it and was paid $0.45: that cost stays."). The
buttons are "Keep waiting" and "Give up on it". History's details of such a row have the same button, in a yellow
line that says how long the laptop has been silent (`needs-12`). Afterwards the take reads "Failed, The laptop that
was making it did not come back" in History (`needs-14`, with "Nothing was charged"), on its tile and in its viewer
(`needs-15`), and in its maker's own Needs you list.

### Where the code is

- **`app/src/v2/needs.ts`**: the whole list. `followNeeds(isManager)` reads everything once and then follows the app's
  own events; `useNeeds(version)` gives the rows and the count. The frame starts the following and shows the count
  (`Frame.tsx`), the page lists the same rows (`pages/NeedsPage.tsx`), so the two always agree, whichever page is open.
  `SOON` is gone from `Frame.tsx`.
- **The list is put together in the web view**, from commands and stores that were there: the update deadline's own
  store (`updateDeadline.tsx`); the person's own takes through the gallery's commands (`list_projects`, then for each
  project that had a take in the last 7 days `tile_index` with that date and `rows` of its failed and unfinished
  takes: `rows` says whose a take is and why it failed); the models offered (`models`); the Drive store
  (`lib/drive.ts`: `drive_status`, and `drive_progress` of each project once at the start, then `drive-changed`); for
  managers `manage_keys`, `manage_models` and `manage_history` with the new filter `stuck`.
- **When it is read again**: a project's takes 1.5 seconds after `gens-changed` names it (once for a burst); every
  project after `projects-changed`; the models after `models-changed`; the managers' part after `models-changed`
  (the Keys and the Models page send it), when the laptop is back on the server, once a minute, and when the page
  opens. No new timer is faster than a minute.
- **An editor's app never asks for the managers' part** (`readTeam` returns at once for anyone else, and the app core
  and the server refuse all the same), so nothing of it is in what an editor's web view holds.
- **Hide** is kept in the web view's own storage, `takes.needs.hidden.<the person's id>`: the row's key and a stamp
  (the newest failed take's id; a send's state and counts). A row is away while its stamp is the kept one.
- **Give up** (the only part that needed Rust): `pages/GiveUp.tsx` (the question), `lib/oversight.ts`
  (`manageGiveUp`, `howLong`), `HistoryPage.tsx` (the line and the button, the sentence of such a failure),
  `lib/record.ts` (the same sentence for the tile's viewer), the command `manage_give_up`
  (`app/src-tauri/src/oversight.rs`, `Host::manage_give_up` in `crates/app-core/src/oversight.rs`).
- **The server**: `TAKES_LAPTOP_SILENT_S` (`Config::laptop_silent`; the one constant is
  `DEFAULT_LAPTOP_SILENT_SECS`, 12 hours). `queue::silent_sql` is the one definition of "stuck": the take is still in
  the making, it came from a laptop, and no laptop has held it for that long, counted from the moment its last lease
  ran out (a laptop that works a take renews the lease every 40 seconds) or, for a take no laptop ever took, from
  the moment it was due. `GET /v1/manage/history` gives each row `stuck` and `silent_since` and takes `stuck=true`.
  `POST /v1/manage/generations/{id}/give-up` (managers and the owner; 403 for an editor, 409 `not_stuck` when the
  laptop came back meanwhile) calls `queue::give_up`: in one transaction the take becomes failed with the neutral
  words `laptop_gone`, its lease and its "waiting for its laptop" mark are cleared, and its hold is closed as a
  failure closes one (released when nothing was charged). The audit row is `generation_given_up`, with who gave up,
  whose take it was, the state it was in and whether a hold was released. No new table and no migration.
- **How the laptop is told to drop it**: with what the laptop design already had. The take is failed, so `claim` never
  hands it out again; its lease is gone, so a write of a laptop that still holds it in memory answers 409
  `lease_lost` and the laptop stops and drops the key; and the failed take is in the change feed, so the maker's app
  shows it as failed when it is back. No new `drop` answer was needed.
- The browser's sample data has one such take and answers `manage_give_up` (`lib/devManage.ts`).

### Choices made where the brief was silent

- **The Keys page has no state called "Needs you".** Its mark for a key that needs a person is "Fault" with the
  server's words ("key refused", "no credit"). The row is made from those words: a sentence for each of the two, and
  "The key X has a problem: <the words>." for any other.
- **A team with no key at all gets one row**, not one for every model.
- **A model's row** is for a model that is switched on and has no key that is on, which is what the Models page
  itself says. A model whose only keys have a fault is not such a row; each of those keys is.
- **"Update now" is the deadline line's own action** (the button "Restart and update now" at the top of the app): it
  gets the version when it is not here yet. Settings' own button only shows once the version is downloaded.
- **The gallery has no "failed only" filter** (it has "Hide failed"), so "Open the project" opens the project as it is.
- **Offline is in the list**, as the brief says, though such requests do go on when the connection is back: one row
  per project counts every take of the person that is not finished.
- **The 7 days also bound the waiting requests**: a project is only read when it had a take in the last 7 days.
- **Drive.** "Connect again" shows whenever Drive is not connected on this laptop and a send is stopped or failed,
  whoever ended the sign-in (also the person's own Disconnect). With Drive connected, a send the person stopped is
  a row too, because it does not go on by itself; it has Hide. A failed send's old sentence about the sign-in is not
  repeated once Drive is connected again.
- **The count in the closed menu** sits on the bell: the menu item does not draw its end content when the menu is
  closed, so the icon carries a small badge there, and the item's name is "Needs you: 3" (the tooltip).
- **The order**: the update, the team's keys and models, Drive's sign-in, waiting requests, failed takes (the newest
  failure first), stopped sends, stuck takes (the longest wait first).
- **Stuck is counted per take**, from that take's own lease, not from when the laptop was last heard of at all. The
  managers' list asks for at most 50 such takes.
- **Giving up** is open to managers and the owner, also for a take of their own. It is the same for every state a
  take can be stuck in. A manager's agent has no tool for it, and `takes` no command.
- **The server's note on such a take** (History's details show it as "What happened", not "What the API said"):
  "A manager gave up on this take: the laptop that was making it did not come back."
- **`Soon.tsx` stays in the tree**; nothing uses it now.

### How it was seen to work

In the debug desktop app of this worktree, its pages on a page server of the walk's own (port 1443; each window's
address was read first: `http://localhost:1443/`), against a `takes-server` of the walk's own (database `takes_needs`,
port 8967; dropped afterwards) with `TAKES_LAPTOP_WAIT_SECS=20` and `TAKES_LAPTOP_SILENT_S=90`, the stand-in provider
(8968, 8969; a job takes 6 seconds, `#slow` a minute), the stand-in for Google and Drive (8970), a program in the
browser's place, and a releases folder that offers 0.2.0 and holds no file. Three windows, each with its own data
folder, web view profile, downloads folder, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`, a short `PATH` and a
scratch user folder: the owner (Olivia Owner), an editor who joined with an invite (Eddie Editor), and the same
editor signed in on a second data folder (a second laptop). Driven with real mouse and key events through the
DevTools Protocol. Three things were set up without the page's own button: the update deadline was set and cleared
with the app core's command, and one model was switched off in the walk's own database while its server was stopped.

1. **A new team.** The owner's first sign-in: the bell says 1, "The team has no key yet, so nobody can make
   anything." (`needs-02`). "Open Keys", the stand-in key added: the row and the count left at once. The page then
   says "Nothing needs you right now." (`needs-01`).
2. **The update deadline**, three days ahead: the row came by itself within half a minute. "Update now", with no
   update file on the server: "The new version is not on the team server yet. Tell the owner, then try again." in
   the row and in the line at the top (`needs-03`).
3. **Failed takes.** Three takes in "Dog joints ad", two with `#fail` and `#refuse`: the bell 1, "2 takes failed in
   Dog joints ad." Hide: the row and the count left. One more with `#error`: the row was back, "3 takes failed" with
   the new reason. "Open the project" opened it in the tab.
4. **Drive.** Connected through the stand-ins, four full files, each piece slowed to 5 seconds. Stop at "Sending 2
   of 4": "The send of Dog joints ad to your Google Drive stopped at 1 of 4 files." Go on: "The send goes on. The
   top of the project shows how far it is.", and the row left. Then the stand-in ended the sign-in in the middle:
   within seconds the list said "Google Drive needs you to connect again." (`needs-06`); the same after the page was
   loaded afresh. "Open Settings", Connect again: the row became the send's own, with Go on; Go on finished it. The
   stand-in's Drive held the four files once each.
5. **Keys and models.** A second key with a wrong text: the Keys page said "key refused", the list "The API refused
   the key Revana spare. Replace the key, or switch it off." Both keys switched off for Kling 4.0 on Models and APIs:
   "Nobody can use Kling 4.0: no key is on for it." Four rows, the bell 4 (`needs-04`, `needs-05`). The key switched
   off on the Keys page: its row left and the bell went from 3 to 2 at once. "Open Models and APIs" opens that page.
6. **The editor.** With the owner's key and model rows showing, the editor's page said "Nothing needs you right now."
   (`needs-07`). A refused take: "1 take failed in Cat food ad." The walk's server stopped and a request made: "1
   request in Cat food ad waits for the connection. This laptop cannot reach the team server. It goes on when it
   can." (`needs-08`). The server started again with the model switched off: "1 request in Cat food ad waits: its
   model is switched off. A manager can switch it on. Or cancel it in the project." (`needs-09`). The owner switched
   the model on: the row left by itself within 25 seconds and the take was made.
7. **A take stuck on a laptop.** A `#slow` take in the editor's window, then that window's process stopped by its
   PID. On the editor's second laptop, 2 minutes 17 seconds later: "1 request in Cat food ad waits for the laptop it
   was sent from. It goes on when the app is open there." (`needs-10`). In the owner's window, on another page, the
   bell went from 2 to 3 by itself 4 minutes 12 seconds after the stop (the lease of 2 minutes, the 90 seconds, then
   the next read): "Eddie Editor's take in Cat food ad has been being made since today, 01:39. Their laptop has not
   answered for 2 minutes." (`needs-11`). History's details showed the line and the button (`needs-12`); the question
   (`needs-13`); "Keep waiting" changed nothing. "Give up on it" on the Needs you page: the row left, "Given up. The
   take is marked failed and the money set aside for it is released." The server's record: failed, `laptop_gone`, no
   lease, the hold of 0.90 released and nothing settled, and the audit row `generation_given_up` by Olivia Owner
   ("was": "running", "released": true). On the editor's second laptop, without a press: "2 takes failed in Cat food
   ad. The newest: The laptop that was making it did not come back." The editor's window started again: the tile
   says Failed and the viewer "The laptop that was making it did not come back." (`needs-15`); the key for that take
   had been handed out once, before the stop, and was not handed out again; nothing was charged. A second take the
   same way, on the second laptop, given up from History's details: the panel closed, the list was read again, and
   its details say "What happened: A manager gave up on this take: the laptop that was making it did not come
   back." and "Cost: Nothing was charged" (`needs-14`).
8. **What an editor must not see.** The editor's page never showed a row about a key, a model or another person's
   take (`needs-16`). In the editor's window `manage_keys`, `manage_models`, `manage_history` and `manage_give_up`
   answer "Only managers can do this."; the server answers the editor 403 on the keys, the models, the history and
   the new route. Every command the editor's web view called in 75 seconds with the page open was recorded:
   `list_projects`, `tile_index`, `rows`, `models`, `update_deadline`, `posters_wanted`; no manager command. The
   editor's change feed has no field named for a cost, a price, an API, an account, a key or a silent laptop. As
   the owner the new route answers 409 `not_stuck` for a take that is not stuck and 404 for one that does not exist.
9. **The Windows sign-ins** of the walk (two sessions and the owner's Drive sign-in under "Tavio Generator") were
   taken away through the app: Disconnect, and Sign out in every window.

### What is left

- **An editor is not told why a request waits on a key.** A request that was given to a key the API refuses, or one
  with no credit, stays "Waiting" on its tile and is not in the editor's list; the manager's list has the key. Seen
  in the walk: such a request went on by itself a minute after the key was switched off. A plain row for the editor
  after a long wait ("... has waited for 20 minutes. Tell a manager.") would need a rule for what "long" is.
- **A take the API is still making when a manager gives up** may still be charged by the API: the hold is released
  and nobody asks the API about it any more. The question does not say this.
- Not seen: a take the API had finished before its laptop went silent (the question's other sentence; its money is
  handled by the code a failure uses); a laptop that sleeps and comes back still holding the take (the 409
  `lease_lost` of the laptop design); "the team server has a problem" (only "cannot reach"); the line that says the
  managers' part could not be read; more than one stuck take at once; a manager who is not the owner; the real
  Google, a real provider, an update that installs.
- A waiting request that is older than 7 days, and the failed takes of an archived project, are not listed.
- The managers' part is read once a minute: a key that was replaced leaves the list at the next read, or when the
  page opens, not at once. A stuck take shows up to a minute after the server counts it as stuck.
- History's table does not mark a stuck take; only its details do. Production does not either.
- Hide is kept per person on one computer.
- The browser's sample data for this page (`?owner`, `?editor`) was type-checked, not looked at.
- No old test was run. A test that lists the server's routes, the fields of a history row or the server's settings
  will need the new entries.
- Not built, as asked: requests from managers, Slack, spending approvals, marks and notes.

## A lock on each setting

Built on 2026-11-24 on branch `v2-locks` (from `v2` at 5aee9cc), after the owner tried the app and asked: "For each
of the dropdown menu such as aspect ratio or quality add a small Lock icon on the right side and pressing this lock
icon will lock that selection and it will not change no matter what and only if the user comes in and press the lock
icon again he can change stuff from the dropdown menu." Only the web view changed (no Rust, no server, no command).
No test was written or run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures are
`docs/v2/shots/locks-01` to `locks-12`, of the web view only, at 1600 by 900.

### What a person sees

1. **A small lock at the right of every list and every slider** of the Make form's settings (Aspect ratio, Quality,
   Size, Duration, and any other one a model has), in the setting's own cell (`locks-01`). A list and its lock are
   one box. An open lock is a quiet outline. A closed lock is filled and has the accent's edge, like the way of
   making that is on (`locks-02`). Under the pointer the lock says "Lock this setting" or "Unlock to change it"
   (`locks-07`). The keyboard reaches it with Tab; Space or Enter presses it.
2. **Closed means the setting keeps its value.** A locked list has no arrow, cannot be opened by a click or a key,
   and its value reads as before (not greyed). A locked slider and its Auto switch are off, with the value beside
   them. Only a press on the same lock opens it again.
3. **Nothing else changes a locked value**: another model (`locks-04`), another way of making, another tab, another
   project, an old take's settings put back with "Use the prompt and settings again" (`locks-03`; the toast then says
   "The prompt and the references are back in the Make form. Your locked settings stayed as they are."), a manager's
   change, closing the app and opening it again (`locks-09`).
4. **When the chosen model cannot make the locked value**, the value stays. One plain line stands under the control,
   "Seedance 2.5 cannot make 1080p. Unlock to change it, or pick another model." (`locks-05`), and the same line
   stands above Generate, which is off (also Ctrl + Enter sends nothing and says the line). When the managers do not
   allow the value: "Your managers do not allow 1080p with Kling 4.0. Unlock to change it, or pick another model."
   (`locks-10`). For a slider: "Seedance 2.5 cannot make 3 seconds." and "Kling 4.0 cannot make an automatic
   duration." No other value is ever sent in its place. When the lock is opened there, the control shows the value
   the form itself holds for that model.
5. **The list of models marks the ones that cannot make a locked value**: "Cannot make your locked 1080p" under the
   model's name, "Cannot make your locked 4:5 and 4K" for two (`locks-06`).
6. **Where the way of making fixes a value**, that rule keeps its place: a video made from a start frame (or an edit
   of a video) follows the frame's shape, so Aspect ratio shows "Auto" there. A lock that is closed on it stays
   closed, and one line says "Follows the start frame. Your locked 9:16 is kept." (`locks-08`). The locked value is
   back with another way of making. With no lock on it, the lock is off there ("Nothing to lock: this way of making
   sets it.").
7. **The Video side and the Picture side each have their own locks** (`locks-11`, `locks-12`), and **each person has
   their own**: another person who signs in on the same laptop starts with every lock open, and the first person's
   locks are there again when they sign in.
8. **The on/off switches (Sound, and the extra ones a model may have) have no lock.** The owner asked for the lists;
   a switch can get the same lock when wanted.

### Where it is

- **`app/src/state/locks.ts`** (new): the locks. One small store, `{ who, video, image }`, each side a list of
  `setting id -> locked value`. Kept through `lib/prefs.ts` as `takes.locks.<the person's id>` (`local` where nobody
  signs in), read again when another person signs in. `toggle(side, id, value)` closes a lock on the value the
  control shows, or opens it. A lock is **not part of a Make form**: each tab has its own form (`v2/tabs.ts` saves
  and puts back the whole composer store), and all of them are under the same locks at once.
- **`app/src/lib/manifest.ts`**: `cellViews(model, draft, held)` and `toRequest(model, draft, projectId, held)` take
  the locked values of the side (`Held`). A control's value is, in this order: the value the way of making fixes
  (`locked`, as before), else the person's locked value, else the form's own. `CellView` has three new fields:
  `held` (the person's lock is on it), `heldText` (the locked value in words) and `heldProblem` (the sentence when
  the model cannot have it; `checkValue`, the same check the rules use, decides). `heldStop` is the first such
  sentence of a form, `heldMiss` the words for the list of models. `toRequest` stops with that sentence before
  anything else; else it lays the locked values over the form's settings and runs the rules as before. `locked` and
  `lockHint` keep their names and their meaning (the way of making). `normalize`, the copy of the Rust rules, is
  not changed.
- **`app/src/v2/project/Settings.tsx`**: each list is an `InputGroup` (the design system's box for a field with a
  button) holding the `Selector` and the lock, a `ToggleButton` with an open and a closed lock icon. A locked list is
  `isReadOnly`. The slider's lock stands beside it, small. `Problem` is the line under a control.
- **`app/src/v2/project/MakePanel.tsx`**: three small changes outside the top row. It reads the locks of the side
  that is shown and hands them to `cellViews`; the model list's options get `description: heldMiss(...)`; the footer
  shows `heldStop` above Generate and switches Generate off.
- **`app/src/composer/useGenerate.ts`**: hands the locks of the model's side to `toRequest`.
- **`app/src/state/composer.ts`**, in the settings part: one new action, `hold(held)`, puts each locked value the
  model accepts into the form's own settings. `state/locks.ts` calls it after every change of the form or of a lock
  (once per change, after the store has settled). So what stood locked is what the form holds, in every tab, and
  the value stays when the lock is opened.
- **`app/src/v2/project/actions.ts`**: "Use the prompt and settings again" says the other sentence when a locked
  setting stayed against the item's own (`lockKept`).
- **`app/src/v2/project/project.css`**: the lock's edge, and the look of a closed one (`.pj-lock`), with the theme's
  own variables, beside the rules for the way buttons. They belong in the theme once the theme files are free.

### How each "does not change" is kept

| What happens | Why the locked value stays |
|---|---|
| Another model is chosen (`pickModel`), the side is changed, a manager's change arrives (`modelsChanged`) | The form may move its own value to one the new model has; the control and the request use the lock's value, not the form's. Back on a model that has the value, `hold` puts it into the form again |
| Another way of making (`pickWay`) | The settings are not touched by it; where the way fixes a value, the lock's value waits in the lock |
| Another tab, a new tab, another project in the tab | The locks are outside the forms; every form is drawn and sent under them |
| An old take's settings (`loadFrom`), a new tab's form (`emptyForm`), a form put back (`putForm`) | They write into the form; the control and the request use the lock's value, and `hold` then writes it back |
| The app is closed and opened | `takes.locks.<person>` is read at the start |
| A click, a key, the slider | The list is read-only, the slider and its Auto switch are off |

An AI agent's requests do not pass any of this: `generate` in `crates/app-core/src/door_work.rs` takes the rows as
the agent sent them (model, mode, prompt, settings, files) and sends them to the team server as they are. The locks
live in the web view's own storage, which the app core never reads; nothing in `crates/` or `app/src-tauri` names
them. Seen too: with Aspect ratio, Quality and Duration locked at 9:16, 1080p and 10 seconds, `takes submit` sent a
Kling 4.0 video with 16:9, 720p and 5 seconds through the open app; it was made with exactly those, and the form
kept its locks.

### Choices made where the brief was silent

- **A lock holds a value, not a model.** It is kept per setting id, so "Quality" locked under one video model is the
  same lock under the other. A model that has no such setting at all simply does not show it; the lock waits.
- **Both lines are the same sentence** (under the control and above Generate), as asked. With two settings a model
  cannot make, each has its own line and Generate says the first.
- **The line is plain grey text**, not the design system's coloured status box: in the narrow cell that box was a
  yellow panel five lines tall.
- **"Your managers do not allow ..."** is said whenever the managers limited that setting of that model, because an
  editor's app only knows the allowed values, not what the model had before the limit.
- **Opening a lock while the model cannot make its value** shows the value the form holds for that model (its
  default, or what was picked there before), which can then be changed.
- **A lock can be closed on a setting with only one value** (one the managers allow, or the model has): it then
  holds when another model is chosen.
- **Where the way of making sets the value and no lock is on it, the lock is off**: locking "Auto" there would lock
  it for the other ways too, which nobody would expect.
- **The lock's own tooltip names the kept value in that case**: "Locked at 9:16. It comes back with another way of
  making."
- **A manager's change that takes a locked value away** also shows the old line "Your managers changed what can be
  picked here." near the model, as for any form.
- **The slider's lock is the small size**; a list's lock is as tall as the list.
- **A locked number outside another model's range**: the slider rests at its nearest end and the words beside it
  say the locked value itself.
- **For a screen reader** the list inside the box is named "value", so the two names read "Quality, value".
- **Locks are kept on this laptop only** (like the prompt box's height and the hidden rows of Needs you). They do
  not follow the person to another laptop.

### Walked in the desktop app

The debug `takes-app.exe` of this worktree (built with `TAURI_CONFIG` naming this branch's page server, port 1444;
the window's address was read first: `http://localhost:1444/`), against a `takes-server` of the walk's own (database
`takes_locks`, port 8957; dropped afterwards), the stand-in provider (8958, 8959; all four models routed), the
DevTools Protocol on 8960. One window with its own data folder, web view profile, downloads folder,
`TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`, a short `PATH` (with stand-ins for the browser and for `claude`)
and a scratch user folder; two people made with `takes-server admin create` (Olivia Owner, Sam Second). Driven with
real mouse and key events; the app core's commands were called directly only to read (who is signed in, a take's
record). The real Google, a real provider, the real `claude` and anyone's browser were never used. For the pictures
the prompt box was made shorter with its own handle, so the model and the settings fit in one picture. A worktree
has no Postgres of its own: the walk used the project's one (port 54329, its files are beside the main checkout),
which was running both times, and only made and dropped its own database there; it never started or stopped it.

1. **Open and closed** (`locks-01`, `locks-02`): three open locks under Seedance 2.5. Quality set to 720p, then
   Aspect ratio and Quality locked: the arrows went, the locks closed. A click on a locked list, the keys 1, Down,
   Enter and Space on it: nothing opened and nothing changed. An open list opened as before. The locked slider: a
   click on its track, the arrow keys and its Auto switch changed nothing. Tab from the slider reached its lock;
   Space closed it, Enter opened it.
2. **An old take's settings** (`locks-03`): a take made at 480p, "Use the prompt and settings again" with Quality
   locked at 720p: the prompt came back, Quality stayed 720p, and the toast said so.
3. **What is sent**: a take with 16:9, 720p and 10 seconds locked was made with exactly those; after other values
   were locked (9:16, 480p) and the first take's settings put back, the next take was made with 9:16 and 480p (read
   from the takes' own records).
4. **Another model** (`locks-04`): Kling 4.0 chosen: Aspect ratio 9:16 and Quality 720p stayed, both locks closed.
5. **A model that cannot** (`locks-05`, `locks-06`): Quality locked at 1080p under Kling 4.0, Duration locked too,
   then Seedance 2.5: the line under Quality and above Generate, Generate off. The list of models: "Cannot make
   your locked 1080p" under Seedance 2.5. The other way round (480p locked, then Kling 4.0): a click on Generate and
   Ctrl + Enter sent nothing (the gallery's count stayed, the toast said the line); the lock opened there: Quality
   showed 720p with its arrow, and Generate was on.
6. **The way of making** (`locks-08`): Kling 4.0, "Start and end frame" with a pasted start frame: Aspect ratio
   "Auto", the lock closed, "Follows the start frame. Your locked 9:16 is kept."; back on "Prompt and references":
   9:16. The same with "Edit a video" of Seedance 2.5 ("Follows the frame or the source video. ..."). With the lock
   open, the lock was off there, a press did nothing, and it said "Nothing to lock: this way of making sets it."
7. **Tabs and projects**: a second tab with a second project started with the same locked values. Quality locked in
   tab two was locked in tab one at once; each tab kept its own model. The shape's lock opened in tab one was open
   in tab two, and tab two still showed the value it had shown locked. Another project opened in the same tab: the
   same locks.
8. **Closed and opened** (`locks-09`): the window closed like a click on its X and started again: signed in, the
   same tab, Kling 4.0, the three locks closed on 10s, 9:16 and 1080p. (Seen a second time after the whole stack
   of the walk had been stopped and started again.)
9. **The managers** (`locks-10`): as the owner, on Models and APIs in a second tab, the tick of 1080p taken away
   from Kling 4.0 while it was locked: the form said "Your managers do not allow 1080p with Kling 4.0. ..." and
   Generate was off, without a press in that tab. The tick put back: the line left and Generate was on.
10. **The Picture side** (`locks-11`, `locks-12`): its locks were open while the Video side had three closed. 4:5
    and 4K locked under Nano Banana 2.1; Seedream 5.5 can make neither: two lines, Generate off, "Cannot make your
    locked 4:5 and 4K" in the list. Back on the Video side its own three locks were as before.
11. **A slider's value another model does not have**: 3 seconds locked under Kling 4.0, then Seedance 2.5 (4 to
    30): "3s" beside the slider, "Seedance 2.5 cannot make 3 seconds. ..."; Auto locked under Seedance 2.5, then
    Kling 4.0: "Kling 4.0 cannot make an automatic duration. ...".
12. **Two people**: the owner signed out, Sam Second signed in: every lock open; Quality locked there. Signed out,
    the owner again: the owner's own locks, as left. The web view's storage held one entry for each person.
13. **The agent's door**: see above ("How each ... is kept").
14. **The Windows sign-ins** of the walk were taken away through the app and `takes`: Sign out, and `takes logout`.

### What is left

- **The switches have no lock** (Sound, Save the last frame, Web search). Ask, and they get the same one.
- **Locks do not travel**: another laptop, or the same person after the web view's storage is cleared, starts with
  every lock open.
- **Not seen**: an editor's window (the walk was the owner's and a second owner's; the code does not look at the
  role); Duration drawn as a list because the managers limited it, with a lock on it; a model with a single value
  of a setting; a look at the lock in the light theme; the browser's sample data.
- **The line under a list is narrow** (the cell is half the form): the managers' sentence takes five short lines
  there. The line above Generate takes two.
- **The lock's look is in `project.css`** (see above), not in the theme.
- **`astryx doctor`** was not run (it checks a built app; nothing was built for release).
- **Old tests.** None was run. `CellView` has three new fields, and `cellViews` and `toRequest` take one more,
  optional, argument: a test that compares a whole `CellView`, or the whole text of the "Use again" toast, will need
  them. The old tests of `manifest.ts` read single fields and should hold.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1444 until it is built again.

## The window: no browser keys, no bounce, and the headers

Done on 2026-11-24 on branch `v2-window` (from `v2` at 5aee9cc), one commit for each point: five things the owner
asked for after trying the app. Checked with `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json`; no
test was written or run. Seen in the debug `takes-app.exe` of this worktree (its pages on port 1443; the window's
address was read first: `http://localhost:1443/`) and, for the keys, the menus and the window, also in a release
build of it (`cargo build --release -p takes-app --features tauri/custom-protocol`, the pages built in:
`http://tauri.localhost/`). One window as the owner (Olivia Owner), with its own data folder, web view profile,
scratch user folder, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`, against a `takes-server` of the check's own
(database `takes_window`, port 8967; dropped afterwards) and the stand-in provider (8968, 8969). The real Google, a
real provider, the real `claude` and anyone's browser were never used. Pictures: `docs/v2/shots/window-01` to
`window-07`, of the web view only, 1600 by 900.

| | What changed | Where | Seen |
|---|---|---|---|
| W1 | **A browser's own keys, menu and habits are off.** F5, Ctrl+R and the other reloads, find, print, save, view source, downloads, history, open a file, the developer tools, caret browsing, zoom, back and forward, a new window: none of them does anything. The right-click menu of the browser (Back, Refresh, Save as, Print, Inspect) opens nowhere; a text field keeps a short menu (Undo, Redo, Cut, Copy, Paste, Paste as plain text, Select all). Nothing opens a second window, and only the app's own pages load in the window. Text editing keys and the app's own keys work as before | `app/src-tauri/src/window.rs` (new), `lib.rs`, `capabilities/default.json`, `Cargo.toml`; `app/src/v2/browserGuard.ts` (new), `main.tsx` | Seen with real key presses in the old build, the new debug build and the release build: see "How the keys were checked" |
| W2 | **The app does not move or bounce in its window.** The page (html, body, `#root`) is fixed to the window and is no scroll box; the page has `overscroll-behavior: none`; the web view starts with its `ElasticOverscroll` feature off | `app/src/styles/globals.css`, `app/src-tauri/tauri.conf.json` (`additionalBrowserArgs`) | The page cannot scroll on any page (56 states); the lists still scroll; the bounce itself was not seen, before or after: see "The bounce" |
| W3 | **The heading of Needs you is at the left**, with the page's own edge and padding like History and Production (the page had a centred column of 980). The rows start at the left and are never wider than 980. The empty state is in the middle of the page's width, as on Projects | `app/src/v2/pages/NeedsPage.tsx` (the layout only) | `window-06`, `window-07`: the heading at 72 from the left on Needs you, Projects, Library, History and Production (it was at 358) |
| W4 | **The back button of a project is the arrow alone**, with "Back to Projects" under the pointer and as its name for a screen reader | `app/src/v2/project/ProjectHeader.tsx` | `window-01` |
| W5 | **The Make form starts with two large icons.** The heading "Make" is gone. Video and Picture are two icons of 32 in buttons of 72 by 48, at the top left of the form; the one that is on has the accent's edge and fill, like the way that is on under "How to make it". Each icon's word is under the pointer and is its name for a screen reader | `app/src/v2/project/MakePanel.tsx` (`Sides` only), `project.css` (`.pj-sides`) | `window-01` (Video on), `window-02` (the word "Picture" under the pointer), `window-03` (Picture on) |

### Where the browser's habits are switched off

Two layers, each seen to work with the other one switched off for the check.

- **In the web view itself** (`window.rs`, called once in `setup`, for a debug and a release build alike; the
  window is still made from `tauri.conf.json`, and tauri 2.12 has no field for the first of these, so it is set
  through `with_webview` and `webview2-com`, the version tauri itself is built with):
  - `AreBrowserAcceleratorKeysEnabled` is off: every key that is a browser's own. By that setting's own rule the keys
    of text editing stay, and the page still gets every key press, so the app's own keys work.
  - Zoom control, pinch zoom, swipe navigation and the status bar are set off too (tauri sets them off by default;
    here they no longer depend on that).
  - `ContextMenuRequested`: outside a text field no menu opens; in a text field everything but the text editing
    items is taken out of the web view's menu, by the web view's own names for its items.
  - `NewWindowRequested`: every request for a second window ends there (the app opens none).
  - A small tauri plugin (`stay_on_the_app`) answers every navigation: only the app's own pages load, which is the
    page server's address while developing (`build.devUrl`) and `tauri.localhost` in a built app. A dropped file, a
    link, a script or the DevTools Protocol cannot take the window to another address; loading the same pages again
    (the page server's own reload) stays possible.
  - The capability has `core:webview:deny-internal-toggle-devtools`: in a debug build tauri itself listens for
    Ctrl+Shift+I and opens the developer tools, whatever the web view's setting says (seen: it still opened them).
- **In the page** (`browserGuard.ts`, called before the app is drawn): the known keys, Ctrl+wheel, the mouse's side
  buttons and the wheel button's own scrolling, a link pressed with Shift, Ctrl or the wheel button, the browser's
  menu outside a text field, Ctrl+A outside a text field, and a drop that no part of the app took. It only calls
  `preventDefault` and never stops an event. All but two of its listeners run last (on the window, after the page's
  own): the design system's handlers skip an event that was already answered, and the large picture's own zoom
  (Ctrl+wheel) would have stopped working. The browser's keys and the right-click run first.
- `additionalBrowserArgs` in `tauri.conf.json` are tauri's own defaults, which it only passes when none are set
  (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required`, read
  from the web view's own process before the change), with `ElasticOverscroll` added. The debugging port of
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` is still added to them: every check here ran through it, in both builds.

### How the keys were checked

With real key presses (Windows `SendInput`) into the check's own window only. The helper sends a key only while
that window is the foreground window and the keyboard focus is inside one of its own processes; otherwise it sends
nothing and says so. Afterwards it gives the front back to the window that had it. What a key did was read through
the DevTools Protocol (was the page loaded again, did the history move, is anything zoomed, which keys did the page
get) and from the app's own windows and the pages on its debugging port (a find bar, a print page and the developer
tools are windows or pages of their own).

| Key | Old build | New debug build | Release build |
|---|---|---|---|
| F5, Ctrl+R, Ctrl+Shift+R | the page was loaded again | nothing | nothing |
| Ctrl+F | the find bar opened | nothing | nothing |
| Ctrl+P | the print page opened (`edge://print/`) | nothing | nothing |
| Ctrl+J | the downloads list opened | nothing | nothing |
| F12, Ctrl+Shift+I | the developer tools opened | nothing | nothing |
| Alt+Left | went back in the history | nothing | nothing |
| Ctrl+S, Ctrl+U, Ctrl+G, Ctrl+H, Ctrl+O, Ctrl+N, F7, Ctrl+Plus | nothing was seen to happen (this web view has no such thing, or tauri had it off) | nothing | nothing |
| Ctrl+F5, F3, Ctrl+Shift+J, Ctrl+Shift+C, Ctrl+Minus, Ctrl+0, Alt+Right | not pressed | nothing | nothing |

- **Each layer alone.** The page's guard alone (the old program with the new pages): F5, Ctrl+R, Ctrl+Shift+R,
  Alt+Left, Ctrl+F, Ctrl+P, Ctrl+J and F12 did nothing; Ctrl+Shift+I still opened the developer tools. The web
  view's layer alone (the new program, the page's guard switched off for the check): F5, Ctrl+F, F12, Alt+Left,
  Ctrl+P, Ctrl+J, Ctrl+Shift+J and Ctrl+Shift+C did nothing, and Ctrl+Shift+I did nothing once tauri's own hotkey
  was refused.
- **41 more keys in one go** (new debug build): F1, F2, F4, F6, F8, F9, F11, Ctrl with B D E I K L M Q 1 9,
  Ctrl+Shift with N P S U O B D E K M X Y G T W and Delete, Alt+Home, Shift+F3, Ctrl with the number pad's + - 0,
  Ctrl+Page Up and Down, Ctrl+A outside a text field. Nothing was loaded again, moved, zoomed, marked or opened.
  The page got 38 of them: Ctrl+B was held back by the helper (the focus was not the window's at that moment) and
  not sent again, and Ctrl+Shift+O and Ctrl+Shift+B were sent but the page did not get them.
- **Text editing**, real keys in the prompt box: typing, Ctrl+A (all marked), Ctrl+C, Ctrl+X and Ctrl+V (the page
  got its copy, cut and paste events; the check stopped them there, so the computer's clipboard was not touched),
  Home, End, Shift+Home, Shift+Right, typing over a marked part, Ctrl+Z, Ctrl+Y, Backspace, Delete, Left, Right,
  Ctrl+End.
- **The app's own keys**, real keys: "@" opened the list of references; Ctrl+T opened a tab, Ctrl+Tab went on,
  Ctrl+W closed one; with the viewer open the arrows moved through the gallery and Escape closed the viewer. Through
  the DevTools Protocol only: Ctrl+Enter made an item, Arrow Down and Enter picked a model.
- **Not keys.** The right-click menus: right-clicks through the DevTools Protocol in ten places, in both builds; the
  web view's menu is a window of its own, and its items were read from its accessibility tree (a tile and a project
  card open the app's own menu; the gallery beside its tiles, a heading, a label, the left menu, an empty page and a
  table row open none; the prompt box and a search box open Undo, Cut, Copy, Paste, Paste as plain text, Select
  all). A second window: `window.open`, and Shift, Ctrl and wheel-button clicks on a link put into the page for the
  check: none opened. Another page: an address of another port, a file, `about:blank` and a `data:` address given
  from script, and `Page.navigate`: the window stayed. Zoom: Ctrl+wheel and a pinch through the DevTools Protocol.
  The mouse's side buttons: as window messages to the web view's own input window; with the page's guard they did
  nothing, with it switched off they went back and forward, so only the page's guard stops them. A file dropped on
  the gallery: the DevTools Protocol's own drop; the window stayed.
- **The app's own mouse habits** still work: a wheel-button click and Ctrl + click on a project card open a tab, a
  wheel-button click on a tab closes it, a tile's right-click menu opens (`window-04`), and the large picture still
  zooms with Ctrl+wheel while the page does not.

### The bounce

- **The page itself was never scrollable.** In the old build, on Projects, Library, History, Needs you, Settings,
  Keys, Models and APIs, Docs and a project (gallery at both ends, Make form at its end, viewer open, a tile's menu
  at the window's bottom edge, the left menu open), at 1600 by 900 and at 1100 by 700 (the real window at both
  sizes), each with and without the update line: 56 states, the document was always exactly as large as the
  window, and nothing could scroll it from code.
- **What the page allowed.** html and body had `overflow: visible` and `overscroll-behavior: auto`, and every list
  hands its scroll on to the page when it is at its own end (seen: with the page made scrollable for a moment, a
  wheel over a gallery that was at its end moved the page). On a touchpad or a touch screen the web view pulls a
  page that a scroll goes past the end of, like a rubber band. This laptop has a touchpad. That is the cause by
  what was measured, but the pull itself was not seen: a script cannot make a touchpad's input here, and the
  DevTools Protocol's own gestures (a finger, and a wheel like a touchpad's) moved nothing in the old build either,
  also not with the feature switched on by hand (pictures taken while the gesture lasted were compared with the
  page at rest).
- **Now.** html: `position: fixed`, `overflow: hidden`, `overscroll-behavior: none`. body: fixed, `overflow: clip`.
  `#root`: `overflow: clip` (a clipped box is no scroll box, so not even code can scroll it). The same 56 states
  (the two sizes set through the DevTools Protocol this time): the document is as large as the window and nothing
  scrolls it. The lists scroll with the wheel as before, and still
  hand on inside the app: a wheel over the prompt box moves the Make form, a wheel over a tile moves the gallery
  (`window-05`: both at their ends, pulled further).

### Choices made where the brief was silent, and one that differs from it

- **`overscroll-behavior: none` is on the page only, not on every scroll box.** The brief asked for it on every
  scroller. Put on every element, the wheel no longer moved the gallery while the pointer was over a tile (seen in
  this web view, Edge 158, then taken back): a box between the tile and the list ended the wheel's way there. On
  the lists themselves it would also end the handing on inside the app (the prompt box to the form). The rubber
  band belongs to the page, and the page has the rule.
- **A text field keeps the web view's menu**, cut down to text editing, so a person can cut, copy and paste with
  the mouse. Nowhere else is there a menu of the browser, also not on marked text outside a field (Ctrl+C copies it).
- **The developer tools are off for a person in a debug build too** (the owner's test app is a debug build). The
  DevTools Protocol on the debugging port is not a key or a menu and still works.
- **Ctrl+A outside a text field does nothing** (it marked the whole window like a web page), and the wheel button
  no longer starts the browser's own scrolling (the round arrows).
- **The app's own tab keys stay**: Ctrl+T, Ctrl+W, Ctrl+Tab and the wheel-button click are the app's, not the
  browser's.
- **Needs you**: the rows keep their old greatest width (980) from the left. The empty state sits as on Projects
  (at the top, in the middle of the page's width), not as in the Library (the middle of a gallery).
- **Make**: the icons' words show above them, like the other tooltips. The line "No picture model is switched on
  yet." stays under the icons.

### What is left

- **The bounce was never seen**, so its end was not seen either: the owner's two fingers on the touchpad are the
  test. `ElasticOverscroll` is Chromium's name for the feature; it is on the web view's command line, its effect was
  not seen.
- The mouse's side buttons are stopped by the page only (the web view has no setting for them). A real wheel, a
  real pinch, a real swipe and a real side button were not used: no pointer was moved on this computer.
- A file was not dragged from Explorer. The app takes such drops itself (`dragDropEnabled`), so the page never
  sees them; if that is ever switched off, the page's guard and the navigation rule are what keeps the window.
- Still a browser's, not asked: marking text across the window with the mouse, dragging a picture out of the
  window, and the web view's suggestions under a text field.
- **Settings** has the same centred column as Needs you had (`contentWidth` 760): its heading is still in the
  middle. That file belongs to another builder now.
- The browser arguments of the window changed. tauri's own note says that web views with different arguments
  need different data folders: close an app that still runs before the new build opens the same data folder.
- F1 and the other keys of the sweep, and all of text editing, were pressed in the debug build only; the release
  build got the 24 named keys.
- No old test was run. `app/src/v2` has none; `shell/hardening.test.ts` reads `Cargo.toml` and the capability,
  and as read it still holds (no line names the devtools feature, nothing new for the process and updater plugins).

### For whoever walks next

- Never send a real key to "the window in front": use a helper that looks first whether the front window and the
  keyboard focus are the check's own. While the keys were sent here, the page twice got keys the check had not
  sent (an arrow, two spaces): a person was typing on this computer.
- The window's size was set with `Emulation.setDeviceMetricsOverride` after the first scan (the window was
  minimized by then). It lasts only while that connection is open, so every script sets it at its start.
- A right-click through the DevTools Protocol opens the web view's real menu, as a window on the screen, where one
  is still allowed (a text field). It does not close by itself: close it by its handle.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1443 until it is built again.

## References are shown at once, and the mention shows what it is

Built on 2026-11-24 on branch `v2-refs` (from `v2` at 5aee9cc; `v2` at 0f27f90 was merged in before the last walk,
so what was walked and pictured is the joined form with the locks and the window fixes). The owner's words: ten
chosen pictures showed nothing and then "randomly" appeared; "the image must be going in as it is"; a mention must
show that it is an image, be removed by a click, and show the picture or the playing video under the pointer, never
cut to another shape. No test was written or run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json`
pass. The pictures are `docs/v2/shots/refs-01` to `refs-08`, of the web view only, at 1600 by 900.

### What a person sees

1. **A file shows the moment it is given** (chosen in the dialog, dropped, pasted; one file or thirty). Each is a
   tile of its own at once, in the chosen order, under the name the prompt uses (`@Image1` ...), so the names never
   jump. While the file is copied in, the tile has a turning ring and the file's name; then the tile takes the
   picture's true shape with a ring until its picture is there (`refs-01`: five large PNG files still being added,
   five JPG files already in). Each tile goes on by itself; none waits for another. The same for the start frame, the
   end frame and the video to edit. Generate pressed meanwhile waits for the files and then sends the request.
2. **A file that cannot be taken says why on its own tile**, with its name, in the place it was chosen
   (`refs-03`): "GIF pictures cannot be used here. Save it as JPG or PNG, then add it again.", "That image could not
   be read. Save it again as PNG or JPG and retry.", "That file is too large. The limit is 200 MB.", "That file is
   empty.", "That is the limit: 10 images for one video.", "Frames take images only.", "Both frames are set. Remove
   one first." The tile stays until the person closes it with its cross; it is never counted, named or sent. With a
   start and end frame (no row of references) such tiles stand under the two frames.
3. **True shapes.** A tile has one height (72 px) and the width its picture gives it: a 9:16 file is 41 wide, a
   16:9 file 128 (`refs-02`). A very long picture (3:1) is fitted whole inside the widest tile. Nothing is cropped
   and nothing is laid over the picture; a video's frame has a small play mark in its corner. The start and end
   frame, the video to edit, the @ list (`refs-04`), the card under the pointer, the references in the viewer of a
   made item and the small pictures of the list view are all the whole picture. A click on a tile shows the picture
   large; a video plays large.
4. **The mention** (`refs-05`): a small picture of the reference stands before its name, in the place of the '@'
   (a video's frame, a note for sound). The pointer on it turns to a hand and a small cross shows; after a moment a
   card opens beside it with the picture (`refs-06`: a 9:16 picture, 180 by 320) or the video playing, muted and
   again and again (`refs-07`: a 16:9 video, 320 by 180), its name, the file's name and length, and "Click the
   mention to take it out of the prompt." The card closes when the pointer leaves. A click takes the mention out of
   the prompt with one of the spaces around it and puts the caret there (`refs-08`); the file stays under
   References. A tile of the References row has the same card.
5. **The file dialog** lists "All files" under the app's own types, so a HEIC or a GIF can be chosen and is then
   told in words. Taken today, as before: PNG, JPG and WebP pictures, MP4, MOV and WebM videos, MP3, WAV and M4A
   sound (`ref_ext` in `crates/core/src/types.rs`, the list the server uses too). Not more, because the file goes
   to the API as it is: another type would have to be converted on the way.

### As it is

The file that goes to the model is the chosen file, byte for byte. The app core copies it into its store under its
content's hash (`Store::put_ref_file`, `put_ref_bytes`); the laptop's worker sends that stored file to the API
(`crates/app-core/src/work.rs`, `submit`: `store.ref_path` to `upload_reference`, which streams the file). Nothing
resizes, compresses or converts it, before this change or now. Seen: after takes with references, each file the
stand-in held was fetched back and compared with the chosen file (SHA-256): ten of ten the same. Only the small
picture is made new (a WebP, 384 px), and it is for looking at only. A photograph stored on its side with a note to
turn it (a phone's) is shown upright, tile and card; the file itself is not touched.

### Where the code is

- **The app core** (`crates/app-core/src/intake.rs`): `ref_take_path` and `ref_take_bytes` take a file in without
  decoding it: checked, its size read from its first bytes (`takes_media::picture_size`), copied while hashed (read
  once, never held whole in memory), recorded. `ref_thumb(id)` makes a picture's small picture afterwards; at most
  six pictures are decoded at once (fewer on a laptop with few cores). `tell_ref` (`drain.rs`) makes a missing small picture before it tells the team
  server of a reference. `ref_add_path` and `ref_add_bytes` (the agent's door) still do both in one call.
  Commands: `ref_add_path` (one file; it replaces `ref_add_paths`), `ref_add_bytes`, `ref_thumb`.
- **Pictures are read in `crates/media/src/picture.rs`**, and `Cargo.toml` builds `takes-media`, `image`, its
  codecs and `blake3` optimised in debug builds too. The decoders are generic code, built where they are used: from
  the unoptimised app core one large picture took some ten seconds, which is why the test app was so slow.
- **The form** (`app/src/state/incoming.ts`, new): a file on its way is an entry of the draft (`state: 'adding'`,
  then the real file in its place, or `'refused'` with `why`). Plain functions of a form's data, so a file lands in
  the form of the tab it was given to, open or not (`tabs.ts`: `inTab`), and in the other side's form when the
  person changed between Video and Picture. `composer/intake.ts` gives the files and follows each;
  `state/composer.ts` got `takeIn` and `applyForm` (apart from the settings code); `useGenerate.ts` waits.
- **The tile and the card**: `app/src/v2/project/RefTile.tsx` (`RefTile`, `RefPreview`, `RefMini`; plain markup
  like `Tile.tsx`, styles in `project.css`), used by `References.tsx`, `PromptBox.tsx` and `Viewer.tsx`.
- **The mention**: the prompt is still the see-through textarea over the mirror. The box's font gives every '@' a
  wide place (`@font-face "Tavio Prompt At"` at the end of `project.css`: one character, a system font made 2.4
  times as wide), in both layers alike, so they lay the text out the same to the pixel and the caret, the selection
  and every key stay the textarea's own. The mirror paints the small picture into that place. The text that is sent
  is unchanged. The pointer is matched against the mirror's mentions (`chipAt`).

### The numbers

Ten pictures of about 4000 by 6000 (five JPG of 2 to 7 MB, five PNG of 52 to 88 MB; 401 MB), chosen in the real
file dialog, in the debug app on a new data folder:

| | Before (5aee9cc) | Now |
|---|---|---|
| The ten tiles are there | after 101.2 s, all at once | after 0.13 s, each saying it is being added |
| Every file is a reference | 101.2 s | 0.46 s (the first after 0.2 to 0.3 s) |
| Every picture is on the screen | 101.2 s | 1.2 s (the first after 0.6 s) |

After the join, the same kind of set (348 MB) given as a drop: tiles 0.08 s, every file a reference 0.40 s, every
picture 1.07 s. The app core alone: a file is in after 9 to 16 ms (JPG) or 37 to 74 ms (a PNG of 52 to 88 MB); its
small picture takes 0.28 to 0.56 s for 24 million pixels; all ten at once 1.1 s. Generate pressed 0.11 s after three
new large JPG files were given: the request was written after 0.57 s, with all three and their small pictures.

### Choices made where the brief was silent

- **The tile does not show the stored original while the small picture is made.** It was built and measured: ten
  originals of up to 90 MB loaded by the web view took 3.7 s and held the small pictures back (and the closed @
  list loaded them a second time: 7.6 s). The picture's place, in its true shape, with a ring for at most a
  second, is faster. An older file with no small picture still shows the file itself.
- **A refused tile stays until the person closes it.** It leaves by itself only when the app is started again.
- **A file that turns out unreadable after it was shown** (its small picture cannot be made) becomes a refused
  tile, and the mentions behind it move up, as when a reference is removed. Generate that was waiting for it sends
  nothing and says which file.
- **The mirror was kept**, not an editable element with real chips: the caret is right by construction. The price:
  every '@' of the prompt is wide, also one in an e-mail address, and the small picture is as tall as a line of
  text (the prompt's lines are 24 px now, were 23).
- **A click on a mention removes it from the prompt only.** A press on a mention places no caret; to put the caret
  beside a mention, click beside it or use the arrow keys.
- **The card of a mention** stands to the right of it and never takes the pointer.
- **Files of a tab that is left** go on arriving in that tab's form; the old sentence "You went to another tab" is
  only said by Generate now, when the tab was changed while it waited.
- **A picture model's "Image 1"** (it names no file with an @) is still plain words in the prompt, with no picture.

### How it was seen to work

In the debug app of this worktree (pages on port 1442; the window's address was read first), against a
`takes-server` of its own on a Postgres of its own (port 8980, data in `dev-data\refs`; the shared one was not
running), the stand-in (8978, 8979), one window as the owner on its own data folder, web view profile, scratch user
folder, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`. Driven and pictured through the DevTools Protocol only.
The stand-in's key, the projects and the sign-in were set up without the pages' buttons.

- **Before the join, with the real file dialog** (answered with window messages to the dialog of the test app's own
  process): the timing above; the dialog's list of types ("Pictures", "All files"); eight files chosen with "All
  files", six of them refused, each with its own sentence; a video over 200 MB; one file for each frame and for the
  video to edit.
- **Before the join, with files given as the drop event the app core sends, or pasted**: twelve pictures for Kling
  4.0, two refused for the limit; a pasted video and a third picture refused under the two frames; a sound clip
  refused for the edit of a video; a tab left while its three files were arriving (the other tab stayed empty, the
  files were in when the person came back); a photograph stored on its side; the caret at six places against the
  painted text, and a prompt of twenty lines with twelve mentions: both layers the same height, scrolled alike;
  Generate pressed while three new files were arriving.
- **After the join** (drop events only; the dialog was not opened again, so that no window came to the front, and
  the test window was made without the keyboard and put behind the others): ten files at once (`refs-01`,
  `refs-02`); the refusals (`refs-03`); the @ list, the mentions, both cards and the click (`refs-04` to
  `refs-08`); the video in the card playing (its time moved on, muted); Generate (a take was made, and the files
  the stand-in held were the chosen files); the viewer's references in their shapes.

### What is left

- **A picture over 30 MB is taken in and then fails at Generate**: the app's limit is 200 MB for every file, the
  team server refuses a request with a picture over 30 MB, a video over 50 MB or sound over 15 MB ("A reference
  file is too large. ..."). The tile could say so at once if the app knew those limits. `MAX_REF_BYTES` was left as
  it is.
- Not seen: a real drop from Explorer and the dialog after the join; "Use as a reference" from a tile and from the
  Library (they call the same `takePaths`); a tab closed while its files arrive; the app closed while files arrive
  (a kept form drops such entries when it is put back: `swept`); typing with an input method; the first composer
  (the bench) and the browser's sample data, which were only type-checked; a real API.
- Windows keeps the file dialog's history: its lists of lately chosen files hold the test files' names (chosen in
  the real dialog before the join), with a last folder for the test program (`refs-app.exe`). The owner's app
  (`takes-app.exe`) keeps its own last folder.
- **Old tests.** None was run. These will fail until they are brought up to date: `app/src/composer/intake.test.ts`
  (it answers `ref_add_paths` and expects one toast for a refusal), `PromptBox` and composer tests that expect the
  old `addFiles` flow in `takePaths`, and anything that pins the dialog's one filter or the prompt's `placeholder`.
  The Rust tests of `ref_add_path` and `ref_add_bytes` should still hold (those two still make the small picture).

## One company Google Drive as built

Built on 2026-11-24 on branch `v2-company-drive` (from `v2` at 5aee9cc; `v2` at 7281b15 was merged in before the last
checks). It replaces "Each person's own Google Drive as built", which was a misreading. The owner's words: "I want to
use Google drive of our company account as a hub for all of our company data ... this account will not be logged in by
any of our team members i want this account to be embedded in some way so that our team does not have to log in or do
something with it. I dont want each member to have his or her own account for any reason at all." The way the owner
approved:

1. The owner connects the company's Google account one time, in the app. Only the owner ever does this.
2. That sign-in is kept locked on the team server, next to the API keys.
3. When someone presses Send to Drive, the server asks Google for a one-time upload link for each file and gives it
   to the laptop.
4. The laptop sends the file straight to Google. The file never passes through the team server.

Checked with `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json`. No test was written or run. Walked in
the debug desktop app (its pages on a page server of the walk's own, port 1445; each window's address was read first:
`http://localhost:1445/`) against a `takes-server` of the walk's own (database `takes_cdrive`, port 8937; dropped
afterwards), the stand-in provider (8938, 8939), the stand-in for Google and Google Drive (8940) and a program in the
browser's place. Two people, each window with its own data folder, web view profile, scratch user folder,
`TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`: the owner (Olivia Owner, made with `takes-server admin create`) and an
editor (Eddie Editor, invited with `takes-server invite`). The windows were driven with mouse and key events through
the DevTools Protocol (ports 8941 and 8942, the first two of the spare range). In the second half the windows were
started so that they are never shown, because the owner was using the computer; the page runs and is pictured the
same. Made with calls to the walk's own server, not through the pages: the test key, the editor's acceptance of the
invite, the share of one project, and the wrong file ids of point 8. **The real Google was never called and nobody's
browser was opened.** The pictures are `docs/v2/shots/cdrive-01` to `cdrive-19`, of the web view only, at 1600 by 900.

### What a person sees

- **The owner, in Settings: "Company Google Drive"** (nobody else has this part). Not connected: one sentence, "No
  Google Drive is connected yet." and **Connect** (`cdrive-01`). Connect opens the owner's browser at Google; the app
  says "Finish in your browser. Sign in with the company's Google account, not your own ..." with Cancel. Connected:
  "Connected as <address>", "Since <when>, connected by <name>." and **Disconnect** (`cdrive-02`). Disconnect asks
  first: "The files that are in the Drive stay there, and the app still says where they are. Nobody on the team can
  send new files until you connect again." (`cdrive-10`). When Google has ended the sign-in the part says "Google ended
  the sign-in" with **Connect again** (`cdrive-19`).
- **Everyone else has no Google Drive part in Settings at all** (`cdrive-03`), and never sees a Google sign-in for
  Drive. Signing in to the app itself did not change.
- **Send to Drive** is the same button, count, progress line, Stop and Finish as before, with the words "your team's
  Google Drive": "4 files, 5.9 MB. They go from this laptop into the folder Tavio Generator / Dog joints ad in your
  team's Google Drive." (`cdrive-04`), "Sending file 2 of 4 · 2.0 MB of 5.9 MB" (`cdrive-05`), "4 files are in your
  team's Google Drive" (`cdrive-06`). The files of everyone who sends from a project land in that project's one
  folder.
- **While the team's Drive is not connected** the window says "Your team's Google Drive is not connected yet. Ask the
  owner." and has no Send button (`cdrive-11`); for the owner it says "Connect it in Settings." with the button "Open
  Settings" (`cdrive-12`). A send that was running says "Your team's Google Drive is not connected. Ask the owner. This
  send waits and goes on by itself when it is connected." and "Waiting to send 2 files" (`cdrive-16`).
- **Where a file is.** The cloud mark on a tile, the viewer's "Full file" line and the note above another person's
  take say "In your team's Google Drive". **"Open in Drive" and "Open the Drive folder" are shown only to a person the
  link opens for**: the owner always; everyone else only while the project's folder is open to anyone with the link.
  Otherwise the top of the project says the plain words "In Drive" and the viewer has no button (`cdrive-13`,
  `cdrive-15`).
- **"Anyone with the link can view"** is a switch for managers and the owner: in the Send to Drive window of the
  project (`cdrive-14`; a manager has the button for every project that has a folder), and on Production in the small
  menu "Drive folder" at the foot of a project's card (also for a project the manager is not in).
- **Needs you.** For the owner only: "Google Drive needs you to connect again." with "Open Settings" (`cdrive-18`),
  from the team server's word that Google ended the sign-in. For a member: a send that waits for the team's Drive
  ("The send of Dog joints ad to your team's Google Drive waits. ... Ask the owner. The send goes on by itself when it
  is connected.", `cdrive-17`) and a send that stopped keep their row with "Go on".
- **Settings has its heading at the left** like the other pages, and its parts start at the left (the frame builder's
  rule for every page, asked for with this piece).

### How it works

- **Connect** is the desktop sign-in that was there (a loopback address, `state`, PKCE). The owner's app asks the
  team server for the Google client (`GET /v1/drive/client`, the owner only), opens the browser with the permissions
  `drive.file` and `email`, swaps Google's code for the refresh token, hands that token to the server
  (`PUT /v1/manage/drive`) and forgets it. On the laptop it is in the app core's memory for those seconds only:
  never in the Windows keychain, a file, the local database, a log or anything the web view gets.
- **The server proves the sign-in** (it gets an access token with it and reads the account's address from Drive),
  seals it with the master key and keeps it in `drive_accounts`. Access tokens are kept in the server's memory until
  they run out. Neither token is in a log line, an error, `Debug` output, an audit row or an answer (one exception,
  only with the switch below).
- **Send to Drive.** For each file the laptop asks `POST /v1/drive/uploads`. The server checks the take, makes sure
  the folders are there, opens a resumable upload at Google for exactly that file (name, size, type, folder, and a
  mark with the take's id that only the server's own sign-in can write) and answers the upload's address and until
  when it is good. The laptop sends the bytes to that address in pieces of 4 MiB with `Content-Range` and **no
  `Authorization` header**. The address is kept per file in the laptop's database, so after a restart or a lost
  connection the app asks Google how far the upload is (`bytes */<total>`, answer 308 with `Range`) and goes on from
  there. An address Google no longer knows (404), or one that is older than its life, means: ask the server for a
  new one.
- **The laptop is not believed.** When Google has the whole file it answers the file's id and nothing else; the
  laptop says `PUT /v1/generations/{id}/drive` `{file_id}`. The server reads that file's facts from Google with its
  own sign-in and records the link only when it carries the take's mark, is in the folder the upload was opened in,
  has the size and the name of that upload and is not in the bin. Anything else is 409 `drive_wrong_file`.
- **Nothing twice.** A take the server has as "in Drive" is refused (409 `in_drive`, with the link, so the laptop
  marks it done). Before the server opens a second upload for a take it looks whether Google already has the file of
  the first one (the laptop was closed between Google's last answer and its word to the server); if so it records it
  and the laptop sends nothing.
- **When Google ends the sign-in** (`invalid_grant`; every 7 days while the Google app is in "Testing") the server
  marks the account `needs_connect`, uploads are refused with `drive_not_connected`, and the laptops' sends wait and
  ask again every 10 seconds. Nothing is lost. When the owner has connected again they go on by themselves.
- **One Google client for everything**: the Desktop client people sign in with (`TAKES_GOOGLE_SIGNIN_CLIENT_ID` and
  `_SECRET`). `tools/dev/try.mjs` hands the server exactly these from the owner's `dev-data\try\google.txt`, so the
  owner can connect the real company account in the test app.
- **The switch for the one case that is not proven with the real Google** (that an upload address alone is taken
  from another computer than the one that opened it): with `TAKES_DRIVE_UPLOAD_BEARER=1` on the server, the answer
  to `POST /v1/drive/uploads` also has `bearer`, a short-lived access token (good for 20 minutes at least, an hour at
  most), which the app core sends as `Authorization: Bearer` on the upload requests and keeps in memory only. Each
  hand-out is an audit row. The default is off. With the switch off, a laptop that Google asks for a sign-in says
  "Google did not take the file from this laptop. Tell the owner: the team server needs a setting changed." and the
  server's log says which setting.

### Where it is

- **Server.** Migration `0029_company_drive.sql` (adds only): `drive_accounts.company` and `needs_connect_at`,
  `drive_projects.link` and `anyone`, `outputs.drive_account`, the table `drive_uploads`. `crates/server/src/drive/
  company.rs` (new: all the work), `drive/mod.rs` (the Google client, the access token in memory, the locks),
  `drive/google.rs` (the Google calls; it now signs in as the sign-in's client), `http/company_drive.rs` (new: the
  routes; `http/own_drive.rs` is gone). `http/generations.rs`, `library.rs`, `oversight.rs`, `projects.rs`: a take's
  `file` gains `drive_open`, a project's `drive` is the company folder. `config.rs`: `TAKES_DRIVE_UPLOAD_BEARER`.
  `http/pages.rs`: the privacy page and the home page say what is so now. `cli.rs`: `takes-server drive status` and
  `drive disconnect`.
- **App core.** `crates/app-core/src/drive.rs` (rewritten), `remote.rs` (`drive_status`, `drive_connect`,
  `drive_disconnect`, `drive_upload`, and the two that changed), `host.rs` (the old keychain entry goes),
  `door_work.rs` (the agent's sentence). `crates/client-db`: migration `0014_company_drive.sql` (level 13:
  `generations.drive_open`, `drive_files.session_until`), `own_drive.rs`, `rows.rs`, `sync.rs`.
- **Commands** (`app/src-tauri/src/drive.rs`, the same names): `drive_status` -> `{set_up, connected, needs_connect}`
  and, for the owner, `email`, `since`, `by`; `drive_connect`, `drive_cancel`, `drive_disconnect` (the owner);
  `drive_plan`, `drive_send`, `drive_stop`, `drive_progress` (it gained `blocked`, lost the folder);
  `drive_share(id | project, anyone)` -> true or false; `drive_open(link)`.
- **Pages.** `app/src/lib/drive.ts` (`linkOpens`, `useLinkOpens`), `v2/pages/CompanyDrivePart.tsx` (was
  `DrivePart.tsx`), `SettingsPage.tsx`, `v2/project/SendToDrive.tsx` (`DriveButtons`, `FolderButton`, `FolderMenu`),
  `v2/needs.ts`, the words and the link rule in `Viewer.tsx`, `media.ts`, `Tile.tsx`, `actions.ts`,
  `lib/videoActions.ts`, `lib/library.ts`, `LibraryPage.tsx`, `lib/oversight.ts`, `HistoryPage.tsx`,
  `ProductionPage.tsx`; the how-tos "Send a project to Google Drive" and "Connect the company's Google Drive" (owner)
  in `v2/docs/howTo.ts`; sample data in `lib/devDrive.ts` (`?drivenew`, `?driveended`, `?nodrive`, with `?owner` or
  `?editor`).
- **Tools.** `tools/dev/fake-google.mjs` (below), `try.mjs` (words only), `stack.mjs` (`drive-connect` only says
  where connecting is done now). `crates/cli` (`item_get`, `pull`, `takes show`): "in the team's Google Drive", and
  the link only when it opens for everyone; `docs/agent/TOOLS.md` was printed again, `docs/v2/MCP.md` says the same.

### The routes (`crates/server/src/http/company_drive.rs`; all for the app, an agent's token gets 403 `app_only`)

| Route | Who | What |
|---|---|---|
| `GET /v1/drive/status` | everyone signed in | `{set_up, connected, needs_connect}`; for the owner also `email`, `since`, `by`. Never a token |
| `GET /v1/drive/client` | the owner | the Google client and Google's addresses, for the owner's app core. 404 `drive_off` when the server has no Google client |
| `PUT /v1/manage/drive` `{refresh_token}` | the owner | proves the sign-in, seals and stores it; one company account (another one replaces it; the same one again keeps its folders). Audit `drive_connected` (who, the address). 422 `drive_sign_in_refused`, `drive_no_permission` |
| `DELETE /v1/manage/drive` | the owner | forgets the sign-in and tells Google to end it; the files stay. Audit `drive_disconnected` |
| `POST /v1/drive/uploads` `{generation, name, bytes, mime}` with `X-Takes-Device` | a take's maker, from the laptop that has its file | `{upload_url, expires_at}` and nothing else (`bearer` too with the switch). 404, 409 `not_finished`, `no_file`, `in_drive`, `not_on_this_laptop`, `drive_not_connected`, `drive_full`, `drive_limit`, `drive_refused`; 503 `drive_busy`; 422 `no_device`, `bad_request` |
| `PUT /v1/generations/{id}/drive` `{file_id}` | the take's maker | checks the file at Google, records the link, gives the take a new `seq`: `{ok, link, open}`. 409 `drive_wrong_file`. Audit `drive_file`, or `drive_file_refused` |
| `PUT /v1/projects/{id}/drive` `{anyone}` | managers and the owner | sets or removes "anyone with the link can view" on the project's folder at Google: `{anyone, link}`. The project and its takes in that folder get a new `seq`. 409 `drive_no_folder`. Audit `drive_folder_link` |

A take's `file` on every view: `drive` is the link (left out when the file is not in Drive) and `drive_open` says
whether anyone who has the link can open it. A project's `drive` is a list of one entry at most, `{link, anyone}`
(`by` and `by_name` are empty now). An editor is given these and never the company account's address, a token, a
cost or a key.

### Trying it without Google

    node tools/dev/fake-google.mjs --port 8940 --drive <a folder>

with `TAKES_DEV=1`, the sign-in's two client settings and three addresses (see "Google sign-in as built") and
`TAKES_GOOGLE_API_URL=http://127.0.0.1:8940` on the server. The stand-in now plays the company Drive: the token swap,
its renewal and `invalid_grant`, `POST /revoke`, the account's address, folders, a take's mark (`appProperties`) and
its search, a file's facts, the link permission, and uploads that are opened with a token and whose pieces need
none. It writes one line per upload request with whether an `Authorization` header came (never its value), and
`/drive/log` gives the same as a list. New for checks: `/drive/demand?on=1` (an upload address wants a token: the
other case), `/drive/forget` (every open upload is forgotten: 404), `/drive/bin?id=..` (a file or folder goes in the
bin). `/drive/revoke?email=..`, `/drive/slow`, `/drive/break`, `/drive/expire`, `/drive/full`, `/drive/state` are as
they were.

### Choices made where the brief was silent

- **The tables of the first archive are used again** (`drive_accounts`, `drive_projects`, as the brief suggested),
  with a mark `company`: an account the old archive connected from the command line was made with another kind of
  Google client and is never used. Connecting another Google account switches the one before off (its files stay);
  connecting the same account again keeps its folders, links and switches.
- **`file.drive` is always the link and `file.drive_open` says whether it opens for anyone**; the app adds "or I am
  the owner". So the server's views are the same for every reader, and when a manager flips the switch the project's
  takes are given a new `seq`, so every app shows or hides the button within the second.
- **A project's `drive` keeps its shape** (a list), now with one entry: fewer places changed.
- **The server takes the size the laptop names** and does not compare it with the size written down when the take was
  made (a file is what is on the laptop now). The most is `TAKES_MAX_OUTPUT_BYTES` (1 GiB).
- **A folder is checked at Google at most once a minute** (not for every file). One that was deleted or put in the bin
  is made again under the same name; the new one is not open to anyone, and what was in the old one is not sent again
  by itself. Two projects of the same name get "Name" and "Name (2)".
- **A send waits, it does not fail, while the team's Drive is not connected**; "Go on" (Needs you) only makes it ask
  at once.
- **Disconnect also tells Google** that the sign-in is over (best effort).
- **Old test data.** A take that carries a link into a person's own Drive keeps it, and it counts as open for
  everyone, as it was. The per-person folders (`own_drive_folders`) are no longer read, so "Open the Drive folder"
  of the first design is gone from such a project. An upload of the first design that was half done starts again
  into the team's Drive (local migration 0014).
- **The old keychain entry** (`drive|<server>|<person>`) of the signed-in person is removed when the app starts and
  at sign-in.
- **`takes-server drive connect` is removed** (it was the device sign-in of another kind of Google client); `drive
  status` and `drive disconnect` are kept and work on the new storage. `tools/dev/stack.mjs drive-connect` only says
  that connecting is done in the app.
- **`drive/archive.rs` is left in the tree**, switched off, with its tests' helpers; nothing starts it.
- **An upload link is said to be good for 6 days** (Google keeps one for 7); the app asks for a new one 10 minutes
  before that.
- **The owner's own windows** follow the same rules as everyone's; the owner is told the address only in Settings
  and in the browser tab after connecting.
- **An agent** is told `in_drive` and gets the link only when it opens for everyone.

### How it was seen

| | Seen |
|---|---|
| 1. The owner connects | The browser's stand-in was handed Google's address with `scope=.../auth/drive.file email`, a PKCE challenge and the app's loopback address; the tab said "Google Drive is connected. Your team's files now go to the Drive of company.drive@cdrive.test."; Settings said "Connected as company.drive@cdrive.test. Since today, 12:35, connected by Olivia Owner." (`cdrive-01`, `cdrive-02`). The server's row: sealed (86 bytes), `company`, audit `drive_connected` |
| 2. The editor's Settings | no part for Google Drive; the word "Google" is nowhere on the page (`cdrive-03`). The editor's web view asking to connect is answered "Only the owner can connect or disconnect the team's Google Drive."; the server answers the editor 403 on the client, the connect, the disconnect and the link switch |
| 3. The editor sends, never having signed in to any Google | three videos and a picture made in the app: "4 files, 5.9 MB" (`cdrive-04`), "Sending file 2 of 4 · 2.0 MB of 5.9 MB" in the window and at the top (`cdrive-05`), "4 files are in your team's Google Drive" (`cdrive-06`). The stand-in made `Tavio Generator` and `Dog joints ad` in the company's Drive and held the four files, each byte for byte the laptop's. **Its log: 8 upload requests, 0 with an Authorization header** |
| 4. Stop and going on | three more takes, two made 25 MiB: "3 files, 54 MB", "7 files of this project are already in your team's Google Drive and are not sent again." (`cdrive-07`). Stop at 12,582,912 of 26,214,400 bytes: "The last send was stopped. This one goes on from where it stopped.", "Send 3 files again" (`cdrive-08`); it went on from that byte in the same upload |
| 5. Closed in the middle of a file | the app's process was stopped at 8,388,608 of 26,214,400 bytes of the second big file. Opened again: without a press "Sending file 2 of 3 · 39 MB of 54 MB" (`cdrive-09`), and it finished. In all 10 uploads were opened for 10 files, all 10 byte for byte the laptop's, no request with an Authorization header |
| 6. The old keychain entry | an entry of the first design was made by hand for the editor (`drive|http://127.0.0.1:8937|<id>`); after that start it was gone. The walk's server had two entries then, the two app sign-ins, and none for Drive |
| 7. Disconnect, not connected, connect | Disconnect asked first (`cdrive-10`); the stand-in was told (its sign-in ended) and still held the 10 files. The editor's window: "Your team's Google Drive is not connected yet. Ask the owner.", no Send button (`cdrive-11`); the owner's: "Connect it in Settings." and "Open Settings" (`cdrive-12`). Connected again: the same account, its folders kept |
| 8. A wrong file | with calls as the editor: the owner asking for the editor's take 404; from another laptop 409 `not_on_this_laptop`; from the right laptop the answer's fields are exactly `upload_url` and `expires_at`; naming another file of the same folder, and a file that does not exist: 409 `drive_wrong_file` "That is not the file this take was sent as. Send it to Drive again." (two audit rows `drive_file_refused`). The file sent to the link with no sign-in: 200, the answer's only field is `id` |
| 9. Nothing twice after a lost answer | that file was in the Drive and the server not told. The editor's next send of 3 files opened 2 uploads: the server found the third by its mark and recorded it |
| 10. Google ends the sign-in | in the middle of that send (the stand-in's `/drive/revoke`): the editor's window said "Your team's Google Drive is not connected. Ask the owner. This send waits and goes on by itself when it is connected." and "Waiting to send 2 files" (`cdrive-16`); the server told the editor `{set_up: true, connected: false, needs_connect: true}`; the editor's Needs you had the waiting row (`cdrive-17`); the owner's Needs you: "Google Drive needs you to connect again." (`cdrive-18`), "Open Settings", "Google ended the sign-in" (`cdrive-19`), "Connect again". **6 seconds after the owner's press the editor's send had gone on by itself and finished**: 13 files, 13 different names, no upload left open, 13 of 13 takes "in Drive" on the server; the audit row `drive_sign_in_ended` says `invalid_grant` |
| 11. Anyone with the link | the owner's project shared with the editor. Off: the editor's tiles say "In your team's Google Drive", the top says "In Drive", the viewer has no "Open in Drive" (`cdrive-13`). The owner switched it on in the Send to Drive window (`cdrive-14`): the stand-in's folder said so, and "Open the Drive folder" and "Open in Drive" were in the editor's window (`cdrive-15`); each press handed the browser's stand-in the folder's and the file's address. Off again: both buttons gone, the stand-in's folder closed. The same switch from Production's card menu, for a project the owner is not in: on and off, seen in the stand-in and in the editor's window |
| 12. The switch for the other case | server with `TAKES_DRIVE_UPLOAD_BEARER=1`, the stand-in demanding a token: the file arrived, 2 upload requests, both with an Authorization header, one audit row `drive_token_handed_out`. Server without the switch, the stand-in still demanding: "Google did not take the file from this laptop. Tell the owner: the team server needs a setting changed." The stand-in back to normal, "Send 1 file again": arrived, no Authorization header |
| 13. What the editor's side gets and keeps | six answers of the server to the editor (the status, the whole change feed, the library, the projects, the person, the refused client), what the editor's web view is handed (`drive_status`, the project cards, every send) and every file of the editor's data folder (1,423 files, 235 MB, as text and as UTF-16; after point 12): the company's address, an access token's prefix or the stand-in's refresh tokens were in none. The server's log has no token and no upload address |
| 14. A folder in the bin | the folder `Cat food ad` put in the bin at the stand-in; the owner's next file went into a new folder of that name, and the server's record names the new one, closed to "anyone" |
| At the end | both people signed out in the app; every program of the walk stopped by its process number; the database dropped; the data folders removed; no keychain entry of the walk's server left |

### What is left

- **Nothing was tried with the real Google.** Not proven there: that an upload address alone is taken from another
  computer than the one that opened it (the switch above is for the other case); that the take's mark
  (`appProperties`) and its search work with the permission `drive.file`; Google's consent page with the two
  permissions; real limits (a full Drive, the daily limit of about 750 GB, a 1 GB file). The first real connect is
  the owner's.
- **Not seen:** the fallback after a restart in the middle of a file, or with a token that ran out after an hour (the
  app then asks for a new token only: `renew`); a long time without a connection; two people sending into one
  project's folder at the same moment; a manager who is not the owner; `takes-server drive disconnect`; a database
  that still has data of the first design; the owner's own send waiting; "Go on" on a waiting send; History's and the
  Library's "Open in Drive" under the new rule (the code is the viewer's); the words on Production's card right
  after its switch (changed after it was seen, type-checked only); the browser's sample data (type-checked, not
  looked at).
- **A file or folder a person deletes in the Drive** still reads "In Drive" in the app, and after a folder was made
  again the takes that were in the old one still do. Nothing checks the Drive later.
- **The Library's list** learns of a flipped switch when it is read again (when the page opens), not within the
  second.
- **While the team's Drive is not connected nobody can send**, by design; a send waits and asks every 10 seconds.
- **Not built, as asked:** sending every take by itself without a button; fetching a file back from the Drive for a
  teammate; Drive tools in the agent's door.
- **Old tests.** None was run. These will not compile or will fail until brought up to date:
  `crates/server/tests/drive_connect.rs` (the device sign-in is gone), anything that builds `Google` or `Drive` with
  the old client settings, the server's lists of routes, tables and columns, anything that builds `FileAt`,
  `DriveFileBody` or `DriveFolderBody` by hand or compares a take's `file` or a project's `drive` as whole JSON, the
  local database's level (13 now) and the fields of `DriveSend`, `DriveFile` and `DriveProgress`, and page tests that
  pin "your Drive" or "Connect Google Drive".

### What the owner does

1. **Once, in Google's console** (`https://console.cloud.google.com`, the project whose sign-in screen is named
   Tavio Generator; written from Google's own pages, not done here, and the console's words move now and then):
   - APIs & Services > Library: search "Google Drive API", open it, press **Enable**.
   - Google Auth Platform > Data access > Add or remove scopes: tick `.../auth/drive.file` and press Update, then
     Save. (`email` is there already for the Google sign-in.) Add no other Drive permission.
   - Google Auth Platform > Audience. While it says **Testing**: under Test users press **Add users** and add the
     company's Google address, or Google answers "Access blocked" when you connect. In Testing, Google ends the
     sign-in every 7 days and the app then asks you to connect again.
   - **To stop that: press "Publish app"** on the same Audience page, and Confirm. The status becomes "In
     production". The app asks only for permissions Google does not review (`drive.file`, `email`, the sign-in's
     own), so there is no waiting for Google. Publishing wants the home page and the privacy policy on the Branding
     page: they are the team server's `/` and `/privacy`, so the server must be at its public address first.
     Publishing lets nobody new into Tavio Generator.
   - After publishing, connect once more in the app (step 3): a sign-in made while it was still Testing ends after
     its 7 days all the same.
   - (If the company's address is in a Google Workspace and this console project belongs to that Workspace, the
     audience "Internal" does the same with no test list and no publishing.)
2. **On the team server** nothing new is needed for Drive: it uses the Google client that is there for the Google
   sign-in. In the test app (`tools/dev/try.mjs`) that is the client in `dev-data\try\google.txt`.
3. **In the app:** Settings > Company Google Drive > **Connect**, and sign in with the company's Google account, not
   your own. Settings then says "Connected as" with its address. That is all: everyone can press Send to Drive.
4. **If a send ever says** "Google did not take the file from this laptop. Tell the owner: the team server needs a
   setting changed.": set `TAKES_DRIVE_UPLOAD_BEARER=1` on the team server and start it again. (This is the one case
   that could not be tried without the real Google.)
5. To look from the server: `takes-server drive status` says which account is connected, since when, and how many
   files were sent.

## The key guard as built

Built on 2026-11-24 on branch `v2-guard` (from `v2` at 5aee9cc; `v2` at 98c19d7 was merged in before the last walk).
The owner's words: "our server is only going to host the keys ... all of the generation is going to be done on each
individuals computer ... we do need to make sure that our API keys are some how safe when this application is being
installed in peoples devices so thats why i wanted to use cloudflare". Until now the team server handed the laptop the
real API key each time it worked a request. **Now a laptop never holds a key.** The server gives it a sealed key that
only a small key guard can open; the laptop sends its request to the guard; the guard puts the real key on and passes
it to the API. No test was written or run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass.
Nothing was put on Cloudflare. The pictures are `docs/v2/shots/guard-01` to `guard-04`, of the web view only, at
1600 by 900.

### What a person notices

- **Editors: nothing.** Making looks as before. When the guard cannot be reached, a take that has not started says
  "Waiting", and one in the making keeps the percent it had (`guard-03`). Both go on by themselves.
- **Managers:** the Keys page has a yellow line while something is wrong with the guard: "The key guard cannot be
  reached. Takes wait and go on when it works again." with when a laptop first said so (`guard-02`), or "The key
  guard is not set up on the team server. Nobody can make anything until it is." (`guard-04`). The keys themselves
  stay "On": no key is blamed. The line leaves by itself (the page reads again every 10 seconds while it shows).

### Where the code is

| Part | Where | What |
|---|---|---|
| The guard | `guard/worker.js`, `guard/wrangler.toml`, `guard/README.md` | A Cloudflare Worker in plain JavaScript, no packages. It also runs unchanged under Node |
| The local runner | `tools/dev/guard.mjs`; `stack.mjs` (port 8786) and `try.mjs` (port 8796) start and stop it and give their server the two settings | The same `worker.js` on 127.0.0.1, with `ALLOW_LOCAL=1` |
| The adapters | `crates/providers/src/guard.rs` (`Auth`, `Sealed`, `Keyed`, `KeyUse`), `lib.rs` (`build_with`, `key_use`, `ProviderError::Guard`), `revana.rs`, `kie.rs`, `net.rs` | `Auth::Key` for the server's own calls, `Auth::Guard { url, sealed }` for a laptop. `key_use` says which hosts and headers a key is for |
| The team server | `crates/server/src/guard.rs` (settings, sealing, `check`, what managers read), `routing.rs` (`open_for_laptop` seals; the key never leaves it), `work.rs` (`hand_out`, `fresh_guard`, `guard_trouble`), `http/work.rs` (claim, renew, error), `http/keys.rs`, `config.rs`, `cli.rs` (`takes-server guard check`) | `route.key` is gone. `route.guard = {url, sealed, expires_at}` |
| The wire | `crates/core/src/wire.rs` (`WorkRoute.guard`, `WorkGuard`, `WorkAnswer.guard`, `WorkErrorBody.sent`) | |
| The app core | `crates/app-core/src/work.rs` (`Pass`, `through_guard!`, `renew_now`), `manage.rs` (`GuardState`) | Only ever builds with `Auth::Guard` |
| The page | `app/src/v2/pages/KeysPage.tsx`, `app/src/lib/manage.ts` | The line on the Keys page |
| The stand-in | `crates/standin/src/lib.rs` | One log line for each request: `key=ok`, `wrong` or `none`, never the key |

No migration, no new crate (the sealing uses `ring`, which the server already had).

### The contract

It is written in full in `docs/v2/LAPTOP.md`, "The key in the app (rules)" and "The key guard (the contract)", and at
the top of `guard/worker.js`. In short: any method on `<guard>/pass` with `X-Takes-Target` (the API's address) and
`X-Takes-Key` (the sealed key: base64url of a 12-byte nonce and AES-256-GCM cipher text, extra data
`takes-guard-v1`, holding `{v, exp, hosts, set, gen, who}`). The guard takes https targets only, checks the host
against `hosts`, checks `exp`, passes on six request headers, sets the key's headers, never follows a redirect, and
answers its own refusals as `guard_bad_request` 400, `guard_sealed_bad` 401, `guard_expired` 401, `guard_host` 403,
`guard_upstream` 502. The team server needs `TAKES_GUARD_URL` and `TAKES_GUARD_KEY`; without them `claim` answers 409
`guard_off`, "The key guard is not set up on the team server.", and no plain key is ever sent instead.

### The numbers

**Requests through the guard for one take.** On a Revana key: one for the price, one to send it, one each time the
app asks how far it is (every 3 seconds: the server's `poll_every`, handed out as `poll_s`), one for the result's
address, and one for each reference file the API does not have yet (only the upload's ticket: the file itself goes
straight to an address Revana signs). On a Kie key: one to send it, one for each ask, and one for each reference
file (here the whole file goes through the guard). The finished file never goes through the guard. Counted in the
guard's own log: a take of 9 seconds was 7 requests (10 with three reference files), one of about 85 seconds 31.
**A video of about 3 minutes of making is about 63 requests** (60 asks and 3 more; 61 on Kie). That was worked out
from the rhythm, not run for three whole minutes.

Cloudflare's free plan allows 100,000 requests a day: about **1,580 such videos a day**. Because 63 is above 60, a
proposal (nothing was changed): ask every 3 seconds for the first 30 seconds and every 6 seconds after that. A
3-minute video is then about 38 requests (2,600 a day), and a short take feels as quick as today. It is one place:
`poll_every` in `crates/server/src/config.rs`, which would become two numbers.

**The 100 MB limit of one request.** Only one kind of request carries a file through the guard: a reference sent to
a Kie key. The team server refuses a reference above the limits of the key's API at Generate: on a Revana key 30 MB
(picture), 50 MB (video), 15 MB (sound), and those files do not pass the guard at all; on a Kie key 30 MB (picture)
and 15 MB (sound), but **200 MB for a video** (`LIMITS` in `crates/providers/src/kie.rs`). So one case is left: a
reference video between 100 and 200 MB on a Kie key gets past the server. The adapter refuses it on the laptop
before anything is sent ("the reference file is larger than can be sent through the key guard (100 MB)") and the take
fails as an input that cannot be used. Not seen. Kie's own rules for such a video (480p or 720p, 30 seconds at most)
make a file that large unlikely. To refuse it at Generate with the server's own sentence, exactly one number changes:
`LIMITS.video_bytes` in `kie.rs`, from `200_000_000` to `99_000_000`. `MAX_REF_BYTES` (200 MB, the Make form's own
limit in `crates/app-core/src/intake.rs` and `app/src/composer/intake.ts`) was not touched and need not change for
this.

### Choices made where the brief was silent

- **Every answer of the guard is marked** with the header `X-Takes-Guard`: `pass` on the API's own answer, the
  guard's code on its own refusal. An API's own 401 and the guard's 401 can then never be mixed up, and an answer
  with no mark is known to come from Cloudflare itself.
- **A host in `hosts` is written with its port** when the port is not the usual one (`127.0.0.1:8928` in
  development; nothing changes for a real API).
- **A renewal writes no audit row.** A claim and a reroute write `key_handed_out`, now with `sealed: true` and
  `sealed_until`. A renewal (every 40 seconds) brings a fresh sealed key for the same hand-out.
- **A take never fails because of the guard.** It waits, asked again every 15 seconds, with no attempt spent, no
  fault noted on the key and no move to another key. One case ends a take: a create that may have been passed on to
  an API that takes no idempotency key (Kie) is `submit_unknown`, exactly as a lost connection was before.
- **"May have been passed on"** is said by the laptop (`sent`): yes for `guard_upstream`, a connection that broke
  after it was made, a time-out and a 5xx of Cloudflare itself; no for the guard's other refusals, a connection that
  could not be made and a 4xx of Cloudflare itself.
- **Where managers read it:** the Keys page, from `GET /v1/admin/keys` (`guard: {set_up, problem, since}`). What the
  laptops said is kept in the server's memory (a laptop that waits says it again every 15 seconds; a note that is not
  repeated for 2 minutes is dropped; the first request that gets through clears it), and each new trouble is an
  audit row `guard_trouble`. Needs you has no row for it: that page was another builder's.
- **Rows are not marked "Waiting for its laptop"** while the server has no key guard: they wait for the server.
- **`takes-server guard check`** and one line at the server's start ("the key guard is at ...", or a warning).
- **Too large is not "wait":** when Cloudflare itself answers 413, the take fails as an input that cannot be used.
- **The price call:** trouble of the guard there is told at once and the take waits. Before, any error of the price
  call was passed over.
- **The development secret:** `stack.mjs` makes a new one at every `up`, in memory only. `try.mjs` keeps it in
  `dev-data/try/server/guard.key` and makes a new one whenever neither its server nor its guard runs.
- **`takes_providers::build` stays** for the server's own calls; `build_with` takes the `Auth`.
- **An app from before this change gets no work from a server with it** (it cannot read the new answer), and gets no
  key either. Apps and server must be updated together: the update deadline is the tool for that.

### How it was seen to work

In the debug desktop app of this worktree (its pages on port 1446, read through the DevTools Protocol), against a
server of the walk's own (database `takes_guard`, port 8927; dropped afterwards), the stand-in API (8928, files 8929)
behind the local guard (8931), two people each with their own data folder, web view profile and scratch user folder:
the owner (Olivia Owner) and an editor who joined with an invite (Eddie Editor). The two keys were added with
`takes-server provider add` (one in Revana's shape, one in Kie's), and the owner was put on the Kie key and taken off
it again in the walk's database (the keys' labels were changed there too, for the pictures). Everything below was
seen before the join with `v2`, in both windows. After the join these were seen again, in the owner's window: point
1 on the Revana key, point 2's answer of `claim` and its search of the files, and points 3, 4, 6, 7 and 8. The Kie
key (a file through the guard), the editor's window, the record of what the pages receive and points 5 and 9 were
seen before the join only. `guard-01`, `guard-02` and `guard-04` are of the joined app; `guard-03` is from before.

1. **Made through the guard.** A video from a prompt, a picture from a reference picture, a video with three
   reference files (`guard-01`). The guard's log has one line for each call (time, generation, person, host, status).
   The stand-in's log says `key=ok` on every call to the API and `key=none` on every call to the file host: the
   reference files of a Revana key went up with no key, and every finished file came down with no key. On the Kie
   key the two reference files went through the guard (`POST /api/file-stream-upload key=ok`).
2. **The laptop has no key.** The answer of `claim`, asked by a second "laptop" over plain HTTP with the owner's
   sign-in: `route` has `account, provider, base_url, upload_base, guard, options, local_ok`; `guard` is `{url,
   sealed (316 characters), expires_at}`; no field named key, and the key's text is not in it. The key's text, the
   guard's secret and the server's master key were looked for, as text and as UTF-16, in both data folders (with
   their web view profiles and scratch user folders) and every log: 2,568 files, 234 MB, none found (one folder of
   Windows' own could not be opened). Everything the
   app core handed the pages during takes was recorded (260 things in the owner's window, 150 in the editor's): no
   key, no sealed key, no guard address; the editor's held no API name, price or key word at all.
3. **A sealed key that runs out.** With `TAKES_GUARD_SEALED_S=5` and a take of 85 seconds: six times the guard
   answered 401 `guard_expired`, each time the same call passed within 20 milliseconds (the app had renewed),
   and the take finished with no attempt spent and no trouble noted.
4. **Refusals.** A sealed key changed by one character: 401 `guard_sealed_bad`. The file host and a host on the
   internet as target: 403 `guard_host`. `GET /health`: `{"ok":true}`. A renewal answered another sealed key.
5. **A guard with another secret.** `takes-server guard check` said "The key guard cannot open what the team server
   sealed: the two do not have the same secret.", a take on the Kie key waited (queued again, nothing sent), the Keys
   page said the same sentence, and with the right guard back the take was made.
6. **The guard stopped in the middle.** A take in the making stayed at its percent, a new one said "Waiting"
   (`guard-03`), the owner's Keys page showed the line (`guard-02`), the audit log got `guard_trouble`
   (`guard_unreachable`), both keys stayed without a fault. With the guard back both takes finished within half a
   minute, attempt 0, and the line left the Keys page.
7. **A server without the two settings.** Its start says so; `claim` answers 409 `guard_off` with the sentence; the
   editor's take says "Waiting"; the Keys page shows `guard-04`. With the settings back the take was made.
8. **`takes-server guard check`** with the right secret: "The key guard answers and opens what this server seals."
9. **Another key.** A take whose first API was busy three times was moved to the Kie key (`key_handed_out`, why
   `reroute`, `sealed: true`) and made there with the new sealed key.

In all 23 hand-outs, every one `sealed: true`.

### What is left

- **The Worker runs on Cloudflare since 2026-11-24** ("The guard on Cloudflare, as put there", below) and was
  checked there with made-up keys. With a real API key nothing was sent through it yet: check a picture and a video
  from the app, and above all a reference file to a Kie key, which is the one large body that is streamed through.
- `stack.mjs` and `try.mjs` were changed and parsed (`node --check`) but not run: this worktree has no Postgres of
  its own, and `try.mjs` is the owner's. The walk's own stack started the same `guard.mjs` in the same way.
- Not seen: Cloudflare's own answers (too large, the day's requests used up): written from its documentation; a
  reference above 100 MB on a Kie key; the app closed in the middle of a take and opened again; the guard away for
  hours; a take of three whole minutes; a real provider.
- **While a laptop holds a sealed key it can send requests of its own** to the same API through the guard, for up to
  10 minutes: the guard protects the key, not the spending. A list of allowed paths in the sealed key would narrow
  that. The guard's address is open to anyone: junk sent to it is refused, but counts toward the day's 100,000.
  Cloudflare's own rate limit rules could stop that; none is set up.
- Needs you has no row for the guard, and an agent has no tool that says its state.
- The rhythm of asking was not changed (see the numbers).
- **Old tests.** None was run, and which old test targets still compile was not checked. Tests that pin
  `route.key`, the settings list of the server, the fields of `key_handed_out`, a `match` over every
  `ProviderError`, or `open_for_laptop` with two arguments will need the new shapes.

### Putting the guard on Cloudflare

The steps for the owner are in `guard/README.md`, in plain words. In short:

1. Make the secret once: `node -e "console.log(require('crypto').randomBytes(32).toString('base64'))"`.
2. In the Cloudflare dashboard: Workers & Pages > Create > a plain Worker named `tavio-key-guard` > Edit code > paste
   `guard/worker.js` > Deploy. (Or, in the folder `guard`: `npx wrangler login`, `npx wrangler deploy`.)
3. Give it the secret: Settings > Variables and Secrets > Add > type Secret, name `GUARD_KEY` > Deploy. (Or `npx
   wrangler secret put GUARD_KEY`.)
4. Open `<the guard's address>/health`: it shows `{"ok":true}`.
5. On the team server set `TAKES_GUARD_URL` (the guard's address) and `TAKES_GUARD_KEY` (the same secret), start it
   again, and run `takes-server guard check`.
6. Make sure every app is the version that knows the guard (set an update deadline).

### The guard on Cloudflare, as put there (2026-11-24)

The owner said "Yes, put it there". It was done through Claude's connection to the owner's Cloudflare account (the
API), not with `wrangler`: nobody is signed in to `wrangler` on this computer.

**What is there.** One Worker, `tavio-key-guard` (compatibility date 2025-06-01), with one secret, `GUARD_KEY`, at

    https://tavio-key-guard.<your-subdomain>.workers.dev

The account had no name for workers.dev addresses. That is a change to the account that had not been named before,
so a subdomain (`<your-subdomain>`) was chosen first. Preview addresses are off. There is no route, no custom
domain and no website on the account, and no log is kept (observability is off). Nothing was bought: a new Workers
account is on the free plan. (The billing page cannot be read through the connection.)

**The same file.** Before it sent anything, the upload compared its text with the committed `guard/worker.js`: the
SHA-256 of the file as git stores it (LF line ends, 8,736 bytes) starts `3f561a20` and ends `818aaba6`, and the
upload stops when it differs. On this computer the file has CRLF line ends, so the file's own hash is another one.

**The secret was never shown.** It was made by a key exchange (ECDH P-256, then SHA-256 with a label) between this
computer and the code that did the upload. So the secret itself was in no message, no tool output and no log; the two
sides compared a short tag of it. It is on Cloudflare as `GUARD_KEY` and in `dev-data/live/guard.key` on this
computer (ignored by git; one line, base64 of 32 bytes), and nowhere else. `tools/dev/guard-exchange.mjs` is this
computer's half and says what the other half does. The secret is worth as much as the API keys: with it and one
sealed key from a laptop the API key can be read. The team server will need it as `TAKES_GUARD_KEY`. Cloudflare never
shows a secret again: if the file is lost, make a new secret (`guard/README.md`, "Change the secret later").

**Checked there** with `tools/dev/guard-live-check.mjs`: 16 calls with sealed keys made on this computer the way the
server makes them. No API key is in any of them; the targets are example.com and the echo page httpbin.org.

| Call | Answer |
|---|---|
| `/health` | 200 `{"ok":true}` |
| another path; `/pass` without the two headers | 400 `guard_bad_request` |
| a rubbish sealed key; one made with another secret; a good one with one letter changed | 401 `guard_sealed_bad` |
| a sealed key for no host (what `guard check` sends); an address that is not on the key's list | 403 `guard_host` |
| a sealed key that ran out a minute ago | 401 `guard_expired` |
| plain http; `http://127.0.0.1`; a name and password in the address | 400 `guard_bad_request` (`ALLOW_LOCAL` is off there) |
| a good sealed key for example.com | 200, marked `pass`, the page comes back |
| a made-up `Authorization` in the sealed key, sent with the laptop's own `Authorization`, `Cookie` and an `x-` header | the echo page saw the sealed one only; no `X-Takes-*` header arrived |
| a POST with a JSON body | arrived whole |
| a redirect | came back as 302 with its `Location`, not followed |

`takes-server guard check`, built from this code, against that address: with the secret from the file "The key guard
answers and opens what this server seals."; with a made-up secret "The key guard cannot open what the team server
sealed: the two do not have the same secret."; without the two settings "The key guard is not set up on the team
server." The command no longer opens the database first (`cli.rs`, `guard_check`): it can be run before the database
is up, and here it ran with no database at all.

**What an API sees from the guard.** These headers: `accept`, `accept-encoding`, `authorization` (from the sealed
key), `cdn-loop`, `cf-ew-via`, `cf-ray`, `cf-visitor`, `cf-worker`, `host`, and the others of the guard's short list
when the laptop sends them. `cf-worker: <your-subdomain>.workers.dev` tells the API that the request comes from a
Cloudflare Worker, and it comes from Cloudflare's addresses, not from the laptop's. An API that refuses such requests
would refuse every take. **Kie and Revana accept them** (`tools/dev/guard-api-check.mjs`, 2026-11-24; the owner said
"test things if it is free"): the free balance question, asked straight and through the guard, got the same answer
on both roads. With a made-up key: each API's own "wrong key" (Kie: 200 with code 401 in the body; Revana: 401), and
Kie's upload host its own page. With the owner's real Revana key (read by the tool from `dev-data/live/.env`, never
printed): 200 and the same balance on both roads.

**Not checked there.** A take made through it (with a real key only the balance was asked); a large body (a
reference file to a Kie key); Cloudflare's own
answers (413, the day's requests used up); the app or a team server working through it. The try app keeps its own
local guard: its stand-in API is plain http on this computer, which the guard on Cloudflare refuses.

**To put a changed `worker.js` there.** `npx wrangler deploy` in `guard/`, or the dashboard's "Edit code": both keep
the secret. An upload through the API must say `keep_bindings: ["secret_text"]` in its metadata, or send the secret
again: without either the Worker loses `GUARD_KEY` and refuses everything with `guard_sealed_bad`. Afterwards run
`guard-live-check.mjs` and `takes-server guard check` again.

## The project page, second round (2026-11-24)

Built on 2026-11-24 on branch `v2-project2` (cut from the prepared commit a6bc8c0), after the owner tried the
app and sent a list of screen changes. This is the part of that list about the project page and the Projects page.
Only the web view changed (no Rust, no server, no command), and only in the project page's own files:
`app/src/v2/project/`, `v2/pages/ProjectsPage.tsx`, `state/locks.ts`, `lib/manifest.ts`, `lib/mentions.ts` and
`composer/`. No test was written or run; `npx tsc --noEmit -p tsconfig.json` passes. The pictures are
`docs/v2/shots/proj2-01` to `proj2-19`, of the web view only, at 1600 by 900 (`proj2-01` and `proj2-02` at 1600 by
1000, so that the whole Make form is in one picture).

### What a person sees

1. **The locks are in the headings.** Every setting's lock left its list and stands at the right end of the setting's
   heading: Duration, Aspect ratio, Quality (Size for a picture). It is a small Google lock, 14 px. Open: a quiet
   outline (`proj2-01`). Closed: the filled lock, orange, on a light orange plate (`proj2-02`). Under the pointer it
   says what a press does: "Lock the quality. Nothing changes it until you press this lock again.", "The quality is
   locked at 720p. Nothing changes it. Press to unlock." (`proj2-06`).
2. **"Model" and "How to make it" have a lock too.** A locked model's list cannot be opened. With a locked way the
   other ways step back (dimmed) and a press on them does nothing. Nothing else changes them either: another tab, a
   new tab's empty form, the other side (Video, Picture) and back, an old take put back with "Use the prompt and
   settings again", a manager's change, closing the app and opening it again. Each side has its own two locks, and
   each person their own, like the settings' locks.
3. **When a locked model or way cannot be kept**, nothing is sent. One plain line stands under "How to make it" and
   the same line above Generate, which is off (Ctrl + Enter sends nothing):
   "Kling 4.0 cannot edit a video. You locked this way of making: unlock "How to make it" to change it, or pick
   another model." (`proj2-08`), or "Your locked model, Veo 9, is not offered now. Unlock the model to use another
   one." (`proj2-19`). The list of models says it before the model is picked: "Cannot edit a video (your locked way
   of making)" (`proj2-07`).
4. **A mention is a small box with its name only** (`proj2-03`): "@Video1" in orange (#CF6116), "@Image1" in green
   (#199E70), sound in the light paper tone, each on a tint of its colour with a thin edge. The small picture inside
   the mention is gone. The box has the same room left and right (3 px). The names under the reference tiles have the
   same colours, and so have the mentions in the list and in the viewer's details. As before: the pointer on a
   mention opens its card, the video playing or the picture, in its true shape (`proj2-04`, `proj2-05`), and a click
   takes the mention out of the prompt.
5. **Every tile says picture or video**: a small picture icon or film icon in the tile's bottom left corner, white on
   a dark see-through plate with a light edge, so it reads on a bright picture and on a dark one (`proj2-09`). An item
   that is waiting or failed has it too. The rows of the list have the same mark on their small picture
   (`proj2-11`). Under the pointer, a tile's length stands beside the mark.
6. **All / Pictures / Videos** stands above the gallery, beside Filter (`proj2-10`). The count says what is shown
   ("2 videos"). Each tab keeps its own choice for its project.
7. **In the viewer the picture or video has the whole height of the panel** (`proj2-12`, `proj2-14`, `proj2-15`): in
   its true shape, never cut, with its blurred self in the room that is left. The buttons (Show in folder or
   Download, Use as a reference, More) stay under it, always in sight. **Details** is one button at the top of the
   viewer: a press lays the prompt, the references and the settings (with who and when) over the picture
   (`proj2-13`), another press takes them away.
8. **A right click on a project** on the Projects page has "Share with people" and "Send to Drive" under Open and
   Open in a new tab (`proj2-16`), with the same two dialogs as the top of the project's page. A person who may not
   share a project gets "People in this project" there.
9. **Share with people, and Send to Drive, say what they are.** The Share dialog is named "Share with people" and
   says "To put its files into Google Drive, use Send to Drive."; the Send to Drive window says "To give the project
   to a person on the team, use Share with people." With nobody else on the team the Share dialog says "You are the
   only person on the team. There is nobody to share this project with yet. Invite people on the People page; then
   you can share it here." with the button "Open People" for a manager (`proj2-17`); an editor reads "A manager can
   invite people to the team." The words "Everyone already has it" are gone.
10. **Every dialog of these pages closes on a click beside it**: Share with people, Send to Drive, Rename the
    project, New project, Save to the library, and the two questions "Remove this from your gallery?" and "Take this
    out of the library?".
11. **Every icon of these pages is a Google icon** (Material Symbols, the rounded set).

### Where it is

- **`v2/project/Lock.tsx`** (new): `LockMark`, the small lock (a plain button with `ui/Sym`, a tooltip of the design
  system), and `LockHead`, a heading with its words at the left, a value in words when given (the slider's "10s"),
  and the lock at the right end. Its look is in `project.css` (`.pj-lock`, `.pj-lockhead`, `.pj-ways.is-locked`).
- **`v2/project/Settings.tsx`**: each setting is a `LockHead` over a list or a slider whose own label is hidden.
- **`state/locks.ts`**: beside the settings' locks, `picks` holds for each side the locked model (its id, and its
  name for the sentence when it is no longer offered) and the locked way (`toggleModel`, `toggleWay`). They are kept
  with the settings' locks under `takes.locks.<person>`. `settle`, which already runs after every change of the form
  or of a lock, first puts the form back on the locked model (`pickModel`) while that model is offered, then on the
  locked way (`pickWay`) while the model has it, then lays the locked settings in as before. So whatever moved the
  form (a tab's form put back, a new form, `loadFrom`, a manager's change) is undone before the screen is drawn
  again. `lockKept` also answers for the model and the way, so "Use again" says "Your locked settings stayed as
  they are." then.
- **`lib/manifest.ts`**: `Pins` (the locked model and way of a side), `pinStop` (the sentence when one of them
  cannot be kept), and `heldStop`, `heldMiss` and `toRequest` take the pins: the request stops with that sentence
  before anything else. `composer/useGenerate.ts` hands them over.
- **`v2/project/MakePanel.tsx`**: the two headings with their locks, the read-only model list, the line `#make-pinned`.
- **`v2/project/PromptBox.tsx` and `project.css`**: the mirror paints a mention as one `mark` with its name and the
  class of its kind (`is-video`, `is-image`, `is-audio`). The box's padding is taken back by its margin, so it takes
  no room and the textarea and the mirror still lay the text out alike. The prompt's own font for the '@' (the wide
  place of the small picture) is gone, with its `@font-face`. `lib/mentions.ts` got `mentionKind` (the kind read
  from a mention's word, for the list and the viewer, which have no file at hand).
- **`v2/project/Tile.tsx`, `ListView.tsx`**: the mark `.pj-kind`, from the size byte the tile already had.
- **`v2/project/kindFilter.ts`** (new): the choice of All, Pictures or Videos, kept in the app's memory by tab and
  project, and `onlyKind`, which cuts the shorter list out of the packed list the gallery already has (the records
  of the other kind are left out, the count in the header is set, and the result is read like any list). Nothing is
  asked of the app core again, and `state/history.ts` is not touched. `Gallery.tsx` shows the cut list; the arrow
  keys of the list view walk it too (`ProjectPage.tsx`).
- **`v2/project/Viewer.tsx`, `Player.tsx`**: the viewer is a header (the kind, Details, Close), the stage that takes
  all the height that is left (`.pj-view-stage`, `.pj-stage.is-full`), the details laid over the stage when open
  (`.pj-view-details`), and a footer with the buttons. A note about where the full file is, or that the item was
  removed, stands above the stage only when there is one. `Player` got `isFull`.
- **`v2/pages/ProjectsPage.tsx`**: the menu's two new lines; it opens `ShareDialog` and `SendDialog` (now exported
  from `SendToDrive.tsx`) itself.
- **`v2/project/Ask.tsx`** (new): the short question with Cancel and the answer, built on the design system's dialog.
  The design system's own alert dialog cannot be closed by a click beside it, so `RemoveAsk.tsx` and the question in
  `LibraryAsk.tsx` use this one.
- **`v2/project/icons.tsx`** (new): every Google icon these pages draw, once: the drawings (`raw`, for `Sym`) and
  the same as icon components for the design system's parts that take one (a button's `<Icon icon={...} />`, a menu
  line, a text field). `composer/Icon.tsx` (new) gives the first composer the same icons under its old names.

### Choices made where the brief was silent

- **A locked model or way is put back, not laid over.** A setting's lock lays its value over the form. A model
  cannot be laid over a form of another model (its files, its ways, its settings differ), so the form itself is
  moved back at once. The prompt, the files and the settings stay.
- **A locked model that is no longer offered** keeps its lock closed and its name in the sentence; the form shows
  the model the managers' change moved it to, and sends nothing. When the model is offered again, the form goes
  back to it by itself.
- **The mark of the kind is in the bottom left corner.** The top left has the word "Removed" and the day that floats
  over the wall, the top right the mark of where the full file is.
- **All / Pictures / Videos is not counted as a filter**: Filter's number and "Clear filters" do not know it. It is
  kept while the app is open, not after it was closed.
- **A new take of the other kind is not shown while the gallery shows one kind** (a video made while "Pictures" is
  on appears with "All").
- **The '@' stays in the mention's name** ("@Video1"): it is what the prompt holds and what is sent.
- **The details lie over the picture**, not beside it: the viewer is narrow. They stay open while the arrows move
  through the gallery, and are closed each time the viewer is opened.
- **The viewer starts 416 wide** (was 400), so its three buttons are one row. A width the person dragged is kept.
- **"Send to Drive" is offered to a manager and the owner on every project**, at the top of the project and in the
  right-click menu, also while the team's Drive is not set up or not connected; the window then says what is
  missing ("Google Drive is not set up for this team yet. The team server needs its Google settings first. ...", or
  "Connect it in Settings." with its button). The owner looked for this and found only Share. Editors have it as
  before: once the team's Drive is set up (in the menu), and at the top of a project that has full files of theirs.
- **"You are the only person on the team"** is said when nobody can be picked and nobody else is in the project.
- **A dialog that is saving stays** until the answer is there: Rename, New project, Save to the library, a change in
  Share with people. Send to Drive can be closed while files are sent; the send goes on, as before.
- **The design system's own small icons** (the arrow of a list, the cross of a dialog, the dots of More) come from
  the theme, not from these files, and were left to the frame's builder.

### How it was seen to work

- **In a browser on sample data** (a page server of the walk's own on port 1447, a browser with no window and its
  own profile, driven through the DevTools Protocol): each piece while it was built, the menus as a manager and as an
  editor (`?editor`), and that an editor's page shows no cost, price, API or key word.
- **In the debug desktop app of this worktree**, built with `TAURI_CONFIG` naming port 1447 (the window's address was
  read first: `http://localhost:1447/`) and a window that is never shown, because the owner was using the computer
  (`visible`, `focus` and `skipTaskbar` in the same `TAURI_CONFIG`; the page runs and is pictured the same). Against
  a stack of the walk's own: `takes-server` on 8987 with the database `takes_proj2` (dropped afterwards), the
  stand-in provider on 8988 and 8989 (all four models routed), a local key guard on 8990, one window as the owner
  (Olivia Owner, made with `takes-server admin create`) with its own data folder, downloads folder, web view
  profile, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`. The four ports were taken, so the web view chose its own
  DevTools port (`--remote-debugging-port=0`, read from its profile). Driven with mouse and key events through the
  DevTools Protocol only. The project's Postgres (54329) was running and was only used for the walk's own database.
  No real provider, no real Google and no `claude` was called.
  1. **The form**: two videos (9:16 and 16:9, Seedance 2.5) and two pictures (Nano Banana 2.1) were made through the
     key guard. The five locks open, then closed (`proj2-01`, `proj2-02`), the tooltip (`proj2-06`).
  2. **A locked model**: Kling 4.0 locked. A press on its list, and Down and Enter on it: nothing opened. "Use the
     prompt and settings again" of a Seedance 2.5 take: the prompt came back, the model stayed Kling 4.0, the toast
     said "... Your locked settings stayed as they are." The Picture side had its own open locks; back on the Video
     side: Kling 4.0, locked. A new tab on the same project: Kling 4.0, locked.
  3. **A locked way**: a press on another way did nothing. "Edit a video" locked under Seedance 2.5, then Kling 4.0
     (it has no such way): the line, Generate off, Ctrl + Enter made nothing (`proj2-07`, `proj2-08`). A Seedance
     take made from a prompt put back: the model went to Seedance 2.5 (its lock was open), the way stayed "Edit a
     video".
  4. **Closed and opened**: Kling 4.0 and "Start and end frame" locked, the window closed like a click on its X (a
     close message to the walk's own window) and the app started again: both were there, locked. (After the app was
     ended by force instead, the web view had not yet written its storage and the locks were gone: that is the web
     view's own delay, and the same for everything the app keeps there.)
  5. **A model that is not offered**: the kept lock was set by hand to a model the team does not have, and the pages
     loaded again: the line, Generate off (`proj2-19`); the lock opened: the line left.
  6. **The mentions**: a video and two pictures put in with "Use as a reference"; "@Image1", "@Video1" and "@Image2"
     in a prompt (`proj2-03`): 3 px left and right of each, the textarea's and the mirror's text the same height; the
     cards (`proj2-04`: the video's time moved on; `proj2-05`); a click on "@Video1" took it out, the file stayed,
     and an '@' typed there opened the list.
  7. **The gallery**: four marks, two of each kind (`proj2-09`); Videos: 2 videos; Pictures: 2 pictures; a second
     tab on the same project showed all four while the first still showed the pictures; the list (`proj2-11`).
  8. **The viewer**: the stage was 415 by 671 in a panel 671 high for the tall video, the wide video and the picture
     (each `object-fit: contain`); the video played; Details open and closed, also while another item was picked;
     Escape closed the viewer.
  9. **The dialogs**: the right-click menu, Share with people with one person on the team, Send to Drive (the
     walk's server has no Google part, so its window said so) (`proj2-16` to `proj2-18`). A click beside it closed
     each of: Share with people, Send to Drive, Rename the project, New project (after typing in it), Remove from my
     gallery (the item stayed), Save to the library.

### What is left

- **Not seen**: a manager switching the locked model off on the Models and APIs page (the state was set by hand
  instead); a dialog held open while it saves (the stand-in answers at once); a sound file as a reference, so the
  mention of a sound clip was not seen; an editor's window of the desktop app (the editor was seen in the browser
  only); the light theme; another person's take in the viewer (the note above the stage); a real drop of a file.
- **The first composer** (the bench and the first project page) got the Google icons through `composer/Icon.tsx`.
  It was type-checked only. Its old style sheet sizes some icons by `svg.i`, which no longer matches: an icon there
  is 16 px everywhere.
- **Old tests.** None was run. These will need the new shapes: tests of `PromptBox` that look for the small picture
  in a mention, anything that finds an icon by its heroicon, tests of the Share dialog's old words, of the alert
  dialogs of Remove and of the library, and of the viewer's old order (the prompt and the settings are only in the
  page while Details is open).
- **The choice of All, Pictures or Videos is not kept after the app was closed**, and Claude's `ui_show` cannot set
  it. `ui_show` fills no Make form at all today (the project page reads no filters), so there is nothing of it that
  a lock would have to hold against.
- **The mention's box touches its neighbours closely**: it may not take room of its own, so it has 3 px inside and
  about 1 px of the space outside. More air would need wider spaces in the whole prompt.
- **The dialogs' padding** was left alone: the frame's builder changes it in the theme.
- `astryx doctor` was not run (nothing was built for release).
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1447 until it is built again.

## The frame and the look, second round (2026-11-24)

Built on 2026-11-24 on branch `v2-look` (from the prepared commit a6bc8c0), from the owner's list after trying the
app: the frame, every dialog, the colours and the font of FlowPilot, Google's icons, and the app icon. A second
builder did the project page at the same time; nothing in `app/src/v2/project/`, `ProjectsPage.tsx`, `app/src/state/`
or `app/src/composer/` was touched here. Web view, the theme and the icon files only: no Rust was changed. No test
was written or run. `npx tsc --noEmit -p tsconfig.json` passes, a production build of the pages passes, and
`npx astryx doctor --built` on it has no failed check. The pictures are `docs/v2/shots/look-01` to `look-13` (the web
view of the debug desktop app, 1600 by 900) and `look-icon-a`, `-b`, `-c`, `-sizes`.

### What a person sees

1. **The left menu takes the whole height of the window**, from the very top. The row of tabs starts to the right of
   it and lies above the page only (`look-02` closed, `look-03` open, `look-04` seventeen tabs). Kept from before: the
   menu is closed at every start, its button is the first thing in it, the frame is one tone and the page a darker
   one, tabs like a browser's, nothing wraps. New: the page has a thin edge at its top and left, and the open tab sits
   on that edge with no line under it, so it reads as the top of its page. The lines "Update by ..." and "Shown by
   your agent" are now inside the page's box, under the tabs, and no longer push the menu down.
2. **Every dialog has 24 px of room on all four sides** (25 with its new thin edge): the title, the close "x", the
   fields and the buttons. The title has room above it, the text under a title has room, and the close "x" is on the
   title's line (`look-05` "Save to the library", `look-06`, `look-07`, `look-08`). It is one change in the theme, so
   it reaches the dialogs of the project page too, with none of their files touched.
3. **A click beside a dialog closes it**, in every dialog of the pages built here (Keys: add, replace; People: invite,
   reset link, key; Settings: password), and in every question of the whole app ("Remove this?", "Give up?", "Take
   this out of the library?", "Disconnect?"). Never while it saves.
4. **FlowPilot's accents and font.** Green `#199E70` is the colour of the main button, of what is selected (a menu
   item, a tab's page, a way, a tile, a switch, the focus ring) and of "it worked". Orange `#CF6116` is a warning.
   Ember `#D95926` is danger: the button of a question that removes something, an error message. Text on a green,
   orange or ember fill is the dark page tone, as in FlowPilot. Words are FlowPilot's paper `#ECEBE6` and muted
   `#A9A69E`. The font is Geist, headings in semibold. **No background colour was changed** (page `#0b0d0e`, frame
   `#15191b`, read back in the desktop app).
5. **Google's icons** (Material Symbols, rounded): the menu, the tabs, every page built here, and the design system's
   own icons (the "x" of a dialog, the arrow of a list, the search glass, a banner's mark). The page that is open has
   the filled shape of its icon, in green.
6. **The app icon.** Three drafts (`look-icon-a`, `-b`, `-c`; `look-icon-sizes` shows each at 256, 64, 32 and 16 px
   on a dark and a light taskbar colour). Draft A is installed: TAVIO in tall green letters (the font Anton) on a dark
   tile, with an orange line under it. At 48 px and under the icon is one big T in the same font, because a word
   cannot be read that small. The sign-in page shows the same icon in place of the old sparkle.

### Where it is

| What | Where |
|---|---|
| The frame | `app/src/v2/Frame.tsx` (the shell has no top row any more: the tabs, the two lines and the page are one column beside the menu), `TabBar.tsx` |
| The pages' names and icons | `app/src/v2/pages.ts` (`icon`, and `iconOn` for the open page) |
| Dialogs: the room | the theme (the commands below) |
| Dialogs: a click outside | `app/src/v2/dialogs.ts`: `useSaving()` for a form dialog, `closeAsksOnOutsideClick()` for every question (called once in `main.tsx`); `KeysPage.tsx`, `PeoplePage.tsx`, `PasswordRow.tsx` |
| Colours, font | the theme; `main.tsx` loads `@fontsource-variable/geist` |
| Icons | `<Sym>` where a file draws an icon at a size it names; `app/src/v2/symIcon.tsx` where the design system sizes the icon itself (`symIcon(svg)`: a button's icon, a menu item's, a field's start icon) and for the design system's own built-in icons (`googleIcons`, put into the theme object in `main.tsx`) |
| The app icon | `app/src-tauri/icons/` (written by `npx tauri icon`), `app/src-tauri/icon-drafts/` (the 1024 px pictures, their SVG sources, `use.mjs`, `draw.mjs`); `app/src/v2/SignIn.tsx` |

### The theme editor's commands

All run in `app/`, each as `npx astryx experimental theme editor set tavio ...`, in this order:

    --spacing-4 1.5rem --on dialog                          the sides and the foot of a dialog: 16 px, now 24
    padding-top 10px --on dialog-header-title-block         the title: 24 px from the top
    padding-bottom 6px --on dialog-header-title-block       room between the heading and the fields
    margin-top 4px --on dialog-header-end-content           the close "x" on the title's line
    border "1px solid var(--color-border)" --on dialog      a thin edge
    margin-top 8px --on alert-dialog-description            room under a question's title
    accent "#199E70"
    success "#199E70"
    warning "#CF6116"
    danger "#D95926"
    color "#0b0d0e" --on button --when variant:destructive  dark words on the ember button (the editor's own fix: 3.43 to 1 before)
    --color-text-primary "#ECEBE6"
    --color-text-secondary "#A9A69E"
    --color-icon-primary "#ECEBE6"
    --color-icon-secondary "#A9A69E"
    background-color "var(--color-accent-muted)" --on side-nav-item --state selected
    --color-accent-muted "#199e7029"                        FlowPilot's own tint: the green at 16 percent
    headings semibold
    --color-background-error-inverted "#d95926" --on toast --when type:error --mode dark
    color "#0b0d0e" --on toast --when type:error --mode dark
    font '"Geist Variable", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif'

Tried and taken back with `undo tavio`: `spacing more --on dialog` (it makes everything in a dialog 12 percent
larger, 18 px at the sides, not 24). `font geist` was set first and replaced: the editor's own "geist" names another
package (`@fontsource/geist-sans`), not the one asked for. `npx astryx theme use tavio` was run once at the end (it
wrote `src/astryx-themes.ts` again with the same content).

The editor's answers, for whoever changes the theme next: green keeps its exact colour as a fill, and words on it
are black at more than 4.5 to 1. Green, orange and ember as **words** on their own tints read below 4.5 to 1, so the
editor uses a lighter shade for words and icons (`#35ab7d`, `#fc9f6d`, `#ff9b78`); the fills keep the exact colours.
It still lists problems for coloured cards (`Card variant="blue"` and the like: light words on a pale fill). The app
has no such card. Info (blue) is the base theme's.

### What the theme cannot reach

- **The design system's own icons** are not a setting of the editor. `main.tsx` hands the app the theme `tavio` with
  `googleIcons` put over the base theme's icons. Nothing in `app/themes/` or `app/src/themes/` was edited by hand.
- **A question never closes on a click outside by itself** (the design system builds every `AlertDialog` that way,
  and it takes no setting for it). One listener (`closeAsksOnOutsideClick`) sees a press that starts and ends on the
  dimmed page around an open question and asks the dialog to close the way the web view does (its `cancel` event).
  The dialog's own rules still count: a question that is busy stays open.
- **The row of tabs and the page's box** are drawn in `Frame.tsx` and `TabBar.tsx` with the theme's own colour names
  (`bg-body`, `bg-surface`, `border-border`).
- **The green of the open page's icon** in the menu is the prepared `--tv-green`: the theme's accent words are a
  lighter green, and inside the menu the base theme pins them to its own light tone.
- **The Keys table's API column** is 104 wide (was 90): "Revana" broke into two lines in the new font.

### Choices made where the brief was silent

- **Draft A of the icon is installed.** The owner asked for the word. Draft C (green tile) is the easiest to see
  when very small; draft A's dark tile nearly melts into a dark taskbar and its green T carries it.
- **Small sizes of the word drafts are another drawing** (the big T). `npx tauri icon` makes every size from one
  picture, so `use.mjs` runs it twice and puts the small picture's 16, 24, 32 and 48 px into `icon.ico` and
  `32x32.png`.
- **The lines above the page are inside the page's box**, so the menu always starts at the very top.
- **A thin edge around the page and around a dialog**, the same line the tables use.
- **Selected in the menu**: FlowPilot's green tint behind the item, paper words, a green filled icon.
- **An error message (toast) is ember** with dark words; it was the base theme's dusty red. Tooltips and plain
  messages keep the light pill, as decided in the first round.
- **Headings are semibold** (FlowPilot's weight), not bold.
- **The words of a muted line** are FlowPilot's muted where the theme sets them; inside cards, sections and
  selectors the base theme pins its own tones (`#e8f1f6`, `#96a0ab`), a difference too small to see.
- **`symIcon` beside `Sym`**: a button, a menu item and a field give their icon its size and colour, and want an icon
  component for that. `symIcon` makes one from the same file `Sym` draws, so sizes stay as they were.
- **`app/src/manage/` and `app/src/auth/`** are the old screens; version 2 never shows them. They were left alone.

### How it was seen to work

- **In a browser on sample data** (a headless Edge with a profile of its own and no window, this worktree's page
  server on port 1448, driven through the DevTools Protocol): every page, the menu closed and open, one tab and
  sixteen, each dialog measured from its edges (title 24 from the left and the top, the last button 24 from the right
  and the bottom, 25 with the edge). **Not while it saves**: in "Add a key" a click outside 250 ms after "Add the
  key" left the dialog open (sample data answers after 350 ms) and it closed when the key was added; the same click
  with nothing being saved closed it within 250 ms. An error message's colours were read from the theme's rule there
  (ember, dark words); none was seen on screen with the new colours.
- **In the debug desktop app of this worktree** (built with `TAURI_CONFIG` naming port 1448; the window's address
  was read first: `http://localhost:1448/`), against a stack of the walk's own: database `takes_look` (dropped
  afterwards), the team server on 8997, the stand-in on 8998 and 8999, a local key guard on 9000, one window as the
  owner (Olivia Owner) with its own data folder, web view profile, scratch user folder, `TAKES_CONFIG_DIR` and
  `TAKES_KEYCHAIN_SERVICE`. The real Google, a real provider and the real `claude` were never used.
  - The frame, measured: the menu from 0 to 48 (closed) or 248 (open) wide and from 0 to 900 high; the first tab
    starts at 60 or 260; with seventeen tabs the row scrolls, the window stays 1600 wide and "+" ends at 1592.
  - Three takes were made in a project through the guard and the stand-in. With the guard stopped a new take said
    "Waiting" and the Keys page showed its warning in orange beside the green "Add key" and the green menu item
    (`look-09`); with the guard back the take was made.
  - Dialogs: "Save to the library" from a tile's menu (`look-05`: title at 25 and 25, the last button at 25 and 25),
    "Add a key" (`look-06`), the question "Remove this from your gallery?" (`look-07`: a click outside closed it and
    nothing was removed), "Invite a person" (`look-08`). A click outside closed "Add a key", "Invite a person" and
    the question; "Save to the library" stayed open (it is in the other builder's file).
  - The font was read back: body and headings "Geist Variable", loaded, headings at 600. The program file carries
    the new icon (read out of `takes-app.exe`: the T at 32 px).

### What is left

- **The dialogs of the project files still stay open on a click outside**: "Save to the library", "New project",
  rename, Share, Send to Drive (`purpose="form"`; the other builder switches them). Their questions already close.
- The icon was not seen on a real taskbar or in an installer. The installed app keeps its old icon until a new
  installer is built. `npx tauri icon` also wrote `icons/64x64.png`, which nothing names.
- **To use another draft**: in `app`, `node src-tauri/icon-drafts/use.mjs b` (or `c`, or `a`), then build again.
- Not seen in the desktop app: an editor's window, an error message on screen, a dialog that is busy.
- A primary button that is switched off is a paler green (the design system's own way). The editor's `show` names
  the two lines that would make it grey.
- `app/src/ui/Sym.tsx` says names are written with `-` for `_`. The files keep `_` (`folder_open.svg`,
  `folder_open-fill.svg`). That file was not this builder's to change.
- The old screens (`app/src/manage/`, `app/src/auth/`, `app/src/history/` and others) still draw with
  `ui/Icon`; `@heroicons/react` and `ui/Icon.tsx` stay until the project files no longer use them.
- Seen on the way, not looked into: after an API was chosen for a model on Models and APIs, an open project's Make
  form kept saying "No model is switched on yet" until the pages were loaded again.

### For whoever walks next

- **The test window came to the front when it opened** (a new app window does). It was minimized at once without
  being activated (`ShowWindow` with 7), and everything after that went through the DevTools Protocol. Start the
  window and minimize it in one step.
- A project card's named button is 1 px large: click the card around it (`closest('[class*=clickable-card]')`).
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1448 until it is built again.
- The key guard's secret of a walk lives in memory: to start a stopped guard again, start the server again too with
  a new secret.

## The Google Flow helper (2026-11-24)

Branch `v2-flow`, folder `flow/`. The whole description, the API and the open points are in
[`docs/v2/FLOW.md`](FLOW.md). In short:

- The owner asked for Google Flow in the app, through FlowPilot's extension way: the Nano Banana models and Omni made
  with the person's own Google account instead of a paid provider.
- `flow/helper/` is FlowPilot's own engine, copied and trimmed (72 files unchanged, 18 changed, no website part), with
  a small local API in front (`tavio/`). It runs as a hidden program on the laptop: port 8612 on `127.0.0.1`, a token
  on every call, all its data in the one folder it is given. The owner's FlowPilot is not changed and runs beside it.
- `flow/extension/` is the app's own copy of the Chrome extension, "Tavio Generator: Google Flow" 1.0.0, port 8612.
- `node flow/build.mjs` makes `flow/dist/tavio-flow-helper/` (131.6 MB, no Python needed on the person's computer,
  never a console window) and the extension's zip. Build output is not in git.
- Proved without a Google account, in a hidden scratch Edge: the extension connects, the helper opens Flow, says
  "signed out" in plain words, a take waits with that sentence, takes survive a restart, the queue's pause rules work,
  no window appears. The packaged folder ran the same way.
- **Not proved: no picture or video was made.** That needs a Chrome signed in to Google Flow (the owner's) and comes
  next.
- **The app side** was built next: "Google Flow in the app (2026-11-25)" below.

## All of Revana's models (2026-11-24)

Built on 2026-11-24 on branch `v2-models` (from `v2` at 2ecd77c). The owner's words: "we need to redo the model and API
tab as of now it is not showing all the models that are given to us by https://revana.si/ so please make sure that
they are all present. Then the managers can select from the list of all the models which models will be used." Until
now the app knew four models written by hand. **Now the team's list of models is Revana's own list**: 128 video and
picture models today (74 video, 54 picture). A manager chooses which of them the team uses. No test was written or
run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures are
`docs/v2/shots/models-01` to `models-15` (the web view of the debug desktop app only).

### What a person sees

- **Managers, on Models and APIs** (`models-01`): two groups, Videos and Pictures, with the number in each; a search
  by name (`models-02`); a list of makers; and All, On, Off, New, Cannot be used (`models-03`). One row for a model:
  its name, its maker, small marks for what it can do (from a prompt, from a start frame, from a start and an end
  frame, with reference pictures, edits a video, edits a picture, makes it larger, makes a picture speak, moves a
  picture like a video; each mark says its name when the pointer is on it), its lowest price, the API and how many
  keys serve it, and its switch. "New" stands beside a model that arrived since this manager last looked (leaving the
  page is "I have looked").
- **Several at once** (`models-06`, `models-07`): tick rows, then "Switch on" or "Switch off". A model that cannot be
  used is left out and the message says why.
- **A model's name opens its side panel** (`models-04`, `models-05`): the switch, what it can do in words, ways of
  making that were left out and why, its price tier by tier on each API, the allowed settings (as before: take a tick
  away and editors can no longer pick that value) and the API with its keys (as before).
- **"Refresh the list"** reads Revana's list again and says what changed: "3 new, 1 no longer offered, 12 prices
  changed." (`models-09`). Under the button stands when the list was last read and what that reading found. The
  server also reads it by itself at start and once a day.
- **A new model arrives switched off.** The models that were on stay on and keep their limits. A model Revana no
  longer lists stays in the list, marked "No longer offered"; nothing is erased.
- **Editors** see only models that are on, can be used, are still offered and have a key (`models-11` to
  `models-15`). The Make form is drawn from each model's own description: a list of sizes however a model calls them
  (1MP to 4MP, 768p, 0.5K), a length as a slider (2 to 30 seconds) or as a list when the model makes only a few
  lengths (5 or 10 seconds), sound as a switch only where the model lets the person choose, the shape fixed to "Auto"
  when the video is made from a frame. An editor is never sent a price, a maker, an API or a key.
- **Claude** (for managers): `manage_models_get` answers the long list in short rows with filters, and one model in
  full with `id`; `manage_models_refresh` reads the list again. `docs/agent/TOOLS.md` was printed again.

### The rule: this build's own models against the list

- **A model this build describes itself keeps its description.** Seedance 2.5, Kling 4.0, Nano Banana 2.1 and
  Seedream 5.5 (`crates/core/manifests/`, `source = builtin`) keep their manifests and their own request builders,
  which also serve Kie. For them the list only brings the maker, the price row of Revana and "offered".
- **Every other model comes from the list** (`source = catalogue`): its manifest, its price and how its request is
  written are made from its entry at every reading. Its switch, the managers' limits (cut down to values the model
  still has) and a name a manager gave it stay.
- **Prices of a provider that has a list are never typed.** Every reading writes Revana's price row of every listed
  model again (`price_table.from_list`). With several Revana keys whose prices differ, the dearest tier is kept: a
  hold must cover it.
- **A model is not tied to Revana in the data.** `models` has no provider column. The provider is a property of the
  price row (`price_table`: provider, model, prices, `spec`, `offered`) and of the route (`model_policy`), as before.
  A second provider that makes the same model (FlowPilot for Omni or Nano Banana) gets its own price row and its own
  `spec` for the same model id, and a manager picks its keys on the same page.
- **Text and sound models are left out** (104 language models, 6 sound models): the app makes videos and pictures.

### The mapping (one function for every model)

`crates/providers/src/catalogue.rs`, `map_entry`: nothing in it names a model. It gives a manifest (the form), a list
price and a `spec` (how the request is written), which `revana_body` in `revana.rs` reads.

| The list says | The form gets | The request says |
|---|---|---|
| `kind` video or image | the Video or the Picture side | |
| task `text_to_video`, `text_to_image` | the way "Prompt only" (mode `text`) | `prompt` |
| task `image_to_video` | "Start frame" (mode `frames`, a start frame is needed) | `image_url` |
| task `first_last_frame` | an end frame in the same way ("Start and end frame") | `end_image_url` |
| task `reference_to_video` | references in "Prompt and references" (mode `refs`); the way is called "References" and needs a picture when the model has no prompt-only way | `image_urls` |
| task `image_to_image` | pictures in "Prompt and references"; "Edit a picture" when the model cannot make from a prompt alone | `image_urls` when the list gives `max_input_images`, else `image_url` |
| task `video_to_video` | "Edit a video" (mode `edit`, a source video is needed), with reference pictures when the list gives `max_input_images` (needed when it lists `roles`) | `video_url`, `image_urls` |
| `video_to_video` only, no `max_input_images` | "Move a picture like a video": a video and one picture, no prompt needed | `video_url`, `image_url` |
| `video_to_video` only, no pictures, `capabilities.audio_input` | cannot be used yet: it needs a sound file beside the video, which the form cannot send | |
| task `image_to_video` only, `capabilities.audio_input` | "Picture and voice": one picture and one sound file, both needed | `image_url`, `audio_url` |
| task `upscale` | "Upscale a video" (a source video) or "Upscale a picture" (one picture); no prompt needed | `video_url` or `image_url`, and no `prompt` (Revana refuses one) |
| `options.max_input_images` | how many reference pictures (1 when the list says nothing) | |
| `options.resolutions`, `default_resolution` | the list "Quality" (video) or "Size" (picture), with the model's own names | `resolution` |
| `options.qualities`, `default_quality` | the list "Quality" | `quality` |
| `options.aspect_ratios` | the list "Aspect ratio"; the model's word for "follow the input" (`adaptive`, `auto`, `Auto`) is shown as "Auto"; fixed to "Auto" when made from a frame or a source video | `aspect_ratio`: the model's own word for Auto, or nothing when it has none |
| `options.durations` as a range | a slider from the least to the most seconds | `duration` |
| `options.durations` as a list | a list of exactly these lengths (`ParamDef.values`) | `duration` |
| `durations` of a model that only changes a clip | the shortest and longest source video | (no `duration`: an edit keeps the clip's length) |
| `options.audio` true | the switch "Sound"; fixed on where `audio_always` names the way, and in an edit | `audio` (not in an edit) |
| no `options.audio` | "Sound" fixed off, so the row says the truth | (no `audio`) |
| `options.max_images` | nothing: the app keeps one picture for a take | `num_images: 1` |
| `price.usd` (one figure, or a figure for each tier) | the price row: `*` or the tier names as they are (`720p`, `720p+audio`, `high`, `1:1-high`); `<size>+video_input` is the rate with a video put in | |
| `price.unit` | per second (video) or per picture | |

What the list does not say and the free quote showed is kept as data in `crates/providers/data/revana-findings.json`
(five models today): Gemini Omni refuses its own word `adaptive` when made from a frame (no shape is sent there); LTX
2.5 Fast and Pro list a last frame but refuse one (the form has no end frame); Veo 3.1 Fast and Lite take references
only at 8 seconds (the length is fixed to 8 in that way).

**The hold.** The list price of a request is found among the tiers by what was asked: the size with sound, the size,
the shape with the quality, the quality, `standard`, the one price; when none fits, the lowest tier
(`catalogue::rate_for`, used by `ledger::list_hold`). Revana's free quote, asked just before the send as before,
raises a hold that was too low.

**A size is one byte in a row and in the tile index.** It was 0 to 2 for a video and 10 to 13 for a picture. Now a
video's sizes are 0 to 9 (also 360p, 540p, 512p, 768p, 2K, 4K; 9 is "another size or none") and a picture's are 10 to
29 (also 0.5K, 3K, 8K, 1MP to 4MP, 768SQ; 29 is "another size or none"), so every row of a picture model has a
picture's byte whatever its model calls its sizes (`manifest::size_byte_for`, `app/src/lib/tileIndex.ts`).

### Where it is

| Part | Where |
|---|---|
| The mapping, the list price, the smallest requests for the quote check | `crates/providers/src/catalogue.rs`, `data/revana-findings.json` |
| The generic request, the reading of the list (`Provider::catalogue`) | `crates/providers/src/revana.rs`, `lib.rs` (`Job.spec`) |
| The manifest's new fields (`ModeDef.label`, `ParamDef.values`, `Manifest.prompt_optional`), the size bytes | `crates/core/src/manifest.rs`, `types.rs` |
| The reading: at start, once a day, on a manager's press, after a Revana key is added | `crates/server/src/catalogue.rs` |
| Migration `0030_catalogue.sql` (adds only) | `models`: `maker`, `source`, `unusable`, `left_out`, `offered`, `arrived_at`; `price_table`: `spec`, `offered`, `from_list`; `users.models_seen_at`; the table `catalogue_refreshes` |
| The managers' routes | `crates/server/src/http/manage_models.rs`: `GET /v1/manage/models` (now also `maker`, `source`, `unusable`, `left_out`, `offered`, `arrived_at`, `prices`, and `refresh`, `seen_at`), `POST .../refresh`, `POST .../switch` `{ids, enabled}`, `POST .../seen` |
| What editors get | `http/models.rs`, `models.rs` (`offered_to_editors`); `routing.rs` uses a price row only while it is offered |
| The laptop | `crates/core/src/wire.rs` (`Work.picture`, `WorkRoute.spec`), `crates/app-core/src/work.rs` |
| The stand-in | `crates/standin/src/lib.rs` (`serve_with`, `--catalogue`), `revana.rs` (`GET /v1/models`, any model of the list), `jobs.rs`, `sample-catalogue.json` |
| The page | `app/src/v2/pages/ModelsPage.tsx`, `app/src/lib/manageModels.ts` |
| The Make form | `app/src/lib/manifest.ts` (`wayName`, `requestMode`, `values`), `app/src/v2/project/Settings.tsx`, `References.tsx`, `PromptBox.tsx` |
| The fault (below) | `app/src/v2/AppRoot.tsx`, `tabs.ts` |
| Claude's tools | `crates/cli/src/mcp/managers.rs`, `table.rs`; `docs/agent/TOOLS.md` |
| The quote check | `tools/dev/revana-quote-check.mjs`, `crates/devtools/src/bin/takes-revana-bodies.rs` |

### The quote check (free)

`node tools/dev/revana-quote-check.mjs` asks Revana's free quote (`POST /v1/generations/quote`: "nothing is created,
held or charged") whether it would take the smallest request the app sends, for every video and picture model and
every way of making. The requests are printed by the app's own code (`takes-revana-bodies`), so what is checked is
what is sent. The tool reads the one line `REVANA_API_KEY=` of the owner's key file and can make two calls only, both
free: `GET /v1/models` and the quote. Where a way needs a file, the request names a public sample file (a small
picture, a 5 second video, a 6 second sound); nothing was uploaded.

The first run, with the mapping as first written, had 286 of 303 requests accepted. The 17 refusals each led to a rule
above (an upscaler takes no prompt; an edit names no sound; a model that only changes a clip needs its one picture;
Nemesis needs its pictures) or to one of the five findings.

**The last run (2026-11-24): 128 models, 298 requests asked, 298 accepted, 0 refused; 1 model cannot be used yet.** One request (Kling Avatar Standard) first got an answer of the service itself (502, "An error occurred with this application") and was accepted when asked again; the tool now asks again by itself.**

Against the list price of the same request: 261 the same, 35 above, 2 below.

By way of making: 101 of 101 prompt only, 85 of 85 references or pictures, 59 of 59 start frame, 27 of 27 start and end frame, 17 of 17 a video put in, 9 of 9 a video and pictures put in.

Cannot be used yet: **ByteDance Lip Sync** ("It needs a sound file together with the video. The form cannot send that
yet."). Every other model can be switched on.

The table (the dollar figures are left out here: they are the owner's own prices; `--prices` shows them). "same": the
quote is the list price of that request. "above": Revana counts more than the list price (an edit is billed for the
seconds of the clip put in as well as the result; Gemini Omni 1.1 Flash has a fee for each request; a talking picture
is billed for the length of the sound). "below": PixVerse V6 with a video put in; the comparison counted five seconds
at the price with sound, Revana counted less. Either way the quote, asked before every send, sets the hold.

```
model                          kind   ways asked: answer
seedance-2.5                   video  text same, refs same, frames same, frames+end same, edit above, edit+image above
nemesis                        video  edit above
nemesis-lite                   video  edit above
bytedance-lipsync              video  cannot be used yet
bytedance-video-upscaler       video  edit above
flux-2-flex                    image  text same, refs same
flux-2-max                     image  text same, refs same
flux-2-pro                     image  text same, refs same
flux-3                         image  text same, refs same
flux-3-klein                   image  text same, refs same
flux-3-video                   video  text same, frames same
flux-kontext-max               image  text same, refs same
flux-kontext-pro               image  text same, refs same
gemini-omni                    video  text same, refs same, frames same
gemini-omni-1.1-flash          video  text above, refs above, frames above, frames+end above
gemini-omni-1.2-flash          video  text same, refs same, frames same, frames+end same
gemini-omni-flash-preview      video  text above, refs above, frames above
gpt-4o-image                   image  text same, refs same
gpt-image-1.5                  image  text same, refs same
gpt-image-2                    image  text same, refs same
gpt-image-2.5-flare            image  text same, refs same
gpt-image-2.5-sunburst         image  text same, refs same
gpt-image-2.6-flare            image  text same, refs same
gpt-image-2.6-sunburst         image  text same, refs same
grok-imagine-image             image  text same, refs same
grok-imagine-image-2.0         image  text same, refs same
grok-imagine-image-quality     image  text same, refs same
grok-imagine-video             video  text same, frames same
grok-imagine-video-1.5         video  text same, refs same, frames same, frames+end same
grok-imagine-video-1.5-preview video  text same, frames same
hailuo-02                      video  text same, frames same, frames+end same
hailuo-02-pro                  video  text same, frames same
hailuo-02-std                  video  text same, frames same
hailuo-2.3                     video  text same, frames same
hailuo-2.3-fast                video  frames same
hailuo-2.3-std                 video  frames same
happyhorse-1.0                 video  text same, refs same, frames same, edit above, edit+image above
happyhorse-1.1                 video  text same, refs same, frames same
hunyuan-image-3.5-preview      image  text same, refs same
ideogram-character             image  refs same
ideogram-v3                    image  text same, refs same
imagen-4                       image  text same
imagen-4-fast                  image  text same
imagen-4-ultra                 image  text same
kling-2.1-master               video  text same, frames same
kling-2.1-pro                  video  frames same
kling-2.1-std                  video  frames same
kling-2.5-turbo-pro            video  text same, frames same
kling-2.6-motion-control       video  edit above
kling-2.6-pro                  video  text same, frames same, frames+end same
kling-2.6-std                  video  text same, frames same
kling-3.0                      video  text same, frames same, frames+end same
kling-3.0-motion-control       video  edit above
kling-3.0-omni                 video  text same, refs same, frames same, frames+end same, edit above, edit+image above
kling-3.0-turbo                video  text same, frames same
kling-4.0                      video  text same, refs same, frames same, frames+end same, edit above, edit+image above
kling-4.0-flash                video  text same, refs same, frames same
kling-avatar-pro               video  refs above
kling-avatar-std               video  refs above
kling-image-4.0                image  text same, refs same
kling-o1                       video  text same, refs same, frames same
ltx-2.5-fast                   video  text same, frames same
ltx-2.5-pro                    video  text same, frames same
mai-image-2.6                  image  text same, refs same
mai-image-2.6-flash            image  text same, refs same
mai-image-2.7                  image  text same, refs same
mai-image-2.7-flash            image  text same, refs same
midjourney-v7                  image  text same, refs same
minimax-h3                     video  text same, refs same, frames same, frames+end same
minimax-h3-image               image  text same, refs same
minimax-h3-max                 video  text same, refs same, frames same
nano-banana                    image  text same, refs same
nano-banana-2                  image  text same, refs same
nano-banana-2-lite             image  text same, refs same
nano-banana-2.1                image  text same, refs same
nano-banana-pro                image  text same, refs same
omnihuman-1.5                  video  refs above
omnihuman-2.0                  video  refs above
pixverse-v6                    video  text same, refs same, frames same, frames+end same, edit below, edit+image below
pixverse-v6-max                video  text same, frames same
qwen-image                     image  text same, refs same
qwen-image-2.0                 image  text same, refs same
qwen-image-2.0-pro             image  text same, refs same
qwen-image-2.1                 image  text same, refs same
qwen-image-3.0                 image  text same, refs same
qwen-image-3.0-pro             image  text same, refs same
qwen-image-edit                image  refs same
recraft-crisp-upscale          image  refs same
seedance-2.0                   video  text same, refs same, frames same, frames+end same
seedance-2.0-face              video  text same, refs same, frames same, frames+end same
seedance-2.0-fast              video  text same, refs same, frames same, frames+end same
seedance-2.0-fast-face         video  text same, refs same, frames same, frames+end same
seedance-2.0-mini              video  text same, refs same, frames same, frames+end same
seedance-2.5-flash             video  text same, refs same, frames same, frames+end same, edit above, edit+image above
seedream-3.0                   image  text same
seedream-4.0                   image  text same, refs same
seedream-4.5                   image  text same, refs same
seedream-5.0-flash             image  text same, refs same
seedream-5.0-lite              image  text same, refs same
seedream-5.0-pro               image  text same, refs same
seedream-5.5                   image  text same, refs same
skyreels-v4-fast               video  text same, refs same, frames same, frames+end same
skyreels-v4-std                video  text same, refs same, frames same, frames+end same
veo-3.1                        video  text same, frames same, frames+end same
veo-3.1-fast                   video  text same, refs same, frames same, frames+end same
veo-3.1-lite                   video  text same, refs same, frames same, frames+end same
vidu-q3                        video  refs same
vidu-q3-mix                    video  refs same
vidu-q3-pro                    video  text same, frames same, frames+end same
vidu-q3-turbo                  video  text same, frames same, frames+end same
vidu-q4                        video  refs same, frames same
vidu-q4-preview                video  refs same, frames same
wan-2.2-animate                video  edit above
wan-2.2-turbo                  video  text same, frames same
wan-2.5                        video  text same, frames same
wan-2.6                        video  text same, frames same, edit above
wan-2.6-flash                  video  frames same, edit above
wan-2.6-i2v                    video  frames same
wan-2.6-i2v-flash              video  frames same
wan-2.7                        video  text same, refs same, frames same, frames+end same, edit above, edit+image above
wan-2.7-image                  image  text same, refs same
wan-2.7-image-pro              image  text same, refs same
wan-2.7-r2v                    video  refs same
wan-2.7-videoedit              video  edit above, edit+image above
wan-3.0                        video  text same, refs same, frames same, frames+end same, edit above, edit+image above
wan-3.0-prime                  video  text same, refs same, frames same, frames+end same
z-image                        image  text same
z-image-turbo                  image  text same
```

### The fault: a manager's change did not reach an open Make form

After a manager chose a key for a model, an open project's Make form went on saying "No model is switched on yet"
until the pages were loaded again. The cause: the app tells its pages `models-changed`, but only the project page
listened, and only while it was shown. A change made on Models and APIs in the same tab was announced while no
project page existed; when the project came back, the form had "read the list already" and did not read it again.
Now the app's root listens whichever page is open (`AppRoot.tsx`), and the Make form follows at once
(`tabs.ts`, `followModels`). Refresh the list and the switch of several models tell the pages too.

### Choices made where the brief was silent

- **One picture for a take.** The brief names a count where `max_images` allows. A take in this app is one file (a
  second picture a provider sends is not kept, P1), so the form has no count and the request says `num_images: 1`.
  More pictures for one take would need the take to hold several files.
- **A new key of Revana joins every model Revana lists**, unless the model runs on another API (the owner's rule: a
  model runs on one API). So "switch on" is all a manager has to do; the keys can still be changed per model.
- **Adding a Revana key reads the list at once**, so the models are there when the manager looks.
- **"New" is kept per manager on the server** (`users.models_seen_at`), not in the browser: it is the same on every
  computer, and Claude's `manage_models_get` with `show: new` answers the same.
- **A model that cannot be used cannot be switched on** (422 `cannot_be_used`, with the reason), neither one that is
  no longer offered. One that was on when it became unusable keeps its switch but is not offered to editors.
- **Sound is on at first** where a model lets the person choose (as Seedance 2.5 in this app). On some models sound
  costs more: a manager can allow "Off" only.
- **The prompt box stays for an upscaler** and says "No prompt is needed for this model."; what is typed is not sent.
- **A reference the form does not show is not sent.** A way of making that takes no references (an upscaler) leaves
  a picture that stayed in the form from another model out of its request. Before, it stopped the request.
- **The pictures show Revana's public list prices.** The test stack's stand-in was given the list as Revana answers
  it without a key (`GET /v1/models`, public), not the copy read with the owner's key.
- **Port 9011 for the key guard of the walk** (9010 was taken by another program on this computer).

### How it was seen to work

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1449 and a window that is never
shown; the window's address was read first: `http://localhost:1449/`), driven through the DevTools Protocol only,
against a stack of the walk's own: database `takes_models` (dropped afterwards), `takes-server` on 9007, the stand-in
on 9008 and 9009 with Revana's public list as a file, a local key guard on 9011, two windows (Olivia Owner; Eddie
Editor, who joined with an invite link), each with its own data folder, web view profile, `TAKES_CONFIG_DIR` and
`TAKES_KEYCHAIN_SERVICE`. No real provider, no real Google and no `claude` was called; the real Revana key was never
in this stack.

1. **The list arrives.** A new database had the four models and "There is no Revana key yet". The owner added a key
   on the Keys page: the list was read at once, "124 new, 2 prices changed", 74 videos and 54 pictures, the new ones
   switched off and marked New, the four first models still on.
2. **The page.** Search "kling": 16 of 74. New: 72 of 74. Cannot be used: ByteDance Lip Sync, with its reason. A
   model opened: its marks in words, its prices by tier, its settings and its key; 4K was taken away from Veo 3.1 Fast
   ("Saved. Quality: editors can only make 720p or 1080p.").
3. **Several at once.** Nine rows ticked and "Switch on": "8 models switched on. 1 could not be switched on:
   ByteDance Lip Sync cannot be used yet. It needs a sound file together with the video. The form cannot send that
   yet."
4. **New since the last look.** After leaving the page and coming back, New showed 0. The stand-in was then given
   another list (one model gone, three made-up new ones, twelve prices changed) and "Refresh the list" pressed: "3
   new, 1 no longer offered, 12 prices changed." New showed the new ones only; Hailuo 02 stayed, "No longer offered".
5. **The editor's Make form**, each model's form read first, then a take made through the key guard and the stand-in
   and seen done: Flux 2 Pro (a picture at 2MP and 16:9), Recraft Crisp Upscale (a picture made larger, no prompt;
   without a picture: "Add a picture first."), GPT Image 1.5 (quality high), Hailuo 2.3 (10 of "6s, 10s", 768p),
   Wan 3.0 from a start frame (the shape fixed to Auto), Vidu Q3 (references only; without one: "Add a picture
   first."), ByteDance Video Upscaler (a video made larger, no prompt), OmniHuman 2.0 (a picture and a sound file),
   Kling 2.6 Motion Control (a video and a picture), Veo 3.1 Fast with a reference (the length fixed to 8s; only 720p
   and 1080p offered, the manager's limit). The editor's page and the list of models its app received held no price,
   maker, API or key word.
6. **The fault.** In the owner's window, one tab: a project open; on Models and APIs every model switched off; back
   in the project: "No model is switched on yet". On Models and APIs one model switched on and its key switched off
   and on; back in the project the form showed that model at once. The pages were not loaded again (checked).
7. **Claude's tools**, with `takes mcp` as the owner: the whole list in 3 pages (131 models, the largest answer
   16,101 characters), the filters, one model in full, a limit set, the keys set, a model that cannot be used refused
   with its reason, the list read again.
8. **The stand-in without a file** answered its built-in list of 13 and quoted one of its models.

Two things were broken in the walk and fixed: the server told a picture from a video by the name of its size, so a
picture at 2MP was read as a video and failed as unreadable (it now reads the row's size byte); and a picture left in
the form stopped an upscale (see the choices).

### What is left

- **Nothing was made with the real Revana.** Every request was checked with its free quote; no take of a model of
  the long list was made for money. The first real take of a new kind of model is worth watching.
- **The quote checks the smallest request of each way**, not every value: the longest length, the largest size and
  every shape of each model were not asked. A value Revana refuses comes back at Generate as a failed take.
- **Not usable yet:** ByteDance Lip Sync. A sound file beside a source video needs a place in the Make form.
- **Not in the form:** more than one picture for a take; a negative prompt; a seed; the roles of Nemesis's pictures
  (every picture is a person, Revana's own default); Seedance 2.5's draft mode; `video_extend` (PixVerse V6 extends
  with a length; the form edits without one); a reference sound for Wan 3.0 and Seedance 2.5 Flash.
- **The way's name says little for a few models.** Wan 2.2 Animate and the Kling motion models say "Move a picture
  like a video"; a model's own page at Revana says more. A line of help for each way would need words the list does
  not have.
- **Seedance 2.5, Kling 4.0, Nano Banana 2.1 and Seedream 5.5 keep the sizes this build gives them** (Seedance 2.5:
  480p and 720p). Revana also lists 1080p for Seedance 2.5 and 4K and an edit for Kling 4.0: to offer them, their
  manifests in `crates/core/manifests/` are changed, or the model is taken from the list like the others.
- **`tools/dev/stack.mjs` and `try.mjs`** pass `dev-data/revana/models.json` to the stand-in when the file is there.
  They were parsed (`node --check`) and not run: `try.mjs` is the owner's. The file holds the owner's own prices and
  is not committed (git ignores `dev-data`). An existing try database gets migration 0030 at its next start and its
  models when its stand-in key's list is read (at start).
- **`takes-server price set`** still takes the first four models only, and a price typed for Revana is written over
  at the next reading.
- **Old tests.** None was run. These will need the new shapes: tests that build a `Job` (it has `spec` now), a
  `WorkRoute` or `Work`; tests of `row_fields` (it takes the kind), of `Asked`, of the size bytes, of `results_of`;
  tests of the Models page; tests that read `GET /v1/manage/models` as it was; `fixtures/composer_cases_v1.json` has
  no case for `values`, `prompt_optional` or the new sentences ("Add a picture first.").
- Not seen: the light theme; two managers pressing Refresh at once; a list that cannot be read (the summary says
  so; written, not seen); a model that becomes unusable while it is on; the daily reading (only the one at start).
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1449 and has a hidden window until
  it is built again.

## Google Flow in the app (2026-11-25)

Built on 2026-11-24 and 25 on branch `v2-flow-app` (from `v2` with the Google Flow helper and the Models work joined,
13b7f41). The owner's words: "we need to connect flowpilot (the extension version) aand ship it along with our
application now we want this also available as key or option and we will have this one as a special case that we can
set that force omni model or image generation model of nano banana (and all its types ) to be generated using
flowpilot rather than the models coming from revana." The helper itself (`flow/helper`, `flow/extension`) is described
in [`FLOW.md`](FLOW.md); this part is the app's side of it. No test was written or run; `cargo check --workspace` and
`npx tsc --noEmit -p tsconfig.json` pass. The pictures are `docs/v2/shots/flowapp-01` to `flowapp-16` (the web view of
the debug desktop app only).

### What a person sees

- **Managers, on Keys** (`flowapp-01`): under the keys, a part "Google Flow" with one switch, "The team can make with
  Google Flow". It is no key: it has no secret, no balance and no price. The words there: it costs nothing in
  dollars (a cost of 0 is recorded), each person makes in their own Chrome with their own Google account, and Google
  Flow uses that account's credits and daily limits. Under the switch: how many models are set to it and how many
  takes are in hand.
- **Managers, on Models and APIs** (`flowapp-02`): the column "Made with". A model Google Flow can make has a choice
  there: its API ("Revana") or "Google Flow"; every other model says its API and its keys as before. At the top, one
  switch: "Make Omni and Nano Banana with Google Flow". It sets Gemini Omni 1.1 Flash, Nano Banana Pro, Nano Banana
  2.1, Nano Banana 2 Lite and Nano Banana 2 (as many of them as the team's list has) and never touches Veo. A model on
  Google Flow says "No cost in dollars" in the price column. The model's side panel (`flowapp-13`) has the same
  choice with the notes: what the model is called on Google Flow, that Omni uses the Google account's credits, and
  that the allowed settings and the keys belong to the API and are not used meanwhile.
- **Editors, in the Make form** (`flowapp-03`): under the model one quiet line, "Made with Google Flow, in your own
  Chrome with your own Google account.", then what Google Flow needs from them now (the helper's own sentence) and a
  link to its settings. The settings are the ones Google Flow offers: for Nano Banana the shapes 16:9, 4:3, 1:1, 3:4,
  9:16 and the sizes 1K, 2K, 4K; for Omni 4, 6, 8 or 10 seconds, 16:9 or 9:16, 360p or 720p; for Veo 4, 6 or 8
  seconds (8 with reference pictures). The form has no count: a take is one file in this app.
- **A take that waits** (`flowapp-04`, `flowapp-08`): the tile says in a few words why ("Sign in to Google Flow",
  "Chrome is not connected", "Paused: Google Flow saw unusual activity"), the whole sentence of the helper is its
  tooltip and stands in the viewer, where Cancel is offered.
- **Needs you** (`flowapp-05`, `flowapp-07`): one row, "1 request waits for Google Flow.", with the helper's sentence
  and the buttons the helper offers now: Resume, "Wait 15 minutes", "Show the Flow window"; "Open Settings" when
  neither Resume nor the window is possible. A wait that passes by itself in a moment (starting, checking, a retry)
  makes no row.
- **A take that failed** (`flowapp-09`): the viewer and the Needs you row say the helper's own sentence ("Flow saw a
  famous person in the prompt or a reference image. Change the prompt and try again.").
- **Settings > Google Flow**, for every person (`flowapp-06` signed out, `flowapp-10` connected, the Google address
  blanked): whether the helper runs, whether Chrome is connected, who is signed in to Google Flow, the queue (paused
  or not, how many wait); Resume, "Wait 15 minutes", "Show the Flow window", "Look again"; the yellow bar in plain
  words; the nine steps to put the extension into Chrome with its folder ("Open the folder", "Copy the folder");
  and what to do at Flow's two warnings (wait for me, pause some minutes, reload and go on). The part starts nothing
  by being looked at: the helper starts on "Open Google Flow settings" or when a take needs it, because starting it
  opens a Flow window in Chrome.
- **A real picture** from Google Flow in the gallery and the viewer: `flowapp-11`, `flowapp-12` (and `flowapp-14` to
  `flowapp-16`: the second, with a reference, at 4K).
- "Google Flow" is the one name of a way of making that every person reads. A price, a key and "Revana" still never
  reach an editor: an editor's model list only carries the mark `google_flow` in `caps`.

### The data shapes

- **Migration `0031_google_flow.sql`** (adds only): `models.made_with` (`''` its API, `'flow'` Google Flow) and a
  unique index that allows one `provider_accounts` row with provider `flow`.
- **The option is one row of `provider_accounts`**: provider `flow`, label "Google Flow", no address, an empty text
  sealed like a key (nothing is ever opened), `enabled` is the managers' switch. It is in no model's list of keys
  (`model_policy`) and has no price row. `GET /v1/admin/keys` leaves it out of `keys` and answers it as `flow:
  {exists, enabled, models, in_hand}`; `PUT /v1/admin/flow {enabled}` switches it (audit `flow_switched`).
- **Made with**: `PATCH /v1/manage/models/{id}` takes `made_with: "flow" | "api"` (422 `no_flow_twin` for a model
  Google Flow cannot make, 422 `flow_off` while the option is off); `POST /v1/manage/models/made-with {flow}` is the
  switch for all (`{changed, flow_on}`). `GET /v1/manage/models` says per model `made_with`, `on_flow` (set so and
  the option is on) and `flow` (its twin: `{name, costs_credits, in_switch, note}`, null when it has none), and
  `flow: {on}` for the page.
- **The route**: a model that is `on_flow` goes to the Flow row and to no key (`routing.rs`, `flow_route`), whatever
  its list of keys says; switched off, every model is made with its API again and its setting stays. Its request is
  checked against Flow's form (`models::Model::view`), the managers' allowed settings are not applied, the hold is 0
  and the cost recorded is 0 (`generations.provider` is `flow`).
- **The work a laptop is handed** (`wire::WorkRoute`): `provider: "flow"`, empty `base_url`, an empty `guard` (no
  sealed key, no key guard), `options: {flow_model, allow_credits}`. `allow_credits` is true only for a model that
  uses the Google account's credits, and such a route exists only because a manager set that model to Google Flow.
  No `key_handed_out` audit row is written (no key was handed out). A server without a key guard still hands Flow
  work out when the option is on.
- **The steps are the ones every take has** (`/v1/work/...`): `quote` with no price, `task` with the helper's id of
  the take, `progress`, `succeeded` (files named `flow:0`, never a path), `downloaded`, `poster`, `finished`. What
  differs: a Flow take is "being made" for up to 24 hours before the server's time-out ends it (it may wait for its
  person; the helper has its own time-outs for the making); it never moves to a key (`fallback.rs`); and a failure
  the helper names (`kind` `failed` or `refused`, `code` `flow`, `reason` its sentence) ends the take with
  `error_code` `flow` and that sentence as `error_reason` (one line, at most 300 characters), which every app shows
  as it is.
- **Cancel**: the owner of a Flow take can cancel it also while it is being sent or made (states 5 and 1); the
  laptop's next write is refused and it cancels the take in the helper.

### The laptop

- **The helper** (`crates/app-core/src/flow.rs`, `FlowHelper`, one for the app): started hidden when a take needs it
  or when "Open Google Flow settings" is pressed; never twice (a start checks that nothing listens on 8612, and says
  so in plain words when something does); a new random token for each start, given in `TAVIO_FLOW_TOKEN`, kept in
  memory only; its data in `<app data>/flow`; a job object ties it to the app, so it ends when the app ends however
  that happens; `POST /api/shutdown` at the app's exit. A helper that stopped is started again at the next need. It is
  found by `TAKES_FLOW_HELPER` (developing), else beside the app (`flow/helper/tavio-flow-helper.exe`), else in this
  repository's `flow/dist`. Missing: "The Google Flow helper is not installed with this app...".
- **The extension** is copied to `<app data>/flow-extension` (again when the app carries a newer version), which an
  update of the app does not touch; Settings shows that folder.
- **A take** (`FlowTake`, the adapter the worker in `work.rs` uses for a Flow route): `POST /api/takes` with the
  generation's id as `client_id`, the project's name, Flow's name of the model, the way (`text`; `ingredients` when
  there are reference pictures; `frames`), the prompt, the shape, the size or the length, `count` 1, the references
  as paths of the laptop's own files, and `allow_credits` as the route said. Then `GET /api/takes/{id}` every few
  seconds. The finished file is copied from the helper's folder into the take's place and from there on it is a take
  like any other (`.part`, the small picture, `finished`). While the helper cannot start, or the helper says the
  take waits, the take waits with that sentence (kept per take for the tile and Needs you); it never fails for that.
- **Commands**: `flow_state`, `flow_open`, `flow_act` (resume, pause, wait, show, check), `flow_settings`,
  `flow_settings_set`, `flow_extension_folder`; the event `flow-changed`. For managers: `manage_flow_switch`,
  `manage_made_with_all`, and `made_with` in `manage_patch_model`.

### Where it is

| Part | Where |
|---|---|
| Flow's table as data (it mirrors `flow/helper/tavio/models.py`), the pairs, the form, the server's adapter | `crates/providers/src/flow.rs` |
| The check that the two tables agree | `node tools/dev/flow-models-check.mjs` (`crates/devtools/src/bin/takes-flow-models.rs`): "the same in both places: 8 models, 8 pairs" |
| The server | `migrations/0031_google_flow.sql`, `routing.rs`, `models.rs`, `work.rs`, `http/work.rs`, `http/keys.rs`, `http/manage_models.rs`, `http/generations.rs`, `queue.rs`, `fallback.rs` |
| The laptop | `crates/app-core/src/flow.rs`, `work.rs`, `host.rs`, `generate.rs`, `manage.rs`, `manage_models.rs`, `remote.rs`; `app/src-tauri/src/flow.rs` |
| The pages | `app/src/lib/flow.ts`, `v2/pages/GoogleFlowPart.tsx`, `KeysPage.tsx`, `ModelsPage.tsx`, `NeedsPage.tsx`, `v2/needs.ts`, `v2/project/MakePanel.tsx`, `Tile.tsx`, `Viewer.tsx`, `lib/record.ts` |
| Claude's tools | `crates/cli/src/mcp/managers.rs`, `read.rs`, `table.rs`; `docs/agent/TOOLS.md` printed again |
| Shipping | `tools/release/release.mjs` (`flowParts`), `tools/dev/lib.mjs` (`flowEnv`), `try.mjs`, `stack.mjs` |
| A stand-in for the helper | `tools/dev/flow-standin.mjs` |

**The pairs** (`flow.rs`, `TWINS`): `gemini-omni-1.1-flash` = Omni 1.1 Flash; `nano-banana-pro` = Nano Banana Pro;
`nano-banana-2.1` = Nano Banana 2.1; `nano-banana-2-lite` = Nano Banana 2 Lite; `nano-banana-2` is made as Nano
Banana 2.1 (Flow has no other "2"); `veo-3.1-lite`, `veo-3.1-fast`, `veo-3.1` (= Veo 3.1 - Quality) can be set by
hand and are off. The plain `nano-banana`, the other Omni versions and Imagen have no twin and stay on their API.
Flow's "Veo 3.1 - Lite [Lower Priority]" is in the table and pairs with no model of the team's list.

**Claude** (managers): `manage_models_get` says `made_with` (and `google_flow` with an id), `manage_model_set` takes
`made_with: google_flow | api`, `manage_keys_list` says `google_flow`, `manage_key_set` with key "Google Flow"
switches the option. `briefing` says which of the person's models are made with Google Flow and what that means. The
state of a laptop's helper is not in a tool.

**Shipping.** The release script puts the helper's folder and the extension into the installer as
`flow/helper/` and `flow/extension/` beside the app, and stops with one sentence when `flow/dist/tavio-flow-helper`
is not built. They are named there and not in `tauri.conf.json` for the reason `takes.exe` is: a bundled file must
exist whenever the app is compiled. `try.mjs` gives a test window the helper when it is built in the checkout;
`stack.mjs` prints the two settings.

### Choices made where the brief was silent

- **Switched off, the models go back to their API** and keep their setting, so one switch on the Keys page undoes
  and restores everything.
- **The managers' allowed settings are not applied on Google Flow**: they are values of the API's form.
- **A Flow take can be cancelled while it is with the helper.** An API's take cannot be once it is sent.
- **Settings does not start the helper by being opened**: a button does.
- **One helper for one computer.** A second Tavio Generator window is told that the place (port 8612) is taken.
- **No count in the form**, as for every model.
- **The helper's copy of a finished file stays** in `<app data>/flow`.
- **At most 10 reference pictures** for Nano Banana and Omni on Flow (the engine names no limit), 3 for Veo.
- **24 hours** before the server gives up on a Flow take.
- **A stand-in for the helper** (`tools/dev/flow-standin.mjs`) was written to try waiting, pausing, cancelling and
  failing without Google.

### How it was seen to work

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1450 and a window that is never
shown; its address was read first: `http://localhost:1450/`), driven through the DevTools Protocol only, against a
stack of the walk's own: database `takes_flowapp` (dropped afterwards), `takes-server` on 9021, the stand-in API on
9022 and 9023 with Revana's public list (read without a key), a local key guard on 9024, two windows (Olivia Owner;
Eddie Editor, who joined with an invite), each with its own data folder, web view profile, `TAKES_CONFIG_DIR` and
`TAKES_KEYCHAIN_SERVICE`. No paid API and no `claude` was called.

**With the stand-in helper** (no Google, no Chrome):

1. The owner switched Google Flow on on the Keys page, then pressed the switch for all on Models and APIs: "5 models
   are made with Google Flow now". Nano Banana (plain) stayed "Revana, 1 key".
2. The editor's form of Nano Banana 2.1 said "Made with Google Flow..." and offered Flow's five shapes and three sizes.
3. Generate while "signed out": the app started the helper by itself, sent `POST /api/takes` (the generation's id,
   the project's name, "Nano Banana 2.1", `text`, 9:16, 1k, count 1, `allow_credits` false); the tile said "Sign in
   to Google Flow", the form line, the viewer, Needs you and Settings said the helper's sentence.
4. A pause ("unusual activity"): the Needs you row with Wait 15 minutes, Show the Flow window, Resume. Resume: "The
   queue goes on."; the take was made, copied into the project's folder as `<date>_<time>_g100.webp`, finished on the
   server (state done, the file on this laptop).
5. Cancel of a waiting take in the viewer: the server cancelled it and six seconds later the helper got
   `POST /api/takes/{id}/cancel`.
6. A refusal of Flow: the take failed and the viewer said the helper's sentence.
7. The app was restarted while a take was with the helper: it started the helper again by itself and asked for the
   take (the stand-in forgets on a restart, so that take failed with "no longer knows this take"; the real helper
   keeps its takes on disk).
8. Only the app's own process was ended: the helper ended with it and port 8612 was free.
9. A window without the helper program: Settings said "A part of the app is missing".
10. Claude's tools, with `takes mcp` as the owner: `briefing`, `manage_keys_list`, `manage_models_get`, a Veo model set
    to Google Flow and back, a model Flow cannot make refused (`no_flow_twin`), the option switched off (a set is
    then refused: `flow_off`) and on again.
11. The server's records: every take `provider` `flow`, holds and settlements of 0.000000, no `key_handed_out` row.

**With the real Google Flow** (the packaged helper, the owner's own Chrome with the extension, signed in; the owner's
FlowPilot was running beside it on its own ports and was not touched; nothing was clicked in Chrome and "Show the
Flow window" was never pressed):

1. "Open Google Flow settings" started the helper hidden; Chrome connected by itself; Settings said the helper runs,
   Chrome is connected and who is signed in.
2. **Four pictures were made, all with Nano Banana 2.1, one picture each, in the project "Tavio app test"**: from a
   prompt (41 seconds, 756 x 1344), from a prompt again (25 seconds), with a picture of the gallery as a reference
   (41 seconds), and at 4K with a reference (58 seconds, 3024 x 5376, a 23.7 MB PNG). Each one came into the gallery
   and the viewer and was in the project's folder. **Google Flow gave no warning** (no 49, no 50).
3. Only the app's process was ended: the helper and its driver ended with it at once.

### What is left

- **A model that uses credits was never made**: Omni and Veo through the app are written and not seen (the owner
  said: only what is free). The first real Omni take is worth watching: `allow_credits`, the length, frames.
- **Not seen with the real Flow**: a sign-in while a take waits, a real 49 or 50, a model's daily limit, Nano Banana
  Pro falling back to 2.1 (the take's `note` and `model_used` are not shown anywhere yet), 2K, frames, more than
  one reference, cancel of a take Flow is already making.
- **`POST /api/shutdown` at a normal close of the app was not seen**: a hidden test window cannot be closed like a
  person closes one. What was seen is the helper ending with the app's process.
- **No installer was built.** The release script's new lines were parsed (`node --check`) and not run; whether the
  130 MB folder is carried, lands in `flow/helper/` beside the app and is found there is not tried. `try.mjs` and
  `stack.mjs` were parsed and not run.
- **Two Tavio Generator windows on one computer** cannot both use Google Flow (one port, one helper).
- **The helper's folder grows**: its own copies of finished files and uploaded references are never removed.
- **A take that waits longer than a day** for its person is ended by the server ("took too long").
- **The tile's tooltip of a failed Flow take** is the general sentence; the helper's own is in the viewer and on Needs
  you.
- **Other people in a shared project** see a waiting Flow take as "Being made": the reason is on its maker's laptop.
- **The managers' History and Costs pages** were not looked at with Flow takes (they are recorded with provider
  `flow` and a cost of 0; the name shown is "Google Flow").
- **The switch for all** covers the models the team's list has; a model that arrives later is not set by itself.
- **Old tests.** None was run. These will need the new shapes: tests that build a `Model` (it has `made_with` and
  `on_flow`), a `Keys` answer, `Worker::start` (it takes the helper), `Event` (it has `Flow`), `ModelPatch`, and
  tests of `cancel_by_owner` and of the managers' model routes.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1450 and has a hidden window until
  it is built again. `flow/dist/tavio-flow-helper` in this worktree is a copy of the one built in a sibling worktree.

## The installer and the team server on this PC (2026-11-25)

Built on 2026-11-25 on branch `v2-release` (from `v2` at 34f0654). The owner's words: "Finish all this stuff and also
finish this application update the logo as well and then give me a final version that i will be installing as an
editor and as a manager and as a developer (the top controller)." Two commands now exist and were run: one builds the
signed installer with the Google Flow helper and the Chrome extension inside, and one starts the real team server on
this computer with three sign-ins. The page for the owner is [`INSTALL.md`](INSTALL.md). No test was written or run;
`cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures are
`docs/v2/shots/release-01` to `release-17` (the web view of the installed check app only).

### The installer

- **The command** is the one of `docs/release.md`: `node tools/release/release.mjs build 2.0.0 --notes "..."`. The
  lines of 2026-11-25 that carry `flow/dist/tavio-flow-helper/` and `flow/extension/` worked as they were written:
  the installer puts them at `flow\helper\` and `flow\extension\` beside the app, where `flow.rs` looks. Nothing in
  the Rust code had to change.
- **The logo.** Icon A was already in `app/src-tauri/icons` (the program, its window, the Start menu entry and the
  taskbar take it from the program file). New: `tauri.conf.json` > `bundle.windows.nsis` names it for the installer
  file and the uninstaller (`installerIcon`, `uninstallerIcon`; before, both had the installer tool's own default
  icon), and two new pictures for the installer's pages: `icons/installer-sidebar.bmp` (164 by 314, the first and
  last page) and `icons/installer-header.bmp` (150 by 57, the top of the other pages). They are drawn from
  `icons/icon.png` by `icon-drafts/installer-pictures.ps1`.
- **`build <version> --check`** builds the same installer as another app: the name "Tavio Generator Check", the
  identifier `com.tavio.generator.check`, its own install folder, uninstall entry, data folder and saved sign-in. It
  can be installed beside the real app and removed again without touching it. It is signed with a throwaway key of
  its own (`dev-data/release/check/updater.key`, made when missing): the release key is not read, and
  `tauri.conf.json` is not changed for it (the name, the identifier and the public key reach the build through the
  build's own extra config). The version files a build writes (`tauri.conf.json`, `Cargo.toml`, `Cargo.lock`,
  `app/package.json`, `app/package-lock.json`) are copied first and put back at the end, also when the build fails;
  a build that was cut off is put back at the next `build`. The result is in `dist-release/check-<version>/`.
- **`--check --hidden`**: the check app's window is never shown (`visible: false`), so a program can look at it
  through the DevTools Protocol while a person uses the computer.
- **Numbers.** The installer is 45.59 MiB (47,799,370 bytes). Installed: 285 files, 162 MB, of which the helper is
  133 MB. The first build on an empty `target/release` took 6 min 45 s (4 min 10 s of it compiling); a second one
  3 min 42 s. The silent install took 6 seconds.

### The team server on this computer: `tools/dev/team.mjs`

- `start` builds `takes-server` as a release build (so it never fights the test app's debug program), starts the
  project's Postgres when it is not running, makes the database `takes_team` and starts the real server on
  `http://127.0.0.1:8787`. Its files are in `dev-data/team/`: `server/master.key`, `server/media`, `releases`
  (`TAKES_RELEASES_DIR`), `logs/server.log`, `sign-in.txt`, `team-server.json` (what it started). `TAKES_DEV` is not
  set. No stand-in API: `TAKES_REVANA_URL` and the Kie ones are left at the real addresses.
- **The key guard** is the one on Cloudflare (`TAKES_GUARD_URL` is its address, `TAKES_GUARD_KEY` is read from
  `dev-data/live/guard.key` and handed to the server only). `takes-server guard check` runs before the server is
  started; a start stops there when it fails.
- **Google** uses the owner's Google client the way `try.mjs` does: `dev-data/<name>/google.txt` when there is one,
  else `dev-data/try/google.txt`. The redirect address Google gets is the app's own (`http://127.0.0.1:<a free
  port>/`, `crates/app-core/src/google.rs` and `drive.rs`), not the server's, and a Google client of the type
  "Desktop app" takes any such port. So the server's port does not matter to Google and nothing has to be added in
  Google's console for it.
- `people` (and every `start`) makes three sign-ins when they are missing: `owner@example.com` (the role `admin`,
  which the app calls Owner; made with `takes-server admin create`), `manager@example.com` and `editor@example.com`
  (each an invite from `takes-server invite` that the tool uses at once). The passwords are made here, written to
  `dev-data/<name>/sign-in.txt` before each account is made, and never printed.
- `key <file>` reads the Revana key from a file (the bare key, or a `NAME=value` line; with several lines the one
  whose name holds REVANA), signs in as the owner with the password from `sign-in.txt` and makes the two calls the
  Keys page makes: `POST /v1/admin/keys` for a new key, or `POST /v1/admin/keys/{id}/key` when a key of that label
  ("Revana"; `--label` for another) is there. Nothing of the key is printed.
- `stop`, `status`. `--name <n> --port <p>` runs a second server beside the first (database `takes_<n>`, files in
  `dev-data/<n>`). `TAKES_MAIN_ROOT=<checkout>` borrows Postgres, the guard's secret and the Google client from
  another checkout (for a worktree); the tool then never starts or stops Postgres.
- **Postgres and the test app.** `try.mjs stop` now leaves Postgres running while a team server runs (it looks for
  `dev-data/*/team-server.json`), and `team.mjs stop` leaves it running while the test app's programs run. Each
  stops Postgres only when it started it itself.
- **A release build accepts `http://127.0.0.1:8787`** at sign-in (`check_server_url`: plain http for this computer
  only). It never checks such a server for app updates (release builds ask an https server only).

### What the server asks Revana by itself

Read from the code and then seen, with a made-up key and a small listener in Revana's place (the server's own calls
do not go through the key guard):

| When | The call | How often |
|---|---|---|
| A new key is stored (the Keys page, or `team.mjs key`) | `GET /v1/balance`, then `GET /v1/models` | once each |
| A key gets a new text | `GET /v1/balance` | once |
| Every start of the server | `GET /v1/models` for each Revana key that is switched on | 3 seconds after the start |
| While the server runs | `GET /v1/models` for each such key | once a day |
| While the server runs | `GET /v1/balance` for each key that is switched on | once an hour, the first an hour after the start |
| A manager presses the round arrow beside a key's balance | `GET /v1/balance` for that key | on the press |
| A manager presses "Refresh the list" on Models and APIs | `GET /v1/models` for each such key | on the press |

All are reads with the key in the `Authorization` header. Nothing is made and nothing is charged by them. Every other
call to Revana comes from a laptop when a person presses Generate, through the key guard.

### What the real installer does to the old installed app (0.1.0)

The identifier and the name are the same, so it is an update of the same app:

- It installs into the same folder (`%LOCALAPPDATA%\Tavio Generator`): `takes-app.exe` is replaced, and `takes.exe`,
  `flow\helper\` and `flow\extension\` are new there. The uninstall entry says 2.0.0. The Start menu and desktop
  shortcuts stay as they are. Read from the installer's script, not seen: it first says that an older version is
  installed and offers to uninstall it first or not. Either is fine. With "uninstall first" the old uninstaller
  opens; its box to delete the application data removes the old data folder (the old test projects, which are not
  needed any more). If the old app is open, the installer asks to close it.
- The data folder (`%LOCALAPPDATA%\com.tavio.generator`) is not touched by the installer. The old app saved a
  sign-in there for `http://127.0.0.1:8787` (the old sandbox server), and its token is in the Windows Credential
  Manager. The new team server is on the same address. So at its first start the new app opens the old account's
  folder (`accounts\127_0_0_1_8787_<the old person's id>`), brings its local database up to the new level, and asks
  the server with the old token. The team server does not know that token and refuses it, and the app shows the
  sign-in page with the server address already filled in.
- **No clash of data:** an account's folder is named after the server address and the person's id, and the new
  database gives every person a new id. The old folder is never opened again after the first start; it stays on
  disk.
- **One thing to know:** if the team server is not running at that first start, the new app shows the old sandbox
  projects as "offline" until the server answers. Start the server first.
- Going back to 0.1.0 afterwards is not possible on that data folder: the old account's local database was moved up.

### Choices made where the brief was silent

- The check build has a key of its own in `dev-data/release/check`, made by the build, in place of `keygen` in the
  worktree: no public key ever lands in `tauri.conf.json`, and a check build in the main checkout never reads the
  release key.
- `--hidden` was added because a release app cannot be started hidden from outside, and the window must not come to
  the front on the owner's screen.
- The one setting for a worktree is `TAKES_MAIN_ROOT` (not only Postgres: the guard's secret and the Google client
  are in the same checkout).
- `start` makes the three sign-ins itself; `people` is the same step alone.
- The team server is a release build, in `target/release`, so it can be built while the test app runs.
- `key` gives the key the label "Revana" and replaces the key of that label when it is run again.
- The check install was made with `/S /NS`: no Start menu or desktop shortcut, so nothing appeared on the owner's
  desktop.
- For the made-up key check only, `team.mjs start --revana-url <address>` puts another address in Revana's place (a
  plain http one switches the server's development mode on). The lead's start has no such option.

### How it was seen to work

Everything below was done with the check build, `--name teamcheck --port 8788` and the database `takes_teamcheck`,
which was dropped afterwards.

1. `release.mjs build 2.0.0 --check` and `--check --hidden` both ended with exit code 0; afterwards `git status`
   showed no version file changed. The installer script (`target/release/nsis/x64/installer.nsi`) names the icon and
   the two pictures and has 283 files.
2. The icon was pulled out of the installer file, of the installed `takes-app.exe` and of `uninstall.exe` and looked
   at: icon A (TAVIO at 256 px, the big T at 32 px). The two pictures for the installer's pages were looked at as
   files. **The installer's own pages were not opened**, so the pictures were not seen in place.
3. Silent install for this user (exit code 0): `takes-app.exe`, `takes.exe`, `uninstall.exe`,
   `flow\helper\tavio-flow-helper.exe` with its 272 other files, `flow\extension\manifest.json` with 8 other files;
   the uninstall entry "Tavio Generator Check 2.0.0, Tavio".
4. The installed app, started hidden with `--data` (its main window was checked: not visible), loads its own pages
   (`http://tauri.localhost/`) and shows the sign-in page (`release-01`). It says of itself: "Tavio Generator
   Check", 2.0.0, server mode.
5. **It finds the helper by itself:** the app's own answer (`flow_state`) says `installed: true`, `running: false`,
   with no `TAKES_FLOW_HELPER` set. **Settings was not opened**: opening Settings starts the helper on port 8612,
   which another builder's tests were using. So the sentence on Settings > Google Flow and the extension's folder on
   that page were not seen; the extension's files beside the app were.
6. `team.mjs start`: the database was made, "The key guard answers and opens what this server seals." (the real
   guard on Cloudflare, with a made-up value), the server answered, the three sign-ins were made.
7. Signed in to it in the installed app as the owner, the manager and the editor, one after the other, with the
   passwords from `sign-in.txt` typed by the walk's program. The owner and the manager have the Manage pages
   (`release-03` to `release-11`, `release-13` to `release-16`); the editor has Projects, Library, Needs you, Docs
   and Settings only (`release-17`). After a sign-out the sign-in page has the server address filled in and offers
   "Continue with Google" (`release-12`; it was not pressed).
8. `team.mjs key` with a made-up key in a file, in both forms: the listener in Revana's place got exactly the calls
   of the table above (two for the new key, one for the new text, one `GET /v1/models` 3 seconds after a start). The
   Keys page then showed the key with its last four characters and the made-up balance (`release-11`).
9. The server was stopped and started again while the app was signed in: the app said offline, then online again by
   itself.
10. Silent uninstall: the install folder and the uninstall entry were gone. An empty data folder and one registry
    key with the install path (`HKCU\Software\Tavio\Tavio Generator Check`) stayed and were removed by hand.
11. **The real app was not touched.** Before and after, the same list was made of `%LOCALAPPDATA%\Tavio Generator`
    and `%LOCALAPPDATA%\com.tavio.generator` (every file's name, size and date, the web view's profile left out),
    the uninstall entry's values, and the Start menu and desktop shortcuts: 25 lines, no difference. The newest file
    in the web view's profile is of 23 November.

### What is left

- **The real build** (the release key, the name "Tavio Generator") was not run here; the check build is the same
  script with another name and key.
- **Not seen on a screen:** the installer's pages with their two pictures, the Start menu entry, the taskbar and the
  window's own icon (the files and the program's icon were checked instead), and Settings > Google Flow in the
  installed app.
- **The helper's own program file has no Tavio icon** (`tavio-flow-helper.exe` shows the icon of the tool that
  packs it; a person sees it only in Task Manager or in the install folder). `flow/build.mjs` would give it one
  with PyInstaller's `--icon`.
- **No take was made** with the installed app (no stand-in in this stack, Revana not allowed, the helper off).
- **Google** was never called: no Google sign-in, no company Drive.
- **Postgres between the two tools** (`try.mjs stop` while the team server runs, and the other way round) was
  written and not run: the owner's test app was running and must not be stopped.
- **App updates do not reach an app that is signed in to this computer's server**: release builds check an https
  server only. A new version is installed by hand until the server is in the cloud.
- **On People, a manager's menu on the owner's row** offers "Change key" and "Switch off"; the server refuses both
  (nobody changes the owner there). Seen in `release-15`, not changed.
- **The server's version** is whatever the version files say when it is built: build the installer first, then
  start the team server, or the server is built twice.

## Google Flow, round two (2026-11-25)

Built on 2026-11-25 on branch `v2-flow2` (from `v2` at 34f0654), after the owner tried Google Flow in the app. Six
things, in the owner's words where there are any. The helper's own contract is in [`FLOW.md`](FLOW.md) (helper 1.1.0,
`POST /api/takes/{id}/bigger`, "Round two: what was seen"). No test was written or run; `cargo check --workspace` and
`npx tsc --noEmit -p tsconfig.json` pass; `node tools/dev/flow-models-check.mjs` says "the same in both places: 5
models, 8 pairs". The pictures are `docs/v2/shots/flow2-01` to `flow2-24` (the web view of the debug desktop app only).

### What a person sees

1. **The models are there once a manager allowed them.** "when i have turned on the models in the settings they are
   not showing up in the Project tab". The cause: the switch for all set `made_with = 'flow'` and left the models
   switched off (a model from an API's list arrives off). Now the switch **also switches its models on**, and so does
   "Made with: Google Flow" for one model that is off ("It was switched on too."). Switching Google Flow off never
   switches a model off. The switch shows on only when every one of its models is set to Google Flow **and** switched
   on, so a team server that the fault left behind (set, but off) shows the switch off with the line "4 of them are set
   to Google Flow but switched off: press the switch to switch them on." (`flow2-02`); one press: "1 model is made
   with Google Flow now, with the company's Google account. 5 models were switched on too." (`flow2-03`). A project
   then offers Gemini Omni 1.1 Flash and Veo 3.1 under Videos (`flow2-04`) and the Nano Banana models under Pictures
   (`flow2-06`), at once, without a restart.
2. **One company Google account.** "everyone will be logging in and using the same google ultra account and the same
   extension as well." Every text says the company's Google account now: the Keys page (`flow2-01`), Models and APIs,
   the Make form's line (`flow2-05`), Settings > Google Flow and its steps ("10. Sign in to Google Flow with the
   company's Google account. Ask a manager for it.", `flow2-21`, `flow2-22`), the helper's sentences, Claude's tools.
   Because the account is shared, a pause or a limit is the whole team's: the waiting sentence says "for the company's
   account, which the whole team shares", the tile "Paused for the team: Google Flow saw unusual activity"
   (`flow2-23`, `flow2-24`).
3. **A warning before Google Flow is switched off.** "please show a warning sign or something that it is now going to
   cost more." Before the Keys switch goes off (`flow2-18`), before the switch for all goes off (`flow2-17`) and
   before one model goes from Google Flow to its API (`flow2-15`), a dialog asks: "It is going to cost more. These 6
   models will be made with the paid API again. Every take then costs money.", the models by name with the API's
   price of each, "Keep Google Flow" and "Switch off" ("Use the paid API" for one model). A click beside it, Escape
   and its cross keep Google Flow. Afterwards a model that is switched on, that Google Flow could make and that is
   made with the paid API has a small orange warning mark beside "Made with" ("Costs money on the API. Google Flow
   makes it at no cost in dollars.", `flow2-16`); so has every such model while Google Flow is off for the team
   (`flow2-19`).
4. **Veo 3.1 on Google Flow, always Lower Priority.** "flowpilot behind the scene always uses the Veo 3.1 lower
   priority always!" `veo-3.1`, `veo-3.1-fast` and `veo-3.1-lite` all pair with Flow's "Veo 3.1 - Lite [Lower
   Priority]" and with no other tier; `veo-3.1` is in the switch, which is now called "Make Omni, Nano Banana and Veo
   3.1 with Google Flow"; the Keys page and the switch's own line name Veo 3.1. The helper enforces it too: any Veo
   name is made with the Lower Priority tier and `model_used` says so. The model's side panel tells managers that it
   runs without being asked and still uses a few of the Google account's credits for each video (about 5 to 10)
   although Flow's panel says 0 (`flow2-20`).
5. **"Get in 4K" by right click.** On a finished item that this laptop made with Google Flow, the menu of its tile
   (`flow2-07`), of its list row (`flow2-14`) and of the viewer (`flow2-13`) offers "Get in 4K" and "Get in 2K" (a
   picture; only the sizes above the one it was made in) or "Get in 1080p" and "Get in 4K" (a video, `flow2-12`).
   While it runs the tile says "Getting 4K from Google Flow" under a veil (`flow2-08`), the list row and the viewer
   say the same. The file is saved beside the original as `<name>_4K.<type>`, the original stays, the tile gets a
   small "4K" mark, a toast says "Saved as ..." with "Show in folder" (`flow2-09`), and the menu then offers "Show
   the 4K file in folder". When Flow asks credits for it: "Get it in 4K? This uses 50 Google credits. Get it?"
   (`flow2-11`), and only "Get it" sends it again with the yes. When Flow's limit is reached: "Google Flow's limit for
   4K downloads is reached. Try again later.", with Flow's own words under it, and nothing else changes (`flow2-10`).
   Not offered on any item that was not made with Google Flow on this laptop.

### The data shapes

- **No server migration.** `POST /v1/manage/models/made-with` answers `{changed, switched_on, flow_on}`; with
  `flow: true` it also sets `enabled = true` on its models. `PATCH /v1/manage/models/{id}` with `made_with: "flow"`
  switches a model that is off on (unless the same request says `enabled`), and lets a model that is, or is being, set
  to Google Flow be switched on whatever its API says of it (`cannot_be_used` is for the API). Each change is the audit
  row `model_changed` as before (`{"by": "the switch for all", "enabled": true, "made_with": "flow"}`).
- **The pairs** (`crates/providers/src/flow.rs`): `MODELS` has five entries now (Flow's other Veo tiers are gone from
  the helper's list and from this table); `FlowModel.needs_allow_credits` (false for the pictures and for Veo Lower
  Priority, true for Omni); `TWINS`: `veo-3.1` (in the switch), `veo-3.1-fast`, `veo-3.1-lite` all with `VEO`. The
  twin as managers read it carries `needs_allow_credits`. A Flow route's `options.allow_credits` is
  `needs_allow_credits` (so false for Veo), and `take_body` sends it only then. The check tool also fails when the
  helper offers, or a pair names, any Veo but the Lower Priority tier.
- **The laptop's database, step 15** (`0015_flow_bigger.sql`, level 14): `generations.flow_take`, `flow_project`,
  `flow_media` (the helper's id of the take and Flow's own ids of its file, written when the finished file is
  fetched) and `big_files` (a JSON object from the size to the saved file).
- **Commands**: `flow_items` (`{items: [{id, sizes}]}`: the finished items this laptop made with Google Flow, each
  with the sizes of its bigger files that are still there), `flow_bigger(id, size, allowCredits)` (answers when Flow
  is done: `{state: "done", size, file}`, `{state: "credits", credits, text}` or `{state: "limit", text, flow_says}`;
  every other failure is one plain sentence), `flow_bigger_show(id, size)`. `flow_state` also says `getting: [{id,
  size}]`.
- **The helper**: `POST /api/takes/{id}/bigger` and `bigger` in `GET /api/takes/{id}` (FLOW.md). The app always sends
  Flow's own ids along, so it also works after the helper forgot the take (it forgets finished takes after 7 days)
  and after a restart.

### Where it is

| Part | Where |
|---|---|
| The switch and the single choice switch models on | `crates/server/src/http/manage_models.rs` |
| The pairs, `needs_allow_credits`, the route's yes | `crates/providers/src/flow.rs`, `crates/server/src/work.rs` |
| The helper: always Lower Priority, the gate for a shown price, `bigger`, the texts | `flow/helper/tavio/models.py`, `takes.py`, `bigger.py` (new), `server.py`, `texts.py`, `status.py`; `app/config.py`, `app/mcp/dispatcher.py`, `app/engine/batch_download.py` |
| The laptop | `crates/client-db/migrations/0015_flow_bigger.sql`, `laptop.rs`; `crates/app-core/src/flow.rs` (`FlowHelper::bigger`, `items`, `big_file`); `app/src-tauri/src/flow.rs` |
| The pages | `app/src/lib/flow.ts`, `v2/project/flowBigger.ts` and `FlowBiggerAsk.tsx` (new), `Gallery.tsx`, `Tile.tsx`, `ListView.tsx`, `Viewer.tsx`, `project.css`; `v2/pages/FlowOffAsk.tsx` (new), `ModelsPage.tsx`, `KeysPage.tsx`, `GoogleFlowPart.tsx`, `MakePanel.tsx`; `ui/sym.css` (`tv-costs-money`) |
| Claude's tools | the words in `crates/cli/src/mcp/managers.rs`, `read.rs`, `table.rs`; `docs/agent/TOOLS.md` printed again |
| The stand-in for the helper | `tools/dev/flow-standin.mjs`: the `bigger` route, the scenes `limit` and `credits`, any Veo name answered as the Lower Priority tier |

### Choices made where the brief was silent

- **Flow's other Veo tiers are not in the helper's list at all** (and not in the server's table): what is never used
  is not offered. Their names are still understood, as other words for the Lower Priority tier.
- **A price that Flow's panel shows is never spent without the yes, for any model.** FlowPilot let a free or a
  "routine" model through whatever the panel showed; here the Lower Priority tier runs without the yes only while
  Flow's panel shows 0 for it. If Flow ever shows a price for it, the take fails with "credits were not allowed".
- **The orange mark only on a model that is switched on**: a model that is off costs nothing.
- **The switch for all shows off while one of its models is off**, so one press mends a team that the fault left
  behind. A manager who switches one of them off on purpose sees the switch off, and a press switches it on again.
- **A model set to Google Flow can be switched on although its API cannot use it**: Google Flow makes it.
- **"Show the 4K file in folder"** takes the place of "Get in 4K" once the file is there; "Show in folder" stays the
  original's. There is no Download of a 4K file, because only the laptop that made the take can get it.
- **Only the sizes above the made size are offered** (a picture made in 2K: only 4K; made in 4K: none). For a video
  both 1080p and 4K are always offered: what Flow's menu really has is known only when it is opened, and the app
  then says "Google Flow does not offer 4K for this video. It offers: ...".
- **No toast at the start of "Get in 4K"**: the tile says it. The limit and the credits question are small dialogs,
  not toasts, so they stay until the person has read them.
- **One opening of Flow's download menu at a time, 8 seconds apart**, and none while the queue is paused after a
  warning of Flow.
- **A fetch that was running when the helper stopped is not started again by itself**; asking again does.
- **The limit is recognised, not known**: FlowPilot's code and notes do not say how Flow words it (FLOW.md says what
  is matched).
- **The helper's version is 1.1.0.** The extension is unchanged (1.0.0).

### How it was seen to work

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1451 and a window that is never
shown; its address was read first: `http://localhost:1451/`), driven with mouse and key events through the DevTools
Protocol only, against a stack of the walk's own: database `takes_flow2` (dropped afterwards), `takes-server` on 9031,
the stand-in API on 9032 and 9033 with a saved copy of the providers' list (a file; **no call to Revana was made**,
not even a free one), a local key guard on 9034, one window as the owner (Olivia Owner) with its own data folder, web
view profile, `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`. No paid API and no `claude` was called.

**With the stand-in helper** (no Google, no Chrome):

1. The fault and its fix: the database was set as the fault left it (the five models set to Google Flow, four of
   them off). The switch showed off with its line; one press switched them on and added Veo 3.1 (five audit rows `model_changed`);
   the open project offered Seedance 2.5, Kling 4.0, Gemini Omni 1.1 Flash and Veo 3.1 under Videos, and Nano Banana
   2.1, Seedream 5.5, Nano Banana 2, Nano Banana 2 Lite and Nano Banana Pro under Pictures.
2. A picture with Nano Banana 2.1, then "Get in 4K" by right click: the helper got `POST /api/takes/{id}/bigger`
   with size `4k`, no credits and Flow's ids; the tile said "Getting 4K from Google Flow"; seven seconds later
   `2026-11-25_0323_g101_4K.webp` was beside `2026-11-25_0323_g101.webp`, the tile had its "4K" mark and the toast
   its "Show in folder".
3. The limit (scene `limit`): "Google Flow's limit for 2K downloads is reached. Try again later." with Flow's words
   under it; no file, no mark.
4. A price (scene `credits`): the question with 50 credits; "Get it" sent the same request with `allow_credits`
   true, and the 2K file was saved.
5. A video with Veo 3.1, 4 seconds: the helper was asked for "Veo 3.1 - Lite [Lower Priority]" without
   `allow_credits`; then "Get in 1080p": `..._g102_1080p.mp4` beside the original.
6. The app was stopped and started again (the stand-in forgets its takes): "Get in 4K" on the older picture started
   the helper by itself, the take was known again from Flow's ids, and the file was saved.
7. The three warnings and the orange mark as described above: a click beside the dialog and Escape changed nothing;
   "Use the paid API" set Veo 3.1 back ("Every take of it costs money now."); "Switch off" on the Keys page ("Google
   Flow is off. The 6 models that were set to it are made with their API again. Every take of them costs money
   now.") and on again.
8. A pause after "unusual activity": the tile, the viewer and the Make form said it is the company's account and
   the whole team's.

**With the packaged helper away from Chrome**: FLOW.md, "Round two: what was seen".

**With the real Google Flow** (the packaged helper started by the app, the owner's Chrome, nothing clicked there):
one take was sent, a picture with Nano Banana 2.1 in the project "Tavio app test". **Google Flow answered its
Generate click with "We noticed some unusual activity. Note that browser extensions that modify the page may cause
issues. Please visit the [Help Center](https://support.google.com/flow) for more information."** The queue paused
and waited, the app said so everywhere (`flow2-24`), and all real work was stopped there as ordered: the take was
cancelled in the app, the app was stopped and its helper with it. No picture was made, no bigger file was asked for,
and **no Veo video was sent** (the owner had allowed two).

### What is left

- **Nothing of round two was seen with the real Google Flow beyond that warning.** Not seen: a Veo video on the
  Lower Priority tier through the app (and what it does to the account's credits), "Get in 2K / 4K" of a real
  picture, "Get in 1080p / 4K" of a real video, the words of Flow's download menu, a price in it, and Flow's limit
  for these downloads. The first real "Get in 4K" and the first real Veo take are worth watching.
- **Why Flow gave "unusual activity" on the first click of the day is not known.** The owner's own FlowPilot was
  using the same Google account in the same Chrome at that time. Yesterday four pictures went through the same way
  without a warning.
- **Only the laptop that made a take can get its bigger file.** The team server does not keep Flow's project and
  media id of a take, so another laptop (signed in to the same Google account) is not offered "Get in 4K". The helper
  is ready for it (`bigger` takes Flow's ids for a take it never knew); what is missing is two columns on the
  server, the laptop's report of them, and their way to the other laptops.
- **Items made with Google Flow before this build** have no ids on the laptop, so they are not offered "Get in 4K".
- **A bigger file is not sent to the team's Drive**, is not in the library, and other people do not see the "4K"
  mark: it is a file of this laptop beside the original.
- **A video's sizes are offered without knowing what Flow has for it**, and the helper's download of a video in a
  bigger size (through Flow's menu, as a browser download) was never run, not in FlowPilot's extension way either as
  far as its notes say.
- **A fetch does not survive the app's restart**: the app waits for it in a call of its own; when the app closes
  meanwhile, the helper ends and the fetch is marked as stopped.
- **While Google Flow is off for the team the switch for all still shows on** (its models keep their setting); the
  orange marks and the line under the switch say what is true.
- **Old tests.** None was run. These will need the new shapes: tests of `made_with_all` and of `patch` (they switch
  on now), of `flow::MODELS` and `TWINS`, of `take_body` (`allow_credits` for Veo), of the laptop's database level
  (14), and tests that build a `FlowHelper` view.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1451 and has a hidden window until
  it is built again. `flow/dist/tavio-flow-helper` in this worktree is the new helper (1.1.0), built here.

## The managers' side walked (2026-11-25)

Done on 2026-11-25 on branch `v2-walk-b` (from `v2` at 00dcf6e), before the final installer: every page of the
Manage group, then Needs you and Docs, pressed through as the owner, as a manager and as an editor, at a window of
1600 x 900 and of 1100 x 700, and every fault that was found mended. No feature was added and nothing was redesigned.
No test was written or run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures are
`docs/v2/shots/walkb-03` to `walkb-21` (the web view of the debug desktop app only). The editor's side was walked at
the same time on another branch.

### What was mended

**People**

- **No name or address is broken in a cell.** The Person and Key columns keep a least width, a name and an address
  stay on one line, and one that is too long ends in three dots and shows whole under the pointer. The table fits
  the 1600 window with the menu open (`walkb-03`, `walkb-15`).
- **A row's menu offers only what the team server allows for that person on that row** (`walkb-04`). A manager has no
  menu on the owner's row. The owner's own row has "Change key" only. Nobody is offered "Switch off" for themselves
  or for the owner; a manager is not offered a reset link for a manager.
- **The owner can make an editor a manager and back** ("Make a manager", "Make an editor"). The team server and the
  app core could already; the page had no way to it.
- **The owner's own key can be set.** The server refused every change of an owner's row; it now lets an owner change
  an owner's name and key, and still nothing else (`people.rs`).
- **A person is never listed twice under Open invites.** A new invite for an address ends the older open invite of
  that address (`admin.rs`, never an owner's invite). Before, inviting twice left two rows and two links that worked.
- **The list is read again by itself**, every 20 seconds and when the window comes to the front, so a person who
  joined shows without leaving the page. Toasts say what a switch, a role change and "Take back" did.
- "Signs in with" says "Password" with a capital.

**A new role reaches the person's open app** (`app-core`: `remote.rs`, `sync.rs`, `host.rs`). The app kept the role
of the sign-in until the person signed out: an editor who was made a manager saw no Manage group, and a manager who
was made an editor kept it (the server refused the pages' data, so nothing leaked). Each sync round now asks the
server who is signed in (`GET /v1/me`); a changed role or name is stored and told to the page. Seen: the Manage group
came and went in the other person's open window within the round, and tabs of managers' pages turned into Projects.

**Keys**

- **Rename** is in a key's menu (the server could already).
- **"key refused" reads "The API refused this key"**, and the toasts after Add and Replace say what happened.
- **A key that is switched off is not shown as "Default".** The default is the first key that is on (`keys.rs`).
- A long name ends in three dots (it ran over the next column); tighter columns; the row's menu fits its cell.
- A name that is taken: "A key is already called that. Give this one another name." (it said "account").

**Models and APIs**

- **The switch "Make Omni, Nano Banana and Veo 3.1 with Google Flow" shows what is true.** While Google Flow is off
  for the team it is off and greyed, and its line says so and how many models keep their setting (`walkb-07` before,
  `walkb-08` after).
- **A model's price line is the price on the API it runs on.** It showed another API's price beside "Revana, 2 keys".
  The side panel lists that API's prices first (`walkb-19`).
- The cost warning for one model says "it costs", not "these cost" (`walkb-09`).

**History, Production**: a long name or project in History ends in three dots (it was cut in the middle of a
letter); the table fits the 1600 window with the menu open. Production no longer says "Click one" when nothing matches.

**Dialog titles fit on one line.** The project page's short questions ("Remove this from your gallery?", `walkb-13`
before, `walkb-14` after) and "Google Flow's limit is reached" are 480 wide in place of 440. A person's or a key's
name went from the title to the subtitle ("Send a reset link", "Change the key", "Replace the key"). "Disconnect
Google Drive?".

**Docs** were read page by page against the app. Corrected: the Make form (Video or Picture, "How to make it",
Generate, the laptop makes it), the files (they are on the laptop already: Show in folder, no Download button),
Share with people, Models and APIs (tabs, search, the side panel, a change arrives within seconds, not ten minutes),
Keys and People as they are now. New: "Make with Google Flow" (the set-up on a laptop, the company's Google account,
Get in 4K) and, for managers, "Google Flow for the team" (`walkb-20`).

**The Google Flow helper has Tavio's icon** (`flow/build.mjs`: PyInstaller's `--icon` with the app's `icon.ico`). The
helper was built again and its icon read out of the new exe: the same picture as the app's.

### How it was walked

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1453 and a window that is never
shown), driven with mouse and key events through the DevTools Protocol, against a stack of the walk's own: database
`takes_walkb` (dropped afterwards), `takes-server` on 9051, the stand-in API on 9052 and 9053 with a saved copy of
the providers' list, a local key guard on 9054. Five people: Olivia Owner, two managers, two editors, in up to four
windows, each with its own data folder. No real API, no real Google, no Google Flow helper and no `claude` was used.

Seen working, as the owner and as a manager:

1. **People.** Invite with nothing, with a name only, with a wrong address, with an address that has an account and
   with a name of 120 letters: each with its own sentence. A manager is offered the role Editor only. The message,
   Copy, Take back, a link used twice (refused). Role up and down, switch off and on, a reset link and its taking
   back, a key for one person and for the owner, the search (a name, an address, nothing found).
2. **Keys.** A wrong key (kept, marked refused, listed under Needs you), Replace, a name that is taken, a second
   key, a Kie key with its rate, Rename, Make default, switch off and on, the balance arrow. Google Flow on and off
   with its warning (`walkb-06`); a click beside the warning keeps Google Flow.
3. **Models and APIs.** Both tabs, the search, the Maker filter, All / On / Off / New / Cannot be used (4 + 69 + 1 =
   74), three ticked and switched on and off together, Refresh the list, a model's panel. A model switched on was
   offered in an editor's open project 2 seconds later, and gone 1 second after it was switched off. A Quality limit
   reached the editor's form within seconds. Both keys off for a model: the editor lost it. Made with, its warning
   and the orange mark (`walkb-10`).
4. **Costs, Production, History.** After 57 takes of two people (55 made, 2 failed): $13.37 on Costs, on People and
   in the sum of the keys; every grouping and every period; History's filters, its panel, 57 rows and "That is all";
   an item the editor removed is marked and hidden with "Show removed" off.
5. **Needs you as a manager** (`walkb-11`, `walkb-12`): a refused key, a model with no key on, a take whose laptop
   went silent (the app was closed in the middle of a take) and "Give up on it", each with its button.
6. **Only the owner**: inviting a manager, changing a role, a reset link for a manager, the company's Google Drive
   and the update deadline in Settings. A manager is offered none of them.
7. **An editor** has no Manage group, and no way to a managers' page: an old tab of one shows Projects, a typed
   address changes nothing, and the server refuses the managers' data ("Only managers can do this."). The editor's
   Docs have no managers' page, no price and no API's name.

### What is left

- **In the 1100 window the People, Keys and History tables scroll sideways**, and a row's menu is at the far end.
  They fit from about 1370 wide (People) with the menu closed.
- **A key cannot be removed**, only switched off or replaced (nothing is erased). There is no button for it.
- **Not seen for real**: the dialog "Google Flow's limit is reached" and "Disconnect Google Drive?" (they need Google;
  their widths were counted from the title's letters), the key guard's warning line on Keys, a project's Drive menu
  on Production, a key with no credit.
- **"Made with" in a model's row still says Google Flow while Google Flow is off for the team** (the model keeps its
  setting); the orange mark and the line under the switch say what is true.
- **Needs you writes the time of a stuck take as "today, 04:19"**, History as "4:19 AM".
- **The editor's page "Claude's tools" names the managers' pages and the word "costs"** in the tool `ui_show`'s own
  text (no price and no API's name).
- **Old tests.** None was run. These will need the new rules: an owner changing an owner's key (`people.rs`), two
  open invites for one address, the default key when it is off, `priceLine`, `signInName`. One asserted sentence was
  updated (`crates/e2e/tests/manage.rs`).
- `flow/dist/tavio-flow-helper` in this worktree is the helper with the new icon. The debug `takes-app.exe` in this
  worktree's `target` loads its pages from port 1453 and has a hidden window until it is built again.

## The editor's side walked (2026-11-25)

Walked on 2026-11-25 on branch `v2-walk-a` (from `v2` at 00dcf6e), before the installer is built: every page an editor
has was used like a careful person would use it, and what was broken, cut off or untrue was mended. Nothing new was
added. No test was written or run; `cargo check --workspace` and `npx tsc --noEmit -p tsconfig.json` pass. The pictures
are `docs/v2/shots/walka-01` to `walka-07` (the web view of the debug desktop app only).

### What was mended

| What a person saw | Now | Where |
|---|---|---|
| A model that takes a start frame only (Hailuo 2.3 Fast, Flux 3 Video, Vidu Q4, Wan 2.6) showed a second slot named "end" (`walka-01`) | The slot is gone (`walka-02`). A second dropped picture says "This model takes a start frame only. Remove it first to use another picture.", and an end frame left from another model is let go, so it is never sent unseen | `v2/project/References.tsx`, `state/composer.ts` |
| "Needed: up to 15 images.", and "Add them here" for one file | "Needed: 1 to 15 images."; one file reads "Add it here, drop it on this form or paste it." | `v2/project/References.tsx` |
| After "Save to the library", a right click on the same tile still offered "Save to the library" | The gallery follows the library's marks: "Take out of the library" at once | `v2/project/Gallery.tsx` |
| A project could be renamed to the name of another project of the same person (a new project refuses that), and the list showed two projects that read the same | The rename answers "You already have a project with that name." | `crates/server/src/http/projects.rs` |
| Offline, the viewer of a waiting take said "You can send the next prompt while this one is being made." | "No connection to the team server. It is sent when the connection is back." | `v2/project/Viewer.tsx` |
| A take that waits for Google Flow could be cancelled in the viewer only | The tile's right-click menu has Cancel too | `v2/project/Gallery.tsx` |
| Google Flow's sentence says "press Resume" and the project page had no such button | The viewer of a waiting take has Resume while Flow's queue is paused (`walka-07`) | `v2/project/Viewer.tsx` |
| A take that waited for Google Flow and was cancelled still showed Cancel for a moment | A cancelled or failed take has no Cancel and no Resume | `v2/project/Viewer.tsx` |
| At 1100 by 700 the project's buttons were cut ("Send to Dr...", "Share with peo..."), and beside an open viewer the All / Pictures / Videos switch was pressed into the count of items (`walka-03`) | The project's name gives way, never the buttons; the gallery's controls go under the heading, whole (`walka-04`) | `v2/project/ProjectHeader.tsx`, `Gallery.tsx` |
| At its narrowest the viewer cut "Use the prompt and settings again" | The viewer's narrowest width is 324 px (was 300) | `v2/project/ProjectPage.tsx` |
| The pencil beside the project's name, the grid and list icons and the size button said nothing under the pointer | Each says its word | `v2/project/ProjectHeader.tsx`, `Gallery.tsx` |
| With the Google button and an error line the sign-in card was taller than a 1100 by 700 window: the icon was cut at the top, the card's end at the bottom, and nothing scrolled (`walka-05`) | The screen scrolls from its top when it does not fit (`walka-06`) | `v2/SignIn.tsx` |
| "Choose a password" on the join form did not say how long it must be (the answer came only after a refusal) | "At least 10 characters", as on the reset form | `v2/SignIn.tsx` |
| The Docs page told editors to pick a "Type of generation" such as "New video", to press Download on their own items and Share at the top; none of these is in the app any more | The entries say what the app has: Video or Picture and "How to make it", files saved by themselves and "Show in folder", "Share with people" | `v2/docs/howTo.ts` |

Changed outside the editor's own files, for the join with `v2-walk-b`: `crates/server/src/http/projects.rs` (the
rename check, ten lines in `patch`) and `app/src/v2/docs/howTo.ts` (seven lines of the entries `make`, `references`,
`download`, `share` and `library`).

### How it was walked

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1452 and a window that is never
shown), driven with mouse and key events through the DevTools Protocol, at 1600 by 900 and at 1100 by 700 (the size
of the page was set through the same protocol). A stack of the walk's own: database `takes_walka` (dropped
afterwards), `takes-server` on 9041, the stand-in API on 9042 and 9043 with a saved copy of the providers' list, a
local key guard on 9044, `tools/dev/fake-google.mjs` on 9045 in Google's place (sign-in and the company Drive), a
program in the browser's place (`TAKES_BROWSER`), a `claude.cmd` that only writes its arguments, and
`tools/dev/flow-standin.mjs` as the Google Flow helper of one window. Three windows: the owner (Olivia Owner), an
editor who joined with an invite (Eddie Editor), and a second window that was a manager (Mona Manager) and then a
second editor (Erin, with a name of 78 characters). 12 video and 10 picture models were switched on. The file dialog,
"Show in folder", "Open the folder" and the app's exit were answered inside the page and never reached Windows. No
paid API, no real Google, no real Google Flow and no `claude` was called.

Seen working, as an editor: sign-in (empty fields, a wrong password, a wrong address, a server that is away, an
address without https), sign out and in again, the Google button with the stand-in (waiting and Cancel, an address
the team does not know, the right one), "Join with an invite link" (not a link, a dead link, a short password, two
passwords that differ, with and without a name), "I have a reset link" (the same). Projects: new (empty, spaces, 300
characters, a name that is taken), search, both tabs and their empty states, the right-click menu (Open, Open in a
new tab, Share with people, Send to Drive), rename, cards at both sizes. Tabs: 19 at once, Ctrl+T, Ctrl+W, Ctrl+Tab,
the cross, the last tab; a second person signing in on the same laptop gets their own tabs. The Make form: both
sides, every way of making of 17 models (24 forms) and the models made with Google Flow, references by the Add button, by drop and by paste, 34
pictures against a limit of 30, wrong kinds, an empty and a broken file, remove; the @ list (typed, narrowed, Enter,
Tab, the button, Escape, a click on a mention); a prompt of 6,720 characters ("The prompt is too long. The limit is
4,000 characters."), the handle; every setting and every lock (a locked 720p against a model without it, a locked
model, a locked way); Generate and Ctrl+Enter; nine takes at once with three kinds of failure; Cancel of a waiting
take, in the menu and in the viewer; a manager switching a model off and on while the form is open. The gallery:
grid and list, All / Pictures / Videos, every filter, the right-click menu's entries, the viewer (Details, More,
arrows, Space, Escape, View large), remove and put back, save to and take out of the library, "Show in folder" (the
call only), Send to Drive with the stand-in. Google Flow with the stand-in: the form's line, the waiting sentences
(sign in; paused for the team), Needs you's rows and their buttons, Resume, Cancel, a picture and a Veo video, "Get
in 4K" (saved), "Get in 2K" (the limit; the credits question, a click beside it, "Get it"). The Library: search, the
switch, the model filter, a clip's panel and menu, rename, take out, as its maker and as another person. Needs you.
Settings: the password (four refusals, then the change), Google Flow (it does not start the helper when the page is
opened; the button does), its rules, Claude (connect and disconnect with the stand-in), the company Drive as the
owner. A project shared to look at and then to edit, seen by the second editor, and taken back. Offline: the header,
a waiting take, the Library, Needs you, a new project. No provider's or API's name, price or key was found in any
text an editor reads.

### What is left

- **There is no Archive in version 2's pages.** The app core and the server can archive a project for one person
  (`project_set_archived`); no page has a control for it, and an archived project cannot be reached. Not added here.
- **Another person's full file cannot be had from the app.** "Download" and "Use as a reference" on an item or a
  Library clip that another person made answer "The file is on Eddie Editor's laptop." (with "Open in Drive" once it
  was sent there and the folder opens for the person). The buttons are shown all the same. That is the laptop-first
  design, not a fault of a page; the team's Library is of little use across people until files are sent to Drive.
- **In a project shared to look at**, the tile menu still lists "Use as a reference", "Use the prompt and settings
  again", "Remove from my gallery" and "Take out of the library"; each answers with one sentence why not.
- **"Try again" is not a button of its own.** A failed take offers "Use the prompt and settings again" (then
  Generate). **A take that is being made cannot be cancelled**, only one that still waits.
- **One Make form for a tab**, whatever project the tab opens: the prompt and the references of the last project are
  still there in the next one. By design; a person may take it for a fault.
- The left menu's own button has no word under the pointer (the design system's button takes none).
- Two projects can still read the same when their names differ only in spaces.
- Not walked: a real installer, the real Google, the real Google Flow, a send to Drive that is stopped half way,
  the update line, the app on a second monitor or at another Windows scale.
- Seen once and not found again: the rename dialog closed by itself while the walk's script was typing into it.
- While the page server reloads changed code, the debug page can go blank until it is loaded again (the debug app
  only; an installed app has no page server).

## Keys never reach a laptop: the check (2026-11-25)

A security review on branch `v2-keycheck` (from `v2` at 92abdc8), after the owner's words "make this absolutely sure
that the keys are not present on the installers pc". The code was read as an attacker would, and a made-up key was
followed through a stack of the check's own (database `takes_keycheck`, ports 9071 to 9075, pages 1455; all stopped
and dropped afterwards). No real API, nothing on Cloudflare, no real key. The owner's page is `docs/v2/KEYS.md`.

**The answer: no plain key reached a laptop, in any form that was looked for.** One thing was changed in code (the
guard's methods, below); everything else that was found is written down, not changed.

### What was done with the made-up keys

Three made-up keys of 64 characters. The owner stored one on the Keys page (Revana; the stand-in API takes it), the
manager stored a second (Kie) and replaced it with a third. The editor made three videos and three pictures in the
app (four before and two after a restart of the team server). A hand-made "second laptop" of the editor claimed a
row over plain HTTP, renewed it and tried the guard. Every answer of the server and of the guard went through a
recording proxy (1,335 calls; the 29 without an answer were sent while the server was restarting).

Each key was looked for as UTF-8, UTF-16 (both byte orders), base64 and base64url (three alignments), hex (both
cases) and as three 20-character pieces. The search was proved first on files that do hold a key in each form.

| Place | Result |
|---|---|
| The server's answers to the editor's app and the editor's second laptop (548), whole: status, headers, body | not found |
| The server's answers to the manager's app (349) and the owner's app (354) | not found |
| The server's answers without a sign-in (16) and to the two agent sign-ins (16) | not found |
| The guard's answers to the laptops (52) | not found |
| What the apps sent: the key is in the body of `POST /v1/admin/keys` and `POST /v1/admin/keys/{id}/key` only (13 calls, 10 of them the check's own refused ones) | as it must be |
| The three apps' data folders after they were closed (local database, settings, web view storage, downloads: 2,571 files, 193 MB) | not found; no sealed key either |
| The three apps' entries in the Windows Credential Manager (the sign-in token, 86 bytes each) | not found |
| The team server's log, the guard's log, the stand-in's log, the apps' own output | not found; no sealed key either |
| `pg_dump` of the database: the two keys are there as 104 sealed bytes each (`provider_accounts.key_enc`) and 4 last characters | not found in plain |
| The audit rows (`provider_added`, `provider_key_rotated`, 7 `key_handed_out`, all `sealed: true`) | the last 4 characters only |
| `GET /v1/admin/keys` as manager and as owner: a key's fields are its id, label, API, `key_last4` (4 characters), status, balance, people, spend | no route gives a key back: `GET /v1/admin/keys/{id}` and `.../key` are 405, an editor gets 403 everywhere under `/v1/admin` and `/v1/manage` |
| An agent's sign-in (the command line `takes` and its MCP door): `POST /v1/work/claim` 403 `app_only`; a manager's reads the same Keys list | no key, no sealed key |
| The server's refusals of a key (too short, a taken label, an unknown API, a body that is cut off, a key with a line end) | none repeats the key |
| The release programs in `target/release` (`takes-app.exe`, `takes.exe`): the names of the server's secrets, the guard's address, a `dev-data` path, any 44-character base64 text other than the pages' own hashes and the updater's public key | none inside |
| `tauri.conf.json` and `tools/release/release.mjs`: what an installer carries | the app, `takes.exe`, the Google Flow helper and extension; no `dev-data` file, no key, no guard secret, no master key |
| Stored at once and for good: both keys were in the database after the answer 201, and after the server's restart the next takes were made on the first | yes |

### What the hand-made laptop could and could not do

- The claim's answer has `route: {account, provider, base_url, upload_base, guard, options, local_ok, spec}` and
  `guard: {url, sealed, expires_at}`: a sealed key of 359 characters, good for 600 seconds. It cannot be opened without
  the guard's secret (AES-256-GCM); the key's text is not in it in any readable form. Each renewal brought another
  sealed key (4 for one row). After the row was cancelled a renewal answered 409 `lease_lost`; after signing out, 401.
- **The guard refused:** another port of the same computer, a host on the internet, a host that only starts like
  the API's, a name and password in the address, the API's host written before an `@`, a backslash trick, a sealed
  key with one character changed. The laptop's own `Authorization`, `Cookie` and `X-Forwarded-Host` were not passed on.
- **The guard let through, with the sealed key:** any path on the API's host. The laptop read the API's balance and
  its list of models, read another generation of the same key, and sent a new paid request of its own that the team
  server never saw. The last sealed key still worked at the guard after the row was cancelled, until it ran out.
  This is the known limit ("What is left" under "The key guard as built"): the guard protects the key, not the
  spending.

### What was changed

- `guard/worker.js`: **only `GET`, `HEAD` and `POST` are passed on**; anything else is `guard_bad_request` before the
  sealed key is opened. The adapters send nothing else with a key (`crates/providers/src/revana.rs`, `kie.rs`).
  Before, every method went on to the API: `PUT`, `PATCH` and `DELETE` could change things there, and `TRACE` asks a
  server to send the request back, which would carry the key to the laptop if an API answered it. Seen on the local
  guard: `PUT`, `PATCH`, `DELETE` and `OPTIONS` 400, takes still made. **The Worker on Cloudflare is still the file
  of 2026-11-24** (the committed file of that day has the recorded hash `3f561a20...818aaba6`): the changed file must
  be put there to count. `docs/v2/LAPTOP.md` and `guard/README.md` say so.

No Rust and no page code was changed, so `cargo check` and `tsc` had nothing new to check.

### What was found and not changed (most serious first)

1. **The server PC holds everything.** The database with the sealed keys and the master key file open every key;
   the guard's secret (`dev-data/live/guard.key`) and one sealed key from any laptop open that key. Any file with a
   key in plain text on this PC is the key. No code can change that: the PC must be kept clean and the files kept
   to itself (`docs/v2/KEYS.md`).
2. **The guard checks the host, not the path** (`guard/worker.js`, the host check; `takes_providers::key_use` names
   hosts only). Whether Revana's or Kie's API has an address that shows a key back, or one that repeats the request's
   headers, was not checked (no real API was called). Recommended: a list of path beginnings in the sealed key
   (`paths`, filled by each adapter's `key_use`: for Revana `/v1/uploads` and `/v1/generations`, for Kie
   `/api/v1/jobs/` and its upload path) that the guard checks when it is there. The Worker of today ignores a field
   it does not know, so the server can send it before the Worker is changed.
3. **`ALLOWED_HOSTS` is not set on the Worker** (`guard/wrangler.toml` has the line as a comment). With it set to
   the three real hosts, a wrong address in the server's database could never make the guard send a key elsewhere.
4. **A sealed key is good for 10 minutes** after a cancel, a sign-out or a person being switched off
   (`DEFAULT_SEALED_SECS` in `crates/server/src/guard.rs`). The app renews every 40 seconds, so 2 to 3 minutes
   (`TAKES_GUARD_SEALED_S=180`) would do; shorter needs the server PC's clock to be right within that time.
5. **Spending through the guard that the team server does not see** (above). A person who is signed in can always
   get a sealed key by sending a request. Only the API's own record shows such spending; compare it with the Costs
   page from time to time.
6. **The claim's answer names the API** (`provider`, `base_url`) and the most a take may cost, on an editor's
   laptop. The pages show none of it, but it is in the app core's memory. Not a key matter.
7. The last 4 characters are shown of a key of 8 characters or more (`MIN_KEY_CHARS` in
   `crates/server/src/admin.rs`). Real keys are far longer.

### What was not checked

The real Revana and Kie APIs (whether they can show or repeat a key); the Worker as it runs on Cloudflare (its
settings, Cloudflare's own logs); a reference file through the guard and a move to another key (walked on
2026-11-24); the memory of a running app; Postgres's own log (it is the shared one of the main checkout; by default
it writes no values); the owner's team server, its files and the real key (never touched); an installer opened up
(the programs it is made of were looked at instead).

## Ready for Lightsail (2026-11-25)

Built on 2026-11-25 on branch `v2-deploy` (from `v2` at 92abdc8). The owner's words: "we will use the amazon light
sail. set up everything else literally everything for now just leave the light sail part i will get you the account
soon". There is no Amazon account yet, so **nothing was put anywhere**: no machine, no SSH, no Docker run. What is
here makes the day the account arrives short: the owner clicks ten things at Amazon and gives two facts, and one
command does the rest. The page for the owner is [`LIGHTSAIL.md`](LIGHTSAIL.md); the technical reference is
`deploy/README.md`. No test was written or run.

### What is new

- **`deploy/` is for version 2 now** (it was for version 1 on an Oracle server, and never ran). The image has no
  ffmpeg; the Compose file has no worker and no old-archive settings, and sets the key guard's address and secret,
  the Google client of the sign-in and the company Drive (`TAKES_GOOGLE_SIGNIN_CLIENT_ID` and `_SECRET`), the
  releases folder, the master key, the trusted proxy range and the public address. Every `TAKES_*` setting the
  server's code reads is either set there or named in `deploy/README.md`, "Settings left out", with the reason.
- **https with no domain to buy.** One setting decides, `TAKES_DOMAIN` in the machine's `.env`: empty means the free
  name made from the machine's static IP (`203-0-113-7.sslip.io`), which Caddy gets a certificate for; a domain of
  the owner's own goes there later.
- **`node tools/deploy/pack.mjs`**: one archive of what the server's build needs, from the last commit, byte for
  byte as git stores it (so with LF line ends): the workspace's `Cargo.toml` and `Cargo.lock`, the source of every
  crate without tests, the desktop app's `Cargo.toml` with a one-line placeholder for its code, and `deploy/`.
  216 files, 2.4 MiB of text, 678 KiB packed. It refuses anything that is not source text, and says which changed
  files are not committed and so not in it. The archive is `dist-deploy/tavio-server-<version>-<commit>.tar.gz`
  (ignored by git).
- **`deploy/setup.sh`**: from a fresh Ubuntu to a running server, asking nothing. Docker (Ubuntu's packages), ports
  80 and 443 in the machine's own firewall when that is on, a 4 GB swap file under 4 GB of memory, the settings file
  with a database password and a master key it makes once, the name, the build, the start, a wait for `/v1/health`
  on the machine and over https, the owner's first account when the database has none (the password is made there
  and shown only when a person runs the script at a terminal), `takes-server guard check`, and a nightly backup.
  A second run keeps every secret and account.
- **`deploy/backup.sh`**: one dated copy of the database, the media folder and the settings file (with the master
  key). Every night by cron; the newest 7 are kept.
- **`node tools/deploy/lightsail.mjs`**: `up` packs, sends the archive and this run's settings through SSH, runs
  `setup.sh`, brings the owner's first sign-in to `dev-data/cloud/sign-in.txt` (deleting it on the machine) and asks
  the https address from this computer. `release <version>` sends an installer into the server's releases folder
  (`latest.json` last). `backup` brings a copy to `dev-data/cloud/backups`. `check` is the three checks. `up
  --dry-run` connects to nothing and reads no secret. The key guard's secret and the Google client are read in
  memory and travel inside the SSH connection only; no file holds them on the way.
- **`node tools/dev/team.mjs key <file> --server https://<name>`**: the Keys page's two calls against a server that
  is not this computer's. It signs in as the owner with `dev-data/cloud/sign-in.txt` (or `--sign-in <file>`).
  Plain http is taken for this computer only, as in the app.

### The machine and its cost

- **The plan: 12 dollars a month** (2 GB memory, 2 vCPUs, 60 GB SSD, Ubuntu 24.04). The static IP costs nothing
  while attached (0.005 dollars an hour when not), snapshots 0.05 dollars a GB a month, so about 3 dollars for
  daily snapshots of this disk. Read on Amazon's own price page and FAQ on 2026-11-25.
- **Why 2 GB.** Running needs a few hundred MB. The build needs more: a release build from the unpacked archive on
  this PC, with 2 jobs, took 6 min 20 s, and the largest compiler process held 1,130 MB (Windows, looked at every
  3 seconds). So 2 GB with the 4 GB swap file builds with room; the 1 GB plan (7 dollars) would have to swap through
  the server's own compile, and was not tried. A plan cannot be made smaller later.
- **How long there.** Not measured. A small Lightsail machine's two vCPUs are slower than this PC's cores and may be
  slowed further after a long burst, so the pages say 20 to 40 minutes for the first build. Later builds compile
  only the workspace's own crates: Docker keeps the compiled dependencies between builds (two cache folders).
- **Building for Linux on this PC** is not practical without Docker or WSL: `ring` and OpenSSL (the server's https
  calls use the system's TLS) need a C compiler for Linux. Nothing was installed for it.

### Choices made where the brief was silent

- **Start fresh, not move.** The cloud server starts empty. This PC's team server holds three made-up sign-ins, test
  projects and one key; the key is stored again with one command, every app has to sign in again anyway (the
  address changes), and a move would carry this PC's master key across for nothing the team needs. How a move would
  be done is in `deploy/README.md`.
- The owner's first account is `owner@example.com` unless `--owner-email` says otherwise. The owner's own email there
  lets "Continue with Google" find the account.
- The owner's first password is not shown in the tool's output: it goes to `dev-data/cloud/sign-in.txt` on this
  computer, as the three sign-ins of the local server go to `dev-data/team/sign-in.txt`.
- The machine keeps its state beside the code, not in it (`~/tavio/.env`, `releases`, `backups`), so an update
  replaces the whole code folder and no stale file (an old migration) can stay.
- The archive is made from the last commit, not from the files on disk.
- The server's port is published on the machine's own `127.0.0.1:8787`, for the health check.
- The free name follows the address the sending tool connects to; a run by hand never changes it.
- The image is built with the Rust of this PC (`rust:1.96-bookworm`), not "the newest".
- Each container keeps at most 50 MB of its own output (Docker's log files are capped in the Compose file).
- `setup-ubuntu.sh` is `setup.sh` now; its Oracle firewall part is gone.

### How it was seen to work

Without Docker, a Linux machine or an account, these were done on this PC:

1. `docker-compose.yml` parses as YAML (PyYAML); every `${NAME}` it asks for is in `.env.example`; of the 45
   `TAKES_*` names in the server's code, 14 are set by the Compose file and 31 are in the left-out table.
2. `bash -n` passes on `setup.sh` and `backup.sh`. The settings part of `setup.sh` was run in Git Bash, fed by the
   real `lightsail.mjs` with made-up secrets: 12 checks right (the password and master key made, the guard's secret
   and the Google client arrive unchanged, the free name from an address, no carriage return, the hand-over file
   deleted), the same file byte for byte after a second run, and a domain handed over replaces the name.
3. The archive was unpacked with GNU tar and every file compared with the commit's own (216 files, none differs).
   From the unpacked copy, with no `DATABASE_URL` set: `cargo check --locked -p takes-server` passes (48 s), and
   `cargo build --release --locked -p takes-server -j 2` passes (6 min 20 s). `Cargo.lock` was not changed by either.
4. **The server built from the archive ran**, on port 9086 with the database `takes_deploycheck` and a listener in
   Revana's place: `admin create` with the password on standard input (the way `setup.sh` sends it), then
   `team.mjs key --server` with a made-up key: stored and sealed, the listener got `GET /v1/balance` and
   `GET /v1/models`, a second run gave the key its new text, the default sign-in file was read, and plain http to
   another computer, an address that does not answer, a wrong password and a missing sign-in file were each refused
   in words. Nothing of the key or the password was in the tool's output. 16 checks right; the server stopped, the
   database dropped.
5. `ssh -G` (it only prints how it reads its options) took the tool's options the same way with both ssh programs
   on this PC (Git's and Windows' own). `lightsail.mjs up --dry-run` says its eight steps.
6. The four image tags exist on Docker Hub (`rust:1.96-bookworm`, `debian:bookworm-slim`, `postgres:17`, `caddy:2`).
7. The Caddyfile was read against Caddy's rules, not run.

### What is left

All of it waits for the machine:

- **The image was never built**, so the server was never compiled on Linux. (One block of the server is for Unix
  only: waiting for `docker stop`'s signal.)
- **The Compose stack never ran**: the three containers together, the fixed network range, the releases folder
  mounted read-only, the health check of the database.
- **Caddy and the certificate** for an `sslip.io` name (its site says Let's Encrypt allows it 250,000 certificates),
  and the app signing in to that name.
- **`setup.sh` as a whole**: Ubuntu's Docker packages on Lightsail's image, the swap file, the wait for the machine's
  own package lock, the first account through `docker compose exec`, the cron line. And `backup.sh`, and the restore
  lines of `deploy/README.md`.
- **`lightsail.mjs` over a real SSH connection**: sending through `ssh`'s standard input, the SHA-256 comparison,
  Windows' rule about who may read the key file, a build that outlasts a dropped connection (then: run `up` again).
- **Lightsail itself**: that its Ubuntu image lets the user `ubuntu` use `sudo` with no password, that the default
  firewall has port 80 open and not 443, how long the first build takes, whether Amazon slows it.
- **The key guard from the cloud**: `guard check` from the machine, and a take made by a laptop through the guard
  with the server in the cloud.
- **Google**: "Publish app" wants a home page and a privacy page on the server's address; nobody has tried that
  with an `sslip.io` name.
- **The installer for the team**: `release.mjs build --server` with the default server address (another branch),
  `lightsail.mjs release`, and an installed app updating itself from the cloud server.

## The open gaps closed (2026-11-25)

Built on 2026-11-25 on branch `v2-gaps` (from `v2` at 92abdc8), after the owner read the list of what version 2 did
not have and said: "finish everything and then give me the installer i will install it on two different laptops to
test it". Eight things, the most important first. No test was written or run; `cargo check --workspace` and
`npx tsc --noEmit -p tsconfig.json` pass. The pictures are `docs/v2/shots/gaps-01` to `gaps-23` (the web view of the
debug desktop app only). The version stays 2.0.0.

### What a person sees

1. **The server's address is filled in.** An installer that was built for a team server starts with that address:
   on the sign-in page (`gaps-01`), under "Join with an invite link" (the field starts with `<address>/invite/`,
   `gaps-02`) and under "I have a reset link" (`<address>/reset/`). A person only types the email and the password,
   or the rest of the link. A whole link pasted behind that start takes its place, so the field never holds two
   addresses. The address can still be changed. A build made without an address starts empty, as before. An address
   given at start (`--server`, `TAKES_SERVER`) and the address of the last sign-in still come first.
2. **Remove a key.** "i donot want to get my keys stolen". The three dots of a key's row on Keys have **Remove**. It
   asks first: "Remove this key? Second key: the key is erased from the server and cannot be used again. Its costs
   and history stay." with "Keep the key" and "Remove" (`gaps-17`); a click beside it keeps the key. Then the key is
   gone from Keys, from the choice of keys on People and from every model's list. What was made with it still says
   so in History ("Revana · Stand-in (removed)") and still counts in Costs. The last key that is on can be removed
   too: the page then says "Nothing can be made with Revana now. No key of Revana is switched on. Add a key or
   switch one on to make with it again." (`gaps-18`), and a project offers only what Google Flow makes. A new key
   may have the name of a removed one.
3. **"Try again" on a failed take.** The first line of a failed tile's right-click menu (`gaps-08`), of a failed
   list row's menu, and a green button in the viewer of a failed take (`gaps-09`). It sends the same request again as
   a new take: the same model, way of making, prompt, references and settings. The failed tile stays. A toast says
   "Sent again as a new take. The failed one stays." A model that is made with Google Flow goes to Google Flow again
   (`gaps-10`).
4. **One Make form for each project.** Every project shows its own last form: the side (Video or Picture), the
   model, the way of making, the prompt, the references and the settings (`gaps-05`, `gaps-07`), in whichever tab it
   is opened, and after the app was closed and opened again. A project that is opened for the first time starts with
   an empty prompt and no references, on the model and settings the person was working with (`gaps-06`). The locks
   stay a person's own, as they were.
5. **Archive a project.** On Projects a right click on one of a person's own projects has **Archive**. It asks:
   "Archive this project? Old ad moves to the Archived tab. Nothing in it is deleted, and Put back brings it back."
   (`gaps-03`). A third tab, **Archived**, lists them, each marked "Archived" (`gaps-04`). A click on an archived
   project opens nothing: "Old ad is archived. Right click it and choose Put back to open it again." Its menu has
   **Put back** only.
6. **Tables in a small window.** In a window of 1100 by 700 the People, Keys and History tables no longer scroll
   sideways. The columns that matter least give way first, and the three dots of a row stay at the right edge
   (`gaps-11` to `gaps-16`, `gaps-23` with a row's menu open). No header wraps and no word is broken.
7. **"Get in 4K" from another laptop.** A picture or video that one laptop made with Google Flow offers "Get in 2K"
   and "Get in 4K" (a video: "Get in 1080p", "Get in 4K") on the team's other laptops too (`gaps-20`). The file is
   saved in that laptop's own folder of the project, under the name the original would have there, plus the size
   (`gaps-21`). Items made before this build have no entry.
8. **One way of writing a time.** The time of day is written as "4:19 AM" everywhere: Needs you ("since today,
   1:17 PM", `gaps-22`), History, the reset link's sentence ("until Thu 26 Nov, 1:16 PM", `gaps-19`), the update
   deadline, the company Drive part, Google Flow's pause.

### The data shapes

- **The team server's database, migration 32** (`0032_key_removed_flow_ids.sql`; it only adds):
  `provider_accounts.removed_at` (when a key was removed; NULL for a key that is there) and
  `generations.flow_project`, `generations.flow_media` (Google Flow's own project and its id of the take's file;
  NULL for every take that was not made with Google Flow, and for takes made before this).
- **`DELETE /v1/admin/keys/{id}`** (managers and the owner) -> `{removed: true, label}`. In one transaction: the
  stored secret is replaced by an empty text, sealed like every key (40 bytes in place of the key's); `key_last4`
  is emptied; the key is switched off; its label gets " (removed)" (or " (removed 2)", ...) so the name is free;
  `removed_at` is set; its faults are cleared; its rows in every model's list (`model_policy`) are deleted (they
  are settings, not records); the people who were put on it go back to the team's keys
  (`users.provider_account_id` NULL). The row itself stays: costs, the history and the audit rows point at it. The
  audit row is `provider_removed` with who did it (`{account, provider, models, people}`). 404 `no_such_key` for a
  key that is not there or was removed before, and for the Google Flow option.
- **`GET /v1/admin/keys`** also answers `without_key`: the APIs that had a key once and have none switched on now.
  A removed key is left out of `keys`, of the People page's key choice (`PATCH /v1/admin/people/{id}` refuses its
  id), of a model's list (`PUT /v1/manage/models/{id}/routes` refuses its id), of the overview and of
  the server's own list of accounts (`admin::list_accounts`); it cannot be renamed, switched on or given a new key. No fault is ever noted on it.
- **`POST /v1/work/{id}/finished`** takes `flow_project` and `flow_media` (both optional; letters, digits and `-`,
  at most 64). The server writes them before it marks the take done, so the change that tells the other laptops
  carries them. **`GenerationView`** (what every app is told of a take) has `flow_project` and `flow_media`, for a
  finished take only. An older app ignores them; an older server does not send them.
- **The laptop's database**: no new step. `generations.flow_project` and `flow_media` (step 15) are now also
  written from the team server's view of a take; `flow_take` (the helper's own name of a take) stays a laptop's own.
  `flow_items` and `flow_item` no longer ask for `flow_take`.
- **The helper** is asked as before (`POST /api/takes/{id}/bigger` with `flow_project`, `media_id`, `kind`). For a
  take another laptop made, the id in the address is made up from Flow's id of the file: `t` and its 32 hex digits
  (the helper takes any name of that shape for a take it never knew: `takes.restore`).
- **A build setting**: `TAKES_DEFAULT_SERVER`, read when `takes-app-core` is compiled (`option_env!`).
  `tools/release/release.mjs build` sets it from `--server`, else from `"server"` in
  `tools/release/release.config.json`, and takes it away when there is none. `app_info` answers `default_server`.
- **The tabs kept on a laptop** (`localStorage`, `takes.tabs.<person>`): version 2. `{v: 2, shape, active, tabs,
  forms}`; `forms` is one form for each project (`p<project id>`) and for each tab that has no project yet (the
  tab's id), the 40 used last, without the list of models. The tabs of version 1 are still read; its forms (one for
  a tab) are not.
- **Commands**: `manage_remove_key(id)`. Nothing else is new: "Try again" is `generate` with the failed take's own
  request, Archive is `project_set_archived` and `list_projects(true)`, which were there.

### Where it is

| Part | Where |
|---|---|
| The build's address | `crates/app-core/src/config.rs` (`default_server`), `host.rs` (`resume`), `app/src-tauri/src/lib.rs` (`AppInfo`), `app/src/v2/SignIn.tsx` (`oneLink`), `tools/release/release.mjs`, `docs/release.md` |
| Remove a key | `crates/server/migrations/0032_key_removed_flow_ids.sql`, `crates/server/src/admin.rs` (`remove_account_as`), `http/keys.rs` (`remove`, `without_key`), `http/mod.rs`, `routing.rs` (`note_fault`), `http/people.rs`, `http/manage_models.rs`, `http/overview.rs`; `crates/app-core/src/manage.rs`, `remote.rs`; `app/src-tauri/src/manage.rs`; `app/src/lib/manage.ts`, `v2/pages/KeysPage.tsx` (`RemoveKey`, the banner) |
| Try again | `app/src/v2/project/actions.ts` (`tryAgain`), `Gallery.tsx` (`menuOf`), `Viewer.tsx`, `icons.tsx` (`RetryIcon`) |
| One form for each project | `app/src/v2/tabs.ts` (`keyOf`, `keepOpen`, `takeForm`, `followProject`, `openFormKey`), `composer/intake.ts`, `composer/useGenerate.ts`, `v2/pages/LibraryPage.tsx` |
| Archive | `app/src/v2/pages/ProjectsPage.tsx`, `v2/project/icons.tsx` (`ArchiveIcon`, `UnarchiveIcon`) |
| Tables | `app/src/v2/tableFit.ts` (new: `useRoom`, `fitColumns`), `v2/pages/PeoplePage.tsx`, `KeysPage.tsx`, `HistoryPage.tsx`, `styles/globals.css` (`.tv-fit-table`) |
| Get in 4K from another laptop | `crates/core/src/wire.rs`, `crates/server/src/http/work.rs` (`finished`), `http/generations.rs`; `crates/client-db/src/laptop.rs`, `sync.rs`; `crates/app-core/src/work.rs`, `flow.rs` (`helper_take`); the words in `app/src/v2/project/Viewer.tsx`, `flowBigger.ts` |
| One way of writing a time | `app/src/v2/updateDeadline.tsx` (`dayTime`), `lib/password.ts` (`untilWords`), `v2/pages/GoogleFlowPart.tsx`, `flow/helper/tavio/status.py` |
| The Docs texts | `app/src/v2/docs/howTo.ts` (Try again, a form for each project, Get in 4K on another laptop, Remove a key, the new entry "Archive a project"), `docs/v2/INSTALL.md` |

**How a table fits** (`tableFit.ts`). Each column says the least width it needs (`min`), its share when it shares
the rest (`share`, the number of `proportional(n)`), and its turn to give way (`drop`: 1 leaves first; without it
the column always stays). `useRoom` measures the table's own box; `fitColumns` takes columns away in their turn
until the rest fits. Columns that share the rest keep their shares, so together they need the tightest one's width
for one share times all shares, not the sum of their least widths. The turns:

| Table | Give way, first to last | Always there |
|---|---|---|
| People | Signs in with, Made in all, This month, Made today, Last active, Key, Today | Person, Role, Status, the menu |
| Keys | All time, This month, People, In use now, Today, API | Key, Status, Balance, the menu |
| History | References, the small picture, Model and API, Cost | Who and project, Prompt and settings, State, When |

At 1100 by 700 with the left menu open: People shows Person, Role, Status, Key, Last active, Today; Keys shows API,
Key, Status, Balance, Today; History shows Who and project, Prompt and settings, State, When (a click on a row
still shows everything in the side panel). With the left menu closed each shows one or two more. At 1600 by 900
all columns are there.

**The pinned menu column** is the design system's own (`useTableStickyColumns`, `endKeys: ['id']`). One rule in
`globals.css` goes with it: a table lies edge to edge over the page's side padding, but the web view holds a pinned
cell at the padding's inner edge, 24 px left of its place, where it covered the end of the column before it ("Toda",
"$0.0"). The rule moves the pinned cells back by those 24 px and makes them see-through (the design system paints
them in the card colour, which stood out from the page as a lighter band).

### Choices made where the brief was silent

- **The same address for two things.** `--server` / `"server"` of the release tool was already the address in
  `latest.json`; it is now also the app's default address. It must be `https://...`, or `http://127.0.0.1` /
  `http://localhost` (the app itself refuses plain http to any other computer, as before).
- **The link fields start with the server's part of a link**, not with a second field for the address: an invite
  or a reset link is one text, and people paste it whole.
- **A removed key keeps its row under another label** ("Stand-in (removed)"). The label column is unique; a
  migration may only add, so the name is freed by renaming the removed row. History and Costs then say which key it
  was and that it is gone.
- **A model's list loses a removed key's entry for good** (the rows of `model_policy`). They are settings; nothing
  that was made points at them.
- **Takes when a key is removed.** A take that still waits to be sent on that key is treated as with a key that is
  switched off (it moves to another key of the model, or waits and then fails). A take that is being made with it
  cannot be fetched any more and fails. The question says so when the key is in use ("2 takes are being made with
  it now and will fail."); the removal is not refused, because a key that must go must go at once.
- **The banner names an API that had a key once and has none on now**, not every API a key could be added for: a
  team that never used Kie is not told that nothing can be made with Kie.
- **No tool for Claude removes a key.** The route is there for a manager's app; `manage_key_set` is unchanged.
- **"Try again" only on a person's own failed take** (a cancelled one too: it is a failed take to the app). On
  another person's take in a shared project the menu still shows the line and answers "Only Eddie Editor can try
  this take again."; the viewer shows no button there.
- **"Try again" sends the take's own settings, not the person's locks.** A lock belongs to the form; this is the
  same request again. The app core checks it like every new request: a model that is no longer offered, a setting
  the managers no longer allow, or a reference that is not on this laptop is said in one sentence, and nothing is
  sent.
- **A form belongs to the project on this laptop.** It is kept in the web view's own storage, as the tabs were. It
  does not travel to another laptop, and two tabs on one project show the same form.
- **A tab that has no project yet has a form of its own.** The Library's "Use as a reference" puts a clip into the
  form of the project the tab had open last ("Added to the references of the Make form of the project this tab had
  open last.", with "Open the last project"); in a tab that never had a project it says "Open a project in this tab
  first. The clip then goes into that project's Make form."
- **The first tab no longer takes the form from before there were tabs.** Every project starts empty the first time.
- **Only a person's own project has Archive**, as the brief says; archiving is that person's own
  (`project_members.archived`), so a shared project stays as it is for the others. An archived project that is open
  in another tab stays open there.
- **The Archive question's button is green, not red**: nothing is lost by it.
- **History has no pinned column**: it has no menu; a click on the row opens its side panel.
- **Flow's ids are kept for a finished take only**, and only in Flow's own shape.
- **The time of day: "4:19 AM"** (`clock` in `lib/format.ts`). History, the gallery's list, the viewer, the Library,
  Costs and Keys wrote it so already; Needs you, the update deadline, the company Drive part, the reset link and
  Google Flow's pause wrote "04:19".

### How it was seen to work

In the debug desktop app of this worktree (built with `TAURI_CONFIG` naming port 1454 and a window that is never
shown, and with `TAKES_DEFAULT_SERVER=http://127.0.0.1:9061`), driven with mouse and key events through the
DevTools Protocol, at 1600 by 900 and, for the tables, at 1100 by 700. A stack of the walk's own: database
`takes_gaps` (dropped afterwards), `takes-server` on 9061 (with `TAKES_LAPTOP_SILENT_S=30`), the stand-in API on
9062 and 9063 with a saved copy of the providers' list (128 models), a local key guard on 9064, the page server on
1454, `tools/dev/flow-standin.mjs` as the Google Flow helper. Two windows with two data folders, both signed in as
the owner (Olivia Owner): the first laptop and the second laptop. Three more people were made on the walk's server.
No real API, no real Google, no real Google Flow and no `claude` was used.

The file dialog was blocked before any button that opens one was pressed: the page's own call
(`plugin:dialog|open`) is answered inside the page, also after a reload of the page (the block is put in before the
page's own code). Proved first: the call answered in 1 ms with nothing, was noted as blocked, and the app's process
had no dialog window. One reference was then added through "Add" > "Picture" that way.

1. **The address.** A window started without `--server`: the sign-in page's Server address read
   `http://127.0.0.1:9061`, the join form's link `http://127.0.0.1:9061/invite/`, the reset form's
   `http://127.0.0.1:9061/reset/`. A whole link typed behind the start left only that link. The field could be
   emptied and typed anew.
2. **Remove a key.** "Second key" (a second stand-in key): the menu, the question, a click beside it (the key
   stayed), Remove, the toast "Second key is removed. The key is erased from the server." On the server: the row
   "Second key (removed)", off, no last four characters, in no model's list, its stored secret 40 bytes (an empty
   text, sealed) against 51 of the key that was there, the audit row `provider_removed` by Olivia Owner. Then the
   last key, with one editor put on it first: the page's banner, the editor back on "Team default", a project
   offering only Nano Banana 2.1 (Google Flow) with "No video model is switched on yet", History still saying
   "Revana · Stand-in (removed)". A new key called "Stand-in" again: accepted, in 128 models' lists, the banner
   gone, the six models offered again.
3. **Try again.** Kling 4.0 with one reference and the prompt "... #fail" (the stand-in fails it): "Try again" from
   the tile's menu, then from the list row's menu. Three takes on the server (g100 to g102) with the same model,
   way, prompt, settings and one reference each. Nano Banana 2.1, made with Google Flow, failed in the stand-in's
   scene "fail": "Try again" in the viewer, in the scene "ready", made the picture (g104, made with `flow`).
4. **A form for each project.** Alpha ad: Kling 4.0, a prompt, one reference. Beta ad, opened for the first time:
   an empty prompt, no reference, Kling 4.0; then Seedream 5.5 and its own prompt. Back and forth: each as it was
   left. Alpha in a second tab: the same form. After the app was closed like a person closes it and opened again:
   both forms as they were, the reference too. On the second laptop, with two tabs: each project kept its prompt
   across a change of tab and after its tab was closed.
5. **Archive.** Three projects; "Old ad" archived (the question, a click beside it, Archive, the toast); the tabs
   said My projects 2, Archived 1; a click on the archived card opened nothing and said why; Put back; archived
   again. On the server `project_members.archived` and three audit rows `project_archived`.
6. **Tables.** People (4 people, one with a name of 51 letters), Keys (2 keys) and History (5 takes), at both
   sizes, with the left menu open and closed: no sideways scrolling of the table, the menu button between 1048 and
   1076 px of 1100, no header on two lines, nothing under the menu column, the columns as listed above.
7. **Get in 4K from another laptop.** The first laptop made g104 with Google Flow; the server had its
   `flow_project` and `flow_media`. The first laptop still offered "Get in 2K" and "Get in 4K". The first app was
   stopped (its helper with it, port 8612 free). The second laptop, after sign-in: `flow_items` listed the picture;
   its menu had "Get in 2K" and "Get in 4K"; "Get in 4K" showed "Getting 4K from Google Flow" on the tile; its
   helper was asked `POST /api/takes/t74316132313142628663353137383566/bigger` with Flow's two ids, size `4k`,
   no credits; then "Saved as 2026-11-25_1304_g104_4K.webp" with "Show in folder", the "4K" mark, the file in
   `Tavio Generator/Beta ad/` of the second laptop's own downloads folder, and the menu "Show the 4K file in folder".
8. **Times.** The first app was stopped in the middle of a take. On the second laptop Needs you said "Your take in
   Alpha ad has been being made since today, 1:17 PM." and History "1:17 PM". The reset link's question said "until
   Thu 26 Nov, 1:16 PM".

Everything the walk started was stopped by its own PID (the second laptop's app by asking its own window to
close), the ports 9061 to 9065, 1454 and 8612 were free afterwards, and the database was dropped. No window of the
walk was ever shown and no dialog opened on the screen.

### What is left

- **Not seen: a release build with the address** (the walk's build was a debug build with the same setting), and
  **a build without it** (nothing reads the address then; by reading the code). The address must be one the
  laptops can reach and the app accepts: `https://...`. `http://127.0.0.1:8787` works on the server's own computer
  only.
- **Not seen: removing a key while a take is being made with it** (the question's extra sentence, and the take's
  end), **a manager removing a key** (the server asks for a manager or the owner, like every key route; the walk
  was the owner), and an editor being refused.
- **Needs you still says "The team has no key yet, so nobody can make anything."** when no key is there, also while
  Google Flow could make. The sentence is older than this branch.
- **After the last key of an API is removed and a key is added again, a form that showed a video model stands on
  the Picture side** (the managers' change moved it when the video models left); its video form is put aside and
  comes back with a press on Video. As before for any model that is switched off and on.
- **A form's last changes can be lost when the app is killed** (the task manager, a power cut): the web view writes
  its storage some time after a change. Seen: after a hard stop the forms were about a minute old; after a normal
  close they were whole. The tabs were kept the same way before.
- **A form is this laptop's.** On another laptop the same project starts with an empty form.
- **Try again from another person's take** is refused with a sentence, not hidden, in the tile's and the row's menu.
- **A take from before this build has no ids on the team server**, so only the laptop that made it offers "Get in
  4K". The tile menu of another laptop's item still lists "Download", which answers that the file is on the other
  laptop (as before).
- **The 4K file of another laptop's take is not beside an original**: there is none on that laptop. "Show in
  folder" of the original is not offered there; "Show the 4K file in folder" is.
- **Nothing of number 7 was seen with the real Google Flow**: whether Flow's download menu hands a take of another
  laptop to this laptop's Chrome (same Google account) is what FLOW.md says the helper does; it was not run.
- **The helper's own sentence "The queue is paused until 4:19 AM"** is in `flow/helper/tavio/status.py`: the
  packaged helper says it only after `node flow/build.mjs` was run again. Until then that one sentence keeps "04:19".
- **The right-click menu of a finished Google Flow picture is long** (eight lines): at the place the walk opened
  it, it scrolled inside itself. Not changed.
- **Old tests.** None was run. These will need the new shapes: `Keys` (`without_key`), `FlowItem.take` (now
  optional), `GenerationView` and `FinishedBody` (two new fields), the key routes' list in `http/mod.rs`, tests of
  `tabs.ts` (forms by project, version 2 of what is kept), of `dayTime` and `untilWords` (12-hour), of the
  release tool (the new line it prints, the build's environment), and tests that count the menu's lines of a failed
  tile.
- The debug `takes-app.exe` in this worktree's `target` loads its pages from port 1454, has a hidden window and
  carries the walk's address `http://127.0.0.1:9061` until it is built again. A release build is not touched by that.

## Known gaps

From the open gaps closed (branch `v2-gaps`): see "What is left" under "The open gaps closed (2026-11-25)". It closes these lines
below: no Archive, the tables in the 1100 window, a key that cannot be removed, "Try again", one Make form for a tab, "Get in
4K" on the laptop that made the take only, and the two ways of writing a time. Not seen: a release build with the server's address.


From ready for Lightsail (branch `v2-deploy`): see "What is left" under "Ready for Lightsail (2026-11-25)". Nothing was
put on a machine: the image was never built, the Compose stack, Caddy's certificate, `setup.sh` and the sending tool
over SSH were never run.


From the editor's side walked (branch `v2-walk-a`): see "What is left" under "The editor's side walked (2026-11-25)". There
is no Archive in version 2's pages, and another person's full file cannot be had from the app unless it was sent to Drive.


From the managers' side walked (branch `v2-walk-b`): see "What is left" under "The managers' side walked (2026-11-25)". In the
1100 window the People, Keys and History tables scroll sideways, and a key can be switched off or replaced but not removed.

From Google Flow, round two (branch `v2-flow2`): see "What is left" under "Google Flow, round two (2026-11-25)". With the real
Google Flow only one take was sent, and Flow answered it with "unusual activity": no Veo video and no "Get in 4K" was seen for real.

From the installer and the team server on this PC (branch `v2-release`): see "What is left" under "The installer and
the team server on this PC (2026-11-25)". The real installer was not built there, the installer's own pages and the
installed app's Settings > Google Flow were not seen, and no take was made with the installed app.

From Google Flow in the app (branch `v2-flow-app`): see "What is left" under "Google Flow in the app (2026-11-25)". No take
of a model that uses Google's credits (Omni, Veo) was made, and no installer was built.


From all of Revana's models (branch `v2-models`): see "What is left" under "All of Revana's models (2026-11-24)". No take
of a model of the long list was made with the real Revana; every request was checked with its free quote.

From the project page's second round (branch `v2-project2`): see "What is left" under "The project page, second
round (2026-11-24)".

From the frame and the look, second round (branch `v2-look`): see "What is left" there. The app icon is a draft the
owner chooses from. (Joined with the project page: its dialogs close on a click outside too.)

From the key guard (branch `v2-guard`): see "What is left" under "The key guard as built". The guard is on Cloudflare
since 2026-11-24 and was checked there with made-up keys; no real API was called through it. Until the team server
has its two settings it hands out no work.

From one company Google Drive (branch `v2-company-drive`): see "What is left" under "One company Google Drive as built".

From the references and the mention (branch `v2-refs`): see "What is left" under "References are shown at once, and
the mention shows what it is".

From the window fixes (branch `v2-window`): see "What is left" under "The window: no browser keys, no bounce, and the
headers".

From the locks on the Make form's settings (branch `v2-locks`): see "What is left" under "A lock on each setting".

From the join of `v2-small` and `v2-needs` (each walked alone, not together): one crossing was found by reading the
code, not seen. A fetched result waits as `<name>.part` until a window has drawn its small picture. When its laptop is
silent for `TAKES_LAPTOP_SILENT_S` in that state and a manager gives up on the take, the server no longer hands the row
out, so nothing on the laptop gives the file its real name or takes it away: the `.part` file stays in the project's
folder (the API was paid for it by then). Before `v2-small` the file stayed under its real name.

From Needs you (branch `v2-needs`): see "What is left" under "Needs you as built".

From the small fixes after the walk (branch `v2-small`): see "What is left" under "Small fixes after the walk".

From the walk of the six pieces together (branch `v2-walk5`): see "Still open" under "The laptop design walked
together".

From Claude making through the app (branch `v2-door`): see "Old tests" and "What is left" under "Claude makes through
the app, as built".

(list here anything left undone, and any old test that no longer compiles)

From making on the laptop, the app side (branch `v2-laptop-app`): see "Old tests" and "What is left" under
"Making on the laptop: the app side as built". The local migration is `0012_laptop_files.sql`, the eleventh entry of
the list (level 11).

From making on the laptop, the server side (branch `v2-laptop-server`): see "What is left" under "Making on the
laptop: the server side as built". It also closes nothing above that speaks of the server's worker, its ffmpeg or its
Drive archive: those are switched off, not removed.

From branch `v2-live`: see "What is left" under "Changes that reach every app at once, and putting a removed item
back".

From a forgotten password (branch `v2-reset`): see "What is left" under "A forgotten password as built".

From the walk of the second wave together: see "Still open" under "The second wave walked together".

From the Library (branch `v2-library`): see "What is left" under "The Library as built".

From sharing (branch `v2-share`):

- Walked in the desktop app since (see "Walked in the desktop app" under "Sharing as built", with what is still
  open from that walk).
- Left out on purpose, and no button offers it: media through Google Drive, "Get", "Ask for it", "Send new media",
  "Send a copy", "keep mine or take theirs", "picks only / everything", the limit on what comes down in a month.
- A tile does not say who made it; the viewer does. The list view does not either.
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): A take that its maker removes
  stays on the other members' computers until their data is read afresh (the gap of S2: the feed cannot say "this one
  was removed"). (The feed says it now: 0.2 seconds in the walk.)
- A person who is renamed keeps the old name on other people's takes and cards until those rows are sent again.
- The new member's app reads all its own rows again once per share (see above). On a computer that signs in for the
  first time this can happen once more, when the shared project's row comes after the first page.
- The dialog reads the people once when it opens; a person added to the team meanwhile shows after it is opened
  again. The header's "Shared with N" follows at the next sync.
- A request a person queued while offline for a project that was taken back, or changed to "view", meanwhile fails
  with the server's sentence when it is sent.
- An editor's `tools/list` shows the two new tools; with `TAKES_TOKEN` in the environment the door cannot know the
  role and lists every tool (as before).
- The local migration is numbered 0011 and is the tenth entry. If another branch adds a local migration, the two
  need different places in the list (see the note on 0010 below).
- Every old test compiles but the four of P1 (seven test files got the new fields of a project, a generation and a
  page of changes). None was run. These will fail until they are brought up to date: a test that expects the feed to
  hold only the caller's own generations, or another person's original to be refused inside a shared project; the
  server's list of tables and columns (`project_members_past`, the three new columns); the local database's level
  (10 now); the count of tools at the door (29); a project's name taken by a project that was shared.

From S1 and S2 (branch `v2-server`):

- Every old test still compiles (`cargo check --workspace --tests`). None was run. These will fail until they are
  brought up to date: `crates/server/tests/schema.rs` (its list of tables has no `models`), and
  `crates/client-db/tests/schema.rs` and `short_id.rs` (they expect the local database at level 7; it is 8 now, with
  the column `generations.removed`). Others may: a test that sends several requests at once and expects them all on
  the first key of the list (they now go to the keys in turn), and a test that asks the app core to generate for a
  model the server's list does not have.
- The web view's copy of the manifest (`app/src/lib/manifest.ts`) does not know `manifest.kind` and a setting's
  `only` yet. Until it does, its own rules checker lets a value outside `only` through; the app core and the server
  still refuse it.
- The app's local database got migration `0008_removed.sql`. If F1 also adds a local migration, the two need
  different numbers (a database's level is the file's place in the list in `crates/client-db/src/schema.rs`).
- A switched-off model answers `no_route`, as the contract says. The app keeps such a request in its outbox and tries
  again every round. Since P1 (four models) the requests behind it are sent all the same; the request itself stays
  queued until the model is back or the editor cancels it. A code of its own for "switched off" would let the app say
  so.
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): A manager's change of a model
  reaches the other apps within ten minutes (the model list is read again on a timer, at sign-in, and after a
  refusal). The server refuses a setting that is not allowed at once. (Within a second now.)
- **Closed** ("Changes that reach every app at once, and putting a removed item back"): Remove is told to the server
  and hidden on this computer. A second computer of the same person keeps showing the video until its data is read
  afresh: the change feed has no way yet to say "this one was removed". (It fell out of putting back cheaply: a
  remove and a put-back both give the row a new number, and the feed has a list for each.)
- A reference no picture can be made of is tried again each time its picture is asked for.
- Models can be switched, renamed, limited and routed; adding a model that this build does not know (a new manifest,
  a price for it) has no route yet. `takes-server price set` and `route set` still know only the built-in models.
- `takes` has no command for the managers' projects and history yet (the routes are there; S3).
- The Keys page's "team default" is only the first key of the list now: requests are spread, and the place in the
  list breaks ties.

From F2 and the project facts (branch `v2-server`):

- Every old test still compiles (`cargo check --workspace --tests`; four test helpers got the two new fields of a
  project). None was run. The local database is at level 9 on this branch (10 once 0009 is in), so the two
  client-db tests named above are further off.
- **The local migration is numbered 0010, and 0009 is not on this branch.** Here `0010_project_owner.sql` is the
  ninth entry of the list in `crates/client-db/src/schema.rs`, so it brings level 9. When the branches meet, 0009
  goes on the line above it. A local database that a build of this branch alone has opened must not be opened by
  the merged build (it would skip 0009 and run 0010 a second time): delete that account's folder, the app reads
  everything from the server again.
- A project that was on a computer before this build has no maker stored: it counts as the editor's own and shows no
  owner until the server sends the project again (a rename or an archive does that). A person who is renamed keeps
  the old name on other people's cards the same way.
- **The Projects page's covers do not show in the desktop app.** `ProjectsPage.tsx` uses `covers` as picture
  addresses, but the app core sends poster hashes (the old screen and the Production page turn them into addresses
  with `mediaUrl(info, 'poster', hash)`). Not changed here, because that page is being worked on in branch `v2`.
  Its `created_at ?? opened_at` fallback also read seconds as milliseconds; with `created_at` sent, it is not used.
- The four pages were looked at only in a browser on sample data. Inside the desktop app, against a server, nobody
  has yet seen them: the pictures and videos of other people (through the `media` scheme), `manage_spend`, and a
  real refusal of the server.
- Models and APIs: a price cannot be set from the page (an API without a price for the model is refused with the
  server's sentence); a model cannot be renamed or added there; a key is added on the Keys page. A model whose keys
  are all off, or that has no API, is said to be hidden from editors, but nothing stops a manager from leaving it so.
- Models and APIs shows what runs on each key as it was when the page was opened; it does not tick.
- History and Production do not follow live: their refresh button, a filter change or opening the page reads
  again. A row that is being made keeps the percent it had when it was read.
- History shows a picture model's result as its poster (the small picture); only videos have a larger file to play.
- History's project filter lists every project by name; two projects of different people with the same name look
  the same in that list.
- Costs counts what the server's ledger settled. It has no chart, no dates of one's own choosing and no export;
  "set aside right now" is for the whole team, whatever the period.
- The History table needs a window about 1430 wide with the menu open; narrower, it scrolls sideways. (About 1460
  since its "Model and API" column got 26 px more: "Small fixes after the walk".)
- `npx astryx doctor` fails on this app on a check that was failing before F2 (`src/astryx-themes.ts` differs from
  the module its record generates) and warns about the old screens; the four new pages add no raw `<div>` or
  inline style.

From S3 (branch `v2-mcp`):

- The web view does nothing with `ui-show` yet (listen, open the page with the filters, show "Shown by your agent"),
  and Settings has no Connect Claude button yet. The Rust side of both is there; the commands and the event are in
  `docs/v2/MCP.md`.
- **Closed** ("Connect Claude in one click, and small fixes"): `claude_connect` and `claude_disconnect` compile but were never run: they would change the
  Claude Code settings of the person at this computer. Only `claude_connect_line` was looked at. (Both were run in
  the desktop app, with a stand-in for the `claude` program.)
- **Closed** ("Connect Claude in one click, and small fixes"): The installer does not carry `takes.exe` yet, so on an installed app the line points at a
  file that is not there (`takes_found` is false and `claude_connect` says so). The release has to build `takes-cli`
  and put `takes.exe` next to `takes-app.exe` (Tauri's `bundle.externalBin` or `bundle.resources`; both want the file
  to exist when the app is built, so it is not switched on here). (The release build does it now; no install was
  tried.)
- **Closed** ("Connect Claude in one click, and small fixes"): `takes` has its own sign-in, apart from the app's: after Connect Claude the person still runs
  `takes login` and `takes agent-token new` once in a terminal. Handing the app's sign-in over with one click is not
  built.
- Every old test still compiles; none was run. `crates/cli` was changed inside (`submit`, `cancel`, `manage model`,
  `manage routes`, `project new`, `pull` and `sheet` now share their steps with the door); they were tried by hand
  and print what they printed before.
- One answer can pass 20,000 characters when a single row is longer than that by itself (a prompt of 20,000
  characters): a row is never cut.
- A refused request of `generate` can carry the command line's words ("See: takes models").
- `jobs_wait` and `pull` with a list of ids ask the server once for each id (at most 100).
- The door's file stays when the app closes; `ui_show` then finds nobody listening and says the app is not running.
  An app started with `--data <folder>` is found only when `TAKES_DATA` names that folder for `takes` too.
- A role changed on the server reaches `tools/list` in the next session after a `briefing` (or a new `takes login`).
- No tool for: contact sheets (`takes sheet`), renaming or archiving a project, agent tokens, taking an invite back,
  a person's role, a model's name, adding or replacing a key (by design: a person does that in the app). Not in the
  contract, so not built.

From P1 (branch `v2-p1`):

- **Four old test files no longer compile** (left as they are): `crates/providers/tests/kie.rs` and `revana.rs` (they
  call `caps()` and `auto_seconds()` without a model), `crates/server/tests/balance.rs` and `overview.rs` (their own
  provider has the old `caps`). Every other test compiles (`cargo check --workspace --tests --keep-going`); none was
  run. Tests that pin what P1 changed on purpose will fail until they are brought up to date: Revana's
  `max_cost_exceeded` read as busy; one model in `builtin_models()`; the default prices and the single route of a new
  key; the words "no result video was saved"; the server's schema list (`price_table.unit`, the kinds of `outputs`);
  a request refused for its first key's limits that the second key can take.
- **Nothing was sent to a real provider.** Still open from `docs/v2/providers.md`: which field carries the pictures
  of an edit on Revana (`image_urls` is sent; one constant in `revana.rs`); whether Kie's result addresses download
  without its key; how references are named in a Seedance 2.5 prompt; the words of a refused face.
- 4K (video and Kie's Seedance), Seedance 2.5 at 1080p, Kling 4.0's edit, keyframes, elements, voices and HDR are not
  offered.
- The web view (`app/src`) was not touched: its manifest copy, its size labels (`resolutionLabel`) and its media
  addresses know nothing of pictures yet.
- The Drive archive of a picture is written (name and type by the file) but was not run.
- When a request is moved to the next key after a busy answer (`fallback::try_next`), only the very next key is
  asked; one that cannot make it is not skipped over.
- The stand-in does not play Revana's two-thirds rule for reference clips, and bills Kling 4.0 with input video on
  the Kie shape as twice the output whatever the input's length.
- The app's development simulator (`--simulate`, no server) still finishes every request with a sample video, a
  picture request too.

From the first real run (branch `v2`, 2026-11-23):

- These lines above are closed by it: the covers of the Projects page show; the four manager pages, other people's
  pictures and videos through the `media` scheme and `manage_spend` were seen in the desktop app; the web view
  follows `ui-show` and Settings has the Connect Claude part; the web view knows pictures (the size labels, the
  picture address, "picture" in its rules). Still not seen: a refusal of the server on a manager page, the Connect
  Claude button pressed, the installed app.
- No old test was run. The one change in Rust keeps every signature; a test that counts the calls a manager's
  command makes to the server (add key, a key or a model changed) will see one more, `GET /v1/models`.
- Closed after the run: **a model runs on one API** (the owner's words: "Kling 4.0 from one provider only",
  "Seedance 2.5 from one API provider but multiple API keys"). A new key now joins only the models that have no key
  yet or already run on its API (`join_model` in `crates/server/src/http/keys.rs`); a model on another API keeps it
  until a manager changes that on Models and APIs. The price of the new API is still set, so the change is one
  click. Compiled, not yet tried against a server.
- **Closed** ("Connect Claude in one click, and small fixes"): `ui_show`'s filters reach only Costs (`group_by`, `since`). History, Production, People and
  the others open without them, and `min_usd` is read by nothing.
- "Remove from my gallery" asks first now (closed); **closed** ("Changes that reach every app at once, and putting a
  removed item back"): the editor still has no way to bring an item back; a manager still sees it.
- **Closed** ("Connect Claude in one click, and small fixes"): A failed picture still says "This video could not be made.", and a download that fails says
  "this video" for a picture too (`lib/record.ts`, `lib/videoActions.ts`: sentences the old tests pin). (Open still:
  the tile's own tooltip.)
- **Closed** ("Connect Claude in one click, and small fixes"): A page that throws while it draws leaves the window empty: there is no error boundary. It was
  seen only while files were being changed under the page server.
- **Closed** ("Connect Claude in one click, and small fixes"): The console warns "useToast: No LayerProvider found" at the first toast; the toasts show all
  the same.
- The header's "1 item is being made" stays for a moment after the tile is ready.
- Closed after the run: a test build of `takes-app.exe` stops on a flag it does not know and without a data folder
  of its own (see "For whoever runs the app next"). The installed app still takes an unknown flag as none.
- With the stand-in a request for 10 seconds comes back as a 5 second clip, so the tile says 0:05 where the settings
  say 10 seconds. The stand-in only.
- Not walked: updates and the Drive archive; Library, Needs you and Docs (their pages say what will come); video and
  sound references in the Make form, a start and end frame, Edit a video, Cancel, a request that times out; Shared
  with me, archiving a project, a manager who is not the owner, a second computer of one person.
