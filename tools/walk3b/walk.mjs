// Phase 3b walk-through. Run from the repository root, after `npm run tauri build -- --no-bundle` in app/:
//   node tools/walk3b/walk.mjs [--skip-slow]
// Brings up the development stack with both provider shapes on a fresh database `takes_walk3b` (the walk's data under
// dev-data/walk3b; both are made again on every run: Q37), makes an admin and invites with takes-server, drives two
// copies of the release app (debugging ports 9223 and 9224, their own data folders and fresh web view profiles)
// through the Chrome DevTools Protocol, checks the server side through Postgres (the admin password file, Q9) and the
// admin's token, saves window-only screenshots (PrintWindow) to docs/phase3b-screens/, then runs the bench twice and
// every test suite. One PASS or FAIL line per step; exit 0 only when all fifteen pass.
// Only processes started here are stopped (their own handles, or the PIDs the stack recorded). Postgres is stopped only
// in step 8, with `pg.mjs stop`, and started again there; it is left running at the end. Every Credential Manager entry
// the run made is removed (Q5). Passwords and keys live in this process only: never printed, written or put on a
// command line (the admin password and the provider keys reach takes-server through its environment).
// --skip-slow skips steps 14 and 15 (bench and tests; for working on the walk only) and still stops the stack.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { closeSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cdpCall, evalExpr, pageLoaded, waitUntil, clickExpr, clickText, typeExpr } from '../walk/lib.mjs';
import {
  STEPS, SHOTS, SENTENCES, ledgerOf, ledgerSeq, sameUsd, sumUsd, statusRuns, taskNumber, routeLines,
  WORDS, findWords, typeInput, credTarget, cmdkeyTargets, inviteToken,
} from './lib.mjs';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { SERVER, STANDIN, devDatabaseUrl, serverEnv, stackPaths } from '../dev/lib.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const skipSlow = process.argv.includes('--skip-slow');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const serverExe = join(root, 'target', 'debug', 'takes-server.exe');
const pgTool = join(root, 'tools', 'pg', 'pg.mjs');
const stackTool = join(root, 'tools', 'dev', 'stack.mjs');
const DB = 'takes_walk3b';
const W = join(root, 'dev-data', 'walk3b');
const dataA = join(W, 'a');
const dataB = join(W, 'b');
const shots = join(root, 'docs', 'phase3b-screens');
const shotScript = join(root, 'tools', 'walk', 'shot.ps1');
const sp = stackPaths(root);
const pgp = pgPaths(root);
const APP = JSON.parse(readFileSync(join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8')).productName;
const MODEL = STANDIN.model;
const KIE_ACCOUNT = 'standin-kie';
// The walk's server settings, given to `stack up` and to every restart of the server: the #timeout prompt fails after
// a 20 s job time-out (step 5), and the stand-in's #busy prompt (busy twice) moves on after two busy answers.
const WALK_ENV = { TAKES_JOB_TIMEOUT_SECS: '20', TAKES_FALLBACK_AFTER: '2' };
const TIMED_OUT_LONG = 'The video took too long and was stopped. Try again.';
const TROUBLE_TITLE = 'The server has a problem. Your requests are kept and sent when it is fixed.';
const OFFLINE_TITLE = 'No connection to the server. Your requests are kept and sent when it is back.';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const secret = () => randomBytes(18).toString('base64url'); // 24 letters, digits, - and _
const tag = randomBytes(4).toString('hex');
const people = {
  admin: { email: `admin-${tag}@walk3b.test`, name: 'Walk Admin', password: secret() },
  a: { email: `editor-a-${tag}@walk3b.test`, name: 'Editor A', password: secret() },
  b: { email: `editor-b-${tag}@walk3b.test`, name: 'Editor B', password: secret() },
  c: { email: `editor-c-${tag}@walk3b.test`, name: 'Editor C', password: secret() },
};

// ---------- small helpers ----------

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';
const usd = (n) => Number(n).toFixed(2);
const secs = (ms) => (ms / 1000).toFixed(1);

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

/** The rows of a query on takes_walk3b, as JSON objects. */
const rows = (sql) => JSON.parse(psql(`SELECT coalesce(json_agg(t), '[]'::json) FROM (${sql}) t`, DB));

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
function uuid(id) {
  if (!UUID.test(String(id))) fail(`not a server id: ${JSON.stringify(id)}`);
  return id;
}
const quoted = (s) => `'${String(s).replaceAll("'", "''")}'`;

let srvEnv = null; // the environment of takes-server for takes_walk3b, with WALK_ENV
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
  let json = null;
  try { json = text ? JSON.parse(text) : null; } catch { json = null; }
  return { status: res.status, json };
}

async function health() {
  try { return (await fetch(`${SERVER.url}/v1/health`, { signal: AbortSignal.timeout(1500) })).ok; } catch { return false; }
}

function aliveAs(pid, image) {
  if (!pid) return false;
  const r = run('tasklist', ['/FI', `PID eq ${pid}`, '/FO', 'CSV', '/NH']);
  return r.status === 0 && r.stdout.toLowerCase().includes(`"${image.toLowerCase()}"`);
}

const readPids = () => { try { return JSON.parse(readFileSync(sp.pids, 'utf8')); } catch { return null; } };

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

const localRow = (data, id) => query(accountDb(data), 'SELECT id, server_id, state, error_code, error_reason, client_key FROM generations WHERE id = ?', id)[0];

/** The local row once the outbox has sent it (it has the server's id). */
async function sentRow(data, id, ms = 20000) {
  const r = await waitNode(() => { const x = localRow(data, id); return x?.server_id ? x : null; }, ms, 100);
  if (!r) fail(`request ${id} was not sent to the server within ${secs(ms)} s`);
  uuid(r.server_id);
  return r;
}

/** The server's row of a generation, with its account's label. */
function serverRow(id) {
  const [r] = rows(`SELECT g.id, g.state, g.error_code, g.error_reason, g.provider, g.provider_task_id, g.held_usd::float8 AS held_usd,
                           g.params, a.label AS account
                      FROM generations g LEFT JOIN provider_accounts a ON a.id = g.provider_account_id WHERE g.id = ${quoted(uuid(id))}`);
  if (!r) fail(`the server has no generation ${id}`);
  return r;
}

const LEDGER_COLUMNS = `id, generation_id, kind, amount_usd::float8 AS amount_usd, provider, detail->>'why' AS why`;
const ledgerRows = (ids) => rows(`SELECT ${LEDGER_COLUMNS} FROM usage_ledger WHERE generation_id IN (${ids.map((i) => quoted(uuid(i))).join(', ')}) ORDER BY id`);
const ledgerCount = () => Number(psql('SELECT count(*) FROM usage_ledger', DB));
const auditCount = (action, generation) => Number(psql(`SELECT count(*) FROM audit_log WHERE action = ${quoted(action)} AND detail->>'generation' = ${quoted(uuid(generation))}`, DB));
const inFlight = () => Number(psql('SELECT count(*) FROM generations WHERE state IN (0, 1, 5, 6, 7)', DB));

/** One generation's ledger: { holds, releases, settles } and its rows as words. */
function ledgerFor(id) {
  const r = ledgerRows([id]);
  return { ...(ledgerOf(r)[id] ?? { holds: [], releases: [], settles: [] }), seq: ledgerSeq(r, id), rows: r };
}

const amounts = (list) => list.map(usd).join(', ') || 'none';
const sameList = (got, want) => got.length === want.length && got.every((v, i) => sameUsd(v, want[i]));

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
    if (r.status === 0) { shotLog.push(`${file}: PrintWindow, ${r.stdout.trim()}`); return `${file} (PrintWindow)`; }
    // never the screen: the page of this app only
    const png = await cdpCall(app.ws, 'Page.captureScreenshot', { format: 'png' });
    writeFileSync(out, Buffer.from(png.data, 'base64'));
    shotLog.push(`${file}: page capture (PrintWindow said: ${lastLine(r.stdout + r.stderr)})`);
    return `${file} (page capture; PrintWindow said: ${lastLine(r.stdout + r.stderr)})`;
  };
  if (!(await pageLoaded(app.ev))) fail(`app ${label}: the page never loaded`);
  await app.wait(`document.querySelector('.auth-panel, .p-head, #prompt') !== null`, 30000);
  return app;
}
const shotLog = [];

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
// a walk that ends early never leaves an app it started
process.on('exit', () => { for (const a of apps) if (!a.exitedAt) try { a.proc.kill(); } catch { /* gone */ } });

async function signIn(app, person) {
  if ((await app.ev(`document.querySelector('#authServer')?.value ?? ''`)) === '') await app.act(typeInput('#authServer', SERVER.url), 'server address');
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
const SIGN_IN_SCREEN = `document.querySelector('.auth-panel h1')?.textContent === 'Sign in'`;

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

async function waitDone(app, id, ms, what) {
  const t0 = Date.now();
  const done = await waitNode(async () => {
    const t = await tileById(app, id);
    if (t?.fail) fail(`${what} failed: "${t.text.trim()}" (${t.title})`);
    return isDone(t);
  }, ms, 200);
  if (!done) fail(`${what} was not done within ${secs(ms)} s`);
  return Date.now() - t0;
}

async function waitFailed(app, id, ms, what) {
  const t = await waitNode(async () => { const x = await tileById(app, id); return x?.fail ? x : null; }, ms, 100);
  if (!t) fail(`${what} did not fail within ${secs(ms)} s`);
  return t;
}

// The composer's cells (Duration, Aspect ratio, Quality, More) and their popovers.
const cellFind = (label) => `[...document.querySelectorAll('#cells .cell')].find((b) => b.querySelector('small')?.textContent === ${JSON.stringify(label)})`;
const cellText = (label) => `(${cellFind(label)})?.querySelector('b')?.textContent ?? null`;
const clickCell = (label) => `(() => { const b = ${cellFind(label)}; if (!b) return false; b.click(); return true; })()`;
const popOpen = (label) => `document.querySelector(${JSON.stringify(`.pop[aria-label="${label}"]`)}) !== null`;
const ESC = `(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return true; })()`;
const clickExact = (selector, text) => `(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.textContent.trim() === ${JSON.stringify(text)}); if (!el) return false; el.click(); return true; })()`;

async function closePop(app, label) {
  await app.ev(ESC);
  if (await app.wait(`!(${popOpen(label)})`, 2000)) return;
  await app.act(clickCell(label), `the ${label} cell`); // a second press on the cell closes it too
  if (!(await app.wait(`!(${popOpen(label)})`, 3000))) fail(`the ${label} menu did not close`);
}

/** Duration set to `seconds` through its cell and preset chip (C17: the walk picks 5 s in the UI). */
async function setDuration(app, seconds) {
  const want = `${seconds}s`;
  if ((await app.ev(cellText('Duration'))) !== want) {
    await app.act(clickCell('Duration'), 'the Duration cell');
    if (!(await app.wait(popOpen('Duration'), 5000))) fail('the Duration menu did not open');
    await app.act(clickExact('.pop[aria-label="Duration"] .fchip', want), `the ${want} chip`);
    if (!(await app.wait(`${cellText('Duration')} === ${JSON.stringify(want)}`, 3000))) fail(`the Duration cell does not say ${want}`);
    await closePop(app, 'Duration');
  }
  const quality = await app.ev(cellText('Quality'));
  if (quality !== '480p') fail(`the Quality cell says ${quality}, not 480p`);
}

const LAST_FRAME = '.pop[aria-label="More"] button[aria-label="Save the last frame"]';

/** "Save the last frame" under More switched on or off; fails when More or the switch is not there. */
async function setLastFrame(app, on) {
  if (!(await app.ev(`(${cellFind('More')}) !== undefined`))) fail('the composer has no More cell');
  await app.act(clickCell('More'), 'the More cell');
  if (!(await app.wait(popOpen('More'), 5000))) fail('the More menu did not open');
  if (!(await app.wait(`document.querySelector(${JSON.stringify(LAST_FRAME)}) !== null`, 3000))) fail('"Save the last frame" is not under More');
  const isOn = () => `document.querySelector(${JSON.stringify(LAST_FRAME)})?.classList.contains('on') === true`;
  if ((await app.ev(isOn())) !== on) await app.act(clickExpr(LAST_FRAME), 'Save the last frame');
  if (!(await app.wait(on ? isOn() : `!(${isOn()})`, 3000))) fail(`"Save the last frame" did not switch ${on ? 'on' : 'off'}`);
  await closePop(app, 'More');
}

/** Opens the project `name` from the projects page (nothing when it is open already). */
async function openProject(app, name) {
  if (await app.ev(`document.querySelector('#prompt') !== null && document.querySelector('#projSwitch')?.textContent.includes(${JSON.stringify(name)})`)) return;
  if (!(await app.wait(`document.querySelector(${JSON.stringify(`button[aria-label="Open ${name}"]`)}) !== null`, 45000))) fail(`"${name}" did not appear on the projects page`);
  await app.act(clickExpr(`button[aria-label="Open ${name}"]`), `Open ${name}`);
  if (!(await app.wait(`document.querySelector('#prompt') !== null && document.querySelector('#projSwitch')?.textContent.includes(${JSON.stringify(name)})`, 15000))) fail(`the project "${name}" did not open`);
}

/** The text of the failed stage in the preview. */
const stageMessage = (app) => app.ev(`document.querySelector('.stage .st-msg')?.innerText ?? ''`);

/** The top bar's Offline / Server trouble label: "text|title", or "" when none shows. */
const LABEL = `(() => { const el = document.querySelector('.running.offline'); return el ? el.textContent + '|' + el.title : ''; })()`;

/** Watches the label every 100 ms until it says `text` (or until `ms`); returns when, and every label seen. */
async function watchLabel(app, text, ms) {
  const t0 = Date.now();
  const seen = new Set();
  for (;;) {
    let v = '';
    try { v = await app.ev(LABEL); } catch { /* a page reload: ask again */ }
    if (v) seen.add(v.split('|')[0]);
    if (text === null ? v === '' : v.startsWith(`${text}|`)) return { at: Date.now() - t0, label: v, seen };
    if (Date.now() - t0 > ms) return { at: null, label: v, seen };
    await sleep(100);
  }
}

function startServer() {
  const fd = openSync(sp.serverLog, 'a');
  const child = spawn(serverExe, ['serve'], { cwd: root, env: { ...process.env, ...srvEnv }, detached: true, windowsHide: true, stdio: ['ignore', fd, fd] });
  child.unref();
  closeSync(fd);
  writeFileSync(sp.pids, JSON.stringify({ ...readPids(), server: child.pid })); // so the stack's processes are known
  return child.pid;
}

function stopServer() {
  const pids = readPids();
  if (!aliveAs(pids?.server, 'takes-server.exe')) fail('the recorded server process is not running');
  run('taskkill', ['/PID', String(pids.server), '/F']);
}

/** Stops the stack's two processes by the PIDs `stack up` recorded (as `stack.mjs down` does), not Postgres. */
function stopStack() {
  const pids = readPids();
  const notes = [];
  if (!pids) return 'no recorded stack processes';
  for (const [name, image] of [['server', 'takes-server.exe'], ['standin', 'takes-standin.exe']]) {
    if (aliveAs(pids[name], image)) {
      run('taskkill', ['/PID', String(pids[name]), '/F']);
      notes.push(`${name} stopped (PID ${pids[name]})`);
    } else {
      notes.push(`${name} was not running`);
    }
  }
  rmSync(sp.pids, { force: true });
  return notes.join(', ');
}

/** The manager's overview with the admin's token. */
async function overview() {
  const ov = await api('GET', '/v1/admin/overview', { token: facts.adminToken });
  if (ov.status !== 200) fail(`the overview answered HTTP ${ov.status}`);
  return ov.json;
}
const accountOf = (ov, label) => ov.accounts.find((a) => a.label === label);
const userOf = (ov, email) => ov.users.find((u) => u.email === email);

/** Every job the stand-in's Kie shape made (ids `task_<n>`), read through its own record route. */
async function standinKieTasks(upTo) {
  const found = [];
  for (let n = 1; n <= upTo; n++) {
    const id = `task_${String(n).padStart(6, '0')}`;
    const res = await fetch(`${STANDIN.api}/api/v1/jobs/recordInfo?taskId=${id}`, { headers: { authorization: `Bearer ${STANDIN.key}` } });
    const j = await res.json();
    if (j.code === 200 && j.data) found.push({ id, prompt: JSON.parse(j.data.param)?.input?.prompt ?? null });
  }
  return found;
}

/** Waits until nothing is queued or being made on the server. */
async function settled(ms = 120000) {
  if (!(await waitNode(() => inFlight() === 0, ms, 500))) fail(`${inFlight()} request(s) still in the queue or being made after ${secs(ms)} s`);
}

// ---------- the run ----------

const results = new Map();
const facts = {}; // what later steps need: ids, links, tokens, apps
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
rmSync(W, { recursive: true, force: true });
if (existsSync(W)) { console.error(`FAIL could not remove ${W} (is a copy of the app still running on it?)`); process.exit(1); }
mkdirSync(W, { recursive: true });
mkdirSync(shots, { recursive: true });
const PROMPT = 'A woman holds a jar of cream at a plain table';

// 1
await step(1, async () => {
  const pids = readPids();
  if (pids && (aliveAs(pids.server, 'takes-server.exe') || aliveAs(pids.standin, 'takes-standin.exe'))) {
    fail('the development stack is already running; stop it first with: node tools/dev/stack.mjs down');
  }
  const pg = run('node', [pgTool, 'up']);
  if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr)}`);
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
  psql(`CREATE DATABASE ${DB}`);
  const up = run('node', [stackTool, 'up', '--job-ms', '4000', '--database', DB], { env: WALK_ENV });
  if (up.status !== 0) fail(`stack up failed: ${lastLine(up.stderr)}`);
  if (!up.stdout.includes(`revana first, kie as the fallback) and routed ${MODEL}`)) fail(`stack up did not add the two stand-in accounts: ${lastLine(up.stdout)}`);
  srvEnv = { ...serverEnv(root, devDatabaseUrl(readAdminUrl(root), DB), readFileSync(sp.masterKey, 'utf8').trim()), ...WALK_ENV };
  const listed = takesServer(['route', 'list', '--model', MODEL]);
  const routes = routeLines(listed);
  if (!(routes.length === 2 && routes[0].label === STANDIN.account && routes[0].provider === 'revana' && routes[0].on
    && routes[1].label === KIE_ACCOUNT && routes[1].provider === 'kie' && routes[1].on)) fail(`route list says: ${listed.replace(/\r?\n/g, ' / ')}`);
  takesServer(['admin', 'create', '--email', people.admin.email, '--name', people.admin.name], { TAKES_ADMIN_PASSWORD: people.admin.password });
  facts.linkA = takesServer(['invite', '--email', people.a.email, '--role', 'editor']);
  facts.linkB = takesServer(['invite', '--email', people.b.email, '--role', 'editor']);
  for (const l of [facts.linkA, facts.linkB]) if (!/^http:\/\/127\.0\.0\.1:8787\/invite\/[A-Za-z0-9_-]{20,}$/.test(l)) fail('an invite link has an unexpected shape');
  if (inviteToken(facts.linkA) === inviteToken(facts.linkB)) fail('the two invites have the same token');
  const s = await api('POST', '/v1/sessions', { body: { email: people.admin.email, password: people.admin.password, device: 'walk3b' } });
  if (s.status !== 200 || s.json?.user?.role !== 'admin') fail(`the admin could not sign in (HTTP ${s.status})`);
  facts.adminToken = s.json.token;
  const models = await api('GET', '/v1/models', { token: facts.adminToken });
  const m = models.status === 200 ? models.json.find((x) => (x.manifest?.id ?? x.id) === MODEL) : null;
  if (!m) fail(`${MODEL} is not offered by the server`);
  facts.serverPid = readPids().server;
  return `database ${DB} dropped and made; stack up --job-ms 4000 (server settings ${Object.entries(WALK_ENV).map(([k, v]) => `${k}=${v}`).join(', ')}); route list: "${listed.replace(/\r?\n/g, '" then "')}"; the server offers ${MODEL} with caps [${(m.caps ?? []).join(', ')}]; admin made (takes-server admin create) and signed in; 2 invite links (takes-server invite)`;
});

// 2
await step(2, async () => {
  const A = facts.A = await startApp('a', dataA, 9223);
  if (!(await A.wait(`${SIGN_IN_SCREEN} && document.querySelector('#authServer')?.value === ${JSON.stringify(SERVER.url)}`, 20000))) fail('the sign-in screen did not show');
  await joinTeam(A, facts.linkA, people.a);
  if (!(await A.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(people.a.name)}) && document.querySelector('.p-grid .empty') !== null`, 20000))) fail('the projects page did not show after joining');
  facts.idA = settingsOf(dataA).user.id;
  await A.act(clickExpr('#pNew'), 'New project');
  if (!(await A.wait(`document.querySelector('input[aria-label="Project name"]') !== null`, 5000))) fail('the New project form did not open');
  await A.act(typeInput('input[aria-label="Project name"]', 'Walk 3b'), 'project name');
  await A.act(clickText('.np-foot button', 'Create project'), 'Create project');
  if (!(await A.wait(`document.querySelector('#prompt') !== null && document.querySelector('#projSwitch')?.textContent.includes('Walk 3b')`, 15000))) fail('the project page of "Walk 3b" did not open');
  await setDuration(A, 5);
  const g = await generate(A, PROMPT);
  await waitDone(A, g.tile.id, 60000, 'the first video');
  const doneS = secs(Date.now() - g.t0);
  const t = await tileById(A, g.tile.id);
  if (!t.sel) fail('the finished video is not selected');
  const play = await playing(A);
  const row = await sentRow(dataA, g.tile.id);
  facts.first = row.server_id;
  const sr = serverRow(row.server_id);
  if (sr.state !== 2 || sr.provider !== 'revana' || sr.account !== STANDIN.account) fail(`the server row: state ${sr.state}, provider ${sr.provider}, account ${sr.account}`);
  if (sr.params?.duration !== 5 || sr.params?.resolution !== '480p') fail(`the server row was asked for ${JSON.stringify(sr.params)}`);
  const led = ledgerFor(row.server_id);
  if (!(sameList(led.holds, [0.45]) && sameList(led.releases, [0.45]) && sameList(led.settles, [0.45]))) fail(`ledger: ${led.seq.join('; ')}`);
  await sleep(300);
  const shot = await A.shot(SHOTS[0]);
  return `A joined and made "Walk 3b"; Duration 5s and Quality 480p in the composer; done ${doneS} s after the press, selected, ${play}; server: state 2 on ${sr.account} (${sr.provider}), asked for 5 s at 480p; ledger ${led.seq.join(', ')}; ${shot}`;
}, { needs: [1] });

// 3
await step(3, async () => {
  const A = facts.A;
  const B = facts.B = await startApp('b', dataB, 9224);
  if (!(await B.wait(SIGN_IN_SCREEN, 20000))) fail('B: the sign-in screen did not show');
  await joinTeam(B, facts.linkB, people.b);
  if (!(await B.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(people.b.name)})`, 20000))) fail('B: the projects page did not show after joining');
  facts.idB = settingsOf(dataB).user.id;
  const [proj] = query(accountDb(dataA), `SELECT server_id FROM projects WHERE name = 'Walk 3b'`);
  facts.project = uuid(proj.server_id);
  takesServer(['project', 'add-member', '--project', facts.project, '--email', people.b.email]);
  await openProject(B, 'Walk 3b');
  await setDuration(B, 5);

  const set = takesServer(['budget', 'set', '--scope', 'user', '--email', people.a.email, '--period', 'day', '--usd', '1.00']);
  const g1 = await generate(A, 'A wooden bowl of apples on a table');
  await waitDone(A, g1.tile.id, 60000, 'the second video of A');
  await settled(30000);
  const ua = userOf(await overview(), people.a.email);
  if (!sameUsd(ua.spent_day_usd + ua.held_usd, 0.9)) fail(`after the second video A has spent ${ua.spent_day_usd} and holds ${ua.held_usd}`);
  if (!sameUsd(ua.limit_day_usd, 1)) fail(`A's day limit in the overview is ${ua.limit_day_usd}`);
  const before = ledgerCount();
  const g2 = await generate(A, 'A bowl of lemons on a table');
  const failed = await waitFailed(A, g2.tile.id, 30000, 'the request over the limit');
  if (!failed.sel) fail('the refused tile is not selected');
  if (!(await A.wait(`(document.querySelector('.stage .st-msg')?.innerText ?? '').includes(${JSON.stringify(SENTENCES.personDay)})`, 5000))) fail(`the preview says: ${(await stageMessage(A)).replace(/\s+/g, ' ')}`);
  const local = localRow(dataA, g2.tile.id);
  if (!(local.state === 3 && local.error_code === 'rejected' && local.error_reason === SENTENCES.personDay && local.server_id === null)) fail(`the local row: ${JSON.stringify(local)}`);
  await sleep(2000);
  const onServer = Number(psql(`SELECT count(*) FROM generations WHERE client_key = ${quoted(local.client_key)}`, DB));
  const after = ledgerCount();
  if (onServer !== 0) fail('the refused request is on the server');
  if (after !== before) fail(`the ledger grew from ${before} to ${after} rows for the refused request`);
  const shot = await A.shot(SHOTS[1]);
  const gb = await generate(B, 'A red bicycle against a white wall');
  await waitDone(B, gb.tile.id, 60000, "B's video");
  const rowB = await sentRow(dataB, gb.tile.id);
  const ledB = ledgerFor(rowB.server_id);
  if (!sameList(ledB.settles, [0.45])) fail(`B's ledger: ${ledB.seq.join('; ')}`);
  const cleared = takesServer(['budget', 'clear', '--scope', 'user', '--email', people.a.email, '--period', 'day']);
  return `B joined and was added to "Walk 3b"; "${set}"; one more video of A done: A spent ${usd(ua.spent_day_usd)} today and holds ${usd(ua.held_usd)} (limit ${usd(ua.limit_day_usd)}); the next tile failed, selected, the preview says "${SENTENCES.personDay}"; local row rejected with that sentence and no server id; no server row and no ledger row for it (${before} rows before and after); ${shot}; B made one: ${ledB.seq.join(', ')}; "${cleared}"`;
}, { needs: [2] });

// 4
await step(4, async () => {
  const A = facts.A;
  const B = facts.B;
  await settled(30000);
  const team0 = (await overview()).team;
  const spent = sumUsd([team0.spent_day_usd, team0.held_usd]);
  const limit = (Math.round((spent + 0.5) * 100) / 100).toFixed(2);
  const set = takesServer(['budget', 'set', '--scope', 'team', '--period', 'day', '--usd', limit]);
  const gb = await generate(B, 'A blue bicycle against a brick wall');
  await waitDone(B, gb.tile.id, 60000, "B's video under the team limit");
  await settled(30000);
  const team1 = (await overview()).team;
  const before = ledgerCount();
  const ga = await generate(A, 'A bowl of oranges on a table');
  await waitFailed(A, ga.tile.id, 30000, "A's request over the team limit");
  if (!(await A.wait(`(document.querySelector('.stage .st-msg')?.innerText ?? '').includes(${JSON.stringify(SENTENCES.teamDay)})`, 5000))) fail(`the preview says: ${(await stageMessage(A)).replace(/\s+/g, ' ')}`);
  const local = localRow(dataA, ga.tile.id);
  if (!(local.state === 3 && local.error_code === 'rejected' && local.error_reason === SENTENCES.teamDay && local.server_id === null)) fail(`the local row: ${JSON.stringify(local)}`);
  await sleep(2000);
  if (ledgerCount() !== before) fail('the ledger grew for the refused request');
  if (Number(psql(`SELECT count(*) FROM generations WHERE client_key = ${quoted(local.client_key)}`, DB)) !== 0) fail('the refused request is on the server');
  const cleared = takesServer(['budget', 'clear', '--scope', 'team', '--period', 'day']);
  return `team spent ${usd(spent)} today; "${set}" (${limit}); B's next video done (team ${usd(team1.spent_day_usd)} spent, limit ${usd(team1.limit_day_usd)}); A's next refused: the preview says "${SENTENCES.teamDay}", the local row carries it, no server row, no ledger row; "${cleared}"`;
}, { needs: [3] });

// 5
await step(5, async () => {
  const A = facts.A;
  const g = await generate(A, 'A red kite over a green field #busy');
  await waitDone(A, g.tile.id, 90000, 'the #busy video');
  const ms = Date.now() - g.t0;
  const row = await sentRow(dataA, g.tile.id);
  facts.busyId = row.server_id;
  const sr = serverRow(row.server_id);
  if (sr.provider !== 'kie' || sr.account !== KIE_ACCOUNT) fail(`the #busy video's provider is ${sr.provider} (${sr.account})`);
  const led = ledgerFor(row.server_id);
  const shape = led.rows.map((r) => `${r.kind}:${r.provider}`).join(',');
  if (shape !== 'hold:revana,release:revana,hold:kie,release:kie,settle:kie') fail(`ledger: ${led.seq.join('; ')}`);
  if (led.rows[1].why !== 'rerouted') fail(`the first hold was released as ${led.rows[1].why}`);
  if (!(sameUsd(led.rows[0].amount_usd, 0.45) && sameUsd(led.rows[2].amount_usd, 0.7) && sameUsd(led.rows[4].amount_usd, 0.45))) fail(`ledger: ${led.seq.join('; ')}`);
  const rerouted = auditCount('rerouted', row.server_id);
  if (rerouted !== 1) fail(`${rerouted} audit rows "rerouted" for it`);
  const tile = await tileById(A, g.tile.id);

  const t = await generate(A, 'A clock on a plain wall #timeout');
  const failed = await waitFailed(A, t.tile.id, 90000, 'the #timeout request');
  const failS = secs(Date.now() - t.t0);
  if (failed.title !== TIMED_OUT_LONG || failed.text.trim() !== 'Timed out') fail(`the timed-out tile says "${failed.text.trim()}" (${failed.title})`);
  const trow = await sentRow(dataA, t.tile.id);
  const tsr = serverRow(trow.server_id);
  if (!(tsr.state === 3 && tsr.error_code === 'timeout' && tsr.provider === 'revana' && tsr.account === STANDIN.account)) fail(`the timed-out server row: ${JSON.stringify({ state: tsr.state, error: tsr.error_code, provider: tsr.provider, account: tsr.account })}`);
  const tled = ledgerFor(trow.server_id);
  const tshape = tled.rows.map((r) => `${r.kind}:${r.provider}:${r.why ?? ''}`).join(',');
  if (tshape !== 'hold:revana:,release:revana:failed') fail(`the timed-out request's ledger: ${tled.seq.join('; ')}`);
  if (auditCount('rerouted', trow.server_id) !== 0) fail('the timed-out request was rerouted');
  // the stand-in's own record: every job its Kie shape made, none for the #timeout prompt
  const known = rows(`SELECT provider_task_id FROM generations WHERE provider_task_id IS NOT NULL`).map((r) => taskNumber(r.provider_task_id)).filter((n) => n !== null);
  const upTo = Math.max(0, ...known) + 300;
  const kieTasks = await standinKieTasks(upTo);
  if (!kieTasks.some((k) => k.id === sr.provider_task_id)) fail(`the stand-in's Kie tasks (${kieTasks.length} up to task_${upTo}) do not include the #busy video's ${sr.provider_task_id}`);
  const forTimeout = kieTasks.filter((k) => (k.prompt ?? '').includes('#timeout'));
  if (forTimeout.length) fail(`the stand-in's Kie shape made ${forTimeout.map((k) => k.id).join(', ')} for the #timeout prompt`);
  return `#busy: done ${secs(ms)} s after the press (tile "${tile.text.trim().replace(/\s+/g, ' ')}"), the row's provider is kie (${sr.account}); ledger ${led.seq.join(', ')}; 1 audit row "rerouted"; #timeout (job time-out 20 s): failed "Timed out" ${failS} s after the press, server state 3 timeout on ${tsr.account} (revana), ledger ${tled.seq.join(', ')}, never rerouted; the stand-in's Kie shape has ${kieTasks.length} task(s) (read task_000001 to task_${upTo}), the #busy video's ${sr.provider_task_id} among them and none with the #timeout prompt`;
}, { needs: [2] });

// 6
await step(6, async () => {
  const set = takesServer(['route', 'set', '--model', MODEL, '--account', KIE_ACCOUNT]);
  const routes = routeLines(takesServer(['route', 'list', '--model', MODEL]));
  if (routes[0]?.label !== KIE_ACCOUNT) fail(`route list after route set: ${JSON.stringify(routes)}`);
  const models = await api('GET', '/v1/models', { token: facts.adminToken });
  const caps = models.json.find((x) => (x.manifest?.id ?? x.id) === MODEL)?.caps ?? [];
  if (!caps.includes('return_last_frame')) fail(`with the Kie shape first the server offers caps [${caps.join(', ')}]`);
  // the app asks for the model list when it starts: closing and starting it is one models refresh
  const took = await closeApp(facts.A, 8000);
  if (took === null) fail('app A did not end within 8 s of closing its window');
  const A = facts.A = await startApp('a2', dataA, 9223);
  if (await A.ev(`document.querySelector('.auth-panel') !== null`)) fail('app A asked for a sign-in again');
  await openProject(A, 'Walk 3b');
  if (!(await A.wait(`(${cellFind('More')}) !== undefined`, 15000))) fail('the composer shows no More cell after the restart');
  await setLastFrame(A, true);
  await setDuration(A, 5);
  const g = await generate(A, 'A paper boat on a still pond');
  await waitDone(A, g.tile.id, 60000, 'the video with its last frame');
  const ms = Date.now() - g.t0;
  const row = await sentRow(dataA, g.tile.id);
  const sr = serverRow(row.server_id);
  if (sr.provider !== 'kie' || sr.params?.return_last_frame !== true) fail(`the server row: provider ${sr.provider}, params ${JSON.stringify(sr.params)}`);
  const lastOut = Number(psql(`SELECT count(*) FROM outputs WHERE generation_id = ${quoted(row.server_id)} AND kind = 'last_frame'`, DB));
  if (lastOut !== 1) fail(`the server keeps ${lastOut} last frame(s) for it`);
  await A.act(clickExpr(`.tile[data-id="${g.tile.id}"]`), 'the finished tile');
  if (!(await A.wait(`document.querySelector('.tile.sel')?.dataset.id === ${JSON.stringify(String(g.tile.id))} && document.querySelector('#dlBtn') !== null`, 10000))) fail('the Download button did not show');
  const downloads = join(dataA, 'downloads');
  const before = new Set(filesUnder(downloads));
  await A.act(clickExpr('#dlBtn'), 'Download');
  if (!(await A.wait(`document.querySelector('#dlBtn.done') !== null`, 30000))) fail('Download did not finish within 30 s');
  const added = await waitNode(() => {
    const f = filesUnder(downloads).filter((p) => !before.has(p) && !p.endsWith('.part'));
    return f.some((p) => p.toLowerCase().endsWith('_last.jpg')) && f.some((p) => p.toLowerCase().endsWith('.mp4')) ? f : null;
  }, 15000);
  if (!added) fail(`the downloads folder got: ${filesUnder(downloads).filter((p) => !before.has(p)).map((p) => p.slice(W.length + 1)).join(', ') || 'nothing'}`);
  const mp4 = added.find((p) => p.toLowerCase().endsWith('.mp4'));
  const jpg = added.find((p) => p.toLowerCase().endsWith('_last.jpg'));
  if (added.length !== 2 || jpg !== mp4.replace(/\.mp4$/i, '_last.jpg')) fail(`the download wrote ${added.map((p) => p.slice(W.length + 1)).join(', ')}`);
  const jpgBytes = readFileSync(jpg);
  if (jpgBytes.length < 100 || !(jpgBytes[0] === 0xff && jpgBytes[1] === 0xd8 && jpgBytes[2] === 0xff)) fail(`${jpg.slice(W.length + 1)} is ${jpgBytes.length} bytes and no JPEG`);
  const hex = row.server_id.replaceAll('-', '');
  const original = join(sp.media, 'original', hex.slice(0, 2), `${row.server_id}.mp4`);
  if (!existsSync(original) || !readFileSync(mp4).equals(readFileSync(original))) fail('the downloaded .mp4 is not the server original');
  await sleep(300);
  const shot = await A.shot(SHOTS[2]);
  await setLastFrame(A, false);
  const back = takesServer(['route', 'set', '--model', MODEL, '--account', STANDIN.account]);
  const routes2 = routeLines(takesServer(['route', 'list', '--model', MODEL]));
  if (!(routes2[0]?.label === STANDIN.account && routes2[0].provider === 'revana' && routes2[1]?.label === KIE_ACCOUNT)) fail(`route list at the end: ${JSON.stringify(routes2)}`);
  return `"${set}"; the server's caps became [${caps.join(', ')}]; app A closed (${took.toFixed(1)} s) and started again: no sign-in, "Save the last frame" under More, switched on; done ${secs(ms)} s after the press on kie, the server keeps its last frame; Download wrote ${mp4.slice(W.length + 1)} (${readFileSync(mp4).length} bytes, byte for byte the server original) and ${jpg.slice(W.length + 1)} (${jpgBytes.length} bytes, a JPEG); ${shot}; the switch off again; "${back}": route list has the Revana shape first again`;
}, { needs: [2] });

// 7
await step(7, async () => {
  const A = facts.A;
  const wrong = `wrong-${secret()}`; // generated here, never printed
  const r1 = takesServer(['provider', 'rotate-key', '--label', STANDIN.account], { TAKES_PROVIDER_KEY: wrong });
  const pid = readPids().server;
  const g = await generate(A, 'A green apple on a white plate');
  const t0 = Date.now();
  const fault = await waitNode(async () => accountOf(await overview(), STANDIN.account)?.last_fault === 'key refused', 45000, 500);
  if (!fault) fail(`the overview's account says last_fault ${JSON.stringify(accountOf(await overview(), STANDIN.account)?.last_fault)}`);
  const faultS = secs(Date.now() - t0);
  await sleep(3000);
  const row = await sentRow(dataA, g.tile.id);
  const queuedTile = await tileById(A, g.tile.id);
  const sr = serverRow(row.server_id);
  if (!(queuedTile.run && queuedTile.text.includes('Queued'))) fail(`the tile is not queued: "${queuedTile.text.trim()}"`);
  if (sr.state !== 0 || sr.account !== STANDIN.account) fail(`the server row: state ${sr.state} on ${sr.account}`);
  const r2 = takesServer(['provider', 'rotate-key', '--label', STANDIN.account], { TAKES_PROVIDER_KEY: STANDIN.key });
  const t1 = Date.now();
  await waitDone(A, g.tile.id, 150000, 'the video once the key was right');
  const doneS = secs(Date.now() - t1);
  if (readPids().server !== pid || !aliveAs(pid, 'takes-server.exe')) fail('the server was restarted');
  const acc = await waitNode(async () => { const a = accountOf(await overview(), STANDIN.account); return a.last_fault === null ? a : null; }, 15000, 500);
  if (!acc) fail(`last_fault is still ${JSON.stringify(accountOf(await overview(), STANDIN.account)?.last_fault)}`);
  const led = ledgerFor(row.server_id);
  if (!sameList(led.settles, [0.45])) fail(`ledger: ${led.seq.join('; ')}`);
  return `"${r1}" (a generated wrong key, through TAKES_PROVIDER_KEY); A's next video stayed queued (server state 0 on ${sr.account}) and the overview's account showed last_fault "key refused" ${faultS} s after the press; "${r2}" (the right key): done ${doneS} s later, same server process (PID ${pid}), last_fault null (key …${acc.key_last4}); ledger ${led.seq.join(', ')}`;
}, { needs: [2] });

// 8
await step(8, async () => {
  const A = facts.A;
  const pid = readPids().server;
  if (!aliveAs(pid, 'takes-server.exe')) fail('the server is not running');
  if (await A.ev(LABEL)) fail(`a label shows before the step: ${await A.ev(LABEL)}`);
  const stopped = run('node', [pgTool, 'stop']);
  if (stopped.status !== 0) fail(`Postgres did not stop: ${lastLine(stopped.stderr)}`);
  let trouble;
  let held;
  let shot;
  let serverUp;
  try {
    trouble = await watchLabel(A, 'Server trouble', 120000);
    if (trouble.at === null) fail(`Server trouble did not show within 120 s of stopping Postgres (labels seen: ${[...trouble.seen].join(', ') || 'none'})`);
    if (trouble.seen.has('Offline')) fail(`Offline showed while Postgres was stopped (labels seen: ${[...trouble.seen].join(', ')})`);
    if (trouble.label !== `Server trouble|${TROUBLE_TITLE}`) fail(`the label is "${trouble.label}"`);
    await sleep(300);
    shot = await A.shot(SHOTS[3]);
    serverUp = aliveAs(pid, 'takes-server.exe') && (await health());
    if (!serverUp) fail('the server process did not stay up while Postgres was stopped');
    held = await watchLabel(A, '__never__', 5000);
    if (held.seen.has('Offline') || held.label !== `Server trouble|${TROUBLE_TITLE}`) fail(`the label changed while Postgres was stopped: ${[...held.seen].join(', ')} (now "${held.label}")`);
  } finally {
    const started = run('node', [pgTool, 'start']);
    if (started.status !== 0) fail(`Postgres did not start again: ${lastLine(started.stderr)}`);
  }
  const gone = await watchLabel(A, null, 120000);
  if (gone.at === null) fail(`the label stayed after Postgres was back: "${gone.label}"`);
  stopServer();
  const off = await watchLabel(A, 'Offline', 35000);
  if (off.at === null) fail(`Offline did not show within 35 s of stopping the server (now "${off.label}")`);
  if (off.label !== `Offline|${OFFLINE_TITLE}`) fail(`the Offline label is "${off.label}"`);
  const t1 = Date.now();
  facts.serverPid = startServer();
  if (!(await waitNode(health, 30000, 300))) fail('the server did not answer after the restart');
  const back = await watchLabel(A, null, 90000);
  if (back.at === null) fail(`Offline stayed after the server came back: "${back.label}"`);
  return `pg.mjs stop with the server up: "Server trouble" (with its title) ${secs(trouble.at)} s later, no Offline before or for 5 s after it, the server process still up and its health answering; ${shot}; pg.mjs start: the label went ${secs(gone.at)} s later; the server stopped by its PID: Offline (with its title) ${secs(off.at)} s later; started again with the same environment: Offline gone ${secs(Date.now() - t1)} s later`;
}, { needs: [2] });

// 9 (ruling C9: B's request is kept queued by --max-in-flight 1 while A's #slow video runs)
await step(9, async () => {
  const A = facts.A;
  const B = facts.B;
  facts.maxInFlight = Number(psql(`SELECT max_in_flight FROM provider_accounts WHERE label = ${quoted(STANDIN.account)}`, DB));
  takesServer(['provider', 'set', '--label', STANDIN.account, '--max-in-flight', '1']);
  let disabled = false;
  try {
    const slow = await generate(A, 'A sailing boat on a calm sea #slow');
    const slowRow = await sentRow(dataA, slow.tile.id);
    facts.slow = slowRow.server_id;
    if (!(await waitNode(() => serverRow(slowRow.server_id).state === 1, 30000, 300))) fail("A's #slow video did not start running");
    const gb = await generate(B, 'A yellow bicycle against a white wall');
    const rowB = await sentRow(dataB, gb.tile.id);
    facts.cancelledB = rowB.server_id;
    await sleep(3000);
    const before = serverRow(rowB.server_id);
    if (before.state !== 0 || !sameUsd(before.held_usd ?? 0, 0.45)) fail(`B's request on the server: state ${before.state}, hold ${before.held_usd}`);
    const out = takesServer(['user', 'disable', '--email', people.b.email]);
    disabled = true;
    if (!/: \d+ sessions ended, 1 requests cancelled$/.test(out)) fail(`user disable said "${out}"`);
    const t0 = Date.now();
    if (!(await B.wait(SIGN_IN_SCREEN, 90000))) fail("B's app did not show the sign-in screen within 90 s");
    const signS = secs(Date.now() - t0);
    await sleep(300);
    const shot = await B.shot(SHOTS[4]);
    const after = serverRow(rowB.server_id);
    if (!(after.state === 4 && after.error_code === 'cancelled' && after.held_usd === null)) fail(`B's request after the switch: ${JSON.stringify({ state: after.state, error: after.error_code, held: after.held_usd })}`);
    const led = ledgerFor(rowB.server_id);
    if (!(led.rows.length === 2 && led.rows[0].kind === 'hold' && led.rows[1].kind === 'release' && led.rows[1].why === 'cancelled' && sameUsd(led.rows[1].amount_usd, 0.45))) fail(`B's ledger: ${led.seq.join('; ')}`);
    const on = takesServer(['user', 'enable', '--email', people.b.email]);
    disabled = false;
    await signIn(B, people.b);
    if (!(await B.wait(`document.querySelector('.auth-panel') === null`, 20000))) fail('B could not sign in again');
    await openProject(B, 'Walk 3b');
    const mine = rows(`SELECT id, state FROM generations WHERE user_id = (SELECT id FROM users WHERE email = ${quoted(people.b.email)}) AND project_id = ${quoted(facts.project)}`);
    const shown = await waitNode(async () => {
      const t = await B.tiles();
      return t.length === mine.length && t.some((x) => x.id === gb.tile.id && x.fail && x.text.trim() === 'Cancelled') ? t : null;
    }, 30000, 300);
    if (!shown) fail(`B sees ${(await B.tiles()).length} tile(s) (the server has ${mine.length} of B's)`);
    return `A's #slow video running and the account at --max-in-flight 1 (was ${facts.maxInFlight}): B's request stayed queued with a hold of 0.45; "${out}"; B's app showed the sign-in screen ${signS} s later; ${shot}; B's request: state 4 cancelled, no hold left, ledger ${led.seq.join(', ')}; "${on}"; B signed in again and sees ${shown.length} tiles, the server's ${mine.length} videos of B (${shown.filter(isDone).length} done, the cancelled one "Cancelled")`;
  } finally {
    if (disabled) takesServer(['user', 'enable', '--email', people.b.email]);
  }
}, { needs: [3] });

// 10 (fast-mode plan, Step W): a queued video cancelled from the preview
await step(10, async () => {
  const A = facts.A;
  {
    if (facts.maxInFlight === undefined) {
      facts.maxInFlight = Number(psql(`SELECT max_in_flight FROM provider_accounts WHERE label = ${quoted(STANDIN.account)}`, DB));
      takesServer(['provider', 'set', '--label', STANDIN.account, '--max-in-flight', '1']);
    }
    // a fresh #slow video of A holds the account's one place for 40 s, once the one from step 9 has left it
    const account = `(SELECT id FROM provider_accounts WHERE label = ${quoted(STANDIN.account)})`;
    if (!(await waitNode(() => psql(`SELECT count(*) FROM generations WHERE provider_account_id = ${account} AND state IN (0, 1, 5)`, DB) === '0', 90000, 500))) fail('the account still has a request queued or being made after 90 s');
    const slow = await generate(A, 'A lighthouse on a rocky coast #slow');
    const slowRow = await sentRow(dataA, slow.tile.id);
    if (!(await waitNode(() => serverRow(slowRow.server_id).state === 1, 30000, 300))) fail('the #slow video did not start running');
    const slowNote = `a #slow video of A running on the account at --max-in-flight 1`;
    const g = await generate(A, 'A cup of coffee on a saucer');
    const row = await sentRow(dataA, g.tile.id);
    await sleep(2000);
    const before = serverRow(row.server_id);
    if (before.state !== 0 || !sameUsd(before.held_usd ?? 0, 0.45)) fail(`the request on the server before Cancel: state ${before.state}, hold ${before.held_usd}`);
    const sel = await tileById(A, g.tile.id);
    if (!sel.sel || !(sel.run && sel.text.includes('Queued'))) fail(`the new tile is not selected and queued: ${JSON.stringify(sel)}`);
    if (!(await A.wait(`document.querySelector('#cancelBtn') !== null && (document.querySelector('.stage .st-msg')?.innerText ?? '').includes('Queued')`, 10000))) fail('the preview shows no Cancel button for the queued video');
    const t0 = Date.now();
    await A.act(clickExpr('#cancelBtn'), 'Cancel');
    const cancelled = await waitNode(async () => { const t = await tileById(A, g.tile.id); return t?.fail && t.text.trim() === 'Cancelled' ? t : null; }, 15000, 100);
    if (!cancelled) fail(`the tile says "${(await tileById(A, g.tile.id))?.text.trim()}"`);
    const tookS = secs(Date.now() - t0);
    if (cancelled.title !== 'This video was cancelled.') fail(`the cancelled tile's title is "${cancelled.title}"`);
    const after = serverRow(row.server_id);
    if (!(after.state === 4 && after.held_usd === null)) fail(`the request on the server after Cancel: state ${after.state}, hold ${after.held_usd}`);
    const led = ledgerFor(row.server_id);
    if (!(led.rows.length === 2 && led.rows[0].kind === 'hold' && led.rows[1].kind === 'release' && led.rows[1].why === 'cancelled' && sameUsd(led.rows[1].amount_usd, 0.45))) fail(`ledger: ${led.seq.join('; ')}`);
    const audit = Number(psql(`SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled' AND subject = ${quoted(row.server_id)}`, DB));
    if (audit !== 1) fail(`${audit} audit rows generation_cancelled for it`);
    await sleep(300);
    const shot = await A.shot(SHOTS[5]);
    return `${slowNote}; A's next request queued on the server with a hold of 0.45, selected, the preview says Queued with Cancel; Cancel pressed: the tile says "Cancelled" (title "${cancelled.title}") ${tookS} s later; server: state 4, no hold left; ledger ${led.seq.join(', ')}; 1 audit row generation_cancelled; ${shot}`;
  }
}, { needs: [2] });

// steps 9 and 10 held the account to one request at a time (C9): its own limit again, whatever they came to
if (facts.maxInFlight !== undefined) {
  try {
    const restored = takesServer(['provider', 'set', '--label', STANDIN.account, '--max-in-flight', String(facts.maxInFlight)]);
    console.log(`account: "${restored}" (--max-in-flight ${facts.maxInFlight} again)`);
  } catch (e) {
    console.log(`account: could not restore --max-in-flight ${facts.maxInFlight}: ${e.message}`);
  }
}

// 11
await step(11, async () => {
  await settled(150000);
  const ov = await overview();
  const settles = (email) => rows(`SELECT l.amount_usd::float8 AS amount_usd FROM usage_ledger l JOIN users u ON u.id = l.user_id
                                    WHERE l.kind = 'settle' AND u.email = ${quoted(email)} AND (l.at AT TIME ZONE 'UTC')::date = (now() AT TIME ZONE 'UTC')::date`).map((r) => r.amount_usd);
  const all = Number(psql(`SELECT count(*) FROM usage_ledger WHERE kind = 'settle'`, DB));
  const sa = settles(people.a.email);
  const sb = settles(people.b.email);
  const ua = userOf(ov, people.a.email);
  const ub = userOf(ov, people.b.email);
  if (!ua || !ub) fail('the overview does not list both editors');
  if (!sameUsd(ua.spent_day_usd, sumUsd(sa))) fail(`A: overview ${ua.spent_day_usd}, settle rows ${sumUsd(sa)}`);
  if (!sameUsd(ub.spent_day_usd, sumUsd(sb))) fail(`B: overview ${ub.spent_day_usd}, settle rows ${sumUsd(sb)}`);
  if (!sameUsd(ov.team.spent_day_usd, sumUsd([...sa, ...sb]))) fail(`team: overview ${ov.team.spent_day_usd}, A + B ${sumUsd([...sa, ...sb])}`);
  if (sa.length + sb.length !== all) fail(`${all} settle rows in all, ${sa.length + sb.length} of them today for A and B`);
  if (ua.held_usd !== 0 || ub.held_usd !== 0 || ov.team.held_usd !== 0) fail('a hold is still open');
  facts.linkC = takesServer(['invite', '--email', people.c.email, '--role', 'editor']);
  const joined = await api('POST', '/v1/invites/accept', { body: { token: inviteToken(facts.linkC), name: people.c.name, password: people.c.password, device: 'walk3b' } });
  if (joined.status !== 200 || joined.json?.user?.role !== 'editor') fail(`the third editor could not join (HTTP ${joined.status})`);
  const refused = await api('GET', '/v1/admin/overview', { token: joined.json.token });
  if (refused.status !== 403) fail(`an editor's token got HTTP ${refused.status} from the overview`);
  const none = await api('GET', '/v1/admin/overview');
  await api('DELETE', '/v1/sessions/current', { token: joined.json.token });
  return `nothing queued or being made; overview (admin token): A spent ${usd(ua.spent_day_usd)} today = ${sa.length} settle rows (${amounts(sa)}), B ${usd(ub.spent_day_usd)} = ${sb.length} rows (${amounts(sb)}), team ${usd(ov.team.spent_day_usd)} = A + B; no hold open; a third editor joined over HTTP: the overview answered HTTP ${refused.status} (${refused.json?.error?.code ?? refused.json?.code ?? 'no code'}) to that token, HTTP ${none.status} without one`;
}, { needs: [2, 3] });

// 12
await step(12, async () => {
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
        let all;
        try { all = d.prepare(`SELECT rowid AS __rowid, * FROM "${t.replaceAll('"', '""')}"`).all(); } catch { all = d.prepare(`SELECT * FROM "${t.replaceAll('"', '""')}"`).all(); }
        for (const r of all) {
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
}, { needs: [2, 3] });

// 13
await step(13, async () => {
  const statuses = [];
  for (let i = 1; i <= 31; i++) {
    const r = await api('POST', '/v1/sessions', { body: { email: `nobody-${i}-${tag}@walk3b.test`, password: secret(), device: 'walk3b' } });
    statuses.push(r.status);
  }
  if (statuses[30] !== 429) fail(`the 31st wrong sign-in answered HTTP ${statuses[30]} (all: ${statusRuns(statuses)})`);
  const [lock] = rows(`SELECT failures, round(extract(epoch FROM locked_until - now()))::int AS locked_s FROM login_ip_failures WHERE ip = '127.0.0.1'::inet`);
  if (!lock || lock.locked_s === null || lock.locked_s < 800) fail(`the address's row: ${JSON.stringify(lock)}`);
  const locked = await api('POST', '/v1/sessions', { body: { email: people.admin.email, password: people.admin.password, device: 'walk3b' } });
  if (locked.status !== 429) fail(`a right sign-in from the locked address answered HTTP ${locked.status}`);
  psql(`DELETE FROM login_ip_failures WHERE ip = '127.0.0.1'::inet`, DB);
  const ok = await api('POST', '/v1/sessions', { body: { email: people.admin.email, password: people.admin.password, device: 'walk3b' } });
  if (ok.status !== 200) fail(`after the row was removed a right sign-in answered HTTP ${ok.status}`);
  await api('DELETE', '/v1/sessions/current', { token: ok.json.token });
  return `31 wrong sign-ins over HTTP from 127.0.0.1 with 31 different emails answered ${statusRuns(statuses)}; the address's row: ${lock.failures} failures, locked for ${Math.round(lock.locked_s / 60)} more minutes; a right sign-in from it: HTTP ${locked.status}; the row removed with SQL: a right sign-in answered HTTP ${ok.status}`;
}, { needs: [1] });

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
console.log(`walk folders: ${existsSync(W) ? `could not remove ${W}` : 'dev-data/walk3b removed'}`);
console.log(`screenshots: ${shotLog.join('; ') || 'none'}`);

// 14
const parseBench = (out) => {
  const file = out.match(/report (.+\.json)/)?.[1] ?? '?';
  const lines = out.split(/\r?\n/).filter((l) => /^(PASS|FAIL) B\d/.test(l));
  return { report: file.split(/[\\/]/).pop(), lines };
};
if (skipSlow) report(14, false, 'not run (--skip-slow)');
else await step(14, async () => {
  const appDir = join(root, 'app');
  const warm = run('npm', ['run', 'bench'], { cwd: appDir, shell: true });
  const w = parseBench(warm.stdout);
  const meas = run('npm', ['run', 'bench'], { cwd: appDir, shell: true });
  const m = parseBench(meas.stdout);
  const passes = m.lines.filter((l) => l.startsWith('PASS')).length;
  if (meas.status !== 0 || passes !== 8) fail(`judged run exit ${meas.status}, ${passes}/8 pass: ${m.lines.filter((l) => l.startsWith('FAIL')).join('; ') || lastLine(meas.stderr)}`);
  return `first run ${w.report} (exit ${warm.status}, ${w.lines.filter((l) => l.startsWith('PASS')).length}/8 pass${w.lines.some((l) => l.startsWith('FAIL')) ? `; ${w.lines.filter((l) => l.startsWith('FAIL')).join('; ')}` : ''}); judged ${m.report}: ${m.lines.map((l) => l.replace(/^PASS /, '')).join(' | ')}`;
});

// 15. The stack's two processes go first (Windows will not let cargo rebuild a running takes-server.exe); Postgres
// stays up for the tests and afterwards (the owner's rule for this run), and takes_walk3b is dropped.
const projectProcesses = () => ['takes-server.exe', 'takes-standin.exe', 'takes-app.exe']
  .filter((im) => run('tasklist', ['/FI', `IMAGENAME eq ${im}`, '/FO', 'CSV', '/NH']).stdout.toLowerCase().includes(`"${im}"`));
const firstError = (text) => (text || '').split(/\r?\n/).find((l) => /^error/.test(l)) ?? lastLine(text);
function dropDatabase() {
  try {
    psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
    return psql(`SELECT count(*) FROM pg_database WHERE datname = '${DB}'`) === '0' ? `${DB} dropped` : `${DB} still there`;
  } catch (e) {
    return `could not drop ${DB}: ${e.message}`;
  }
}
const downNote = `stack processes: ${stopStack()}`;
await sleep(500);
const afterDown = projectProcesses();
if (skipSlow) {
  report(15, false, `not run (--skip-slow); ${downNote}`);
  if (run('node', [pgTool, 'start']).status === 0) console.log(`database: ${dropDatabase()}`);
} else await step(15, async () => {
  const notes = [downNote];
  if (afterDown.length) fail(`still running after the stack was stopped: ${afterDown.join(', ')}`);
  notes.push('then no takes-server.exe, takes-standin.exe or takes-app.exe ran');
  const pgUp = run('node', [pgTool, 'start']);
  if (pgUp.status !== 0) fail(`Postgres is not running for the tests: ${lastLine(pgUp.stderr)}`);
  try {
    const cargo = run('cargo', ['test', '--workspace', '--exclude', 'takes-app']);
    const sums = [...(cargo.stdout + cargo.stderr).matchAll(/test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored/g)];
    const passed = sums.reduce((n, x) => n + Number(x[2]), 0);
    const failedN = sums.reduce((n, x) => n + Number(x[3]), 0);
    const ignored = sums.reduce((n, x) => n + Number(x[4]), 0);
    const warnings = (cargo.stderr.match(/^warning:/gm) ?? []).length;
    if (cargo.status !== 0 || failedN > 0) fail(`cargo test exit ${cargo.status}, ${failedN} failed: ${firstError(cargo.stderr)}`);
    if (warnings) fail(`cargo test printed ${warnings} warning(s)`);
    notes.push(`cargo test --workspace --exclude takes-app: ${passed} passed, 0 failed, ${ignored} ignored, no warnings`);
    const npm = run('npm', ['test'], { cwd: join(root, 'app'), shell: true });
    const npmTests = npm.stdout.replace(/\x1b\[[0-9;]*m/g, '').match(/Tests\s+(\d+) passed/)?.[1];
    if (npm.status !== 0) fail(`npm test exit ${npm.status}: ${lastLine(npm.stdout)}`);
    notes.push(`npm test: ${npmTests} passed`);
    const lists = ['tools/pg/*.test.mjs', 'tools/dev/*.test.mjs', 'tools/walk/*.test.mjs', 'tools/walk3a/*.test.mjs', 'tools/walk3b/*.test.mjs', 'tools/sample-media/*.test.mjs', 'tools/release/*.test.mjs'];
    const node = run('node', ['--test', ...lists]);
    const np = node.stdout.match(/ℹ pass (\d+)/)?.[1];
    const nf = node.stdout.match(/ℹ fail (\d+)/)?.[1];
    if (node.status !== 0 || nf !== '0') fail(`node --test exit ${node.status}, ${nf} failed`);
    notes.push(`node --test (pg, dev, walk, walk3a, walk3b, sample-media, release): ${np} passed, 0 failed`);
  } finally {
    notes.push(`database: ${dropDatabase()}`);
  }
  const left = projectProcesses();
  if (left.length) fail(`still running at the end: ${left.join(', ')}`);
  const pgStatus = run('node', [pgTool, 'status']).stdout.trim();
  if (!pgStatus.startsWith('running')) fail(`Postgres is ${pgStatus} at the end`);
  if (ours().length) fail(`${ours().length} Credential Manager entr(y/ies) for ${SERVER.url} left`);
  notes.push(`at the end Postgres is ${pgStatus} (left running) and no takes-server.exe, takes-standin.exe or takes-app.exe runs; no Credential Manager entry for ${SERVER.url}`);
  return notes.join('; ');
});
if (!skipSlow && results.get(15) !== true) {
  // step 15 did not get to drop it
  try {
    if (psql(`SELECT count(*) FROM pg_database WHERE datname = '${DB}'`) !== '0') console.log(`database: ${dropDatabase()}`);
  } catch (e) {
    console.log(`database: ${e.message}`);
  }
}
console.log(`postgres: ${run('node', [pgTool, 'status']).stdout.trim()}`);

const bad = STEPS.filter((s) => results.get(s.id) !== true).length;
console.log(bad === 0 ? 'ALL PASS' : `${bad} FAILED`);
process.exit(bad === 0 ? 0 : 1);
