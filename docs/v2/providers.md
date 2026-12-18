# Providers and models: what their documentation says today

Research for Tavio Generator v2, done on 2026-11-23. Reading only: no provider API was called, nothing was run or
built, and no file other than this one was changed.

## 0. How to read this file

- Every source was read on **2026-11-23**. A tag such as `[K10]` after a fact points to its address in section 1.
- "**not found**" means the documentation does not say it; the place that was searched is named. Nothing here is a
  guess.
- The pages were read as text through a fetch tool. Model names, field names, allowed values and prices were read
  twice. Check the price rows once more on the provider's page before money rules are coded.
- **Seedance 2.5** and **Kling 4.0** both exist under exactly these names, on both providers. No stand-in model was
  needed.
- In the code the manifest type is called `Manifest` (`crates/core/src/manifest.rs`). `docs/v2/BUILD.md` calls it
  `ModelManifest`. It is the same thing.

## In short

- Kie and Revana both sell Seedance 2.5, Kling 4.0, Nano Banana 2.1 and Seedream 5.5 today (section 2).
- Seedance 2.5 on both providers still has the field names, states and prices the code uses. One price moved by a
  tenth of a cent, and Kie added 4K (sections 5 and 9).
- The biggest risk in the code: the price the server holds is sent to Revana as the most it may charge, and Revana
  can charge more than that for a start frame or a short reference clip, so it may refuse those videos (9.1 row 1).
- Kling 4.0 and the picture models cannot be sent yet: both adapters are fixed to Seedance 2.5 (9.2). What to change
  is in section 10.
- Kie is the better single home for Kling 4.0 (10.4).
- A rule about real faces is written down only by ByteDance and, as an error reason, by Revana (section 8).

## 1. Sources (all read 2026-11-23)

| Tag | Address | What it is |
|---|---|---|
| K1 | https://docs.kie.ai/llms.txt | Kie: list of every documentation page |
| K2 | https://docs.kie.ai/getting-started.md | Kie: rate limit, how long files are kept |
| K3 | https://docs.kie.ai/market/common/get-task-detail.md | Kie: asking for a task's state and result |
| K4 | https://docs.kie.ai/file-upload-api/quickstart.md | Kie: the three ways to upload |
| K5 | https://docs.kie.ai/file-upload-api/upload-file-stream.md | Kie: stream upload |
| K6 | https://docs.kie.ai/common-api/get-account-credits.md | Kie: credit balance |
| K7 | https://docs.kie.ai/common-api/webhook-verification.md | Kie: callback signature |
| K8 | https://docs.kie.ai/common-api/quickstart.md | Kie: credits and download link |
| K9 | https://docs.kie.ai/common-api/download-url.md | Kie: download link for a result file |
| K10 | https://docs.kie.ai/market/bytedance/seedance-2-5.md | Kie: Seedance 2.5 |
| K11 | https://docs.kie.ai/market/bytedance/seedance-2-5-flash.md | Kie: Seedance 2.5 Flash |
| K12 | https://docs.kie.ai/market/bytedance/seedance-2-5-draft.md | Kie: Seedance 2.5 Draft |
| K13 | https://docs.kie.ai/market/kling/v4-reference-to-video.md | Kie: Kling 4.0 Reference To Video |
| K14 | https://docs.kie.ai/market/kling/v4-keyframe-to-video.md | Kie: Kling 4.0 Keyframe To Video |
| K15 | https://docs.kie.ai/market/kling/v4-flash-reference-to-video.md | Kie: Kling 4.0 Flash, references |
| K16 | https://docs.kie.ai/market/kling/v4-flash-keyframe-to-video.md | Kie: Kling 4.0 Flash, first frame |
| K17 | https://docs.kie.ai/market/kling-4-0/image.md | Kie: Kling 4.0 Image |
| K18 | https://docs.kie.ai/market/google/nanobanana-2-1.md | Kie: Nano Banana 2.1 |
| K19 | https://docs.kie.ai/market/google/pro-image-to-image.md | Kie: Nano Banana Pro |
| K20 | https://docs.kie.ai/market/seedream/5-5-text-to-image.md | Kie: Seedream 5.5, text to picture |
| K21 | https://docs.kie.ai/market/seedream/5-5-image-to-image.md | Kie: Seedream 5.5, picture edit |
| K22 | https://docs.kie.ai/market/gpt/gpt-image-2-6-sunburst-text-to-image.md | Kie: GPT Image 2.6, text to picture |
| K23 | https://docs.kie.ai/market/gpt/gpt-image-2-6-sunburst-image-to-image.md | Kie: GPT Image 2.6, picture edit |
| K24 | https://kie.ai/pricing | Kie: "from" prices, credit rate |
| K25 | https://kie.ai/seedance-2-5 | Kie: Seedance 2.5 price card |
| K26 | https://kie.ai/kling-4-0 | Kie: Kling 4.0 price card and form |
| K27 | https://kie.ai/kling-4-0-flash | Kie: Kling 4.0 Flash price card |
| K28 | https://kie.ai/nano-banana-2-1 | Kie: Nano Banana 2.1 prices |
| K29 | https://kie.ai/seedream-5-5 | Kie: Seedream 5.5 prices |
| K30 | https://kie.ai/nano-banana-pro | Kie: Nano Banana Pro prices |
| K31 | https://kie.ai/gpt-image-2-6 | Kie: GPT Image 2.6 prices |
| K32 | https://docs.kie.ai/market/bytedance/seedance-2.md | Kie: Seedance 2.0 (read only for `asset://`) |
| R1 | https://revana.si/llms.txt | Revana: the whole API in text (first 100,000 characters read, and the model lists at the end) |
| R2 | https://revana.si/openapi.json | Revana: OpenAPI, `info.version` 2026-10-31 |
| R3 | https://revana.si/docs.html | Revana: quickstart and reference |
| R4 | https://revana.si/data/models.json | Revana: models, options, prices; `generated_at` 2026-11-21 |
| R5 | https://revana.si/models/seedance-2.5.md | Revana: Seedance 2.5 model page |
| R6 | https://revana.si/seedance-2-5.md | Revana: Seedance 2.5 overview |
| R7 | https://revana.si/models/kling-4.0.md | Revana: Kling 4.0 model page |
| R8 | https://revana.si/seedance-2-5/vs-kling-4-0.md | Revana: Seedance 2.5 against Kling 4.0, prices as of 2026-11-21 |
| R9 | https://revana.si/models/nano-banana-2.1.md | Revana: Nano Banana 2.1 model page |
| R10 | https://revana.si/models/seedream-5.5.md | Revana: Seedream 5.5 model page |
| R11 | https://revana.si/pricing.html | Revana: price list and credit packs |
| R12 | https://revana.si/queue.md | Revana: the queue API with callbacks |
| O1 | https://kling.ai/document-api/api/usage-guide/kling-4-0.md | Kling's own API guide for Kling 4.0 |
| O2 | https://byteplus.com/en/blog/dreamina-seedance2-5 | ByteDance (BytePlus): Seedance 2.5 announcement, dated 2026-08-06 |
| O3 | https://fal.ai/kling-4 | fal: Kling 4.0 page, updated 2026-10-21 |
| O4 | https://docs.byteplus.com/en/docs/ModelArk/2315856 | BytePlus help page "Add real-human assets to asset library", updated 2026-11-20; only its title could be read |
| O5 | https://docs.apiyi.com/en/faq/seedance2-face-asset-whitelist, https://apidog.com/blog/seedance-2-5-no-restrictions/, https://community.adobe.com/questions-404/seedance-2-5-firefly-is-having-issues-with-ai-generated-faces-it-categorises-ai-generated-faces-as-real-human-face-and-blocks-the-generation-1643856 | Third-party pages on Seedance and faces; seen only as web-search summaries, not read in full |

## 2. What exists where

| Model | Kie model name | Revana model id |
|---|---|---|
| Seedance 2.5 | `bytedance/seedance-2-5` [K10] | `seedance-2.5` [R4] |
| Kling 4.0 | `kling-4.0/reference-to-video` [K13] and `kling-4.0/keyframe-to-video` [K14] | `kling-4.0` [R4, R7] |
| Nano Banana 2.1 (picture) | `nano-banana-2-1` [K18] | `nano-banana-2.1` [R4, R9] |
| Seedream 5.5 (picture) | `seedream/5-5-text-to-image` [K20] and `seedream/5-5-image-to-image` [K21] | `seedream-5.5` [R4, R10] |

- Both providers sell all four, so no third provider was needed. Kling's own API [O1] and fal [O3] were read only
  as a cross-check.
- Cheaper sister models exist: Seedance 2.5 Flash (`bytedance/seedance-2-5-flash` [K11], `seedance-2.5-flash` [R4])
  and Kling 4.0 Flash (`kling-4.0/flash-reference-to-video` [K15], `kling-4.0/flash-keyframe-to-video` [K16],
  `kling-4.0-flash` [R4]).
- The two picture models were chosen because both are on both providers under one clear name, both make a picture
  from text and edit with up to 10 reference pictures, and both have a fixed price per picture. Other picture models
  seen are in section 7.3.

## 3. Kie: rules shared by every model

| Topic | What the documentation says | Source |
|---|---|---|
| Create | `POST https://api.kie.ai/api/v1/jobs/createTask`, header `Authorization: Bearer <key>`, JSON body `{model, input, callBackUrl}` (`callBackUrl` optional). Answer `{code, msg, data: {taskId}}`. The HTTP status is 200 even when it fails: read `code`. | K10, K13, K2 |
| Ask for the result | `GET https://api.kie.ai/api/v1/jobs/recordInfo?taskId=<id>`. `data` has `taskId`, `model`, `state`, `param`, `resultJson`, `response`, `failCode`, `failMsg`, `costTime`, `completeTime`, `createTime`, `creditsConsumed`. The example also shows `progress` and `updateTime`; they are not in the schema. | K3 |
| States | `waiting`, `queuing`, `generating`, `success`, `fail` | K3 |
| Result | `resultJson` is a JSON **string**: `{"resultUrls":[...]}` for videos and pictures. Seedance with `return_last_frame` adds `lastFrameUrl`. GPT Image 2.6 adds `usage`. | K3, K10, K22 |
| Failure | `failCode` is a number as text (examples "400", "500"); `failMsg` is free text. Examples: "video_1 duration must be between 2 and 30 seconds, got 45", "duration 5s allows at most 6 frames (first + keyframes + last), got 7". There is no list of failure texts. A failed task uses 0 credits. | K3, K13, K14 |
| `code` values | 200 success; 401 key missing or wrong; 402 not enough credits; 404 not found; 408 no result for over 10 minutes (named in the error schema only); 422 validation error, also an unknown task (`recordInfo is null`); 429 rate limit; 433 a sub-key is over its usage limit; 455 maintenance; 500 server error; 501 generation failed; 505 feature disabled | K3, K13, K14 |
| Callback | Optional. Kie POSTs to `callBackUrl` on success or failure with `code` 200 or 501 and the same `data` as above; answer with a 2xx. Signature: headers `X-Webhook-Timestamp` and `X-Webhook-Signature` (base64 HMAC-SHA256 of `taskId + "." + timestamp`, key `webhookHmacKey` from kie.ai/settings). It does **not** cover the body. Retry policy and allowed clock difference: not found (K7). | K7, K10 |
| Polling advice | Start at 2 to 3 seconds and slow down; some video tasks take over 10 minutes. | K3 |
| Upload a file | Host `https://kieai.redpandaai.co`, same key. Three ways: `POST /api/file-stream-upload` (multipart `file`, `uploadPath`, optional `fileName`); `POST /api/file-base64-upload` (JSON `base64Data`, `uploadPath`, `fileName`; 10 MB advised at most); `POST /api/file-url-upload` (JSON `fileUrl`, `uploadPath`, `fileName`; 100 MB advised at most; 30 s to fetch). The answer's `data.downloadUrl` is the address to use. Free. **Deleted 24 hours after upload.** The same name overwrites. Codes 200, 400, 401, 405, 500. Largest size for a stream upload: not found. | K4, K5 |
| Upload host oddity | K5's own specification block names `https://api.kie.ai` as the server, while its example and K4 use `https://kieai.redpandaai.co`. | K4, K5 |
| How long results stay | Generated files are kept **14 days**, then deleted. Logs are kept 2 months. | K2, K3 |
| Download link | `POST https://api.kie.ai/api/v1/common/download-url` with `{url}` turns a result address into a link valid **20 minutes**. Whether a `resultUrls` address can be downloaded directly, and for how long: not found (K3, K8, K9). | K8, K9 |
| Rate limits | 20 new generation requests per 10 seconds per account; "100+" tasks can run at once; over the limit the answer is `code` 429 and the request is not queued. The owner can also set hourly, daily and total caps on each key. | K2, K25, K26 |
| Credits | One balance for all models. 1 credit is about $0.005. Credits do not expire. Large top-ups add bonus credits (the one example: $1,250 adds 10 %). Failed tasks are not charged. | K24 |
| Balance | `GET https://api.kie.ai/api/v1/chat/credit` answers `{code, msg, data}`; `data` is a number and may have decimals. | K6 |
| Real cost of a task | `creditsConsumed` in the result (may have decimals, for example 6.3). | K3, K20 |

## 4. Revana: rules shared by every model

| Topic | What the documentation says | Source |
|---|---|---|
| Base | `https://api.revana.si/v1`, header `Authorization: Bearer <key>` | R1, R2 |
| Create | `POST /v1/generations`, body `{model, input, task, max_cost_usd, max_wait_s}` (only `model` and `input` required). Answer 202 with a Generation (200 for a replay). Unknown input fields are refused. Body at most 1 MB. | R2, R3 |
| Idempotency | Header `Idempotency-Key`, at most 200 characters. Same key and body: the same generation, nothing made twice. Same key, other body: 409. After a failed generation use a new key. The OpenAPI marks the header optional; the model pages tell you to send it. | R2, R7 |
| Input shapes | `SeedanceInput` for `seedance-2.5`; `NemesisInput` for Revana's own models; `ModelInput` (one generic shape) for **every other model**, Kling 4.0 and the picture models included. | R2 |
| Ask for the result | `GET /v1/generations/{id}`. `status`: `queued`, `running`, `succeeded`, `failed`. There is no progress figure. Poll every few seconds. | R2, R3 |
| Result | `output.urls` lists every file. They are `/content` addresses: they need the key and redirect to a short-lived file link. `GET /v1/generations/{id}/content` is the first file; `/content/2` to `/content/99` the others. Also `duration_s`, `width`, `height`, `has_audio`. `cost_usd` is the charge. | R2 |
| Failure | `error.code`: `content_policy`, `invalid_input`, `model_declined`, `reference_changed`, `max_cost_exceeded`, `model_busy`, `model_unavailable`, `timeout`, `all_routes_failed`, `review_required`, `processing_failed`. With `content_policy` there is `error.reason`: `sexual`, `minors`, `copyright`, `real_person`, `other`. `error.retryable` says whether sending again can work. A failed generation is not charged. | R2, R3 |
| Errors at create | 400 `invalid_request`; 401 `unauthorized`; 402 `insufficient_credits`; 403 `account_disabled`, `generation_not_enabled`, `card_required`; 409 `idempotency_conflict`; 413 `body_too_large`; 422 `invalid_input`, `max_cost_exceeded`, `model_not_available`; 429 `rate_limited`, `concurrency_limit` (with `Retry-After`); 503 `busy`, `model_unavailable` (with `Retry-After`); 500 `server_error` | R2 |
| Callback | None on `/v1/generations`. Only the queue API (`POST /v1/queue/revana/{model_id}?fal_webhook=<url>`) sends one: header `Revana-Signature: t=...,v1=...` (HMAC-SHA256 over the time, a dot and the raw body), up to 30 tries in 24 hours. | R3, R12 |
| Upload a file | `POST /v1/uploads` with `{content_type, bytes, filename}` answers `{id, url, expires_at, upload_url, upload_method: "PUT", upload_headers, upload_expires_at}`. PUT the file within one hour with exactly those headers. `url` works for **14 days** without a key. Picture 30 MB, video 50 MB, sound 15 MB. 413 `too_large`; 503 `uploads_unavailable`. Any public https address that downloads directly also works. Free. | R2, R3 |
| How long results stay | "Download them promptly; files expire": no number of days is given. The redirect link is "short-lived": no number. Files can be deleted with `DELETE /v1/generations/{id}/content`; the address then answers 410 `deleted`. | R2, R3 |
| Rate limits | No numbers for this API. 429 `rate_limited` means too many requests in the same second; 429 `concurrency_limit` means too many generations in progress. "20 calls a second per key" is stated for Revana's MCP server only. There is no monthly quota. | R1, R3 |
| Money | US dollars; 100 credits = $1; packs from $10 to $5,000. The price is held at submit (`reserved_usd`) and charged only on success, at the price of the route that delivered. Backup routes can cost more. `max_cost_usd` (default and most: 100) skips dearer routes; if none is left the answer is 422 `max_cost_exceeded`. | R2, R3, R11 |
| Free quote | `POST /v1/generations/quote`, same body, answers `quoted_usd`, `reserved_usd`, `estimated_seconds`, `available_usd`, `enough_credit`. The docs say some inputs cost more than the listed rate and to pass the quote as `max_cost_usd`. | R2, R3 |
| Balance | `GET /v1/balance` answers `available_usd`, `held_usd`, `balance_usd` and the same in credits. | R2 |
| Live model list | `GET /v1/models` (no key) and R4. | R2, R4 |

## 5. Seedance 2.5 (ByteDance)

### 5.1 Kie: `bytedance/seedance-2-5` [K10]

| Field in `input` | Default | Allowed values |
|---|---|---|
| `prompt` | none | up to 20,480 characters (not marked required) |
| `first_frame_url` | none | picture address or `asset://{assetId}`; cannot be mixed with reference pictures, videos or sound |
| `last_frame_url` | none | needs `first_frame_url` |
| `reference_image_urls` | none | up to 30 |
| `reference_video_urls` | none | up to 10 |
| `reference_audio_urls` | none | up to 10 |
| `omni_reference_task_type` | chosen by Kie | `auto`, `reference`, `edit`, `extend`; only with reference files. `edit` needs a 4 to 30 s reference video, `aspect_ratio: "adaptive"` and `duration: -1`. `extend` needs a reference video and `aspect_ratio: "adaptive"`. |
| `resolution` | `720p` | `480p`, `720p`, `1080p`, `4k`. `4k` is 3840x2160 at 16:9, H.265 10-bit, and slower. |
| `aspect_ratio` | `adaptive` | `1:1`, `4:3`, `3:4`, `16:9`, `9:16`, `21:9`, `adaptive` |
| `duration` | 5 | 4 to 30 seconds; `-1` lets the model choose (an edit keeps the input video's length) |
| `generate_audio` | true | sound on or off |
| `return_last_frame` | false | the last frame comes back as a JPEG in `resultJson.lastFrameUrl` |
| `output_format` | `mp4` | `mp4`, `mov` |
| `web_search` | none | on or off |
| `draft` | false | draft at 480p only; the draft's task id works for 7 days; it is finished with the model `bytedance/seedance-2-5-draft` (`draft_task_id`, `resolution` only `1080p`) [K12] |
| `nsfw_checker` | false | when false no extra content filter is applied |
| seed, number of outputs | not offered | one video per task |

Modes: text only; first frame; first and last frame; references (pictures, videos, sound); edit and extend of a
reference video.

Limits on input files [K10]:

| File | Limits |
|---|---|
| Reference pictures | jpeg, png, webp; under 30 MB each; each side 300 to 6000 px; width divided by height between 0.4 and 2.5; up to 30 |
| Reference videos | mp4, mov, mkv; **480p or 720p only**; 409,600 to 927,408 pixels in all (640x640 to 834x1112); up to 200 MB each; 24 to 60 frames a second; 2 to 30 s each; 30 s together; up to 10 |
| Reference sound | wav, mp3, aac, ogg; up to 15 MB each; 2 to 30 s each; 30 s together; up to 10 |
| First and last frame pictures | limits not found on K10 |

How references are named inside the prompt (for example `@Image1`): not found on K10.

### 5.2 Revana: `seedance-2.5` [R2, R5]

| Field in `input` | Default | Allowed values |
|---|---|---|
| `prompt` | required | 1 to 30,000 characters |
| `resolution` | `720p` | `480p`, `720p`, `1080p`. The OpenAPI list also has `4K`, but the price list, the model data and the model page do not offer it [R2, R4, R5, R6]. |
| `duration` | 5 | 4 to 30; not allowed together with `video_url` |
| `aspect_ratio` | `16:9` | `16:9`, `9:16`, `1:1`, `4:3`, `3:4`, `21:9`, `adaptive` |
| `audio` | false | sound on or off; same price |
| `image_url` | none | the exact first frame; not allowed with reference files |
| `end_image_url` | none | last frame; needs `image_url` |
| `image_urls` | none | 1 to 30 reference pictures |
| `video_url` | none | a 4 to 30 s clip to edit; the result keeps its length. The model page writes it with `"task": "video_edit"` beside `model`. |
| `video_urls` | none | 1 to 10 reference clips, 30 s in all |
| `audio_urls` | none | 1 to 10 reference sounds, 30 s in all |
| seed, number of outputs, last frame, web search, draft, MOV | not offered | |

Limits on input files: public https addresses that download directly, or uploads (30 / 50 / 15 MB). File formats,
pixel sizes and the length of one clip: not found (R1, R5). How references are named inside the prompt: not found
(R1, R5).

### 5.3 Prices, US dollars per second

| Quality | Kie | Kie with video input | Revana | Revana with video input | Revana backup routes, up to |
|---|---|---|---|---|---|
| 480p | 28 credits = 0.14 | 17 credits = 0.085 | 0.09 | 0.059 | 0.128 (0.078) |
| 720p | 63 credits = 0.315 | 38 credits = 0.19 | 0.21 | 0.15 | 0.286 (0.172) |
| 1080p | 158 credits = 0.79 | 95 credits = 0.475 | 0.52 | 0.34 | 0.714 (0.429) |
| 4K | 251 credits = 1.255 | 155 credits = 0.775 | not offered | not offered | |

Sources: Kie [K25], Revana [R4, R5, R11]. In the last column the figure in brackets is the backup price with video
input.

How seconds are counted:

- Kie: with a reference video, the lower price x (reference video seconds + output seconds). Pictures and sound add
  nothing. With `duration: -1` the length actually made is billed. [K10, K25]
- Revana: with video input, output seconds + reference clip seconds, and **the reference counts as at least two
  thirds of the output** (a 6 s clip from a 2 s reference is billed as 10 s). An edit is billed at the video-input
  price for seconds in and out (a 10 s 720p edit is $3.00). Sound costs nothing extra. [R5, R6]
- Revana: "Some inputs cost more than a model's listed rate", and a Seedance 2.5 first frame is the example given.
  The amount is not found; the free quote gives it. [R1, R3]

## 6. Kling 4.0 (Kuaishou)

### 6.1 Kie has two model names

`kling-4.0/reference-to-video` [K13]. With no reference at all it "behaves as plain text-to-video".

| Field in `input` | Default | Allowed values |
|---|---|---|
| `prompt` | required | 1 to 8,000 characters. References are named `@image_1`, `@video_1` (in list order, from 1) and `@name` for elements and voices. A name with no matching file is refused. |
| `duration` | 5 | 3 to 30 seconds |
| `resolution` | `720p` | `720p`, `1080p`, `4k` |
| `dynamic_range` | `sdr` | `sdr`, `hdr`. HDR only at 1080p or 4k; 720p with HDR is refused. HDR output is HEVC 10-bit. |
| `aspect_ratio` | `auto` when a reference is given, else `16:9` | `auto`, `16:9`, `9:16`, `1:1`, `21:9`, `4:3`, `3:4` |
| `image_urls` | empty | up to 10 reference pictures |
| `video_urls` | empty | up to 5 reference videos, 2 to 30 s each |
| `keep_original_sound` | false | keeps the reference video's own sound; only with `video_urls` |
| `elements` | empty | up to 7 named subjects (at most 3 from video). Each: `name`, then `image_urls` (2 to 4 views) or `video_url` (3 to 8 s, one shot, short side 700 px or more), `tag` (`character`, `animal`, `prop`, `costume`, `scene`, `effect`, `others`), `description` (100 characters), `voice_url` |
| `voices` | empty | up to 3: `name`, `audio_url` |
| all files together | | at most 15; reference videos plus video elements at most 5 |
| sound on or off | no such field | "If no reference video is provided, native audio is always generated." |
| seed, negative prompt, number of outputs | not offered | |

`kling-4.0/keyframe-to-video` [K14]

| Field in `input` | Default | Allowed values |
|---|---|---|
| `prompt` | required | 1 to 8,000 characters. Frames can be named `@first_frame`, `@keyframe_1`, `@last_frame`. |
| `duration` | 5 | 3 to 30 seconds. It also limits the number of frames: 3 s 4, 4 s 5, 5 s 6, 6 s 7, 7 s 8, 8 s 9, 9 s or more 10. |
| `resolution` | `720p` | `720p`, `1080p`, `4k` |
| `dynamic_range` | `sdr` | `sdr`, `hdr` |
| `aspect_ratio` | `16:9` | `auto`, `16:9`, `9:16`, `1:1`, `21:9`, `4:3`, `3:4`. Used only when no frame is given; with a frame the video takes the first frame's shape. |
| `first_frame_url` | none | picture address. Not in the required list, but a failure example names "a missing first_frame_url". |
| `keyframe_urls` | empty | up to 8 middle frames, in time order |
| `last_frame_url` | none | picture address |
| sound on or off | no such field | K14 does not say whether the video has sound; K26 says Kling 4.0 has "native audio output". |

Both schemas allow no other fields. Results are `.mp4` addresses in `resultUrls`.

Limits and other facts for Kie:

| Topic | What is stated | Source |
|---|---|---|
| Reference pictures | each side 300 to 65,536 px; width divided by height 0.40 to 2.5; public http(s) addresses | K13 |
| Picture formats and size through the API | not found on K13 or K14. Kie's own web form shows JPEG, PNG, WEBP and 10 MB. Kling's own guide says up to 30 MB a picture. | K26, O1 |
| Reference videos | 2 to 30 s each (K13); 30 s together, video elements included (K26). Format and size through the API: not found. Kie's web form shows MP4, MOV, MKV, AVI, WEBM and 10 MB. | K13, K26 |
| Editing an existing video | not found for Kling 4.0 on Kie (K13, K14, K26). Kling's own API has a "video to edit" input. | O1 |
| Time to make a 5 s video | 4K about 164 s; 1080p HDR about 156 s; 4K HDR about 226 s | K13 |
| 4k or HDR that cannot be made | the task fails; it does not fall back to 1080p | K13, K14 |

### 6.2 Revana: `kling-4.0` uses the generic input [R2, R4, R7, R8]

| Field | Default | Allowed values |
|---|---|---|
| tasks | | text to video, image to video, first and last frame, reference to video, video to video |
| `prompt` | | 1 to 30,000 in the generic shape; a Kling limit is not found |
| `resolution` | `720p` | `720p`, `1080p`, `4K` |
| `duration` | not found | 3 to 30 seconds |
| `aspect_ratio` | not found | `16:9`, `9:16`, `1:1`, `21:9` |
| `audio` | | "always with stereo sound"; the example sends `"audio": true`. Whether `false` is accepted: not found. |
| `image_url` | none | the start frame |
| `end_image_url` | none | the last frame; needs `image_url` |
| `image_urls` | none | reference pictures, up to 10 |
| `video_url` | none | a clip to edit, with `"task": "video_edit"` beside `model` |
| `negative_prompt`, `seed` | none | in the generic shape (5,000 characters; 0 to 4294967295). Whether Kling 4.0 uses them: not found. |
| not in the shape | | a list of reference videos, keyframes, elements, voices, HDR |
| limits on files; how references are named in the prompt | | not found (R1, R7) |

### 6.3 Prices, US dollars per second

| Quality | Kie | Kie with video input | Revana | Revana with video input |
|---|---|---|---|---|
| 720p | 28.5 credits = 0.1425 | 17 credits = 0.085 | 0.135 | 0.08 |
| 1080p | 42.5 credits = 0.2125 | 25.5 credits = 0.1275 | 0.20 | 0.12 |
| 4K | 99 credits = 0.495 | 59 credits = 0.295 | 0.62 | not found (R4, R7, R11) |
| HDR, added per output second | 1080p +8.5 credits = +0.0425; 4K +14 credits = +0.07 | | not offered | |

Sources: Kie [K26], Revana [R4, R7, R11].

- Kie, with video input: price x (output x 2) when the input videos together are not longer than the output; price
  x (input + output) when they are longer. The page's examples: 10 s output with a 5 s input is billed as 20 s; with
  a 15 s input, 25 s. HDR is charged on output seconds only. A 10 s 1080p video from text and pictures is 425
  credits ($2.125). [K26]
- Kie: high-tier top-ups add 10 % credits, so the real price is about 10 % lower. [K26]
- Revana: sound is included; 3 routes; a 3 s 720p video lists at $0.41. How input seconds are counted: not found.
  [R4, R7]
- Kling 4.0 Flash: Kie 720p 17 credits = $0.085 a second (11.3 credits = $0.0565 with video input), 3 to 20 s,
  720p only [K27, K15, K16]. Revana `kling-4.0-flash` $0.10 a second [R4].

## 7. Picture models

### 7.1 Nano Banana 2.1 (Google)

Kie: `nano-banana-2-1`, one name for text to picture and for edits [K18].

| Field in `input` | Default | Allowed values |
|---|---|---|
| `prompt` | required | up to 20,000 characters |
| `image_input` | empty | up to 10 picture addresses (upload first); jpeg, png, webp; 30 MB |
| `aspect_ratio` | `auto` | `1:1`, `2:3`, `3:2`, `1:4`, `4:1`, `3:4`, `4:3`, `4:5`, `5:4`, `1:8`, `8:1`, `9:16`, `16:9`, `21:9`, `auto` |
| `resolution` | `1K` | `1K`, `2K`, `4K` |
| `output_format` | `jpg` | `png`, `jpg` |
| seed, number of pictures | not offered | one task gives `resultUrls` |

Revana: `nano-banana-2.1` [R4, R9, R2].

| Field | Default | Allowed values |
|---|---|---|
| `prompt` | | text |
| `resolution` | `1K` | `1K`, `2K`, `4K` |
| `aspect_ratio` | not found | `1:1`, `16:9`, `9:16`, `4:3`, `3:4`, `3:2`, `2:3`, `5:4`, `4:5`, `21:9`, `1:4`, `4:1`, `1:8`, `8:1` |
| `num_images` | 1 | up to 4 |
| input pictures | | up to 14. In the generic shape `image_url` is "the picture to edit" and `image_urls` are "reference pictures". Which of the two this model wants for an edit: not found (R9 shows no edit example). |

| Price per picture | 1K | 2K | 4K | Source |
|---|---|---|---|---|
| Kie | 4 credits = $0.02 | 6 credits = $0.03 | 9 credits = $0.045 | K28 |
| Revana | $0.03 | $0.03 | $0.04 | R4, R9 |
| Revana backup routes, up to | $0.03 | $0.04 | $0.06 | R4 |

### 7.2 Seedream 5.5 (ByteDance)

Kie has two names.

| Field in `input` | `seedream/5-5-text-to-image` [K20] | `seedream/5-5-image-to-image` [K21] |
|---|---|---|
| `prompt` | required, 5 to 5,000 characters | required, 5 to 5,000 characters |
| `image_urls` | not a field | required, 1 to 10; JPEG, PNG, WEBP; 10 MB each |
| `aspect_ratio` | **required**: `1:1`, `4:3`, `3:4`, `16:9`, `9:16`, `2:3`, `3:2`, `21:9` | default `auto`; the same list plus `auto` |
| `size` | default `2K`: `1K`, `1.5K`, `2K` | the same |
| `output_format` | default `png`: `png`, `jpeg` | the same |
| `background` | default `auto`: `auto`, `transparent` (png only), `opaque` | the same |
| `nsfw_checker` | default false | default false |
| seed, number of pictures | not offered | not offered |

Revana: `seedream-5.5` [R4, R10]: `resolution` `1K` (default), `1.5K`, `2K`; `aspect_ratio` `1:1`, `4:3`, `3:4`,
`16:9`, `9:16`, `3:2`, `2:3`, `21:9`, `2:1`, `1:2`, `9:21`; up to 10 input pictures; `num_images` up to 4. The field
that carries the pictures for an edit: not found on R10 (see 7.1).

| Price per picture | 1K | 1.5K | 2K | Source |
|---|---|---|---|---|
| Kie | 3.6 credits = $0.018 | 3.6 credits = $0.018 | 6.3 credits = $0.0315 | K29 |
| Revana | $0.02 | $0.02 | $0.055 (its routes list 0.06) | R4, R10, R11 |

Kie also bills **each input picture** of an edit on top [K21]. The rate is not stated. Two published figures point
to 1.44 credits ($0.0072) a picture: K21's example charges 7.74 credits for one 2K picture made from one input (1.44
more than the 2K price), and K24 lists Seedream 5.5 "from 1.44 credits per image". Treat it as unconfirmed.

### 7.3 Other picture models seen (not worked out in full)

| Model | Kie | Revana |
|---|---|---|
| Nano Banana Pro | `nano-banana-pro`: `image_input` up to 8 (jpeg, png, webp, 30 MB), `1K` / `2K` / `4K`; 18 credits = $0.09 at 1K and 2K, 24 credits = $0.12 at 4K [K19, K30] | `nano-banana-pro`: $0.04 at 1K and 2K, $0.08 at 4K; up to 14 input pictures [R4, R11] |
| GPT Image 2.6 | `gpt-image-2-6/sunburst-text-to-image` and `gpt-image-2-6/sunburst-image-to-image` (`input_urls` up to 16). **Priced per token**, not per picture: text in 900 credits ($4.50), picture in 1,440 ($7.20), picture out 5,400 ($27.00) per million tokens [K22, K23, K31] | `gpt-image-2.6-sunburst`, `gpt-image-2.6-flare`: $0.02 at 1K and 2K; up to 16 input pictures [R4] |
| Kling Image 4.0 | `kling-4-0/image` (dashes, unlike the video names): `image_urls` up to 10, `2k` / `4k` / `8k`, `count` 1 to 9 [K17]. Price per picture: not found for the plain form (K24 shows the long-image forms only). | `kling-image-4.0`: $0.08 at 2K, $0.11 at 4K, $0.18 at 8K [R4] |

## 8. Real human faces in input pictures

| Who | What is stated | Source |
|---|---|---|
| ByteDance, the maker of Seedance | Its Seedance 2.5 announcement lists "technical controls to restrict making videos from images or videos that contain real faces". Vetted clients can verify a real person and get permission for that person's likeness in its console. It offers a library of more than 10,000 virtual humans. | O2 |
| ByteDance help pages | A page "Add real-human assets to asset library" exists; its text could not be read. | O4 |
| Kie | Nothing about faces on the Seedance 2.5 page, the Seedance 2.5 price page or the Kling 4.0 pages. Seedance fields accept `asset://{assetId}` in place of an address (all five file fields); how such an asset is made is not found. No failure text for a refused face is documented. | K10, K25, K13, K14, K26, K32 |
| Revana | A refused generation has `error.code: "content_policy"` and `error.reason: "real_person"` (a real or famous person's likeness). It is not retryable and not charged. No other rule and no consent step. | R2, R3 |
| Kling 4.0 | No rule about real faces found at Kie, Revana or in Kling's own guide. | K13, K14, K26, R7, R8, O1 |
| Nano Banana 2.1, Seedream 5.5 | No rule about real faces found. Seedream on Kie has `nsfw_checker` only. | K18, K20, K21, R9, R10 |
| Third-party pages | They report that Seedance 2.0 and 2.5 refuse reference pictures and videos with real human faces whoever uploads them, that realistic AI-made faces are sometimes refused too, and that the refusal reads "The request failed because the input image may contain real person." These were seen only as search summaries. | O5 |

For the app: a real face in a Seedance reference or start frame is likely to be refused on both providers. The
paid face test planned in `docs/plans/2026-11-11-phase0-face-test.md` was never run (`docs/build-status.md`), and
it is still the only way to know for the team's own avatar pictures.

## 9. Where the repository and the documentation differ

### 9.1 Things the code assumes that the documentation says differently, or does not confirm

| # | Where in the code | What the code assumes | What the documentation says | What happens |
|---|---|---|---|---|
| 1 | `crates/server/src/http/generations.rs` (the hold), `crates/server/src/ledger.rs` (`billed_seconds`), `crates/providers/src/revana.rs` (`max_cost_usd`) | The hold is list price x (output seconds + input video seconds), and that figure is sent to Revana as `max_cost_usd`. | Revana counts a reference clip as at least two thirds of the output, and says a Seedance 2.5 first frame can cost more than the list price. A `max_cost_usd` below every route answers 422 `max_cost_exceeded`. [R5, R6, R3] | A frames video, or one with a short reference clip, can be refused. The adapter reads that refusal as "busy", so the video waits, moves to the next key or fails as busy. The adapter already has the free quote (`estimate`); the server does not use it for the hold. |
| 2 | `crates/server/src/http/keys.rs` (`DEFAULT_PRICES`), `crates/server/src/testutil.rs`, `docs/build-status.md` step (b) | Revana, Seedance 2.5, 480p with video input: 0.06 | 0.059 [R4, R5, R11] | The hold is a hair too high. All other Seedance prices in the code still match (section 5.3). |
| 3 | `crates/core/manifests/seedance-2.5.json`, `crates/core/src/types.rs` (`ref_ext`) | A reference video may be `.webm`; a reference sound may be `.m4a`. Only the count and the 30 s total are checked. | Kie: videos mp4, mov, mkv; sound wav, mp3, aac, ogg; each clip 2 to 30 s; videos 480p or 720p and 409,600 to 927,408 pixels; pictures 300 to 6000 px a side. [K10] | Such a file is accepted by the app and then refused by Kie after the upload. |
| 4 | `crates/providers/src/kie.rs` (`kie_code`) | Codes 401, 402, 429, 455 and 422 have a meaning; any other code is a plain refusal. | Kie also lists 408 (no result for over 10 minutes) and 433 (a sub-key is over its limit). [K3, K13] | A create answered 408 or 433 fails the video for good (`crates/server/src/worker.rs` treats a 4xx from Kie as final), where waiting would be right. |
| 5 | `crates/providers/src/kie.rs` (`fetch_outputs`) | The `resultUrls` addresses can be downloaded directly, without the key. | Not stated. Kie documents a separate call that gives a 20-minute download link. [K8, K9] | Unconfirmed until the first real run (the plan's assumption A9). |
| 6 | `crates/providers/src/kie.rs` (`fail_words`), fixture `tests/fixtures/kie/fail_face.json` | A refused face is recognised by words in `failMsg`; the fixture uses code "501" and an invented sentence. | No failure texts are listed; the `failCode` examples are "400" and "500". [K3, K13] | Unconfirmed (assumption A6). The sentence third parties report does contain "real person", which the code would catch. [O5] |
| 7 | `crates/providers/src/revana.rs` (`revana_body`, edit) | An edit sends `video_url` and no `task`. | The model page writes an edit as `"task": "video_edit"` with `input.video_url`; without `task` "each model keeps its own behaviour". [R5, R2] | Works for Seedance by default; Kling 4.0 needs the `task`. |
| 8 | `crates/providers/src/revana.rs` (`revana_error`) | 422 `model_not_available` is an input the provider will never take. | It means the model is not available. [R2] | The video fails as "invalid input" instead of waiting or moving on. |
| 9 | `crates/core/manifests/seedance-2.5.json` (`mention`), `docs/2026-11-11-takes-design.md` section 6 | References are named `@Image1`, `@Video1`, `@Audio1` in the prompt; spoken lines go in `{ }`. | Neither provider's Seedance 2.5 page states how references are named in the prompt, or how speech is written. [K10, R1, R5] | Unconfirmed. |
| 10 | `crates/core/src/manifest.rs` (`row_fields`), `crates/core/src/types.rs` (`Resolution`), design section 6 | Three sizes exist: 480p, 720p, 1080p. | Kie also sells `4k` (lower case) for Seedance 2.5 and Kling 4.0. Revana writes it `4K` (upper case): it sells it for Kling 4.0, and lists it in the Seedance shape without a price. [K10, K13, R2, R4] | A 4K request is refused by the app with "That video size is not available." |

Confirmed by today's documentation (no change needed): Kie's create, poll and credit routes, its five states, the
`resultJson` string, `creditsConsumed`, the upload call and its 24 hours, results kept 14 days, 20 new tasks per 10
seconds, the callback signature that does not cover the body; Revana's routes, statuses, error codes, the
`Idempotency-Key`, the two-step upload and its 14 days, `/content` addresses that need the key, an edit billed for
seconds in and out at the video-input price. Kie's Seedance 2.5 prices are unchanged.

### 9.2 Things fixed to Seedance 2.5 in the code (they stop Kling 4.0 and picture models)

| Where | What is fixed |
|---|---|
| `crates/providers/src/kie.rs` line 28; `crates/providers/src/revana.rs` (`revana_body`) | The model name is a constant (`bytedance/seedance-2-5`, `seedance-2.5`). `Job.model` is ignored. |
| `kie_body` | Always sends `generate_audio`, and Seedance-only names (`reference_image_urls`, `omni_reference_task_type`, `duration: -1`, `adaptive`). Kie's Kling 4.0 shapes allow no extra fields. |
| `Provider::caps()` and `auto_seconds()` in `crates/providers/src/lib.rs` | One answer per provider (`return_last_frame`, `web_search`; 30 s or 5 s). These are Seedance facts, not provider facts. |
| `OutKind` in `crates/providers/src/lib.rs`, `fetch_files` in `crates/providers/src/net.rs`, `kie_poll`, `revana_poll` | A result is a video or a last frame, and a video is saved as `<n>.mp4`. There is no picture result. |
| `price_table` (`crates/server/migrations/0002_prices.sql`, `0004_ledger.sql`), `ledger::billed_seconds` | Every price is per second, with one rule for input video. No price per picture. |
| `admin::set_price`, `http/keys.rs` (`KEY_MODEL`, `DEFAULT_PRICES`), `manifest.rs` (`builtin_models`) | One built-in model; a price must name exactly that model's resolutions. |

## 10. Proposals (text only; no code was changed)

### 10.1 (a) A manifest for Kling 4.0

It uses only the fields `Manifest` has today. It describes Kie's Kling 4.0 (the recommended home, 10.4). Notes on
Revana follow it.

```json
{
  "id": "kling-4.0", "name": "Kling 4.0", "prompt_max_chars": 8000,
  "modes": [
    { "id": "text",   "tab": "create", "inputs": [],                 "required": [] },
    { "id": "refs",   "tab": "create", "inputs": ["image", "video"], "required": [] },
    { "id": "frames", "tab": "create", "inputs": ["start", "end"],   "required": ["start"] }
  ],
  "inputs": [
    { "role": "image", "kind": "image", "max": 10, "mention": "image_", "label": "Image", "plural": "images" },
    { "role": "video", "kind": "video", "max": 5, "min_ms": 2000, "max_ms": 30000, "max_total_ms": 30000, "mention": "video_", "label": "Video", "plural": "videos", "total_label": "Reference videos" },
    { "role": "start", "kind": "image", "max": 1, "label": "Start frame", "plural": "start frame", "hint": "First image of the video" },
    { "role": "end",   "kind": "image", "max": 1, "label": "End frame", "plural": "end frame", "hint": "Optional", "requires": "start" }
  ],
  "params": [
    { "id": "duration", "label": "Duration", "kind": "int", "min": 3, "max": 30, "default": 5, "presets": [5, 8, 10, 15, 20, 30], "unit": "s", "place": "cell", "hint": "3 to 30 seconds." },
    { "id": "aspect_ratio", "label": "Aspect ratio", "kind": "enum", "options": ["auto", "9:16", "16:9", "1:1", "3:4", "4:3", "21:9"], "default": "9:16", "place": "cell",
      "lock": { "modes": ["frames"], "value": "auto", "hint": "Follows the start frame" } },
    { "id": "resolution", "label": "Quality", "kind": "enum", "options": ["720p", "1080p"], "default": "720p", "place": "cell" }
  ]
}
```

Why each choice:

| Choice | Reason |
|---|---|
| `prompt_max_chars` 8000 | Kie's limit [K13, K14] |
| mention words `image_` and `video_` | The prompt then reads `@image_1`, `@video_1`, exactly what Kie expects [K13]. The app's mention code works with any word followed by digits. |
| `image` 10, `video` 5, each 2 to 30 s, 30 s together | K13, K26 |
| `duration` 3 to 30, no "auto", default 5 | K13, K14; Kling has no "model chooses" value |
| ratio locked to `auto` in frames | With a frame the video takes the first frame's shape [K14] |
| only `720p` and `1080p` | `4k` needs a new size in `row_fields` and `Resolution` (9.1 row 10) |
| no `sound` switch | Kling 4.0 always makes sound [K13, K26, R4]. The app then records sound as on. |
| no edit mode | Not documented for Kling 4.0 on Kie (6.1). Revana offers it. |

Left out because `Manifest` cannot say them yet: several keyframes (a new role and a count that depends on the
duration), elements and voices (named groups of files), HDR (allowed only with 1080p or 4k, and priced per second on
top), `keep_original_sound`.

On Revana the same manifest runs with three limits: no reference videos, no `3:4`, `4:3` or `auto` ratio (it lists
`16:9`, `9:16`, `1:1`, `21:9`), and the manager's allowed values of BUILD.md step S1 can hide those.

### 10.2 (b) What each adapter must change

Kie (`crates/providers/src/kie.rs`):

| The app sends | Kie `model` | Fields in `input` |
|---|---|---|
| `seedance-2.5`, any mode | `bytedance/seedance-2-5` | as today |
| `kling-4.0`, text | `kling-4.0/reference-to-video` | `prompt`, `duration`, `resolution`, `aspect_ratio` (leave it out for "auto": Kie then uses 16:9) |
| `kling-4.0`, refs | `kling-4.0/reference-to-video` | the same, plus `image_urls` and `video_urls` in the order of the references; `aspect_ratio` may be `auto` |
| `kling-4.0`, frames | `kling-4.0/keyframe-to-video` | `prompt`, `duration`, `resolution`, `first_frame_url`, `last_frame_url`; no `aspect_ratio` |
| `nano-banana-2.1` | `nano-banana-2-1` | `prompt`, `image_input` (the pictures, if any), `aspect_ratio`, `resolution`, `output_format` |
| `seedream-5.5`, no picture | `seedream/5-5-text-to-image` | `prompt`, `aspect_ratio` (required, never `auto`), `size`, `output_format` |
| `seedream-5.5`, with pictures | `seedream/5-5-image-to-image` | `prompt`, `image_urls` (1 to 10), `aspect_ratio`, `size`, `output_format` |

- Choose the body by `job.model`; stop using the constant model name.
- For Kling and the picture models never send `generate_audio`, `return_last_frame`, `web_search`,
  `omni_reference_task_type`, `duration: -1` or `adaptive`.
- Answer `caps()` and `auto_seconds()` per model. `return_last_frame` and `web_search` belong to Seedance 2.5 only.
- Reference size limits per model. For Kling pictures the API page gives pixel limits only; 10 MB (Kie's own form)
  is the smallest published figure and the safe one until a real run shows more.
- A picture result needs its own kind (for example `OutKind::Image`), saved with the file type the server answers,
  under the picture size limit.
- Read 433 like "no credit" (wait for the key) and 408 like a passing fault.
- Cost stays `creditsConsumed` x the key's dollars per credit.
- The hold for Kling with reference videos must follow Kie's own rule (6.3), not output + input.
- Upload and polling stay as they are.

Revana (`crates/providers/src/revana.rs`):

| The app sends | Revana `model` | Fields in `input` |
|---|---|---|
| `seedance-2.5` | `seedance-2.5` | as today, plus `"task": "video_edit"` beside `model` for an edit |
| `kling-4.0`, text | `kling-4.0` | `prompt`, `resolution`, `duration`, `aspect_ratio`, `audio: true` |
| `kling-4.0`, refs | `kling-4.0` | the same, plus `image_urls` (up to 10). A reference video cannot be sent: refuse it before sending. |
| `kling-4.0`, frames | `kling-4.0` | the same, plus `image_url` and `end_image_url` |
| `nano-banana-2.1`, `seedream-5.5` | the same ids | `prompt`, `resolution` (`1K`, `2K`, ...), `aspect_ratio`, `num_images: 1`, and the pictures in `image_urls` or `image_url` |

- Send `job.model` as `model`. Revana's ids can be the app's own model ids, as `seedance-2.5` already is.
- Never send `video_urls` or `audio_urls` for Kling 4.0: the generic shape has neither, and unknown fields are refused.
- Leave `aspect_ratio` out when it is "auto" for Kling 4.0 (Revana lists no such value; what it then does is not
  found), and never send `3:4` or `4:3`.
- Which field carries the pictures of an edit is not found (7.1). The free quote route answers it at no cost: a
  wrong field is a 422 and nothing is charged.
- Use the free quote for the hold (the adapter's `estimate`), so `max_cost_usd` is never below the real price (9.1
  row 1).
- Picture results: the files are `/content`, `/content/2` and so on, with `output.width` and `output.height`; mark
  them as pictures. Send no `duration` and no `audio` for a picture.
- Read 422 `model_not_available` as "not available now", not as a bad input.
- Write 4K as `4K` here and `4k` at Kie.

Both, outside the adapters: `builtin_models()` (or the `models` table of BUILD.md step S1) must hold the new
manifests; `row_fields` must accept a picture (no duration, sizes `1K`, `2K`, `4K`); `set_price` and the key screen
must stop assuming one model.

### 10.3 (c) Price rows

Video rows fit the table as it is (`provider`, `model`, `usd_per_second`, `video_input`). Figures are today's list
prices from sections 5.3, 6.3 and 7.

| provider | model | usd_per_second | video_input |
|---|---|---|---|
| kie | seedance-2.5 | `{"480p": 0.14, "720p": 0.315}` (no change) | `{"480p": 0.085, "720p": 0.19}` (no change) |
| revana | seedance-2.5 | `{"480p": 0.09, "720p": 0.21}` (no change) | `{"480p": 0.059, "720p": 0.15}` (480p was 0.06) |
| kie | kling-4.0 | `{"720p": 0.1425, "1080p": 0.2125}` | `{"720p": 0.085, "1080p": 0.1275}` |
| revana | kling-4.0 | `{"720p": 0.135, "1080p": 0.20}` | `{"720p": 0.08, "1080p": 0.12}` |

If more sizes are switched on later (the figure in brackets is the price with video input): Seedance 2.5 `1080p`
Kie 0.79 (0.475), Revana 0.52 (0.34); Seedance 2.5 4K Kie 1.255 (0.775); Kling 4.0 4K Kie 0.495 (0.295), Revana 0.62
(video input not found). Kie's HDR add-on (+0.0425 at 1080p, +0.07 at 4K per output second) has no place in the
table.

Picture rows need one new thing: a column that says what the figure is for, for example `unit` with `per_second`
(today's meaning) or `per_image`. The same JSON column can then hold a price per picture by size.

| provider | model | unit | price by size |
|---|---|---|---|
| kie | nano-banana-2.1 | per_image | `{"1K": 0.02, "2K": 0.03, "4K": 0.045}` |
| revana | nano-banana-2.1 | per_image | `{"1K": 0.03, "2K": 0.03, "4K": 0.04}` |
| kie | seedream-5.5 | per_image | `{"1K": 0.018, "1.5K": 0.018, "2K": 0.0315}`, plus each input picture (about 0.0072, unconfirmed, 7.2) |
| revana | seedream-5.5 | per_image | `{"1K": 0.02, "1.5K": 0.02, "2K": 0.055}` |

Kie's real charge still comes from `creditsConsumed` and Revana's from `cost_usd`; these rows only size the hold.

### 10.4 (d) The better single home for Kling 4.0

Kie is the better single home, because it is the only one of the two that documents Kling 4.0's own request (both
model names, every field, the limits, failure examples) and sells the whole model (reference videos, up to 10
keyframes, elements and voices, HDR, and 4K at $0.495 a second against $0.62), while Revana fits it into a generic
input with 10 reference pictures, a first and last frame, one clip to edit and four aspect ratios, and states no
Kling limits. Revana's list price is about 5 % lower at 720p and 1080p ($0.135 and $0.20 against $0.1425 and
$0.2125) and its API is safer to drive (idempotency key, charge in dollars, free quote), so it is the natural second
route for text, frames and picture references.

## 11. Not found (and where it was looked for)

| What | Looked in |
|---|---|
| Kie's rule on real faces, and the text of a face refusal | K10, K13, K14, K25, K26, K32; K1 lists no policy page |
| How a Kie `asset://` id is created | K10, K32, K1 |
| Kie: file formats and largest size for Kling 4.0 inputs through the API | K13, K14 (only K26's web form and O1 give figures) |
| Kie: a way to edit an existing video with Kling 4.0 | K13, K14, K26 |
| Kie: whether `resultUrls` can be downloaded directly, and how long that address works | K3, K8, K9 |
| Kie: callback retries and allowed clock difference | K7 |
| Kie: largest file for a stream upload | K4, K5 |
| Kie: price of a Seedance 2.5 draft; price of one Seedream 5.5 input picture; price of a plain Kling Image 4.0 picture | K12, K25; K21, K29; K17, K24 |
| Kie: limits on first and last frame pictures for Seedance 2.5 | K10 |
| Revana: how many days result files are kept; how long the redirect link works | R1, R2, R3, R11 |
| Revana: numbers for the rate limit and for generations in progress | R1, R2, R3 |
| Revana: Kling 4.0 file limits, prompt limit, default duration, default ratio, whether `audio: false` is accepted, how references are named in the prompt, 4K price with video input, how input seconds are counted | R1, R4, R7, R8, R11 |
| Revana: which field carries the pictures of an edit for Nano Banana 2.1 and Seedream 5.5 | R2, R9, R10 |
| Revana: the extra cost of a Seedance 2.5 first frame | R1, R3, R11 |
| Revana: whether Seedance 2.5 at `4K` can really be ordered | R2 lists it; R4, R5, R6, R11 do not |
| Both: how references are named inside a Seedance 2.5 prompt, and how speech is written | K10, R1, R5 |
| Kling's own rule on real faces | O1 |
| The text of ByteDance's help page on real-person assets | O4 (only the title could be read) |
