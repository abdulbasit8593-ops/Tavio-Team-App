# The Google Flow helper

Built 2026-11-24 on branch `v2-flow`. Everything is in the folder `flow/`. Round two (2026-11-25, branch `v2-flow2`,
helper 1.1.0): one company Google account for the whole team, every Veo take is made as "Veo 3.1 - Lite [Lower
Priority]", and a finished take can be fetched in a bigger size (`POST /api/takes/{id}/bigger`).

## What it is

- Tavio Generator can make pictures and videos on **Google Flow** (flow.google.com). Every person signs in to Google Flow with **the company's one Google account** (the owner, 2026-11-25: "everyone will be logging in and using the same google ultra account and the same extension as well"). So that account's credits, daily limits and pauses ("unusual activity", "too much traffic") are shared by the whole team; the helper's sentences say so.
- It does this with the engine of FlowPilot, the owner's own tool. The engine is copied into this repo and trimmed. The owner's FlowPilot is not changed and keeps working beside it.
- The engine runs as a hidden **helper** program on the person's laptop: `tavio-flow-helper.exe`. It has no window and no website.
- The helper works in the person's **own Chrome**, through a small Chrome extension: "Tavio Generator: Google Flow".
- The app talks to the helper over a small local API (JSON over HTTP on `127.0.0.1:8612`).
- The app is connected to the helper since 2026-11-25: `docs/v2/BUILD.md`, "Google Flow in the app (2026-11-25)". This document is the helper's own contract; its last part says how the app answers each open point.

```
Tavio Generator (Rust core)
   |  HTTP, 127.0.0.1:8612, header X-Flow-Token
tavio-flow-helper.exe                     flow/helper
   |  tavio/      the local API, takes kept on disk
   |  app/mcp/    FlowPilot's queue rules (pacing, warnings 49 / 50, quota, retries, credits guard)
   |  app/engine/ FlowPilot's engine (Playwright)
   |  app/bridge/ looks like a Chrome to the engine
   |  WebSocket ws://127.0.0.1:8612/ext/ws
the extension in the person's Chrome      flow/extension
   |  chrome.debugger, only on the tabs the extension opened itself
Google Flow, signed in with the company's Google account
```

## What a person needs

1. Google Chrome.
2. The extension, loaded once (steps below).
3. To be signed in to Google Flow in that Chrome, with the company's Google account (a manager gives it out).
4. The helper's Flow window stays open and is **not minimized**. It can sit behind other windows. Chrome does not draw a minimized window, and Flow's menus need drawing.
5. Chrome shows a yellow bar: "Tavio Generator: Google Flow started debugging this browser". This is normal. **Do not press Cancel.** If Cancel was pressed: click the extension's button and press **Reconnect**.

The person never types a password into the app or the helper. Signing in, "unusual activity" checks and CAPTCHAs are done by the person in Chrome.

## Install the extension (written for the person)

You do this once per computer. It takes about 2 minutes.

1. Open Google Chrome.
2. Click in the address bar, type `chrome://extensions` and press Enter.
3. Top right: switch **Developer mode** on.
4. Top left: click **Load unpacked**.
5. Pick the folder of the extension and click **Select Folder**. The folder is the one with the file `manifest.json` inside. (The app will show this folder. If you got a zip file: unzip `Tavio-Flow-Extension.zip` first, then pick the folder `Tavio-Flow-Extension` that comes out. Keep that folder; Chrome loads the extension from it.)
6. "Tavio Generator: Google Flow" now shows in the list. Its switch must be on (blue).
7. Click the puzzle piece next to the address bar, then the pin next to **Tavio Generator: Google Flow**. Its button now stays in the toolbar.
8. Open Tavio Generator. Within a few seconds a new Chrome window opens with Google Flow. This is the **Flow window**.
9. If the Flow window shows Google Flow's public page: click "Create with Google Flow" there.
10. Sign in to Google Flow with the company's Google account. Ask a manager for it.
11. Click the extension's button. It says **Connected to Tavio Generator** and shows the Google account.

To update the extension later: open `chrome://extensions` and click the round arrow on its card.

It can live in the same Chrome as the FlowPilot extension. Each one only touches the windows it opened itself.

## Start the helper

```
tavio-flow-helper.exe --port 8612 --data <folder> --token <secret>
```

- `--port`: the port on `127.0.0.1`. Default **8612** (one constant: `DEFAULT_PORT` in `flow/helper/tavio/__init__.py`; the extension's copy is `PORT` in `flow/extension/background.js`). Ports 8001 and 8002 belong to FlowPilot and are refused.
- `--data`: the ONE folder the helper writes. Required. The helper never guesses a folder.
- `--token`: the secret, at least 16 characters. It can also come from the environment variable `TAVIO_FLOW_TOKEN`. Prefer the variable: other programs can read a start line, not a variable.
- `--version` prints the version.
- The helper listens on `127.0.0.1` only.
- It never shows a window. The program is windowless, and the one program it starts (Playwright's driver, `node.exe`) starts without a console window.
- To stop it: `POST /api/shutdown`. Stopping it hard is also safe: the queue is on disk.

Exit codes: `0` stopped normally. `2` a bad start line. `3` the port is in use. `4` another helper already uses this data folder. The reason is the last line of `<data>/logs/helper.log`.

What is in the data folder:

| Folder / file | What |
| --- | --- |
| `takes/takes.json` | every take in hand, and the finished ones of the last 7 days |
| `takes/projects.json` | project name -> Flow project, per Google account |
| `mcp/` | FlowPilot's ledger and queue state (`state.json`, `projects/<id>.json`, `flow_safety.json`, `events.jsonl`) |
| `projects/<flow project>/media/` | every finished picture and video: `<media id>.<ext>` |
| `downloads/` | Flow's own 2K / 4K downloads |
| `uploads/` | copies of the reference pictures that were sent to Flow |
| `registry/` | the account and its project list, as read from Flow |
| `logs/helper.log` | the log (5 MB, 3 old files kept); `logs/screenshots/` failure pictures |
| `config.json` | optional settings (same names as in `flow/helper/app/config.py`); missing = safe defaults |
| `helper.lock` | one helper per data folder |

Playwright also keeps a temporary folder in the system's temp folder while it runs.

## The API

- Every call: header `X-Flow-Token: <secret>`. Without it: `401`.
- A call that carries a browser `Origin` header is refused (`403`), whatever its token. No web page can drive the helper.
- Every answer is JSON with `ok`. An error is `{"ok": false, "error": {"code", "text", "kind", "next"}}`. `text` is one plain sentence for a person.
- The examples use `curl`. `$T` is the token.

### GET /api/status

Is the helper ready, is Chrome connected, who is signed in, is the queue paused.

```
curl -H "X-Flow-Token: $T" http://127.0.0.1:8612/api/status
```
```json
{"ok": true, "app": "Tavio Flow helper", "version": "1.0.0", "port": 8612, "uptime_s": 141,
 "ready": false, "code": "SIGNED_OUT",
 "text": "Sign in to Google Flow in Chrome, in the window Tavio Generator opened (flow.google.com). The work starts by itself after you sign in.",
 "chrome_connected": true, "extension": {"version": "1.0.0", "browser": "Chrome/158.0.0.0"},
 "signed_in": false, "account": null,
 "flow": {"state": "signed_out", "text": "...", "window": {"tabs": 1, "url": "https://flow.google.com/about"}},
 "queue": {"paused": false, "queued": 0, "running": 0, "max_at_once": 25, "seconds_between_takes": 8.0, "actions": ["pause", "wait"]}}
```

- `ready`: true when a take sent now would start. `code` + `text`: what blocks work, in one sentence (missing `code` = nothing).
- `flow.state`: `no_chrome` (the extension is not connected), `starting`, `checking`, `signed_out`, `account_unknown`, `ready`.
- `signed_in`: `true`, `false`, or `null` (not known yet). `account`: `{email, name, plan, credits}` when signed in.
- `queue` when paused:

```json
{"paused": true, "code": "FLOW_50", "reason": "unusual_activity", "flow_code": 50,
 "text": "Google Flow said \"too much traffic\". The queue is paused until 23:06 (15 min), then goes on by itself.",
 "needs_you": false, "until": "2026-11-24T18:06:05+00:00", "left_s": 900, "since": "2026-11-24T17:51:05+00:00",
 "actions": ["resume", "pause", "wait"], "queued": 2, "running": 0, "max_at_once": 25, "seconds_between_takes": 8.0}
```

- `needs_you`: true = a person must do something (sign in, look at Flow, press Resume). False = it goes on by itself.
- `actions`: which of the queue buttons make sense now.
- Also possible: `one_at_a_time_s`, `blocked_models: [{model, code, until, text}]` (a model reached its limit for today; other models keep working), `pro_fallback: {model, goes_as, since, tries_again_at, text}` (Nano Banana Pro's daily cap: its takes are made with Nano Banana 2.1).

Queue pause codes: `FLOW_49` (Flow said "unusual activity"), `FLOW_50` ("too much traffic"), `FLOW_STOP` (several warnings in a short time), `PAUSED_BY_YOU`, `SIGNED_OUT`, `WRONG_ACCOUNT`, `PAGE_CHANGED` (Flow's page looks different: the helper may need an update), `CHROME_BUSY`, `FLOW_DOWN`, `MODEL_QUOTA`.

### GET /api/models

What Flow can make and with which settings. Read from the engine's own tables (`flow/helper/app/engine/settings.py`). Build the forms from this.

```json
{"ok": true, "models": [
  {"id": "nano-banana-pro", "name": "Nano Banana Pro", "kind": "image", "costs_credits": false, "needs_allow_credits": false,
   "aspect_ratios": ["16:9", "4:3", "1:1", "3:4", "9:16"], "counts": [1, 2, 3, 4], "sizes": ["1k", "2k", "4k"],
   "ways": {"text": {"references": {}}, "ingredients": {"references": {"ingredient": {"min": 1, "max": null}}}},
   "falls_back_to": "Nano Banana 2.1"},
  {"id": "veo-3-1-lite-lower-priority", "name": "Veo 3.1 - Lite [Lower Priority]", "kind": "video", "costs_credits": true, "needs_allow_credits": false,
   "aspect_ratios": ["16:9", "9:16"], "counts": [1, 2, 3, 4], "resolutions": ["360p", "720p"],
   "ways": {"text": {"seconds": [4, 6, 8], "references": {}},
            "frames": {"seconds": [4, 6, 8], "references": {"start": {"min": 1, "max": 1}, "end": {"min": 0, "max": 1}}},
            "ingredients": {"seconds": [8], "references": {"ingredient": {"min": 1, "max": 3}}}}},
  {"id": "omni-1-1-flash", "name": "Omni 1.1 Flash", "kind": "video", "costs_credits": true, "needs_allow_credits": true,
   "aspect_ratios": ["16:9", "9:16"], "counts": [1, 2, 3, 4], "resolutions": ["360p", "720p"],
   "ways": {"text": {"seconds": [4, 6, 8, 10], "references": {}},
            "frames": {"seconds": [4, 6, 8, 10], "references": {"start": {"min": 1, "max": 1}, "end": {"min": 0, "max": 1}}},
            "ingredients": {"seconds": [4, 6, 8, 10], "references": {"ingredient": {"min": 1, "max": null}}}}}
 ], "aliases": {"Nano Banana 2": "Nano Banana 2.1", "Veo 3.1 - Fast": "Veo 3.1 - Lite [Lower Priority]"}, "notes": {}}
```

- The models (five since round two): Nano Banana Pro, Nano Banana 2.1, Nano Banana 2 Lite (pictures); Veo 3.1 - Lite [Lower Priority], Omni 1.1 Flash (videos).
- **Veo is always the Lower Priority tier** (the owner, 2026-11-25: "flowpilot behind the scene always uses the Veo 3.1 lower priority always"). Flow's other tiers (Veo 3.1 - Lite, Fast, Quality) are not offered. A take that names ANY Veo model (also "Veo 3.1 - Fast", "veo-3-1-quality", "veo 3.1") is made with "Veo 3.1 - Lite [Lower Priority]": `find_model` in `tavio/models.py` answers that name for every Veo name, the take says `model_used` from the start, and the feed loop checks it once more before the take reaches the queue. It is the only Lower Priority tier Flow has.
- `needs_allow_credits: false` with `costs_credits: true` is that one model: it is a "routine" model of the engine (`ROUTINE_MODELS` in `app/engine/settings.py`), so it runs without `allow_credits`. **It is not free:** Flow's panel shows 0 for it, yet the account's credits fall by about 5 to 10 for each video (FlowPilot's notes of 2026-10-22 and 10-24). Should Flow's panel ever show a price for it, the take is refused (`PAID_REFUSED`) unless `allow_credits` was sent.
- `model` in a take may be the `name` or the `id`.
- `costs_credits: false` means Flow's panel showed 0 credits for the model on the owner's plan. The helper reads Flow's panel again before every Generate click. If the panel shows a cost and `allow_credits` is false, the take is refused and nothing is spent (since round two this holds for every model; FlowPilot let a free or routine model through).
- Veo ingredients: 8 seconds only, at most 3 pictures. `max: null` = the engine has no limit of its own.
- `sizes`: 2k and 4k are Flow's own "Upscaled" download of a finished picture. The picture is made at 1k first.

### POST /api/takes

One request = one take. It answers at once with an id. The take goes through the queue rules.

```
curl -X POST -H "X-Flow-Token: $T" -H "Content-Type: application/json" http://127.0.0.1:8612/api/takes -d '{
  "client_id": "8f2c...the app's own id",
  "project": "SPOT 1700",
  "kind": "video",
  "model": "Omni 1.1 Flash",
  "way": "frames",
  "prompt": "The apple rolls slowly.",
  "aspect_ratio": "9:16",
  "count": 1,
  "seconds": 6,
  "resolution": "720p",
  "allow_credits": true,
  "references": [{"role": "start", "path": "<DATA_DIR>/Pictures/apple.png"}]
}'
```
```json
{"ok": true, "id": "tf77c85cf8d6fe826", "state": "queued", "repeat": false}
```

| Field | Meaning |
| --- | --- |
| `client_id` | required. The app's own id of this take. A `client_id` the helper has seen before returns the first take (`repeat: true`). Nothing is made twice. To make a failed take again, send a new `client_id`. |
| `project` | required. A name. The helper keeps one Flow project per name and per Google account. It uses a Flow project that already has this name, or makes one. |
| `kind` | `image` or `video`. |
| `model` | a name or id from `/api/models`. Any Veo name is made with "Veo 3.1 - Lite [Lower Priority]". |
| `way` | `text` (no references), `frames` (videos: a start picture, and an end picture if wanted), `ingredients` (reference pictures). Default `text`. |
| `prompt` | required, at most 4000 characters. Line breaks become spaces. |
| `aspect_ratio` | default `16:9`. |
| `count` | 1 to 4. Default 1. |
| `seconds` | videos. Default 8. |
| `resolution` | videos, optional: `360p` or `720p`. |
| `size` | pictures: `1k` (default), `2k`, `4k`. |
| `allow_credits` | default false. A model that needs it (`needs_allow_credits`: Omni) is refused without it (`CREDITS_NOT_ALLOWED`). Veo 3.1 - Lite [Lower Priority] runs without it. |
| `references` | `[{role: start | end | ingredient, path}]`. `path` is a picture on this computer (png, jpg, webp, gif), with its full path. The helper uploads each picture to the Flow project once. |

A request that cannot be made is refused at once with `422`:

```json
{"ok": false, "error": {"code": "SECONDS", "text": "Veo 3.1 - Fast makes 8 seconds this way, not 6.", "kind": "input", "next": "fix_input", "field": "seconds"}}
```

Refusal codes: `CLIENT_ID`, `PROJECT`, `KIND`, `MODEL`, `WAY`, `PROMPT`, `PROMPT_TOO_LONG`, `COUNT`, `SIZE`, `SECONDS`, `SETTINGS`, `REFERENCES`, `FILE_NOT_FOUND`, `CREDITS_NOT_ALLOWED`, `BAD_REQUEST`.

### GET /api/takes/{id}

```json
{"ok": true, "id": "t10f956c80b759056", "client_id": "proof-001", "state": "waiting",
 "project": "Tavio proof", "kind": "image", "model": "Nano Banana 2.1", "way": "text", "count": 1,
 "created_at": "2026-11-24T17:43:20.269Z", "updated_at": "2026-11-24T17:43:20.474Z",
 "waiting": {"code": "SIGNED_OUT", "text": "Sign in to Google Flow in Chrome, in the window Tavio Generator opened (flow.google.com). The work starts by itself after you sign in."}}
```

When it is done:

```json
{"ok": true, "id": "t...", "state": "done", "model": "Nano Banana Pro", "model_used": "Nano Banana 2.1",
 "flow_project": "45fc86c0-...", "flow_project_url": "https://flow.google.com/project/45fc86c0-...",
 "outputs": [{"media_id": "b798bbf9-...", "path": "C:\\...\\data\\downloads\\Apple_b798bbf9_4K_20261124231502.jpg",
              "path_1k": "C:\\...\\data\\projects\\45fc86c0-...\\media\\b798bbf9-....png", "kind": "image", "size": "4k"}],
 "note": "Nano Banana Pro reached its limit for today, so this take was made with Nano Banana 2.1.",
 "credits": {"cost": "free"}, "finished_at": "..."}
```

When it failed:

```json
{"ok": true, "id": "t...", "state": "failed",
 "error": {"code": "FLOW_12", "text": "Flow saw a famous person in the prompt or a reference image. Change the prompt and try again.",
           "kind": "policy", "next": "rephrase", "flow_code": 12, "detail": "..."}}
```

The states:

| State | Meaning | Extra fields |
| --- | --- | --- |
| `queued` | waits for its turn | `position` |
| `waiting` | cannot go on now | `waiting: {code, text, until?}` |
| `preparing` | the helper finds the project, uploads the references, sets the model, types the prompt | `step` (plain words) |
| `generating` | Flow is making it | `progress` (0-100, when Flow shows it), `step` |
| `downloading` | Flow finished; the files are being saved (and the 2K / 4K version made) | `step` |
| `done` | the files are on this computer | `outputs`, `missing`, `note`, `model_used`, `credits` |
| `failed` | it was not made | `error` |
| `canceled` | canceled by the app | `note` |

- `outputs[].path` is the file on this computer. `kind` is `image` or `video`. `media_id` is Flow's id. For a 2K / 4K picture, `path` is the big one and `path_1k` the normal one. If Flow could not make the big one, `size` says `1k` and `note` says why.
- `missing`: Flow made fewer than asked (some failed); `note` says how many.
- `model_used`: what Flow really made it with. It differs from `model` only when Nano Banana Pro reached its daily cap. A Veo take says "Veo 3.1 - Lite [Lower Priority]" here from the moment it is taken in.
- `credits`: `{cost: "free" | "credits", panel, before, after, drop}`. `panel` is what Flow's panel showed before the click; `before` and `after` are the account's credits around it (`drop` their difference: approximate, the whole team uses the account).
- `bigger`: the bigger files asked for with `POST /api/takes/{id}/bigger`, by size (below).
- `waiting.code`: `NO_CHROME`, `STARTING`, `CHECKING`, `SIGNED_OUT`, `ACCOUNT_UNKNOWN`, `RETRY`, `MODEL_QUOTA`, or one of the queue pause codes above.
- A take that waits for a sign-in waits as long as needed. It never fails by itself for that.

### GET /api/takes

What is in hand. Call it when the app starts, to pick up takes again.

- `GET /api/takes`: every take that is not finished.
- `GET /api/takes?which=recent`: those, and the takes finished in the last 24 hours.
- `GET /api/takes?which=all`: everything the helper still remembers (finished takes are kept 7 days; their files are never deleted).

```json
{"ok": true, "takes": [ {"id": "...", "client_id": "...", "state": "waiting", "waiting": {"code": "SIGNED_OUT", "text": "..."}} ]}
```

### POST /api/takes/{id}/bigger

A FINISHED take in a bigger size: "Get in 4K". Flow's own download menu of the take's tile does it.

```
curl -X POST -H "X-Flow-Token: $T" -H "Content-Type: application/json" http://127.0.0.1:8612/api/takes/t10f956c80b759056/bigger -d '{
  "size": "4k", "allow_credits": false,
  "flow_project": "45fc86c0-...", "media_id": "b798bbf9-...", "kind": "image"
}'
```
```json
{"ok": true, "repeat": false, "bigger": {"state": "working", "size": "4k", "step": "Waiting for Google Flow's download menu", "asked_at": "..."}}
```

| Field | Meaning |
| --- | --- |
| `size` | a picture: `2k` or `4k` (Flow's "2K / 4K Upscaled": Flow upscales on its side and its answer carries the picture). A video: `1080p` or `4k` (the same menu's entry of that size, when Flow offers one for the video). |
| `allow_credits` | default false. A menu entry that shows a credits price is clicked only with it. |
| `flow_project`, `media_id`, `kind` | optional: Flow's own ids of the take's file (they are in the take's answer: `flow_project`, `outputs[].media_id`). With them the route also works for a take this helper no longer knows (it forgets finished takes after 7 days) or never knew (another laptop made it with the same Google account): the take is then known again under the id in the address. Without them such a take is `404 NO_SUCH_TAKE`. |

- It answers at once. How it is doing comes with `GET /api/takes/{id}`, as `bigger`, one entry for each size asked for:

```json
{"ok": true, "id": "t...", "state": "done", "outputs": [...],
 "bigger": {"4k": {"state": "done", "size": "4k", "path": "C:\\...\\data\\downloads\\Apple_4K_20261125141502.jpg", "bytes": 5210044,
                   "chosen": "4K Upscaled", "asked_at": "...", "finished_at": "..."}}}
```

- `state`: `working` (with `step` in plain words), `done` (with `path`: the file on this computer), `failed` (with `error`: `{code, text, kind, next}`).
- The jobs are kept on the take in `takes/takes.json`, so the answer is there after a restart. A job that was `working` when the helper stopped is `failed` with `BIGGER_STOPPED`; asking again starts it again.
- The same size asked again: a job that works, or a finished one whose file is still there, is answered as it is (`repeat: true`); a failed one is tried anew. A picture that was made in that size (`outputs[0].size`) is answered with its own file and nothing is asked of Flow.
- Refused at once: `422 SIZE`, `409 NOT_FINISHED`, `409 NO_OUTPUT`, and with `409` the helper's waiting code and sentence while Chrome is not connected, nobody is signed in or the queue is paused (a pause after Flow's warning stops this click too).
- One opening of Flow's download menu at a time, at least 8 seconds apart. An upscale the browser dropped is asked again, three times at most (FlowPilot's rule).
- **A price.** When the menu entry shows a credits price and `allow_credits` is false, nothing is clicked: the job fails with `BIGGER_COSTS_CREDITS`, `credits` (the number Flow shows, when it shows one) and `entry` (the menu's own words). The app asks the person and sends the request again with `allow_credits: true`.
- **Flow's limit.** When Flow refuses because its limit for upscaled / 4K downloads is reached, the job fails with `BIGGER_LIMIT`, and `flow_says` carries Flow's own sentence when it gave one. **Flow's exact words for this are not written down anywhere in FlowPilot's code or notes**, so the limit is recognised by what such an answer must carry (`_limit_words` in `tavio/bigger.py`); any one of these is enough:
  - Flow's answer to the upscale names one of its quota errors: code 2, 32, 34, 48, 70 or 71 (`PUBLIC_ERROR_*QUOTA*`; their message in Flow's own table is "You've reached your usage limit. Please try again later.");
  - the answer's RPC status is 8 (RESOURCE_EXHAUSTED), or its HTTP status is 429;
  - the answer's text, or a notice Flow's page showed while the helper waited, says quota, "usage limit", "daily limit", "limit reached", RESOURCE_EXHAUSTED or "too many downloads". (While a job runs the helper reads the notices of Flow's page every second and writes each new one to the log: `Google Flow's page shows: ...`. That is how the real words will be learned.)

  **Seen for real: no.** No bigger file could be asked of the real Flow on 2026-11-25 at all (Flow answered the first take of that day with "unusual activity", and all real work stopped there), so neither the limit nor the menu's own words were seen. The stand-in (`tools/dev/flow-standin.mjs`, scene `limit`) plays the limit for the app's side.
- Flow's code 49 or 50 on the upscale pauses the queue as it does after a Generate click.
- `BIGGER_NOT_OFFERED`: Flow's menu has no entry of that size for this take (`offered` lists what it has).

### POST /api/takes/{id}/cancel

```json
{"ok": true, "state": "canceled", "note": null}
```

- A take that was not sent to Flow yet is simply taken out.
- A take Flow already started cannot be stopped on Flow. The helper stops following it and does not download it. `note` says so. Credits it cost are spent.
- While the helper is typing the take into Flow (a few seconds): `409`, code `BEING_SENT`. Try again in a few seconds.
- A finished take: `409`, code `ALREADY_FINISHED`.

### The queue: what a person does on a pause

| Route | Body | What it does |
| --- | --- | --- |
| `POST /api/queue/resume` | `{}` or `{"retry_models": true}` | The queue goes on. `retry_models` also tries a model again that reached its limit. |
| `POST /api/queue/pause` | `{"minutes": 15}` | Pause N minutes (1-1440), then go on by itself. |
| `POST /api/queue/wait` | `{}` | Pause until Resume is pressed. |

Each answers `{"ok": true, "did": "<one sentence>", "queue": {...}}`.

### GET /api/settings, PUT /api/settings

The person's rules. They are kept in `<data>/mcp/flow_safety.json`.

```json
{"ok": true, "settings": {
   "flow49": {"action": "wait", "minutes": 10},
   "flow50": {"action": "wait", "minutes": 15},
   "slow_minutes": 0, "stop_after_hits": 3, "stop_window_minutes": 30,
   "pro_fallback": true, "max_in_flight": 25, "pacing_seconds": 8.0, "uploads_at_once": 5},
 "limits": {"max_in_flight": 25, "minutes": 1440, "actions": ["wait", "pause", "refresh"]}}
```

- `flow49` / `flow50`: what to do when Flow answers OUR Generate click with "unusual activity" (49) or "too much traffic" (50). `wait` = stop until Resume (the default). `pause` = pause `minutes`, then go on. `refresh` = reload the Flow tab and go on at once. A 49 always reloads the helper's Flow tab once first.
- `stop_after_hits` within `stop_window_minutes` of work: after that many warnings the queue stops and waits for the person (`FLOW_STOP`). 0 = off.
- `slow_minutes`: after a resume, one take at a time for N minutes. 0 = off.
- `pro_fallback`: Nano Banana Pro's daily cap sends its takes as Nano Banana 2.1.
- `max_in_flight`: takes Flow may be making at once (1-25).
- `pacing_seconds`: seconds between two Generate clicks (1-300).
- `uploads_at_once`: 1-10.
- `PUT` takes any part: `{"pacing_seconds": 10, "flow50": {"action": "pause", "minutes": 15}}`. A bad value: `422`, code `BAD_SETTING`, with a plain sentence.

### The Flow window

| Route | What it does |
| --- | --- |
| `POST /api/flow/show` | Brings the Flow window to the front. Call it only when the person asks ("Show the Flow window", "Sign in"). |
| `POST /api/flow/check` | Looks again: connects to Chrome if it is there and reads who is signed in. Answers like `/api/status`. Not needed normally: the helper notices a sign-in by itself. |
| `GET /api/flow/page` | What the Flow tab shows now (address, title, the first words). For support. |

### Support

| Route | What it does |
| --- | --- |
| `GET /api/log?lines=200` | The last log lines (at most 500). Lines from FlowPilot's files still say "FlowPilot". |
| `POST /api/shutdown` | Stops the helper cleanly. It lets go of Chrome; the tabs stay open. |

Only when the helper was started with the environment variable `TAVIO_FLOW_DEBUG=1`:

| Route | What it does |
| --- | --- |
| `POST /api/debug/flow-warning` `{"code": 49}` | Acts as if Flow had answered with 49 or 50. The queue does what the settings say. Nothing is sent to Flow. Good for building the "Needs you" page. |
| `GET /api/debug/extension` | What the extension itself says: its connection, its own tabs, what the helper last told it. |

## What the helper does by itself (the queue rules)

These are FlowPilot's rules, unchanged unless said under "What was copied".

- **Pacing.** At least `pacing_seconds` (8) between two Generate clicks, account-wide. At most `max_in_flight` (25) takes at once. Takes of one project go one after another; different projects go side by side, each in its own Flow tab.
- **"Unusual activity" (49) and "too much traffic" (50).** Only on our own Generate click. The queue does what the settings say. A burst counts once. The memory of a warning survives a restart: a restart is not the person's Resume.
- **A model's quota.** A quota error blocks only that model for 6 hours. Its takes wait (`MODEL_QUOTA`); other models keep working.
- **Nano Banana Pro's daily cap.** Its takes are sent again as Nano Banana 2.1 with the same prompt, settings and references. One take tries Pro again after 6 hours, or at midnight if that comes sooner.
- **Retries.** Flow busy: 3 tries, after 60, 180 and 600 seconds. A click that did not register, a lost take, a timeout: Flow's records are checked first, then ONE new try, and only for a model that costs nothing. A model that costs credits is never sent twice by the helper.
- **The credits guard.** A model that costs credits needs `allow_credits`, except the one routine model, Veo 3.1 - Lite [Lower Priority]. Flow's panel is read before every click; a cost that shows there without `allow_credits` refuses the take, whatever the model. A download menu entry with a price is clicked only with `allow_credits` (`bigger`).
- **Refused by Flow's filters.** The take fails with Flow's own reason. The same prompt with the same references is not sent again.
- **Signed out.** The queue pauses and goes on by itself after the sign-in.
- **Every finished output is saved at once**, by Flow's own signed address. No clicks, no scrolling.
- **Restart.** Takes and the queue are on disk. After a restart: a take that was not sent yet is queued again. A take that was being made is looked up in Flow's own records and picked up from there. If Flow's records cannot be read yet (Chrome closed, signed out), it waits; it is not sent again blind. If nothing is found on Flow, a free take is sent once more and a paid take fails with `LOST` and a reason.

## The error table

A failed take has `error.code`, `error.text` (one sentence: what happened + what to do), `error.kind`, `error.next`.
The table is FlowPilot's own: `flow/helper/app/mcp/errors.py` (the rules) and `flow/helper/app/services/flow_errors.py` (Flow's 68 codes and names). The advice sentence per `next` is in `flow/helper/tavio/texts.py`.

`error.next` (what to do) and the sentence a person reads:

| `next` | Sentence |
| --- | --- |
| `rephrase` | Change the prompt and try again. |
| `change_reference` | Use a different reference picture and try again. |
| `change_image` | Use a different picture and try again. |
| `convert_image` | Save the picture as PNG or JPEG and try again. |
| `resize_image` | Use a picture of another size and try again. |
| `switch_model` | Pick another model, or try this one again tomorrow. |
| `stop_quota` | The Google Flow account has no credits or quota left. Wait until it renews, or use another model. |
| `wait_retry` | Wait a few minutes and try again. |
| `retry_once` | Try again once. |
| `pause` | Look at the Flow window in Chrome, then press Resume. |
| `human_signin` | Sign in to Google Flow in Chrome. |
| `human_switch_account` | Switch Chrome back to the Google account this project was made with. |
| `recover_browser` | Keep the Flow window in Chrome open and not minimized, then try again. |
| `check_outputs_then_retry` | Look in Google Flow whether the result is there; make it again if it is not. |
| `fix_input` | Change the settings of this take and try again. |
| `set_allow_paid` | Allow Flow credits for this take to make it. |
| `retry_later` | Try again later. |
| `give_up` | Google Flow cannot make this. |

The most common codes:

| Code | Kind | What happened |
| --- | --- | --- |
| `FLOW_1`, `FLOW_14`, `FLOW_15`, `FLOW_16`, `FLOW_47`, `FLOW_61` | policy | Flow's content filter blocked the prompt or the output. |
| `FLOW_12` | policy | Flow saw a famous person in the prompt or a reference. |
| `FLOW_8`, `FLOW_17`-`FLOW_20`, `FLOW_22` | policy | The uploaded picture was refused. |
| `FLOW_23`-`FLOW_25`, `FLOW_41` | policy | The reference picture was refused. |
| `FLOW_2`, `FLOW_48` | quota | The account's limit is reached. |
| `FLOW_32`, `FLOW_34` | quota | The model's daily cap is reached. |
| `FLOW_3`, `FLOW_4`, `FLOW_28`, `FLOW_72` | capacity | Flow is busy (the helper tried 3 times). |
| `FLOW_7` | flow_failed | Flow only accepts English prompts. |
| `FLOW_27` | timeout | Flow gave up making it. |
| `FLOW_49`, `FLOW_50` | unusual_activity | Flow's warnings (the queue pauses; the take waits). |
| `SIGNED_OUT` | signed_out | Google asks for a sign-in. |
| `PAGE_NOT_READY`, `BROWSER_CLOSED` | page, browser | Flow's page or Chrome did not answer. |
| `SETTINGS_REJECTED`, `INVALID_SETTINGS` | settings, input | Flow did not take a setting. |
| `PICKER_FAILED`, `REFERENCES_REJECTED` | references | A reference picture could not be attached. |
| `FILE_NOT_FOUND`, `UPLOAD_REFUSED` | input, policy | A reference file is missing, or Flow refused it. |
| `PAID_REFUSED` | paid_guard | Flow's panel showed a cost and credits were not allowed. |
| `PROJECT_NOT_FOUND` | project | The Flow project was deleted or belongs to another account. |
| `LOST` | lost | The take was in flight in a restart and Flow's records do not show it. |
| `DOWNLOAD_FAILED` | download | Flow made it but did not hand over the file (it is in the Flow project). |
| `NO_OUTPUT` | flow_failed | Flow finished without a result. |
| `BIGGER_COSTS_CREDITS` | paid_guard | "Get in 4K": Flow's menu shows a credits price; nothing was clicked (`credits`, `entry`). |
| `BIGGER_LIMIT` | quota | "Get in 4K": Flow's limit for upscaled / 4K downloads is reached (`flow_says`). |
| `BIGGER_NOT_OFFERED` | download | "Get in 4K": Flow's menu has no entry of that size (`offered`). |
| `BIGGER_STOPPED` | lost | "Get in 4K": the helper stopped while it was getting the file. |
| `UPSCALE_FAILED`, `UPSCALE_REFUSED` | upscale | Flow did not finish, or refused, the bigger picture. |

Every code of Flow (1 to 74) has its row in `errors.py` (`FLOW_RULES`); `flow_code` in the error is Flow's number.

## What was copied from FlowPilot

Source: `<FLOWPILOT_DIR>` (the FlowPilot extension repository) as it was on 2026-11-24. Files keep their names and their place under `app/`, so a later fix in FlowPilot can be carried over file by file. Compare with `diff --strip-trailing-cr` (line endings differ).

**Copied unchanged** (72 files):

- `app/bridge/relay.py`, `app/bridge/__init__.py`
- `app/engine/`: `account.py`, `browser.py`, `flow_state.py`, `health.py`, `human.py`, `js_assets.py`, `location.py`, `media.py`, `mentions.py`, `navigate.py`, `pagectx.py`, `prompt.py`, `settings.py`, `state.py`
- `app/engine/js/`: 40 of its 41 page scripts
- `app/mcp/`: `errors.py`, `ledger.py`, `refs.py`, `safety.py`
- `app/services/`: `accounts.py`, `auto_download.py`, `download_jobs.py`, `flow_errors.py`, `flow_rpc.py`, `locks.py`, `registry.py`, `scanner.py`, `submit.py`
- `app/winfix.py`, `app/__init__.py`, `app/services/__init__.py`

**Changed** (18 files), and why:

| File | What changed | Why |
| --- | --- | --- |
| `app/config.py` | written new | No `config.json` of FlowPilot, no user path. The data folder and port come from the start line. Since round two `routineModels` is FlowPilot's own again (Veo 3.1 - Lite [Lower Priority] runs without `allow_credits`: the owner's order of 2026-11-25); in round one it was empty. |
| `app/ws.py` | replaced by a stand-in | The dashboard socket is gone. `manager.send_all` and `fire_status` do nothing, so 8 copied files keep their calls unchanged. |
| `app/logger.py` | writes to `<data>/logs/helper.log` | No console, no dashboard. |
| `app/restart.py` | only `restarted_because` and `on_flow_error` left | No supervisor: the app starts and restarts the helper. |
| `app/bridge/routes.py` | only `/ext/ws` and `/ext/cdp` left | The HTTP routes moved behind the token (`tavio/server.py`). |
| `app/bridge/engine.py` | `status()` without `datalock` | No shared data folder, no ports 8001 / 8002. |
| `app/engine/__init__.py` | no re-exports | They pulled in the liked-video downloads and the scanners. |
| `app/engine/batch_download.py` | -5 lines, +4 | No project archive manifest. Round two: `request_upscale` takes `allow_paid` (FlowPilot never clicked a priced upscale entry; the helper does only with `allow_credits`). |
| `app/engine/media_source.py` | -23 lines | The last-resort "Download" tile menu lived in `engine/downloads.py`, which is not carried. Files come by signed address; 2K / 4K by `batch_download.py`. |
| `app/engine/media_tracker.py` | -5 lines | No kit thumbnails. |
| `app/engine/projects.py` | -32 lines | No project cover thumbnails. |
| `app/services/generation_tracker.py` | -8 lines | No project refresh after a batch. |
| `app/services/project_sync.py` | -71 lines | No cover thumbnails. |
| `app/services/warmup.py` | -75 lines, +4 | No archives step. Flow's public page (`flow.google.com/about`) counts as signed out. |
| `app/engine/js/page_health.js` | +3 lines | The same: Flow's public page counts as "sign-in needed", so the queue pauses as signed out instead of reloading. |
| `app/mcp/backend.py` | -72 lines | No dashboard jobs, archives or the dashboard's tracked single upload. |
| `app/mcp/dispatcher.py` | +25 lines | After a restart, "nothing found on Flow" is believed only when Flow's records could be READ. FlowPilot took a failed read for "not on Flow" and sent a free take again. Now the take waits (up to a day). Round two: a price that Flow's panel shows is never spent without `allow_paid`, for any model (FlowPilot let a routine or free model through). |
| `app/mcp/__init__.py` | new text | Says what the folder is. |

**Left out**: kit pages and kits, studies, review pages, audio, analysis, whisper, the MCP tool server and the `mcp` package, the dashboard and everything in `static/`, all HTTP routes of `app/api/`, tests, tools, `datalock` (ports 8001 / 8002, the shared data folder), `supervise.py` and the launcher, the liked-video downloads, the project archive, the project scanner, the upload tracker of the dashboard, 7 unused page scripts, `config.json`, `.mcp.json`, every data, log and cookie file.

**New** (not from FlowPilot): `tavio_flow_helper.py` (the start line) and `tavio/` (`server.py` the API and the token, `takes.py` the takes, `bigger.py` a finished take in a bigger size, `status.py`, `models.py`, `texts.py`). About 1,500 lines. The copied engine is about 14,900 lines.

**The extension** (`flow/extension`) is a copy of FlowPilot's `extension/` 1.0.3 with these changes:

- name "Tavio Generator: Google Flow", version 1.0.0, the app's own icon;
- port 8612 only (FlowPilot: 8002);
- permissions: `debugger`, `tabs`, `storage`, `alarms`, `downloads`. Dropped: `tabGroups`, `sidePanel` and all host permissions (the connection works without them: seen);
- the code that took tabs out of "FlowPilot" tab groups is gone (it would touch FlowPilot's tabs);
- close / activate / focus / move only work on tabs the extension opened itself;
- the popup says in plain words whether it is connected to Tavio Generator, who is signed in, and what Flow needs. It gets this from the helper over the socket, not over HTTP;
- no web font.

## Build the package

```
node flow/build.mjs          the helper folder + the extension (unpacked and zipped)
node flow/build.mjs --zip    only the extension's zip
```

- Needs Python 3.12 on the build computer only. It makes its own Python environment in `flow/helper/.venv` and installs the pinned packages.
- Output (not in git):
  - `flow/dist/tavio-flow-helper/` with `tavio-flow-helper.exe` and `_internal/`: **131.6 MB in 273 files**. 88 MB of it is `node.exe`, Playwright's own driver. No browser is inside: the browser is the person's Chrome.
  - `flow/dist/extension/` (unpacked) and `flow/dist/Tavio-Flow-Extension.zip` (21 KB; also `flow/Tavio-Flow-Extension.zip`).
- The person's computer needs no Python.
- Packaging: PyInstaller, one folder, windowless.

The packages (all from PyPI, open licences):

| Package | Version | Licence | In the shipped folder |
| --- | --- | --- | --- |
| fastapi | 0.139.0 | MIT | yes |
| starlette | 1.10.0 | BSD-3-Clause | yes |
| uvicorn | 0.51.0 | BSD-3-Clause | yes |
| websockets | 16.1 | BSD-3-Clause | yes |
| playwright | 1.61.0 | Apache-2.0 | yes (with its driver: Node.js, MIT) |
| pydantic / pydantic_core | 2.13.4 / 2.46.4 | MIT | yes |
| anyio | 4.16.0 | MIT | yes |
| h11 | 0.16.0 | MIT | yes |
| idna | 3.20 | BSD-3-Clause | yes |
| click | 8.5.1 | BSD-3-Clause | yes |
| greenlet | 3.5.6 | MIT and PSF-2.0 | yes |
| pyee | 13.0.1 | MIT | yes |
| typing_extensions | 4.16.0 | PSF-2.0 | yes |
| typing-inspection, annotated-types, annotated-doc | 0.4.5, 0.8.0, 0.0.7 | MIT | yes |
| Python | 3.12.8 | PSF-2.0 | yes |
| pyinstaller | 6.16.0 | GPL-2.0-or-later with an exception that allows shipping the packaged program under any licence | build only (its small starter is in the .exe, covered by the exception) |
| pyinstaller-hooks-contrib, altgraph, pefile, pywin32-ctypes, packaging, setuptools | | Apache-2.0 / GPL-2.0, MIT, MIT, BSD-3-Clause, Apache-2.0 or BSD-2-Clause, MIT | build only |

FlowPilot's own Playwright is 1.61.0 too (the engine needs its `is_local`).

## What was proved (2026-11-24)

All of this was seen, on this computer, with Microsoft Edge 158 started hidden (headless) on a new scratch profile with the extension loaded, and nobody signed in. The owner's Chrome and the owner's FlowPilot were not touched.

1. The helper starts on its own data folder, from source and as the packaged folder.
2. Without the token: `401`. With a browser `Origin`: `403`. With the token: answers.
3. The extension connects (`/ext/ws`), the engine connects through it (`/ext/cdp`), the helper opens Google Flow in a tab of its own. The extension owned and attached only that tab; the other tab of the browser was left alone.
4. Flow sent the signed-out tab to its public page. The helper said: `signed_in: false`, `SIGNED_OUT`, "Sign in to Google Flow in Chrome...". The extension got the same words for its popup.
5. A take sent while signed out waited with that sentence. It did not hang and it did not fail. A second request with the same `client_id` returned the same take.
6. Bad requests were refused at once with a plain sentence (credits not allowed, wrong length for the model, unknown model, missing reference file).
7. Restart with takes in the queue: stopped cleanly, stopped hard, started again. Every take came back. Tested for a take not sent yet, a take in FlowPilot's queue, and a take marked as being made: that one waited for Flow's records instead of being sent again. (The last two were written into the scratch data folder by hand, to stand for a helper that stopped in the middle of work. Without a sign-in no take can get that far by itself.)
8. The queue rules through the API, with the simulator: a "49" stopped the queue and waited for the person; a "50" with the setting "pause 15 minutes" paused until a time; Resume, Pause and Wait worked; the settings were kept over a restart.
9. Cancel: a waiting take, a queued take and a take in flight (with the honest note).
10. A second helper on the same data folder was refused (exit 4), on the same port too (exit 3), port 8002 too (exit 2).
11. No window: a list of every window on the desktop before and after starting the packaged helper showed no new window. The helper, its driver (`node.exe`) and the driver's console host had no window at all. The scratch browser's windows were all hidden.
12. The packaged folder ran the same way as the source: steps 2 to 10 were run on it.

## What was NOT proved

- **No picture or video was made.** That needs a Chrome that is signed in to Google Flow: the owner's. It comes next.
- So these were not seen in the helper: making or finding the Flow project by name, uploading a reference, choosing the model and settings, typing the prompt, pressing Generate, following a take, saving the file, the 2K / 4K download, the credits guard reading Flow's panel, a real 49 / 50, a real quota block, Nano Banana Pro falling back to 2.1. This code is FlowPilot's and works there; the wiring around it in `tavio/takes.py` (after sign-in) is new and untested.
- The extension in **Google Chrome** itself, and beside the owner's FlowPilot extension in the same Chrome. (It ran in Edge 158. The two extensions use different ports and each keeps its own list of tabs.)
- The helper and FlowPilot running at the same time. FlowPilot was not running on this computer during this work: nothing listened on ports 8001 or 8002. They use different ports and different data folders.
- The extension's popup was not looked at with eyes (its scripts were checked for errors and the service worker ran).
- `POST /api/flow/show` was not called: it brings a window to the front.
- A person signing in while a take waits, and the work starting by itself after that.
- A visible (not headless) Chrome: the yellow bar, a minimized window.

## The owner's first real test

1. In your Chrome: open `chrome://extensions`, switch Developer mode on, click **Load unpacked**, pick `<PROJECT_DIR>\flow\extension`. Your FlowPilot extension stays as it is.
2. Start the helper (a builder does this for you; it is one line, with a new empty data folder and a made-up token).
3. A new Chrome window opens with Google Flow. You are already signed in in your Chrome, so it shows your Flow home. The yellow bar "Tavio Generator: Google Flow started debugging this browser" appears: leave it.
4. Click the extension's button: it should say **Connected to Tavio Generator** and show your Google account.
5. The builder sends ONE take with a model that costs nothing (Nano Banana 2.1, one picture, a new project name such as "Tavio helper test") and watches it go `queued`, `preparing`, `generating`, `downloading`, `done`.
6. Look in Flow: a project "Tavio helper test" with one picture. Look in the data folder: the same picture under `projects/<id>/media/`.
7. Your FlowPilot keeps running the whole time on its own port and its own window.

## How the app answers the open points (2026-11-25)

The app's side is in `crates/app-core/src/flow.rs` (the helper and a take), `crates/providers/src/flow.rs` (Flow's
table as data on the server) and the pages; the whole description is in `docs/v2/BUILD.md`, "Google Flow in the app
(2026-11-25)". Point by point, with the numbers of the list below:

1. **Starting it**: as asked. A new token for each start in `TAVIO_FLOW_TOKEN`, the data in `<app data>/flow`, a job
   object, `POST /api/shutdown` at the app's exit. It is started when a take needs it or when the person opens its
   settings, and started again at the next need after it stopped. Exit codes 3 and 4 are said in plain words.
2. **Port 8612**: still fixed. The app checks that nothing listens there before it starts the helper.
3. **One helper per Windows user**: not shared. A second window is told that the place is taken.
4. **Where the extension lives**: `<app data>/flow-extension`, copied from the app's own files, shown in Settings >
   Google Flow with "Open the folder" and "Copy the folder" and the steps. The Chrome Web Store is still open.
5. **The option and the special case**: built. A provider `flow` without a key, the managers' switch on the Keys page,
   "Made with" for each model and one switch for Omni and Nano Banana on Models and APIs. The server keeps Flow's
   table as data (`crates/providers/src/flow.rs`); `node tools/dev/flow-models-check.mjs` compares it with
   `tavio/models.py`.
6. **Files**: the app copies `outputs[0].path` into the take's place in the project's folder. The helper's copy stays.
7. **Polling**: a take is asked about every few seconds while the app works it; the status every 3 seconds while the
   helper runs.
8. **"Needs you"**: one row for the person's takes that wait, with the helper's sentence and its buttons.
9. **Credits**: `allow_credits` is true only for a model that uses credits, and only because a manager set that
   model to Google Flow. The cost recorded in dollars is 0.
10. **Texts**: shown as the helper writes them.
11. **Many accounts**: as the helper does it; `WRONG_ACCOUNT` is shown like every other wait.
12. **The installer**: the release script carries `flow/dist/tavio-flow-helper` and `flow/extension`. Not built yet.
13. **Carrying over a fix**: unchanged.

Seen with the real Google Flow through the app on 2026-11-25, in the owner's Chrome beside the running FlowPilot:
four pictures with Nano Banana 2.1 (from a prompt twice, with a reference, at 4K with a reference), no warning.

## Round two: what was seen (2026-11-25)

Branch `v2-flow2`, helper 1.1.0. The app's side is in `docs/v2/BUILD.md`, "Google Flow, round two (2026-11-25)".

**With the packaged helper, away from Chrome** (started on a port of its own, 9039, with a scratch data folder and a
made-up token; no extension connects there, so nothing reaches Google): five models in `/api/models`; a take that
asked for "Veo 3.1 - Fast", "veo-3-1-quality", "Veo 3.1 - Lite" or the Lower Priority tier itself was taken in as
`model` and `model_used` "Veo 3.1 - Lite [Lower Priority]" without `allow_credits`; Omni without `allow_credits` was
refused (`CREDITS_NOT_ALLOWED`); `bigger` for an unknown take answered `404 NO_SUCH_TAKE`, with Flow's ids `409
NO_CHROME`, and a picture in `1080p` `422 SIZE`.

**With the real Google Flow** (the packaged helper started by the app, the owner's Chrome with the extension, the
company's account signed in; nothing was clicked in Chrome): the helper connected, read who is signed in and the
account's 294 projects, and found the Flow project "Tavio app test" by its name. The first take (Nano Banana 2.1, one
picture) was typed and Generate was pressed, and **Google Flow answered that very click with its warning**:

> We noticed some unusual activity. Note that browser extensions that modify the page may cause issues. Please visit
> the [Help Center](https://support.google.com/flow) for more information.

(`PUBLIC_ERROR_UNUSUAL_ACTIVITY`, Flow's code 49.) The queue paused by itself and waited for the person, the take
waited with the helper's sentence, and the app showed it on the tile, in the viewer and in the Make form. All real work
was stopped there, as ordered: the take was cancelled in the app (the helper's log says so) and the helper was stopped.
So these were **not seen with the real Flow** in round two: a Veo video (none was sent), `bigger` on a real picture or
video (the menu's words, a price, the limit), and the credits around a Veo take. The same Google account was in use by
the owner's own FlowPilot in the same Chrome the whole time.

**With the stand-in** (`tools/dev/flow-standin.mjs`): everything of the app's side, see BUILD.md.

## Open points for the builder who connects it to the app

1. **Starting it.** The Rust core starts `tavio-flow-helper.exe` with a new random token per start (pass it as `TAVIO_FLOW_TOKEN`, not on the start line), a data folder under the app's own data, and no window flags needed. Put it in a Windows job object so it ends when the app ends. Stop it with `POST /api/shutdown`. Restart it when it exits with a code other than 0, 2, 3, 4.
2. **Port 8612 is fixed in the extension.** If the port is taken on a laptop the helper exits with 3. A second port needs a new extension version that tries a short list of ports.
3. **One helper per Windows user.** Two Tavio Generator windows must share one helper.
4. **Where the extension lives.** `Load unpacked` remembers the folder. Copy `flow/dist/extension` to a folder that survives an app update (not the install folder), show its path with a "copy" button, and show the install steps above. Publishing it in the Chrome Web Store would remove "Load unpacked" and Developer mode; that is the owner's decision.
5. **The option and the special case** (the owner's words: "force omni model or image generation model of nano banana (and all its types) to be generated using flowpilot rather than the models coming from revana"). Not built here. The server needs a provider "Google Flow" and a setting per model that says "make this through Flow"; the Rust core then sends such a take to the helper instead of the provider. `GET /api/models` gives the Flow side of the list.
6. **Files.** `outputs[].path` is inside the helper's data folder. The app should copy (or move) the file into its own library, then it may delete the helper's copy. The helper never deletes files; `uploads/` and `projects/` grow.
7. **Polling.** There is no push. Poll `GET /api/takes` every 1-2 seconds while takes are in hand, and `GET /api/status` every few seconds. Both are cheap.
8. **"Needs you".** `status.queue.needs_you`, `status.code` and `takes[].waiting` are made for that page: `SIGNED_OUT`, `NO_CHROME`, `FLOW_49`, `FLOW_50`, `FLOW_STOP`, `PAGE_CHANGED`, `WRONG_ACCOUNT`. The buttons are the queue routes and `POST /api/flow/show`.
9. **Credits.** `allow_credits` is the person's (or a manager's) yes for that take. `credits` in the take says `free` or `credits`; Flow does not say the exact charge per take.
10. **Texts.** The sentences are English, in `flow/helper/tavio/texts.py`. Lines in `/api/log` that come from FlowPilot's files still say "FlowPilot".
11. **Many accounts.** A project name maps to one Flow project per Google account. A person who switches the Google account in Chrome gets new Flow projects for the same names. Takes already queued for the old account wait with `WRONG_ACCOUNT`.
12. **The installer.** 131.6 MB more (about a third of that when compressed). Most of it is `node.exe`.
13. **Carrying over a fix from FlowPilot.** Copy the file over the one with the same name under `flow/helper/app/`, then re-apply the small change listed in the table above if the file is in it.
