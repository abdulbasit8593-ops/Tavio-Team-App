// Phase 3a walk-through. Run from the repository root, after `npm run tauri build -- --no-bundle` in app/:
//   node tools/walk3a/walk.mjs [--skip-slow]
// Brings up the development stack on a fresh database `takes_walk3a`, makes an admin and two invites with
// takes-server, drives two copies of the release app (debugging ports 9223 and 9224, their own data folders under
// dev-data/walk3a and fresh web view profiles) through the Chrome DevTools Protocol, saves window-only screenshots
// (PrintWindow) to docs/phase3a-screens/, then runs the bench and the test suites and takes the stack down.
// One PASS or FAIL line per step; exit 0 only when all thirteen pass. Only the processes started here are stopped
// (by their own handles, or the PIDs the stack recorded). Every Credential Manager entry the run made is removed.
// Passwords and tokens live in this process only: they are never printed, written or put on a command line.
// --skip-slow skips steps 12 and 13 (bench and tests; for working on the walk only) and still takes the stack down.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { closeSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cdpCall, evalExpr, pageLoaded, waitUntil, clickExpr, clickText, typeExpr } from '../walk/lib.mjs';
import { STEPS, SHOTS, inviteToken, countBy, WORDS, findWords, typeInput, credTarget, cmdkeyTargets } from './lib.mjs';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { SERVER, STANDIN, devDatabaseUrl, serverEnv, stackPaths } from '../dev/lib.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const skipSlow = process.argv.includes('--skip-slow');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const serverExe = join(root, 'target', 'debug', 'takes-server.exe');
const DB = 'takes_walk3a';
const W = join(root, 'dev-data', 'walk3a');
const dataA = join(W, 'a');
const dataB = join(W, 'b');
const dataBig = join(W, 'a-big');
const shots = join(root, 'docs', 'phase3a-screens');
const shotScript = join(root, 'tools', 'walk', 'shot.ps1');
const sp = stackPaths(root);
const pgp = pgPaths(root);
const APP = JSON.parse(readFileSync(join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8')).productName;
const REFUSED_LONG = 'A reference looks like a real person. Use a different picture and try again.';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const secret = () => randomBytes(18).toString('base64url'); // 24 letters, digits, - and _
const tag = randomBytes(4).toString('hex');
const people = {
  admin: { email: `admin-${tag}@walk3a.test`, name: 'Walk Admin', password: secret() },
  a: { email: `editor-a-${tag}@walk3a.test`, name: 'Editor A', password: secret() },
  b: { email: `editor-b-${tag}@walk3a.test`, name: 'Editor B', password: secret() },
};

// ---------- small helpers ----------

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';

function run(file, args, { env, cwd = root, shell = false, input } = {}) {
  const r = spawnSync(file, args, { cwd, shell, input, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, env: env ? { ...process.env, ...env } : process.env });
  if (r.error) fail(`could not run ${file}: ${r.error.message}`);
  return r;
}

async function waitNode(test, ms, every = 200) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await test();
    if (v) return v;
    if (Date.now() > end) return null;
    await sleep(every);
  }
}

// The admin password reaches psql through the environment, never the command line and never the output.
function psql(sql, db = 'postgres') {
  const password = readFileSync(pgp.password, 'utf8').trim();
  const r = run(join(pgp.bin, 'psql.exe'), ['-h', '127.0.0.1', '-p', String(PG.port), '-U', PG.user, '-d', db, '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1', '-c', sql], { env: { PGPASSWORD: password } });
  if (r.status !== 0) fail(`psql failed: ${lastLine(r.stderr)}`);
  return r.stdout.trim();
}

let srvEnv = null; // the environment of takes-server for takes_walk3a
function takesServer(args, extra = {}) {
  const r = run(serverExe, args, { env: { ...srvEnv, ...extra } });
  if (r.status !== 0) fail(`takes-server ${args.slice(0, 2).join(' ')} failed: ${lastLine(r.stderr)}`);
  return r.stdout.trim();
}

async function api(method, path, { token, body } = {}) {
  const res = await fetch(`${SERVER.url}${path}`, {
    method,
    headers: { ...(token ? { authorization: `Bearer ${token}` } : {}), ...(body ? { 'content-type': 'application/json' } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  return { status: res.status, json: text ? JSON.parse(text) : null };
}

async function health() {
  try { return (await fetch(`${SERVER.url}/v1/health`, { signal: AbortSignal.timeout(1500) })).ok; } catch { return false; }
}

function aliveAs(pid, image) {
  if (!pid) return false;
  const r = run('tasklist', ['/FI', `PID eq ${pid}`, '/FO', 'CSV', '/NH']);
  return r.status === 0 && r.stdout.toLowerCase().includes(`"${image.toLowerCase()}"`);
}

function filesUnder(dir) {
  if (!existsSync(dir)) return [];
  const out = [];
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...filesUnder(p));
    else out.push(p);
  }
  return out;
}

/** The account database of a data folder: <data>/accounts/<host>_<user id>/takes.db. */
function accountDb(data) {
  const acc = join(data, 'accounts');
  if (!existsSync(acc)) return null;
  for (const d of readdirSync(acc)) {
    const p = join(acc, d, 'takes.db');
    if (existsSync(p)) return p;
  }
  return null;
}

function query(dbPath, sql, ...params) {
  const d = new DatabaseSync(dbPath, { readOnly: true });
  try { return d.prepare(sql).all(...params); } finally { d.close(); }
}

/** The secret the app stored in Credential Manager under `target`, read into this process only (never printed). */
function readCredential(target) {
  const ps = `$ErrorActionPreference='Stop'
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class WalkCred {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  public struct CREDENTIAL { public uint Flags; public uint Type; public string TargetName; public string Comment; public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten; public uint CredentialBlobSize; public IntPtr CredentialBlob; public uint Persist; public uint AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName; }
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] public static extern bool CredReadW(string target, uint type, uint flags, out IntPtr cred);
  [DllImport("advapi32.dll")] public static extern void CredFree(IntPtr cred);
  public static string Read(string target) {
    IntPtr p; if (!CredReadW(target, 1, 0, out p)) return "";
    try { CREDENTIAL c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL)); byte[] b = new byte[c.CredentialBlobSize]; Marshal.Copy(c.CredentialBlob, b, 0, b.Length); return Convert.ToBase64String(b); } finally { CredFree(p); }
  }
}
"@
[Console]::Out.Write([WalkCred]::Read($env:WALK3A_TARGET))`;
  const r = run('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(ps, 'utf16le').toString('base64')], { env: { WALK3A_TARGET: target } });
  if (r.status !== 0) fail(`reading the Credential Manager entry failed: ${lastLine(r.stderr)}`);
  const blob = Buffer.from(r.stdout.trim(), 'base64');
  if (blob.length === 0) return null;
  const utf16 = blob.length % 2 === 0 && [...blob].every((b, i) => i % 2 === 0 || b === 0);
  return utf16 ? blob.toString('utf16le') : blob.toString('utf8');
}

const cmdkeyList = () => cmdkeyTargets(run('cmdkey', ['/list']).stdout);
const ours = () => cmdkeyList().filter((t) => t.startsWith(`${SERVER.url}|`));

// ---------- the apps ----------

const apps = [];
async function startApp(label, data, port) {
  const profile = join(W, `webview-${label}`);
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(profile, { recursive: true });
  const proc = spawn(exe, ['--server', SERVER.url, '--data', data, '--downloads', join(data, 'downloads')], {
    cwd: root,
    stdio: 'ignore',
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: profile, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  const app = { label, data, port, proc, pid: proc.pid, exitedAt: null, ws: null };
  app.exited = new Promise((r) => proc.on('exit', (code) => { app.exitedAt = Date.now(); r(code); }));
  proc.on('error', () => { app.exitedAt = Date.now(); });
  apps.push(app);
  const end = Date.now() + 60000;
  while (!app.ws && Date.now() < end) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      const page = list.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
      if (page) {
        const sock = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((ok, no) => { sock.onopen = ok; sock.onerror = () => no(new Error('ws')); });
        app.ws = sock;
      }
    } catch { /* not up yet */ }
    if (!app.ws) await sleep(400);
  }
  if (!app.ws) fail(`app ${label}: the page never appeared on port ${port}`);
  app.ev = async (expression) => {
    const m = evalExpr(expression);
    const r = await cdpCall(app.ws, m.method, m.params);
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  app.wait = async (test, ms = 10000) => app.ev(waitUntil(test, ms));
  app.act = async (expr, what) => { if ((await app.ev(expr)) === false) fail(`app ${label}: nothing to act on (${what})`); };
  app.text = () => app.ev(`document.body.innerText`);
  app.tiles = async () => JSON.parse(await app.ev(`JSON.stringify([...document.querySelectorAll('.tile')].map((t) => ({ id: Number(t.dataset.id), run: t.classList.contains('run'), fail: t.classList.contains('fail'), sel: t.classList.contains('sel'), pct: t.querySelector('.pct') !== null, title: t.title, text: t.innerText })))`));
  app.invoke = (cmd, args = {}) => app.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then((v) => JSON.stringify(v), (e) => 'ERR ' + String(e))`);
  app.shot = async (file) => {
    const out = join(shots, file);
    const r = run('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', shotScript, '-ProcessId', String(app.pid), '-Out', out]);
    if (r.status === 0) return `${file} (PrintWindow)`;
    const png = await cdpCall(app.ws, 'Page.captureScreenshot', { format: 'png' });
    writeFileSync(out, Buffer.from(png.data, 'base64'));
    return `${file} (page capture; PrintWindow said: ${lastLine(r.stdout + r.stderr)})`;
  };
  if (!(await pageLoaded(app.ev))) fail(`app ${label}: the page never loaded`);
  await app.wait(`document.querySelector('.auth-panel, .p-head, #prompt') !== null`, 30000);
  return app;
}

/** Closes the app's window like the user's close button; resolves with the seconds it took the process to end, or null. */
async function closeApp(app, within = 8000) {
  if (app.exitedAt) return 0;
  try { app.ws?.close(); } catch { /* ignore */ }
  const t0 = Date.now();
  run('powershell.exe', ['-NoProfile', '-Command', `$p = Get-Process -Id ${app.pid} -ErrorAction SilentlyContinue; if ($p) { [void]$p.CloseMainWindow() }`]);
  const r = await Promise.race([app.exited.then(() => 'exit'), sleep(within).then(() => 'timeout')]);
  return r === 'timeout' ? null : (app.exitedAt - t0) / 1000;
}

async function stopApp(app) {
  if (app.exitedAt) return;
  if ((await closeApp(app, 5000)) === null && !app.exitedAt) {
    app.proc.kill(); // only the process started here
    await Promise.race([app.exited, sleep(5000)]);
  }
}

async function signIn(app, person) {
  await app.act(typeInput('#authEmail', person.email), 'email');
  await app.act(typeInput('#authPassword', person.password), 'password');
  await app.act(clickExpr('.auth-panel button[type=submit]'), 'Sign in');
}

async function joinTeam(app, link, person) {
  await app.act(clickExpr('.auth-switch'), 'Join with an invite link');
  if (!(await app.wait(`document.querySelector('#authLink') !== null`, 5000))) fail('the join form did not open');
  await app.act(typeInput('#authLink', link), 'invite link');
  await app.act(typeInput('#authName', person.name), 'name');
  await app.act(typeInput('#authNewPassword', person.password), 'password');
  await app.act(clickExpr('.auth-panel button[type=submit]'), 'Join');
}

const settingsOf = (data) => JSON.parse(readFileSync(join(data, 'settings.json'), 'utf8'));
const isDone = (t) => t && !t.run && !t.fail;

/** The selected video in the preview is loaded (readyState >= 2) and plays (currentTime rises). */
async function playing(app) {
  const r = JSON.parse(await app.ev(`(async () => { const end = Date.now() + 20000; let v = null; while (Date.now() < end) { v = document.querySelector('.stage video'); if (v && v.readyState >= 2) break; await new Promise((r) => setTimeout(r, 100)); } if (!v) return JSON.stringify({ none: true }); const t0 = v.currentTime; await new Promise((r) => setTimeout(r, 1500)); return JSON.stringify({ rs: v.readyState, t0, t1: v.currentTime }); })()`));
  if (r.none) fail('no video element in the preview');
  if (!(r.rs >= 2 && r.t1 > r.t0)) fail(`the preview video did not play (readyState ${r.rs}, currentTime ${r.t0} -> ${r.t1})`);
  return `readyState ${r.rs}, currentTime ${r.t0.toFixed(2)} -> ${r.t1.toFixed(2)} s`;
}

async function generate(app, prompt) {
  const before = new Set((await app.tiles()).map((t) => t.id));
  await app.act(typeExpr('#prompt', prompt), 'prompt');
  const t0 = Date.now();
  await app.act(clickExpr('#genBtn'), 'Generate');
  const tile = await waitNode(async () => (await app.tiles()).find((t) => !before.has(t.id)), 5000, 50);
  if (!tile) fail(`no new tile after Generate (prompt "${prompt}")`);
  return { tile, t0, ms: Date.now() - t0 };
}

const tileById = async (app, id) => (await app.tiles()).find((t) => t.id === id);

function startServer() {
  const fd = openSync(sp.serverLog, 'a');
  const child = spawn(serverExe, ['serve'], { cwd: root, env: { ...process.env, ...srvEnv }, detached: true, windowsHide: true, stdio: ['ignore', fd, fd] });
  child.unref();
  closeSync(fd);
  const pids = JSON.parse(readFileSync(sp.pids, 'utf8'));
  writeFileSync(sp.pids, JSON.stringify({ ...pids, server: child.pid })); // so `stack.mjs down` stops it
  return child.pid;
}

function stopServer() {
  const pids = JSON.parse(readFileSync(sp.pids, 'utf8'));
  if (!aliveAs(pids.server, 'takes-server.exe')) fail('the recorded server process is not running');
  run('taskkill', ['/PID', String(pids.server), '/F']);
}

// ---------- the run ----------

const results = new Map();
const facts = {}; // what later steps need: ids, links, times
function report(id, ok, note) {
  results.set(id, ok);
  const s = STEPS.find((x) => x.id === id);
  console.log(`${ok ? 'PASS' : 'FAIL'} ${id} ${s.name}${note ? ` - ${note}` : ''}`);
}

async function step(id, fn, { needs = [] } = {}) {
  const missing = needs.filter((n) => results.get(n) !== true);
  if (missing.length) return report(id, false, `not run: step ${missing.join(', ')} did not pass`);
  try {
    report(id, true, await fn());
  } catch (e) {
    let seen = '';
    for (const app of apps.filter((a) => !a.exitedAt && a.ws)) {
      try { seen += ` | app ${app.label} shows: ${(await app.text()).replace(/\s+/g, ' ').slice(0, 200)}`; } catch { /* page gone */ }
    }
    report(id, false, `${e instanceof Fail ? e.message : `unexpected: ${e.stack ?? e.message}`}${seen}`);
  }
}

if (!existsSync(exe)) { console.error(`FAIL no app at ${exe} (build it with: npm run tauri build -- --no-bundle, in app/)`); process.exit(1); }
for (const d of [W]) rmSync(d, { recursive: true, force: true });
mkdirSync(W, { recursive: true });
mkdirSync(shots, { recursive: true });

// 1
await step(1, async () => {
  const pids = (() => { try { return JSON.parse(readFileSync(sp.pids, 'utf8')); } catch { return null; } })();
  if (pids && (aliveAs(pids.server, 'takes-server.exe') || aliveAs(pids.standin, 'takes-standin.exe'))) {
    fail('the development stack is already running; stop it first with: node tools/dev/stack.mjs down');
  }
  const pg = run('node', [join(root, 'tools', 'pg', 'pg.mjs'), 'up']);
  if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr)}`);
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
  psql(`CREATE DATABASE ${DB}`);
  const up = run('node', [join(root, 'tools', 'dev', 'stack.mjs'), 'up', '--job-ms', '4000', '--database', DB]);
  if (up.status !== 0) fail(`stack up failed: ${lastLine(up.stderr)}`);
  const routed = up.stdout.includes(`routed ${STANDIN.model}`);
  if (!routed) fail('stack up did not add the stand-in account and route');
  srvEnv = serverEnv(root, devDatabaseUrl(readAdminUrl(root), DB), readFileSync(sp.masterKey, 'utf8').trim());
  takesServer(['admin', 'create', '--email', people.admin.email, '--name', people.admin.name], { TAKES_ADMIN_PASSWORD: people.admin.password });
  facts.linkA = takesServer(['invite', '--email', people.a.email, '--role', 'editor']);
  facts.linkB = takesServer(['invite', '--email', people.b.email, '--role', 'editor']);
  for (const l of [facts.linkA, facts.linkB]) if (!/^http:\/\/127\.0\.0\.1:8787\/invite\/[A-Za-z0-9_-]{20,}$/.test(l)) fail('an invite link has an unexpected shape');
  if (inviteToken(facts.linkA) === inviteToken(facts.linkB)) fail('the two invites have the same token');
  const s = await api('POST', '/v1/sessions', { body: { email: people.admin.email, password: people.admin.password, device: 'walk3a' } });
  if (s.status !== 200 || s.json?.user?.role !== 'admin') fail(`the admin could not sign in (HTTP ${s.status})`);
  facts.adminToken = s.json.token;
  const models = await api('GET', '/v1/models', { token: facts.adminToken });
  if (models.status !== 200 || !models.json.some((m) => (m.manifest?.id ?? m.id) === STANDIN.model)) fail(`${STANDIN.model} is not offered by the server`);
  return `database ${DB} dropped and made; stack up (job 4000 ms); stand-in account, price and route for ${STANDIN.model} added by takes-server provider add / price set / route set (via stack up), the server offers it; admin made (takes-server admin create) and signed in; 2 invite links (takes-server invite)`;
});

// 2
await step(2, async () => {
  facts.A = await startApp('a', dataA, 9223);
  if (!(await facts.A.wait(`document.querySelector('.auth-panel h1')?.textContent === 'Sign in' && document.querySelector('#authServer')?.value === ${JSON.stringify(SERVER.url)}`, 20000))) fail('the sign-in screen with the server address did not show');
  return `sign-in screen, server address filled in; ${await facts.A.shot(SHOTS[0])}`;
}, { needs: [1] });

// 3
await step(3, async () => {
  const A = facts.A;
  await joinTeam(A, facts.linkA, people.a);
  if (!(await A.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(people.a.name)}) && document.querySelector('.p-grid .empty')?.textContent.includes('No projects yet.') && document.querySelectorAll('.pcard').length === 0`, 20000))) fail('the projects page with the name and no project did not show');
  const settings = settingsOf(dataA);
  const keys = Object.keys(settings).sort();
  if (keys.join(',') !== 'server,user') fail(`settings.json has the keys ${keys.join(', ')}`);
  facts.idA = settings.user.id;
  const target = credTarget(SERVER.url, facts.idA, APP);
  if (!cmdkeyList().includes(target)) fail('cmdkey /list has no entry for the app');
  const token = readCredential(target);
  if (!token || token.length < 20) fail('the Credential Manager entry holds no token');
  // C23: the token value is in no file of settings.json and accounts/** (as UTF-8 or UTF-16); also no "token" key.
  const scanned = [join(dataA, 'settings.json'), ...filesUnder(join(dataA, 'accounts'))];
  const needles = [Buffer.from(token, 'utf8'), Buffer.from(token, 'utf16le')];
  const quoted = Buffer.from('"token"', 'utf8');
  const holding = scanned.filter((f) => { const b = readFileSync(f); return needles.some((n) => b.includes(n)); });
  if (holding.length) fail(`the token value is in ${holding.length} file(s)`);
  const quotedIn = scanned.filter((f) => readFileSync(f).includes(quoted));
  if (quotedIn.length) fail(`the text "token" is in ${quotedIn.map((f) => f.slice(W.length + 1)).join(', ')}`);
  const plainWord = scanned.filter((f) => readFileSync(f).toString('latin1').toLowerCase().includes('token')).map((f) => f.slice(W.length + 1));
  const allData = filesUnder(dataA).length;
  return `projects page shows "${people.a.name}" and "No projects yet."; cmdkey /list has the app's entry (${APP}, account <server>|<user id>); settings.json keys: server, user; the ${token.length}-char token (read from Credential Manager into memory) is in none of the ${scanned.length} files of settings.json and accounts/** (UTF-8 and UTF-16), and the text "token" with quotes is in none (the bare word appears only in ${plainWord.join(', ') || 'no file'}: the FTS5 tokenize= option); ${allData} files under the data folder in all`;
}, { needs: [2] });

// 4
await step(4, async () => {
  const A = facts.A;
  await A.act(clickExpr('#pNew'), 'New project');
  if (!(await A.wait(`document.querySelector('input[aria-label="Project name"]') !== null`, 5000))) fail('the New project form did not open');
  await A.act(typeInput('input[aria-label="Project name"]', 'Walk 3a'), 'project name');
  await A.act(clickText('.np-foot button', 'Create project'), 'Create project');
  if (!(await A.wait(`document.querySelector('#prompt') !== null && document.querySelector('#projSwitch')?.textContent.includes('Walk 3a')`, 15000))) fail('the project page of "Walk 3a" did not open');
  const g = await generate(A, 'A woman holds a jar of cream at a plain table');
  facts.id1 = g.tile.id;
  if (!(g.tile.run && g.tile.text.includes('Queued'))) fail(`the new tile is not queued: ${JSON.stringify(g.tile)}`);
  const queuedMs = g.ms;
  const running = await waitNode(async () => { const t = await tileById(A, facts.id1); return t && t.run && t.pct ? t : null; }, 30000, 100);
  if (!running) fail('the tile never showed running with a percentage');
  const pct = running.text.match(/\d+%/)?.[0];
  const shot2 = await A.shot(SHOTS[1]);
  const done = await waitNode(async () => isDone(await tileById(A, facts.id1)), 60000 - (Date.now() - g.t0), 100);
  const doneS = ((Date.now() - g.t0) / 1000).toFixed(1);
  if (!done) fail('the video was not done within 60 s');
  const t = await tileById(A, facts.id1);
  if (!t.sel) fail('the finished video is not selected');
  const play = await playing(A);
  await sleep(300);
  const shot3 = await A.shot(SHOTS[2]);
  return `queued tile ${queuedMs} ms after the press; running at ${pct}; done ${doneS} s after the press; selected; ${play}; ${shot2}, ${shot3}`;
}, { needs: [3] });

// 5
await step(5, async () => {
  const A = facts.A;
  const g = await generate(A, 'A person on a street #fail');
  facts.idFail = g.tile.id;
  const failed = await waitNode(async () => { const t = await tileById(A, facts.idFail); return t && t.fail ? t : null; }, 30000, 100);
  if (!failed) fail('the #fail request did not fail within 30 s');
  if (failed.title !== REFUSED_LONG) fail(`the failed tile's title is "${failed.title}"`);
  const s = ((Date.now() - g.t0) / 1000).toFixed(1);
  await sleep(300);
  return `tile ${facts.idFail} failed after ${s} s, short text "${failed.text.trim()}", title "${failed.title}"; ${await A.shot(SHOTS[3])}`;
}, { needs: [4] });

// 6
await step(6, async () => {
  const A = facts.A;
  await A.act(clickExpr(`.tile[data-id="${facts.id1}"]`), 'the finished tile');
  if (!(await A.wait(`document.querySelector('.tile.sel')?.dataset.id === ${JSON.stringify(String(facts.id1))} && document.querySelector('#dlBtn') !== null`, 10000))) fail('the Download button did not show for the finished video');
  await A.act(clickExpr('#dlBtn'), 'Download');
  if (!(await A.wait(`document.querySelector('#dlBtn.done') !== null`, 30000))) fail('Download did not finish within 30 s');
  const downloads = join(dataA, 'downloads');
  const mp4 = await waitNode(() => { const f = filesUnder(downloads).filter((p) => p.toLowerCase().endsWith('.mp4')); return f.length >= 1 ? f : null; }, 15000);
  const all = filesUnder(downloads);
  if (!mp4 || mp4.length !== 1 || all.length !== 1) fail(`${mp4?.length ?? 0} .mp4 file(s) and ${all.length} file(s) under the downloads folder`);
  const dbPath = accountDb(dataA);
  const [row] = query(dbPath, 'SELECT server_id FROM generations WHERE id = ?', facts.id1);
  const hex = row.server_id.replaceAll('-', '');
  const original = join(sp.media, 'original', hex.slice(0, 2), `${row.server_id}.mp4`);
  if (!existsSync(original)) fail('the server has no original for that video');
  const a = readFileSync(mp4[0]);
  const b = readFileSync(original);
  if (!a.equals(b)) fail(`the download (${a.length} bytes) differs from the server original (${b.length} bytes)`);
  return `${mp4[0].slice(W.length + 1)} (${a.length} bytes) is byte for byte dev-data/server/media/original/${hex.slice(0, 2)}/<server id>.mp4`;
}, { needs: [4] });

// 7
await step(7, async () => {
  const A = facts.A;
  stopServer();
  const stoppedAt = Date.now();
  await waitNode(async () => !(await health()), 5000);
  const g = await generate(A, 'A glass of water on a desk');
  facts.idOffline = g.tile.id;
  if (!(g.tile.run && g.tile.text.includes('Queued'))) fail(`the new tile is not queued: ${JSON.stringify(g.tile)}`);
  const off = await waitNode(async () => A.ev(`document.querySelector('.running.offline')?.textContent === 'Offline'`), 35000, 100);
  if (!off) fail('Offline did not show within 35 s');
  const offS = ((Date.now() - stoppedAt) / 1000).toFixed(1);
  const titleOk = await A.ev(`document.querySelector('.running.offline').title === 'No connection to the server. Your requests are kept and sent when it is back.'`);
  if (!titleOk) fail('the Offline label has another title');
  const stillQueued = await tileById(A, facts.idOffline);
  if (!(stillQueued.run && stillQueued.text.includes('Queued'))) fail('the offline tile is no longer queued while the server is down');
  await sleep(300);
  const shot = await A.shot(SHOTS[4]);
  const t1 = Date.now();
  startServer();
  if (!(await waitNode(health, 30000, 300))) fail('the server did not answer after the restart');
  const done = await waitNode(async () => isDone(await tileById(A, facts.idOffline)), 60000, 200);
  if (!done) fail('the offline request did not run to done within 60 s of the restart');
  const doneS = ((Date.now() - t1) / 1000).toFixed(1);
  const gone = await A.wait(`document.querySelector('.running.offline') === null`, 10000);
  if (!gone) fail('Offline stayed after the server came back');
  return `server stopped (its recorded PID); the request stayed queued; Offline (with its title) ${offS} s after the stop; ${shot}; server started again: done ${doneS} s later, Offline gone`;
}, { needs: [4] });

// 8
await step(8, async () => {
  const A = facts.A;
  const g = await generate(A, 'A cup of tea on a wooden table');
  facts.id8 = g.tile.id;
  const running = await waitNode(async () => { const t = await tileById(A, facts.id8); return t && t.run && t.pct ? t : null; }, 30000, 50);
  if (!running) fail('the request never showed running');
  const dbPath = accountDb(dataA);
  const [row] = query(dbPath, 'SELECT server_id, state FROM generations WHERE id = ?', facts.id8);
  if (!row.server_id) fail('the running request has no server id');
  const took = await closeApp(A, 8000);
  if (took === null) fail('app A did not end within 8 s of closing its window');
  if (took > 3) fail(`app A took ${took.toFixed(1)} s to end (limit 3 s)`);
  await sleep(300);
  const integrity = query(dbPath, 'PRAGMA integrity_check')[0].integrity_check;
  if (integrity !== 'ok') fail(`integrity_check says ${integrity}`);
  const serverDone = await waitNode(() => psql(`SELECT state FROM generations WHERE id = '${row.server_id}'`, DB) === '2', 60000, 500);
  if (!serverDone) fail('the server did not finish the video within 60 s');
  const A2 = await startApp('a2', dataA, 9223);
  facts.A = A2;
  if (await A2.ev(`document.querySelector('.auth-panel') !== null`)) fail('app A asked for a sign-in again');
  if (await A2.ev(`document.querySelector('#prompt') === null`)) {
    await A2.act(clickExpr('button[aria-label="Open Walk 3a"]'), 'Open Walk 3a');
  }
  if (!(await A2.wait(`document.querySelector('#prompt') !== null`, 15000))) fail('the project did not open');
  const done = await waitNode(async () => isDone(await tileById(A2, facts.id8)), 30000, 200);
  if (!done) fail('the video was not shown done after the restart');
  await A2.act(clickExpr(`.tile[data-id="${facts.id8}"]`), 'the finished tile');
  const play = await playing(A2);
  return `closed while running (state ${row.state} locally, sent): the process ended in ${took.toFixed(1)} s, integrity_check ok; the server finished it with no app open; app A started again with a fresh web view profile: no sign-in screen (Credential Manager), the video is done and plays (${play})`;
}, { needs: [4] });

// 9
await step(9, async () => {
  const B = await startApp('b', dataB, 9224);
  facts.B = B;
  await joinTeam(B, facts.linkB, people.b);
  if (!(await B.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(people.b.name)}) && document.querySelector('.p-grid .empty')?.textContent.includes('No projects yet.') && document.querySelectorAll('.pcard').length === 0`, 20000))) fail('B did not see the projects page with the name and no project');
  facts.idB = settingsOf(dataB).user.id;
  const dbA = accountDb(dataA);
  const [proj] = query(dbA, `SELECT server_id FROM projects WHERE name = 'Walk 3a'`);
  takesServer(['project', 'add-member', '--project', proj.server_id, '--email', people.b.email]);
  const t0 = Date.now();
  if (!(await B.wait(`[...document.querySelectorAll('.pcard')].some((c) => c.textContent.includes('Walk 3a') && c.textContent.includes('No videos yet'))`, 45000))) fail('the project did not appear for B with 0 videos within 45 s');
  const appearS = ((Date.now() - t0) / 1000).toFixed(1);
  await sleep(300);
  const shot = await B.shot(SHOTS[5]);
  const aBefore = (await facts.A.tiles()).map((t) => t.id).sort((x, y) => x - y);
  await B.act(clickExpr('button[aria-label="Open Walk 3a"]'), 'Open Walk 3a');
  if (!(await B.wait(`document.querySelector('#prompt') !== null`, 15000))) fail('B could not open the project');
  if ((await B.tiles()).length !== 0) fail('B sees tiles before making any');
  const g = await generate(B, 'A red bicycle against a white wall');
  const done = await waitNode(async () => isDone(await tileById(B, g.tile.id)), 60000, 200);
  if (!done) fail("B's video was not done within 60 s");
  const bTiles = await B.tiles();
  if (bTiles.length !== 1) fail(`B's wall has ${bTiles.length} tiles`);
  await sleep(4000); // a sync round on A
  const aAfter = (await facts.A.tiles()).map((t) => t.id).sort((x, y) => x - y);
  const aRows = query(dbA, `SELECT g.id, g.server_id FROM generations g JOIN projects p ON p.id = g.project_id WHERE p.name = 'Walk 3a' ORDER BY g.id`);
  const [bRow] = query(accountDb(dataB), 'SELECT server_id FROM generations WHERE id = ?', g.tile.id);
  if (JSON.stringify(aAfter) !== JSON.stringify(aBefore)) fail(`A's wall changed: ${aBefore} -> ${aAfter}`);
  if (JSON.stringify(aAfter) !== JSON.stringify(aRows.map((r) => r.id))) fail("A's wall is not exactly A's own rows");
  if (aRows.some((r) => r.server_id === bRow.server_id)) fail("B's video reached A's database");
  const ov = await api('GET', '/v1/admin/overview', { token: facts.adminToken });
  if (ov.status !== 200) fail(`overview answered HTTP ${ov.status}`);
  const ua = ov.json.users.find((u) => u.email === people.a.email);
  const ub = ov.json.users.find((u) => u.email === people.b.email);
  if (!ua || !ub) fail('the overview does not list both editors');
  if (!(ua.done === 3 && ua.failed === 1 && ua.queued === 0 && ua.active === 0)) fail(`A in the overview: ${JSON.stringify(ua)}`);
  if (!(ub.done === 1 && ub.failed === 0 && ub.queued === 0 && ub.active === 0)) fail(`B in the overview: ${JSON.stringify(ub)}`);
  const editorOv = await api('GET', '/v1/admin/overview', { token: null });
  return `B joined: no project; takes-server project add-member: "Walk 3a" appeared for B with 0 videos after ${appearS} s; ${shot}; B made 1 video: B's wall 1 tile; A's wall still exactly A's ${aAfter.length} (ids ${aAfter.join(', ')}); overview (admin token): A done ${ua.done} failed ${ua.failed}, B done ${ub.done} failed ${ub.failed}; without a token HTTP ${editorOv.status}`;
}, { needs: [4] });

// 10
await step(10, async () => {
  const notes = [];
  const bad = [];
  const look = (where, text) => {
    for (const h of findWords(text, WORDS)) {
      if (h.boundary) bad.push(`${where}: "${h.word}" in ${JSON.stringify(h.context)}`);
      else notes.push(`${where}: "${h.word}" only inside ${JSON.stringify(h.context)} (not the word)`);
    }
  };
  for (const app of [facts.A, facts.B]) look(`window ${app.label}`, await app.text());
  let cells = 0;
  let tables = 0;
  for (const [label, data] of [['A', dataA], ['B', dataB]]) {
    const d = new DatabaseSync(accountDb(data), { readOnly: true });
    try {
      const names = d.prepare(`SELECT name FROM sqlite_master WHERE type = 'table'`).all().map((r) => r.name);
      for (const t of ['sqlite_master', ...names]) {
        tables++;
        let rows;
        try { rows = d.prepare(`SELECT rowid AS __rowid, * FROM "${t.replaceAll('"', '""')}"`).all(); } catch { rows = d.prepare(`SELECT * FROM "${t.replaceAll('"', '""')}"`).all(); }
        for (const r of rows) {
          for (const [col, v] of Object.entries(r)) {
            if (col === '__rowid' || typeof v !== 'string') continue;
            cells++;
            look(`db ${label} ${t}.${col} rowid ${r.__rowid ?? '?'}`, v);
          }
        }
      }
    } finally { d.close(); }
  }
  if (bad.length) fail(`${bad.length} hit(s): ${bad.slice(0, 5).join('; ')}`);
  return `none of ${WORDS.join(' ')} in the text of both windows or in ${cells} text cells of ${tables} tables (sqlite_master included) of both local databases${notes.length ? `; substring-only matches, decided by a word-boundary check: ${notes.join('; ')}` : '; no substring-only match either'}`;
}, { needs: [9] });

// 11
await step(11, async () => {
  const seeded = takesServer(['dev', 'seed-history', '--email', people.a.email, '--project', 'Big', '--items', '50000']);
  // The earlier copies sign out (their Credential Manager entries go) and close.
  for (const app of [facts.A, facts.B]) {
    const r = await app.invoke('sign_out');
    if (r.startsWith('ERR')) fail(`sign out on app ${app.label}: ${r}`);
    await stopApp(app);
  }
  const left = ours();
  if (left.length) fail(`${left.length} Credential Manager entr(y/ies) left after both signed out`);
  const C = await startApp('big', dataBig, 9223);
  facts.C = C;
  if (!(await C.wait(`document.querySelector('#authEmail') !== null`, 20000))) fail('the sign-in screen did not show on the fresh data folder');
  const t0 = Date.now();
  await signIn(C, people.a);
  const rowsTask = (async () => {
    const ok = await waitNode(() => {
      const p = accountDb(dataBig);
      if (!p) return false;
      try { return query(p, `SELECT count(*) AS n FROM generations g JOIN projects p ON p.id = g.project_id WHERE p.name = 'Big'`)[0].n >= 50000; } catch { return false; }
    }, 180000, 250);
    return ok ? (Date.now() - t0) / 1000 : null;
  })();
  const posterTask = (async () => {
    if (!(await C.wait(`document.querySelector('button[aria-label="Open Big"]') !== null`, 60000))) return null;
    await C.act(clickExpr('button[aria-label="Open Big"]'), 'Open Big');
    const ok = await C.wait(`[...document.querySelectorAll('.tile img')].some((i) => i.complete && i.naturalWidth > 0)`, 120000);
    return ok ? (Date.now() - t0) / 1000 : null;
  })();
  const [rowsS, posterS] = await Promise.all([rowsTask, posterTask]);
  facts.S1 = { rowsS, posterS };
  const states = countBy(query(accountDb(dataBig), `SELECT state FROM generations`), 'state');
  const total = Object.values(states).reduce((a, b) => a + b, 0);
  const note = `"${seeded}"; S1: 50,000 rows of Big in the local database ${rowsS === null ? 'NOT within 180 s' : `${rowsS.toFixed(1)} s`} after pressing Sign in (limit 120 s); first poster on screen in Big ${posterS === null ? 'never' : `${posterS.toFixed(1)} s`} after it; ${total} rows in all, by state ${JSON.stringify(states)}`;
  if (rowsS === null || rowsS > 120) fail(note);
  if (posterS === null) {
    const dbp = accountDb(dataBig);
    const [pc] = query(dbp, `SELECT sum(g.poster_hash IS NOT NULL) AS lit, sum(g.remote_poster IS NOT NULL) AS wanted, count(*) AS n FROM generations g JOIN projects p ON p.id = g.project_id WHERE p.name = 'Big'`);
    const posters = filesUnder(join(dirname(dbp), 'media', 'poster')).length;
    const dom = await C.ev(`JSON.stringify({ tiles: document.querySelectorAll('.tile').length, imgs: [...document.querySelectorAll('.tile img')].slice(0, 2).map((i) => ({ src: i.src.slice(0, 80), complete: i.complete, w: i.naturalWidth })), first: document.querySelector('.tile')?.outerHTML.slice(0, 300) })`);
    fail(`${note}; Big rows with a poster ${pc.lit}, still wanting one ${pc.wanted}, of ${pc.n}; ${posters} poster file(s) in the account store; page: ${dom}`);
  }
  return note;
}, { needs: [9] });

// Clean up the apps and the keychain (Q5): sign out where still signed in, close, remove any entry left.
for (const app of apps.filter((a) => !a.exitedAt)) {
  try { await app.invoke('sign_out'); } catch { /* page gone */ }
  await stopApp(app);
}
for (const id of [facts.idA, facts.idB].filter(Boolean)) {
  const t = credTarget(SERVER.url, id, APP);
  if (cmdkeyList().includes(t)) run('cmdkey', [`/delete:${t}`]);
}
const leftEntries = ours();
console.log(`keychain: ${leftEntries.length === 0 ? `no Credential Manager entry for ${SERVER.url} left (cmdkey /list)` : `${leftEntries.length} entr(y/ies) still there`}`);
for (let i = 0; i < 10 && existsSync(W); i++) {
  try { rmSync(W, { recursive: true, force: true }); } catch { await sleep(500); }
}
console.log(`walk folders: ${existsSync(W) ? `could not remove ${W}` : 'dev-data/walk3a removed'}`);

// 12
const parseBench = (out) => {
  const report = out.match(/report (.+\.json)/)?.[1] ?? '?';
  const lines = out.split(/\r?\n/).filter((l) => /^(PASS|FAIL) B\d/.test(l));
  return { report: report.split(/[\\/]/).pop(), lines };
};
if (skipSlow) report(12, false, 'not run (--skip-slow)');
else await step(12, async () => {
  const appDir = join(root, 'app');
  const warm = run('npm', ['run', 'bench'], { cwd: appDir, shell: true });
  const w = parseBench(warm.stdout);
  const meas = run('npm', ['run', 'bench'], { cwd: appDir, shell: true });
  const m = parseBench(meas.stdout);
  facts.bench = { warm: w, measured: m, warmExit: warm.status };
  const passes = m.lines.filter((l) => l.startsWith('PASS')).length;
  if (meas.status !== 0 || passes !== 8) fail(`measured run exit ${meas.status}, ${passes}/8 pass: ${m.lines.filter((l) => l.startsWith('FAIL')).join('; ') || lastLine(meas.stderr)}`);
  return `warm-up ${w.report} (exit ${warm.status}, ${w.lines.filter((l) => l.startsWith('PASS')).length}/8 pass${w.lines.some((l) => l.startsWith('FAIL')) ? `; ${w.lines.filter((l) => l.startsWith('FAIL')).join('; ')}` : ''}); measured ${m.report}: ${m.lines.map((l) => l.replace(/^PASS /, '')).join(' | ')}`;
});

// 13. The stack goes down first: Windows will not let cargo rebuild a takes-server.exe that is running. Postgres is
// then started alone for the tests (and to drop takes_walk3a), and stopped; nothing of this project may run after.
const pgTool = join(root, 'tools', 'pg', 'pg.mjs');
const projectProcesses = () => {
  const images = ['takes-server.exe', 'takes-standin.exe', 'takes-app.exe'];
  const running = images.filter((im) => run('tasklist', ['/FI', `IMAGENAME eq ${im}`, '/FO', 'CSV', '/NH']).stdout.toLowerCase().includes(`"${im}"`));
  const pgProcs = run('powershell.exe', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "Name='postgres.exe'" | ForEach-Object { $_.ExecutablePath }`]).stdout
    .split(/\r?\n/).map((x) => x.trim()).filter((x) => x && x.toLowerCase().startsWith(root.toLowerCase()));
  return [...running, ...pgProcs.map(() => 'postgres.exe (this project)')];
};
const firstError = (text) => (text || '').split(/\r?\n/).find((l) => /^error/.test(l)) ?? lastLine(text);
const down = run('node', [join(root, 'tools', 'dev', 'stack.mjs'), 'down']);
const downNote = `stack down (exit ${down.status}): ${down.stdout.trim().split(/\r?\n/).join(', ')}`;
const afterDown = projectProcesses();
if (skipSlow) report(13, false, `not run (--skip-slow); ${downNote}`);
else await step(13, async () => {
  const notes = [downNote];
  if (down.status !== 0) fail(`${downNote}: ${lastLine(down.stderr)}`);
  if (afterDown.length) fail(`still running after stack down: ${afterDown.join(', ')}`);
  notes.push('then no takes-server.exe, takes-standin.exe, takes-app.exe or postgres.exe of this project ran');
  const started = run('node', [pgTool, 'start']);
  if (started.status !== 0) fail(`Postgres did not start for the tests: ${lastLine(started.stderr)}`);
  try {
    const cargo = run('cargo', ['test', '--workspace', '--exclude', 'takes-app']);
    const sums = [...(cargo.stdout + cargo.stderr).matchAll(/test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored/g)];
    const passed = sums.reduce((n, m) => n + Number(m[2]), 0);
    const failed = sums.reduce((n, m) => n + Number(m[3]), 0);
    const ignored = sums.reduce((n, m) => n + Number(m[4]), 0);
    const warnings = (cargo.stderr.match(/^warning:/gm) ?? []).length;
    if (cargo.status !== 0 || failed > 0) fail(`cargo test exit ${cargo.status}, ${failed} failed: ${firstError(cargo.stderr)}`);
    if (warnings) fail(`cargo test printed ${warnings} warning(s)`);
    notes.push(`cargo test --workspace --exclude takes-app: ${passed} passed, 0 failed, ${ignored} ignored, no warnings`);
    const npm = run('npm', ['test'], { cwd: join(root, 'app'), shell: true });
    const npmTests = npm.stdout.replace(/\x1b\[[0-9;]*m/g, '').match(/Tests\s+(\d+) passed/)?.[1];
    if (npm.status !== 0) fail(`npm test exit ${npm.status}: ${lastLine(npm.stdout)}`);
    notes.push(`npm test: ${npmTests} passed`);
    const node = run('node', ['--test', 'tools/pg/*.test.mjs', 'tools/dev/*.test.mjs', 'tools/walk3a/*.test.mjs', 'tools/walk/*.test.mjs', 'tools/sample-media/*.test.mjs']);
    const np = node.stdout.match(/ℹ pass (\d+)/)?.[1];
    const nf = node.stdout.match(/ℹ fail (\d+)/)?.[1];
    if (node.status !== 0 || nf !== '0') fail(`node --test exit ${node.status}, ${nf} failed`);
    notes.push(`node --test (pg, dev, walk3a, walk, sample-media): ${np} passed, 0 failed`);
  } finally {
    dropDatabase();
    run('node', [pgTool, 'stop']);
  }
  const left = projectProcesses();
  if (left.length) fail(`still running at the end: ${left.join(', ')}`);
  notes.push(`at the end Postgres is ${run('node', [pgTool, 'status']).stdout.trim()} and none of this project's processes runs`);
  return notes.join('; ');
});

// Drop takes_walk3a (Postgres must be running).
function dropDatabase() {
  try {
    psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
    const gone = psql(`SELECT count(*) FROM pg_database WHERE datname = '${DB}'`) === '0';
    console.log(`database: ${gone ? `${DB} dropped` : `${DB} still there`}`);
  } catch (e) {
    console.log(`database: ${e.message}`);
  }
}
if (skipSlow || results.get(13) !== true) {
  // Step 13 did not drop it: start Postgres for that alone and stop it again.
  if (run('node', [pgTool, 'start']).status === 0) dropDatabase();
  else console.log(`database: Postgres did not start to drop ${DB}`);
  run('node', [pgTool, 'stop']);
}
console.log(`postgres: ${run('node', [pgTool, 'status']).stdout.trim()}`);

const bad = STEPS.filter((s) => results.get(s.id) !== true).length;
console.log(bad === 0 ? 'ALL PASS' : `${bad} FAILED`);
process.exit(bad === 0 ? 0 : 1);
