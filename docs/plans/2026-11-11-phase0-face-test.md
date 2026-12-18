# Phase 0: Face Test Implementation Plan

**Goal:** Find out, with real requests, whether Revana and Kie accept the team's avatar references on Seedance 2.5 and keep the face, so phase 3 knows which provider adapter to build first.

**Architecture:** One small Node script with no dependencies. Pure functions build the two providers' request bodies and turn a finished job into a verdict; a thin runner uploads each reference, creates one short job per case, polls, downloads the clip and writes a results table. The owner supplies keys and images and judges the clips by eye.

**Tech Stack:** Node 24 built-ins only (`fetch`, `FormData`, `node:test`, `process.loadEnvFile`).

**Spec:** `docs/2026-11-11-takes-design.md`, section 6 ("Faces") and section 12 item 1. Provider facts: `docs/plans/provider-api-facts.md` (written in Task 1 from the providers' own pages).

## Global Constraints

- Keys are read only from `tools/face-test/.env` (`KIE_API_KEY`, `REVANA_API_KEY`). They are never printed, logged, written to results or committed. `.env`, `refs/` and `out/` are git-ignored.
- No paid request is sent without the `--yes` flag. The owner approves the printed estimate first.
- Every job is the cheapest that answers the question: `480p`, 4 seconds, sound off. Revana jobs carry `max_cost_usd: 0.6`.
- Models: Kie `bytedance/seedance-2-5`, Revana `seedance-2.5`.
- Endpoints: Kie `POST https://api.kie.ai/api/v1/jobs/createTask`, `GET https://api.kie.ai/api/v1/jobs/recordInfo?taskId=`, upload `POST https://kieai.redpandaai.co/api/file-stream-upload` (multipart `file`, `uploadPath`, `fileName`). Revana `POST https://api.revana.si/v1/uploads`, `POST https://api.revana.si/v1/generations`, `GET https://api.revana.si/v1/generations/{id}`, `GET https://api.revana.si/v1/generations/{id}/content`. Both use `Authorization: Bearer <key>`.
- A create request is never retried automatically (Kie has no idempotency key, so a retry can charge twice).
- No npm packages. Local git commits only.

## Review Focus

1. Kie answers HTTP 200 for errors. A body `code` other than 200 (for example 402, not enough credits) must be reported as `ERROR`, never as accepted. Test in Task 2 (`classify`) and handled in Task 3.
2. A run that dies while polling must not pay twice. Created task ids are saved at once and `--resume` polls them instead of creating again. Test in Task 2 (`todo`).
3. A reference file the providers would reject (not jpg/jpeg/png/webp, or over 30 MB) is refused locally, by name, before any upload. Test in Task 2 (`checkFile`).
4. Revana's download link redirects to a storage host. The key must not be sent to that host. Handled in Task 3 (manual redirect).
5. A job that never finishes must end as `TIMEOUT` after 20 minutes instead of hanging. Test in Task 2 (`classify(provider, null)`).

---

### Task 1: Pin the provider facts

**Files:**
- Create: `docs/plans/provider-api-facts.md`

**Interfaces:**
- Produces: the exact JSON field names Tasks 2 and 3 read. Where a provider page disagrees with this plan, the page wins and the difference is listed at the top of the file.

- [ ] **Step 1: Read the providers' pages and write the facts down**

Fetch these pages as text: `https://docs.kie.ai/file-upload-api/quickstart.md`, `https://docs.kie.ai/market/common/get-task-detail.md`, `https://docs.kie.ai/market/bytedance/seedance-2-5.md`, `https://revana.si/llms.txt`, `https://revana.si/docs`. Record, each with its source URL:
  - Kie stream upload: the response JSON and which field holds the public file URL.
  - Kie `recordInfo`: where `state`, `resultJson` (a JSON string holding `resultUrls`), `failCode`, `failMsg` and `creditsConsumed` sit in the response.
  - Revana `POST /v1/uploads`: request fields (`content_type`, `bytes`, `filename`) and response fields (`upload_url`, `upload_headers`, `url`).
  - Revana generation object: `id`, `status`, `output.urls`, `cost_usd`, `error.code`, `error.reason`.

- [ ] **Step 2: Check the file**

Every field name used in Tasks 2 and 3 appears in the file with a source URL. If the folder is not a git repository yet, run `git init` in `<PROJECT_DIR>` first.

- [ ] **Step 3: Commit**

```bash
git add docs/plans/provider-api-facts.md
git commit -m "docs: pin Kie and Revana API facts for the face test"
```

### Task 2: Request builders, verdicts and run bookkeeping

**Files:**
- Create: `tools/face-test/lib.mjs`
- Test: `tools/face-test/lib.test.mjs`

**Interfaces:**
- Produces:
  - `casesFor(files: string[]): Case[]` where `Case = { id: string, mode: 'text'|'reference'|'first_frame', file?: string, prompt: string }`
  - `buildKieBody(c: Case, url?: string): object`, `buildRevanaBody(c: Case, url?: string): object`
  - `classify(provider: 'kie'|'revana', final: object|null): { verdict: 'ACCEPTED'|'REFUSED_FACE'|'REFUSED_OTHER'|'ERROR'|'TIMEOUT', reason: string }`
  - `estimateUsd(cases: Case[], providers: string[]): number`
  - `todo(cases: Case[], providers: string[], state: {provider,caseId,taskId}[]): { provider, case, taskId: string|null }[]`
  - `checkFile(name: string, bytes: number): string|null` (null = fine, otherwise the reason)

- [ ] **Step 1: Write the failing tests**

```js
import test from 'node:test';
import assert from 'node:assert/strict';
import { casesFor, buildKieBody, buildRevanaBody, classify, estimateUsd, todo, checkFile } from './lib.mjs';

const U = 'https://files.example/a.png';
const [text, ref, frame] = casesFor(['a.png']);

test('cases: one control, then a reference and a first-frame case per image', () => {
  assert.deepEqual(casesFor(['a.png', 'b.jpg']).map(c => c.id), ['text-control', 'ref-a', 'frame-a', 'ref-b', 'frame-b']);
  assert.equal(ref.prompt, '@Image1 looks into the camera and smiles. Handheld phone video.');
  assert.equal(frame.prompt, 'The person looks into the camera and smiles. Handheld phone video.');
  assert.equal(text.prompt, 'A red ball rolls across a wooden table. Handheld phone video.');
});
test('kie bodies', () => {
  assert.deepEqual(buildKieBody(ref, U), { model: 'bytedance/seedance-2-5', input: { prompt: ref.prompt, reference_image_urls: [U], resolution: '480p', aspect_ratio: '9:16', duration: 4, generate_audio: false } });
  assert.deepEqual(buildKieBody(frame, U).input, { prompt: frame.prompt, first_frame_url: U, resolution: '480p', aspect_ratio: 'adaptive', duration: 4, generate_audio: false });
  assert.deepEqual(buildKieBody(text).input, { prompt: text.prompt, resolution: '480p', aspect_ratio: '9:16', duration: 4, generate_audio: false });
});
test('revana bodies', () => {
  assert.deepEqual(buildRevanaBody(ref, U), { model: 'seedance-2.5', input: { prompt: ref.prompt, image_urls: [U], resolution: '480p', aspect_ratio: '9:16', duration: 4, audio: false }, max_cost_usd: 0.6 });
  assert.deepEqual(buildRevanaBody(frame, U).input, { prompt: frame.prompt, image_url: U, resolution: '480p', aspect_ratio: 'adaptive', duration: 4, audio: false });
});
test('verdicts', () => {
  assert.deepEqual(classify('revana', { status: 'succeeded' }), { verdict: 'ACCEPTED', reason: '' });
  assert.equal(classify('revana', { status: 'failed', error: { code: 'content_policy', reason: 'real_person' } }).verdict, 'REFUSED_FACE');
  assert.equal(classify('revana', { status: 'failed', error: { code: 'content_policy', reason: 'copyright' } }).verdict, 'REFUSED_OTHER');
  assert.equal(classify('revana', { status: 'failed', error: { code: 'model_busy' } }).verdict, 'ERROR');
  assert.equal(classify('kie', { state: 'success' }).verdict, 'ACCEPTED');
  assert.equal(classify('kie', { state: 'fail', failCode: '501', failMsg: 'The input image may contain a real person' }).verdict, 'REFUSED_FACE');
  assert.deepEqual(classify('kie', { state: 'fail', failCode: '501', failMsg: 'internal error' }), { verdict: 'REFUSED_OTHER', reason: '501: internal error' });
  assert.deepEqual(classify('kie', { httpCode: 402, msg: 'Insufficient credits' }), { verdict: 'ERROR', reason: '402: Insufficient credits' });
  assert.equal(classify('kie', null).verdict, 'TIMEOUT');
});
test('estimate at list prices: 4 s at 480p, Kie 0.14/s, Revana 0.09/s', () => {
  assert.equal(estimateUsd([text, ref, frame], ['kie', 'revana']), 2.76);
});
test('resume: a case that already has a task id is polled, not created', () => {
  const state = [{ provider: 'kie', caseId: 'ref-a', taskId: 't1' }];
  assert.deepEqual(todo([text, ref], ['kie', 'revana'], state).map(t => [t.provider, t.case.id, t.taskId]),
    [['kie', 'text-control', null], ['kie', 'ref-a', 't1'], ['revana', 'text-control', null], ['revana', 'ref-a', null]]);
});
test('file checks', () => {
  assert.equal(checkFile('a.png', 1000), null);
  assert.equal(checkFile('a.gif', 1000), 'a.gif: only jpg, jpeg, png and webp are accepted');
  assert.equal(checkFile('a.png', 31 * 1024 * 1024), 'a.png: larger than 30 MB');
});
```

- [ ] **Step 2: Run the tests and see them fail**

Run: `node --test tools/face-test/*.test.mjs`
Expected: FAIL, `Cannot find module ... lib.mjs`

- [ ] **Step 3: Implement the seven functions in `tools/face-test/lib.mjs`**

Kie's face refusals arrive as free text: treat `failMsg` matching `/real.?person|human|face|portrait|likeness|privacy/i` as `REFUSED_FACE`. `estimateUsd` rounds to cents.

- [ ] **Step 4: Run the tests and see them pass**

Run: `node --test tools/face-test/*.test.mjs`
Expected: 7 tests pass.

- [ ] **Step 5: Commit**

```bash
git add tools/face-test/lib.mjs tools/face-test/lib.test.mjs
git commit -m "feat(face-test): request builders, verdicts and resume bookkeeping"
```

### Task 3: The runner

**Files:**
- Create: `tools/face-test/face-test.mjs`, `tools/face-test/README.md`, `tools/face-test/fixtures/dummy.png` (any 1x1 PNG)
- Modify: `.gitignore` (add `tools/face-test/.env`, `tools/face-test/refs/`, `tools/face-test/out/`)

**Interfaces:**
- Consumes: everything Task 2 produces; field names from `docs/plans/provider-api-facts.md`.
- Produces: the command `node tools/face-test/face-test.mjs [--dry-run] [--yes] [--resume] [--provider kie|revana|both] [--refs <dir>]`, and the files `out/state.json`, `out/results.json`, `out/results.md`, `out/<provider>-<caseId>.mp4`.

- [ ] **Step 1: Implement the runner**

Behaviour, in this order:
  1. Load `.env` with `process.loadEnvFile` when it exists. List image files in `--refs` (default `tools/face-test/refs`), run `checkFile` on each, exit 1 with the reason on the first failure.
  2. `--dry-run`: print each request body as JSON with `<uploaded url>` in place of the URL, then `Estimated cost: $<n> at list prices`, and exit 0 without touching the network.
  3. Without `--yes`: print the same list and estimate, then `Add --yes to send these paid requests.` and exit 2.
  4. For each entry of `todo(...)`: upload the image if the case has one (Kie: multipart upload; Revana: `POST /v1/uploads`, then `PUT` the bytes to `upload_url` with `upload_headers`), create the job unless it has a task id, and append `{provider, caseId, taskId}` to `out/state.json` at once. A Kie response whose body `code` is not 200 becomes `{ httpCode: code, msg }` for `classify`. A create that throws is reported as `ERROR` and not retried.
  5. Poll every 5 s for the first minute, then every 15 s. Stop after 20 minutes with `null` (timeout).
  6. On success, download the clip to `out/<provider>-<caseId>.mp4`. For Revana, request `/content` with `redirect: 'manual'` and fetch the `location` header without the Authorization header.
  7. Write `out/results.json` and `out/results.md`: one row per job with provider, case, verdict, reason, seconds taken and cost (Kie: `creditsConsumed` credits and that times 0.005 in USD; Revana: `cost_usd`).

`README.md` tells the owner, in plain words: create `.env` with the two keys, put one to three avatar images in `refs/`, what the run costs, and how to read `out/results.md`.

- [ ] **Step 2: Verify the free paths**

Run: `node tools/face-test/face-test.mjs --dry-run --refs tools/face-test/fixtures`
Expected: six request bodies (three cases on each provider), the line `Estimated cost: $2.76 at list prices`, exit code 0, and no network traffic.

Run: `node tools/face-test/face-test.mjs --refs tools/face-test/fixtures`
Expected: the same list, then `Add --yes to send these paid requests.`, exit code 2.

- [ ] **Step 3: Commit**

```bash
git add tools/face-test/face-test.mjs tools/face-test/README.md tools/face-test/fixtures/dummy.png .gitignore
git commit -m "feat(face-test): runner with dry run, resume and results table"
```

### Task 4: The paid run and the decision (owner present)

**Files:**
- Create: `docs/phase0-face-test-results.md`

**Interfaces:**
- Consumes: the command from Task 3.
- Produces: the decision phase 3 starts from.

- [ ] **Step 1: The owner prepares the inputs**

The owner creates `tools/face-test/.env` with `KIE_API_KEY=...` and `REVANA_API_KEY=...`, and copies one to three avatar images the team really uses into `tools/face-test/refs/`. The worker does not open, print or copy the `.env` file.

- [ ] **Step 2: Show the estimate and get the owner's go-ahead**

Run: `node tools/face-test/face-test.mjs --dry-run`
Expected: `2 + 4 x (number of images)` requests and an estimate of about $2.76 for one image, $4.60 for two, $6.44 for three. Stop here until the owner says to spend it.

- [ ] **Step 3: Run it**

Run: `node tools/face-test/face-test.mjs --yes`
Expected: `out/results.md` with one row per job and a clip for every accepted job. If the run is interrupted, continue with `node tools/face-test/face-test.mjs --yes --resume`.

- [ ] **Step 4: The owner watches the clips**

For each `out/*-ref-*.mp4` and `out/*-frame-*.mp4` the owner answers one question: is this the avatar's face?

- [ ] **Step 5: Write `docs/phase0-face-test-results.md`**

The results table, the owner's answer per clip, and the decision by this rule:
  - A provider passes when its `ref-*` job is `ACCEPTED` and the owner says the face is the avatar's.
  - Revana passes: Revana is the first adapter in phase 3 (it is the cheaper one). Otherwise, Kie passes: Kie is first.
  - Neither passes: phase 3 opens with a research task on suppliers that offer an avatar library (Atlas Cloud's asset library, BytePlus's virtual portrait library), and the owner chooses before an adapter is written. The app design does not change.
  - A `ref-*` job that is accepted but ignores the image means `@Image1` does not pass through that provider. Record it; phase 3 then tests the wording "Image 1".

- [ ] **Step 6: Commit**

```bash
git add docs/phase0-face-test-results.md
git commit -m "docs: face test results and the first-provider decision"
```
