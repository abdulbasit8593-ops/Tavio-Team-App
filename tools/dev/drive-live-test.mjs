// The owner's live Drive archive test on this computer: the stand-in makes the videos, the real Google Drive keeps them.
// Run from the repository root after: node tools/dev/stack.mjs up --database takes_live --drive
// Prints no token, password, key, database URL or Drive id. Deletes nothing: the one original moved aside is put back.
import { spawnSync } from 'node:child_process';
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { existsSync, readFileSync, renameSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const root = process.cwd();
const DATABASE = 'takes_live';
const lib = await import(pathToFileURL(path.join(root, 'tools/dev/lib.mjs')).href);
const pgLib = await import(pathToFileURL(path.join(root, 'tools/pg/lib.mjs')).href);
const pgp = pgLib.paths(root);
const sp = lib.stackPaths(root);
const adminUrl = pgLib.readAdminUrl(root);
const env = {
  ...process.env,
  ...lib.serverEnv(root, lib.devDatabaseUrl(adminUrl, DATABASE), readFileSync(sp.masterKey, 'utf8').trim()),
  ...lib.driveEnv(readFileSync(path.join(root, 'dev-data', 'live', '.env'), 'utf8')),
};
const server = path.join(root, 'target', 'debug', 'takes-server.exe');
const base = lib.SERVER.url;
const results = [];
const line = (ok, what) => { results.push(ok); console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function cli(args, extra = {}) {
  return spawnSync(server, args, { cwd: root, env: { ...env, ...extra }, encoding: 'utf8' });
}

function sql(query) {
  const password = readFileSync(pgp.password, 'utf8').trim();
  const r = spawnSync(path.join(pgp.bin, 'psql.exe'), ['-h', '127.0.0.1', '-p', String(pgLib.PG.port), '-U', pgLib.PG.user, '-d', DATABASE, '-X', '-A', '-t', '-F', '|', '-v', 'ON_ERROR_STOP=1', '-c', query], { env: { ...process.env, PGPASSWORD: password }, encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`psql failed: ${(r.stderr || '').trim().split('\n').pop()}`);
  return r.stdout.replace(/\r/g, '').trim();
}

async function call(method, route, token, body) {
  const r = await fetch(base + route, {
    method,
    headers: { ...(token ? { authorization: `Bearer ${token}` } : {}), ...(body ? { 'content-type': 'application/json' } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await r.text();
  let json = null;
  try { json = text ? JSON.parse(text) : null; } catch { json = null; }
  return { status: r.status, json };
}

// 1. Drive is connected and the server answers.
const status = cli(['drive', 'status']);
const statusText = `${status.stdout}${status.stderr}`.trim();
const connected = status.status === 0 && !/not connected/i.test(statusText);
line(connected, `drive status: ${statusText.split('\n')[0]}`);
const health = await call('GET', '/v1/health');
line(health.status === 200, `server health ${health.status}`);
if (!connected || health.status !== 200) process.exit(1);

// 2. A test admin with a generated password (never printed), signed in.
const stamp = new Date().toISOString().replace(/[-:T.Z]/g, '').slice(0, 14);
const email = `drive-test-${stamp}@tavio.local`;
const password = randomBytes(18).toString('base64url');
const made = cli(['admin', 'create', '--email', email, '--name', 'Drive Test'], { TAKES_ADMIN_PASSWORD: password });
line(made.status === 0, `test account made (${email})`);
const signin = await call('POST', '/v1/sessions', null, { email, password, device: 'drive live test' });
const token = signin.json?.token;
line(signin.status === 200 && !!token, `signed in: ${signin.status}`);
if (!token) process.exit(1);

// 3. A project and two short videos from the stand-in.
const project = await call('POST', '/v1/projects', token, { name: `Drive test ${stamp}` });
line(project.status === 201 || project.status === 200, `project made: ${project.status}`);
const projectId = project.json?.id;
const prompts = ['A red apple on a wooden table, slow push in.', 'Waves on a beach at dusk, wide shot.'];
const ids = [];
for (const prompt of prompts) {
  const g = await call('POST', '/v1/generations', token, {
    client_key: randomUUID(), project_id: projectId, created_at: Date.now(), model: 'seedance-2.5', mode: 'text', prompt,
    params: { duration: 5, resolution: '480p', aspect_ratio: '9:16' }, refs: [],
  });
  line(g.status === 201 || g.status === 200, `video sent: ${g.status}${g.json?.error ? ` ${g.json.error.code}: ${g.json.error.message}` : ''}`);
  if (g.json?.id) ids.push(g.json.id);
}

async function waitFor(what, ms, test) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const views = await Promise.all(ids.map((id) => call('GET', `/v1/generations/${id}`, token)));
    const v = views.map((x) => x.json);
    if (test(v)) return { ok: true, v };
    if (v.some((x) => x && x.state === 3)) return { ok: false, v };
    await sleep(2000);
  }
  return { ok: false, v: null };
}

const done = await waitFor('done', 3 * 60_000, (v) => v.every((x) => x && x.state === 2));
line(done.ok, `both videos done${done.ok ? '' : ` (states: ${JSON.stringify(done.v?.map((x) => [x?.state, x?.error_code]))})`}`);
const t0 = Date.now();
const archived = await waitFor('archived', 10 * 60_000, (v) => v.every((x) => x && x.archived === true));
line(archived.ok, `both videos archived to Drive and checked by checksum${archived.ok ? ` (${((Date.now() - t0) / 1000).toFixed(1)} s after done)` : ''}`);

// 4. The server's own records: each job done (state 1; 2 = given up) with its video, prompt, record, references and its
// one index row; no error left. The video is verified first, so the rest of the job can still be running here.
const list = ids.map((id) => `'${id}'`).join(',');
const jobQuery = `SELECT state, attempt, refs_done, indexed_at IS NOT NULL, index_sent_at IS NOT NULL, video_id IS NOT NULL, prompt_id IS NOT NULL, json_id IS NOT NULL, coalesce(last_error, '') FROM archive_jobs WHERE generation_id IN (${list}) ORDER BY created_at`;
let jobs = '';
for (const until = Date.now() + 5 * 60_000; Date.now() < until; await sleep(2000)) {
  jobs = sql(jobQuery);
  const rows = jobs.split('\n');
  if (rows.length === ids.length && rows.every((r) => !r.startsWith('0|'))) break;
}
console.log(`      archive jobs (state|attempts|refs|indexed|index sent|video|prompt|record|last error):\n      ${jobs.split('\n').join('\n      ')}`);
line(jobs.split('\n').length === ids.length && jobs.split('\n').every((r) => r === '1|0|t|t|t|t|t|t|'), 'each archive job done: video, prompt, record, references and one index row, no error');
const folders = sql(`SELECT count(DISTINCT j.folder_id), count(DISTINCT f.parent_id) FROM archive_jobs j JOIN drive_folders f ON f.folder_id = j.folder_id WHERE j.generation_id IN (${list})`);
line(folders === `${ids.length}|1`, `each video in its own folder, both inside one day folder (${folders.replace('|', ' folders, ')} day folder)`);
const sheet = sql(`SELECT index_sheet_id IS NOT NULL, index_ready FROM drive_projects WHERE project_id = '${projectId}'`);
line(sheet === 't|t', `the project's _index sheet exists and is ready (${sheet})`);

// 5. The original comes back from Drive when the server's copy is gone: moved aside, fetched, compared, put back.
const id = ids[0];
const hex = id.replace(/-/g, '');
const original = path.join(sp.media, 'original', hex.slice(0, 2), `${id}.mp4`);
const aside = `${original}.drive-test`;
if (existsSync(original)) {
  const want = createHash('sha256').update(readFileSync(original)).digest('hex');
  renameSync(original, aside);
  try {
    const r = await fetch(`${base}/v1/generations/${id}/original`, { headers: { authorization: `Bearer ${token}` } });
    const body = Buffer.from(await r.arrayBuffer());
    const got = createHash('sha256').update(body).digest('hex');
    line(r.status === 200 && got === want, `original streamed back from Drive: ${r.status}, ${body.length} bytes, ${got === want ? 'byte for byte the same' : 'DIFFERENT'}`);
  } finally {
    renameSync(aside, original);
  }
} else {
  line(false, 'the server has no original file to move aside');
}

// 6. Sign out.
const out = await call('DELETE', '/v1/sessions/current', token);
line(out.status === 204 || out.status === 200, `signed out: ${out.status}`);
const failed = results.filter((x) => !x).length;
console.log(failed === 0 ? 'ALL PASS' : `${failed} FAILED`);
console.log(`In Drive: the folder "${lib.DRIVE_TEST_ROOT}" > "Drive test ${stamp}" holds the two videos, their prompt and record files, and the _index sheet.`);
process.exit(failed === 0 ? 0 : 1);
