// The manager walk-through (2026-11-14: the Manage page, invites by name, keys, routing by person, right-click
// Download, the name Tavio Generator). Run from the repository root, after `npm run tauri build -- --no-bundle` in app/:
//   node tools/walk4/walk.mjs
// Makes the database `takes_walk4` and dev-data/walk4 again on every run, brings the development stack up on them
// (`--job-ms 4000`; the server's Revana and Kie addresses point at the stand-in, so "Add key" never reaches a real
// provider; a test releases folder with a dummy installer for /download), and drives two copies of the release app
// through the Chrome DevTools Protocol: window A (port 9223) is an admin made with `takes-server admin create`, window B
// (port 9224) the editor who joins with the invite A makes. Checks the server through Postgres (the admin password
// file) and the admin's own token, saves window-only pictures (PrintWindow) to docs/manager-screens/, prints one PASS
// or FAIL line per step (a to j) and exits 0 only when all pass.
// Only processes started here are stopped (the apps by their own windows, the stack's two by the PIDs it recorded);
// Postgres is left running. Every Credential Manager entry the run made is removed. Passwords live in this process
// only: never printed, written or put on a command line (the admin's reaches takes-server through its environment). The
// invite token is never printed, and the pictures show it as dots.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cdpCall, evalExpr, pageLoaded, waitUntil, clickExpr, clickText, typeExpr } from '../walk/lib.mjs';
import {
  STEPS, SHOTS, WORDS4, wordCheck, notesPhrase, usdText, downloadName, maskToken, inviteMessageProblems, releaseFiles, attachmentName,
  PEOPLE_ROWS, KEY_ROWS, PEOPLE_COLUMNS, KEY_COLUMNS, ledgerOf, ledgerSeq, sameUsd, sumUsd, routeEntries, typeInput,
  credTarget, cmdkeyTargets, inviteToken,
} from './lib.mjs';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { SERVER, STANDIN, devDatabaseUrl, serverEnv, stackPaths } from '../dev/lib.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const serverExe = join(root, 'target', 'debug', 'takes-server.exe');
const pgTool = join(root, 'tools', 'pg', 'pg.mjs');
const stackTool = join(root, 'tools', 'dev', 'stack.mjs');
const DB = 'takes_walk4';
const W = join(root, 'dev-data', 'walk4');
const dataA = join(W, 'a');
const dataB = join(W, 'b');
const releases = join(W, 'releases');
const shots = join(root, 'docs', 'manager-screens');
const shotScript = join(root, 'tools', 'walk', 'shot.ps1');
const sp = stackPaths(root);
const pgp = pgPaths(root);
const APP = JSON.parse(readFileSync(join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8')).productName;
const MODEL = STANDIN.model;
// The server's settings for this walk, given to `stack up` and to every takes-server command: a key a manager adds goes
// to the stand-in (both shapes answer on one address), and /download offers the test releases folder.
const WALK_ENV = { TAKES_REVANA_URL: STANDIN.api, TAKES_KIE_URL: STANDIN.api, TAKES_KIE_UPLOAD_URL: STANDIN.api, TAKES_RELEASES_DIR: releases };
const NAME = 'Sara Khan (walk)';
const KEY_LABEL = 'Revana walk';
const PROJECT = 'Walk 4';
const PROMPT = 'A woman holds a jar of cream at a plain table';
const VERSION = JSON.parse(readFileSync(join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8')).version;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const secret = () => randomBytes(18).toString('base64url'); // 24 letters, digits, - and _
const tag = randomBytes(4).toString('hex');
const people = {
  admin: { email: `admin-${tag}@walk4.test`, name: 'Walk Admin', password: secret() },
  sara: { email: `sara-${tag}@walk4.test`, name: NAME, password: secret() },
};

// ---------- small helpers ----------

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';
const secs = (ms) => (ms / 1000).toFixed(1);

function run(file, args, { env, cwd = root, shell = false, input } = {}) {
  const r = spawnSync(file, args, { cwd, shell, input, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: env ? { ...process.env, ...env } : process.env });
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

/** The rows of a query on takes_walk4, as JSON objects. */
const rows = (sql) => JSON.parse(psql(`SELECT coalesce(json_agg(t), '[]'::json) FROM (${sql}) t`, DB));

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
function uuid(id) {
  if (!UUID.test(String(id))) fail(`not a server id: ${JSON.stringify(id)}`);
  return id;
}
const quoted = (s) => `'${String(s).replaceAll("'", "''")}'`;

let srvEnv = null; // the environment of takes-server for takes_walk4, with WALK_ENV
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

const localRow = (data, id) => query(accountDb(data), 'SELECT id, server_id, short_id, state, created_at, downloaded, download_path FROM generations WHERE id = ?', id)[0];

/** The local row once the outbox has sent it (it has the server's id). */
async function sentRow(data, id, ms = 20000) {
  const r = await waitNode(() => { const x = localRow(data, id); return x?.server_id ? x : null; }, ms, 100);
  if (!r) fail(`request ${id} was not sent to the server within ${secs(ms)} s`);
  uuid(r.server_id);
  return r;
}

/** The server's row of a generation, with its account's label. */
function serverRow(id) {
  const [r] = rows(`SELECT g.id, g.state, g.short_id, g.provider, g.params, a.label AS account, g.provider_account_id
                      FROM generations g LEFT JOIN provider_accounts a ON a.id = g.provider_account_id WHERE g.id = ${quoted(uuid(id))}`);
  if (!r) fail(`the server has no generation ${id}`);
  return r;
}

const LEDGER_COLUMNS = `id, generation_id, kind, amount_usd::float8 AS amount_usd, provider, provider_account_id, detail->>'why' AS why`;
function ledgerFor(id) {
  const r = rows(`SELECT ${LEDGER_COLUMNS} FROM usage_ledger WHERE generation_id = ${quoted(uuid(id))} ORDER BY id`);
  return { ...(ledgerOf(r)[id] ?? { holds: [], releases: [], settles: [] }), seq: ledgerSeq(r, id), rows: r };
}
const sameList = (got, want) => got.length === want.length && got.every((v, i) => sameUsd(v, want[i]));
/** Today's settle rows (the budget day: UTC, the server's default TAKES_BUDGET_TZ) where `where` holds. */
const settlesToday = (where) => rows(`SELECT amount_usd::float8 AS amount_usd FROM usage_ledger
  WHERE kind = 'settle' AND ${where} AND (at AT TIME ZONE 'UTC')::date = (now() AT TIME ZONE 'UTC')::date`).map((r) => r.amount_usd);

const cmdkeyList = () => cmdkeyTargets(run('cmdkey', ['/list']).stdout);
const ours = () => cmdkeyList().filter((t) => t.startsWith(`${SERVER.url}|`));
/** The invite link with its token hidden, for a report line. */
const shown = (link) => link.replace(/\/invite\/[^/]+$/, '/invite/<token>');

// ---------- the apps ----------

const apps = [];
const shotLog = [];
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
  app.json = async (expr) => JSON.parse(await app.ev(expr));
  app.tiles = async () => app.json(`JSON.stringify([...document.querySelectorAll('.tile')].map((t) => ({ id: Number(t.dataset.id), run: t.classList.contains('run'), fail: t.classList.contains('fail'), sel: t.classList.contains('sel'), title: t.title, text: t.innerText })))`);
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

/** The native title of the app's main window (the name a person sees in the title bar and the task bar). */
function windowTitle(app) {
  return run('powershell.exe', ['-NoProfile', '-Command', `(Get-Process -Id ${app.pid} -ErrorAction SilentlyContinue).MainWindowTitle`]).stdout.trim();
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
  if (app.exitedAt) return 'had ended';
  const took = await closeApp(app, 8000);
  if (took !== null) return `closed its window, ended in ${took.toFixed(1)} s`;
  app.proc.kill(); // only the process started here
  await Promise.race([app.exited, sleep(5000)]);
  return 'did not end on its window\'s close; stopped by its own process handle';
}
// a walk that ends early never leaves an app it started
process.on('exit', () => { for (const a of apps) if (!a.exitedAt) try { a.proc.kill(); } catch { /* gone */ } });

const SIGN_IN_SCREEN = `document.querySelector('.auth-panel h1')?.textContent === 'Sign in'`;
const settingsOf = (data) => JSON.parse(readFileSync(join(data, 'settings.json'), 'utf8'));
const isDone = (t) => t && !t.run && !t.fail;
const clickExact = (selector, text) => `(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.textContent.trim() === ${JSON.stringify(text)}); if (!el) return false; el.click(); return true; })()`;
const ESC = `(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return true; })()`;

async function signIn(app, person) {
  if ((await app.ev(`document.querySelector('#authServer')?.value ?? ''`)) === '') await app.act(typeInput('#authServer', SERVER.url), 'server address');
  await app.act(typeInput('#authEmail', person.email), 'email');
  await app.act(typeInput('#authPassword', person.password), 'password');
  await app.act(clickExpr('.auth-panel button[type=submit]'), 'Sign in');
}

// ---------- the invite token in pictures ----------

/** Replaces the token in the page's text and inputs by dots (for a picture); returns how many places it changed. */
const MASK = (token) => `(() => { const t = ${JSON.stringify(token)}; const dots = '••••••••'; window.__walkMask = []; const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); for (let n = w.nextNode(); n; n = w.nextNode()) { if (n.nodeValue.includes(t)) { window.__walkMask.push([n, n.nodeValue, false]); n.nodeValue = n.nodeValue.split(t).join(dots); } } for (const el of document.querySelectorAll('input, textarea')) { if (el.value.includes(t)) { window.__walkMask.push([el, el.value, true]); el.value = el.value.split(t).join(dots); } } return window.__walkMask.length; })()`;
const UNMASK = `(() => { const list = window.__walkMask ?? []; for (const [n, v, input] of list) { if (input) n.value = v; else n.nodeValue = v; } window.__walkMask = []; return list.length; })()`;
const TOKEN_ON_PAGE = (token) => `document.body.innerText.includes(${JSON.stringify(token)}) || [...document.querySelectorAll('input, textarea')].some((el) => el.value.includes(${JSON.stringify(token)}))`;

/** A picture of the window with the invite token shown as dots; the page is put back afterwards. */
async function maskedShot(app, file, token) {
  for (let attempt = 1; attempt <= 3; attempt++) {
    const changed = await app.ev(MASK(token));
    if (changed === 0) fail(`${file}: the token is not on the page to hide`);
    if (await app.ev(TOKEN_ON_PAGE(token))) { await app.ev(UNMASK); continue; }
    const r = await app.shot(file);
    const leaked = await app.ev(TOKEN_ON_PAGE(token)); // the page drew it again while the picture was taken
    await app.ev(UNMASK);
    if (!leaked) return `${r}, the invite token shown as dots in ${changed} place(s)`;
    rmSync(join(shots, file), { force: true });
  }
  return fail(`${file}: could not take the picture without the invite token`);
}

// ---------- the composer (phase 3b's helpers) ----------

const cellFind = (label) => `[...document.querySelectorAll('#cells .cell')].find((b) => b.querySelector('small')?.textContent === ${JSON.stringify(label)})`;
const cellText = (label) => `(${cellFind(label)})?.querySelector('b')?.textContent ?? null`;
const clickCell = (label) => `(() => { const b = ${cellFind(label)}; if (!b) return false; b.click(); return true; })()`;
const popOpen = (label) => `document.querySelector(${JSON.stringify(`.pop[aria-label="${label}"]`)}) !== null`;

async function closePop(app, label) {
  await app.ev(ESC);
  if (await app.wait(`!(${popOpen(label)})`, 2000)) return;
  await app.act(clickCell(label), `the ${label} cell`);
  if (!(await app.wait(`!(${popOpen(label)})`, 3000))) fail(`the ${label} menu did not close`);
}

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

async function generate(app, prompt) {
  const before = new Set((await app.tiles()).map((t) => t.id));
  await app.act(typeExpr('#prompt', prompt), 'prompt');
  const t0 = Date.now();
  await app.act(clickExpr('#genBtn'), 'Generate');
  const tile = await waitNode(async () => (await app.tiles()).find((t) => !before.has(t.id)), 5000, 50);
  if (!tile) fail(`no new tile after Generate (prompt "${prompt}")`);
  return { tile, t0 };
}

const tileById = async (app, id) => (await app.tiles()).find((t) => t.id === id);

async function waitDone(app, id, ms, what) {
  const done = await waitNode(async () => {
    const t = await tileById(app, id);
    if (t?.fail) fail(`${what} failed: "${t.text.trim()}" (${t.title})`);
    return isDone(t);
  }, ms, 200);
  if (!done) fail(`${what} was not done within ${secs(ms)} s`);
}

/** The selected video in the preview is loaded (readyState >= 2) and plays (currentTime rises). */
async function playing(app) {
  const r = await app.json(`(async () => { const end = Date.now() + 20000; let v = null; while (Date.now() < end) { v = document.querySelector('.stage video'); if (v && v.readyState >= 2) break; await new Promise((r) => setTimeout(r, 100)); } if (!v) return JSON.stringify({ none: true }); const t0 = v.currentTime; await new Promise((r) => setTimeout(r, 1500)); return JSON.stringify({ rs: v.readyState, t0, t1: v.currentTime }); })()`);
  if (r.none) fail('no video element in the preview');
  if (!(r.rs >= 2 && r.t1 > r.t0)) fail(`the preview video did not play (readyState ${r.rs}, currentTime ${r.t0} -> ${r.t1})`);
  return `readyState ${r.rs}, currentTime ${r.t0.toFixed(2)} -> ${r.t1.toFixed(2)} s`;
}

// ---------- the Manage page ----------

const TAB = (name) => clickExact('.mg [role="tab"]', name);
const tabOn = (name) => `[...document.querySelectorAll('.mg [role="tab"]')].some((t) => t.textContent.trim() === ${JSON.stringify(name)} && t.getAttribute('aria-selected') === 'true')`;
const personRow = async (app, name) => (await app.json(PEOPLE_ROWS)).find((r) => r.name === name);
const keyRow = async (app, label) => (await app.json(KEY_ROWS)).find((r) => r.label === label);
const MENU_FOR = (name) => `.pop[aria-label="Menu for ${name}"]`;

/** Opens a person's row menu on the People tab. */
async function personMenu(app, name) {
  await app.act(clickExpr(`button[aria-label="More for ${name}"]`), `More for ${name}`);
  if (!(await app.wait(`document.querySelector(${JSON.stringify(MENU_FOR(name))}) !== null`, 5000))) fail(`the menu for ${name} did not open`);
}

/** Shows a tab of the Manage page; switching tabs reads its list again (People also reads the keys). */
async function showTab(app, name) {
  await app.act(TAB(name), `the ${name} tab`);
  const table = name === 'People' ? 'table.mg-people' : 'table.mg-keys';
  if (!(await app.wait(`${tabOn(name)} && document.querySelector(${JSON.stringify(table)}) !== null`, 15000))) fail(`the ${name} tab did not show its table`);
}

/** Polls the A window's table until `test(row)` holds for the row; the list is read again by switching tabs. */
async function rowUntil(app, tab, find, test, ms, what) {
  const other = tab === 'People' ? 'Keys' : 'People';
  const end = Date.now() + ms;
  for (;;) {
    const r = await find();
    if (r && test(r)) return r;
    if (Date.now() > end) fail(`${what}: the row is ${JSON.stringify(r)}`);
    await showTab(app, other);
    await showTab(app, tab);
    await sleep(500);
  }
}

// ---------- the stack ----------

/** Stops the stack's two processes by the PIDs `stack up` recorded (as `stack.mjs down` does), not Postgres. */
function stopStack() {
  const pids = readPids();
  const notes = [];
  if (!pids) return { notes: 'no recorded stack processes', pids: [] };
  for (const [name, image] of [['server', 'takes-server.exe'], ['standin', 'takes-standin.exe']]) {
    if (aliveAs(pids[name], image)) {
      run('taskkill', ['/PID', String(pids[name]), '/F']);
      notes.push(`${name} stopped (PID ${pids[name]})`);
    } else {
      notes.push(`${name} was not running`);
    }
  }
  rmSync(sp.pids, { force: true });
  return { notes: notes.join(', '), pids: [[pids.server, 'takes-server.exe'], [pids.standin, 'takes-standin.exe']] };
}

// ---------- the run ----------

const results = new Map();
const facts = { bTexts: [] }; // what later steps need: ids, links, tokens, apps, B's window texts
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
      try { seen += ` | app ${app.label} shows: ${maskToken((await app.text()).replace(/\s+/g, ' ').slice(0, 200), facts.token)}`; } catch { /* page gone */ }
    }
    const msg = e instanceof Fail ? e.message : `unexpected: ${e.stack ?? e.message}`;
    report(id, false, `${maskToken(msg, facts.token)}${seen}`);
  }
}

if (!existsSync(exe)) { console.error(`FAIL no app at ${exe} (build it with: npm run tauri build -- --no-bundle, in app/)`); process.exit(1); }
rmSync(W, { recursive: true, force: true });
if (existsSync(W)) { console.error(`FAIL could not remove ${W} (is a copy of the app still running on it?)`); process.exit(1); }
mkdirSync(W, { recursive: true });
mkdirSync(shots, { recursive: true });

// a
await step('a', async () => {
  // Google is never asked: the walk refuses a shell that would switch the Drive archive on.
  if (process.env.TAKES_GOOGLE_CLIENT_ID || process.env.TAKES_GOOGLE_CLIENT_SECRET) fail('TAKES_GOOGLE_CLIENT_ID or _SECRET is set in this shell; unset them first (this walk never talks to Google)');
  const pids = readPids();
  if (pids && (aliveAs(pids.server, 'takes-server.exe') || aliveAs(pids.standin, 'takes-standin.exe'))) {
    fail('the development stack is already running; stop it first with: node tools/dev/stack.mjs down');
  }
  const pg = run('node', [pgTool, 'up']);
  if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr)}`);
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
  psql(`CREATE DATABASE ${DB}`);
  // the test releases folder: a dummy installer of the app's name (not a program) and the latest.json that names it
  mkdirSync(releases, { recursive: true });
  const rel = releaseFiles(VERSION, new Date().toISOString());
  facts.installer = Buffer.concat([Buffer.from('MZ walk4 dummy installer, not a program\n'), randomBytes(64 * 1024)]);
  facts.installerName = rel.installer;
  writeFileSync(join(releases, rel.installer), facts.installer);
  writeFileSync(join(releases, 'latest.json'), JSON.stringify(rel.latest, null, 2));
  const up = run('node', [stackTool, 'up', '--job-ms', '4000', '--database', DB], { env: WALK_ENV });
  if (up.status !== 0) fail(`stack up failed: ${lastLine(up.stderr)}`);
  if (!up.stdout.includes(`and routed ${MODEL}`)) fail(`stack up did not add the stand-in accounts: ${lastLine(up.stdout)}`);
  facts.stackPids = readPids();
  srvEnv = { ...serverEnv(root, devDatabaseUrl(readAdminUrl(root), DB), readFileSync(sp.masterKey, 'utf8').trim()), ...WALK_ENV };
  const route = routeEntries(takesServer(['route', 'list', '--model', MODEL]));
  if (route.length !== 2) fail(`the route of ${MODEL} has ${route.length} accounts`);
  facts.routeBefore = route.map((r) => r.label);
  takesServer(['admin', 'create', '--email', people.admin.email, '--name', people.admin.name], { TAKES_ADMIN_PASSWORD: people.admin.password });
  const s = await api('POST', '/v1/sessions', { body: { email: people.admin.email, password: people.admin.password, device: 'walk4' } });
  if (s.status !== 200 || s.json?.user?.role !== 'admin') fail(`the admin could not sign in over HTTP (HTTP ${s.status})`);
  facts.adminToken = s.json.token;

  const A = facts.A = await startApp('a', dataA, 9223);
  if (!(await A.wait(`${SIGN_IN_SCREEN} && document.querySelector('#authServer')?.value === ${JSON.stringify(SERVER.url)}`, 20000))) fail('the sign-in screen did not show');
  if (await A.ev(`document.querySelector('.mg-top') !== null`)) fail('the Manage button shows before anyone signed in');
  await signIn(A, people.admin);
  if (!(await A.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(people.admin.name)}) && document.querySelector('.mg-top')?.textContent.trim() === 'Manage'`, 20000))) fail('the projects page with the Manage button did not show after signing in');
  const settings = settingsOf(dataA);
  if (settings.user?.role !== 'admin') fail(`A's settings say role ${settings.user?.role}`);
  facts.idAdmin = settings.user.id;
  const title = windowTitle(A);
  const docTitle = await A.ev('document.title');
  if (title !== APP || docTitle !== APP) fail(`window A's title is "${title}" (page "${docTitle}"), not "${APP}"`);
  return `database ${DB} dropped and made; dev-data/walk4 made again with a releases folder (latest.json naming ${rel.installer}, ${facts.installer.length} bytes); stack up --job-ms 4000 with TAKES_REVANA_URL, TAKES_KIE_URL and TAKES_KIE_UPLOAD_URL at the stand-in (${STANDIN.api}) and TAKES_RELEASES_DIR; route of ${MODEL}: ${facts.routeBefore.join(', ')}; admin made with takes-server admin create (password in its environment) and signed in in window A (port 9223): the projects page and the Manage button show; window title "${title}"`;
});

// b
await step('b', async () => {
  const A = facts.A;
  await A.act(clickExpr('.mg-top'), 'Manage');
  if (!(await A.wait(`document.querySelector('.mg h1')?.textContent === 'Manage' && ${tabOn('People')} && document.querySelector('table.mg-people') !== null`, 15000))) fail('the Manage page did not open on People');
  await A.act(clickText('.mg .p-head button', 'Invite person'), 'Invite person');
  if (!(await A.wait(`document.querySelector('#mgInviteName') !== null && document.querySelector('#mgInviteEmail') !== null`, 5000))) fail('the Invite person dialog did not open');
  await A.act(typeInput('#mgInviteName', NAME), 'name');
  await A.act(typeInput('#mgInviteEmail', people.sara.email), 'email');
  const role = await A.ev(`[...document.querySelectorAll('.mg-dlg [role="radio"]')].find((r) => r.getAttribute('aria-checked') === 'true')?.textContent.trim() ?? ''`);
  if (role !== 'Editor') fail(`the role chosen in the dialog is "${role}"`);
  await A.act(clickExpr('.mg-dlg button[type=submit]'), 'Create invite');
  if (!(await A.wait(`document.querySelector('.mg-dlg .mg-msg') !== null && document.querySelectorAll('.mg-dlg .mg-links dd').length === 2`, 15000))) fail('the dialog did not show the message for Slack');
  const made = await A.json(`JSON.stringify({ message: document.querySelector('.mg-dlg .mg-msg').textContent, links: [...document.querySelectorAll('.mg-dlg .mg-links dd')].map((d) => d.textContent.trim()), copy: [...document.querySelectorAll('.mg-dlg button')].some((b) => b.textContent.trim() === 'Copy') })`);
  const [inviteUrl, downloadUrl] = made.links;
  if (!/^http:\/\/127\.0\.0\.1:8787\/invite\/[A-Za-z0-9_-]{20,}$/.test(inviteUrl)) fail(`the invite link has an unexpected shape: ${shown(inviteUrl)}`);
  facts.token = inviteToken(inviteUrl);
  if (downloadUrl !== `${SERVER.url}/download`) fail(`the download link is ${downloadUrl}`);
  const problems = inviteMessageProblems(made.message, { name: NAME, inviteUrl, downloadUrl });
  if (problems.length) fail(`the Slack message: ${problems.join('; ')}`);
  if (!made.copy) fail('the dialog has no Copy button');
  const [inv] = rows(`SELECT name, role, used_at, revoked_at FROM invites WHERE email = ${quoted(people.sara.email)}`);
  if (!inv || inv.name !== NAME || inv.role !== 'editor' || inv.used_at !== null || inv.revoked_at !== null) fail(`the server's invite: ${JSON.stringify(inv)}`);
  await sleep(300);
  const shot = await maskedShot(A, SHOTS[0], facts.token);
  facts.inviteUrl = inviteUrl;
  facts.downloadUrl = downloadUrl;
  await A.act(clickExact('.mg-dlg button', 'Done'), 'Done');
  if (!(await A.wait(`document.querySelector('.mg-dlg') === null && [...document.querySelectorAll('.mg-invites tbody tr')].some((tr) => tr.querySelector('.mg-name')?.textContent === ${JSON.stringify(NAME)} && tr.innerText.includes(${JSON.stringify(people.sara.email)}) && tr.innerText.includes('Editor'))`, 10000))) fail('the open invites do not list the new invite');
  const lines = made.message.split(/\r?\n/).filter(Boolean);
  return `Manage opened on People; Invite person with the name "${NAME}", an email and role Editor; the dialog shows the message for Slack (${lines.length} lines: "${lines[0]}" / "${lines[1]}" / "${maskToken(lines[2], facts.token)}" / "${lines[3]}"), a Copy button and both links (${shown(inviteUrl)}, ${downloadUrl}); the server keeps the invite with that name, role editor; ${shot}; Done: the open invites list "${NAME}"`;
}, { needs: ['a'] });

// c
await step('c', async () => {
  const notes = [];
  // the invite page, as a browser gets it
  const page = await fetch(facts.inviteUrl);
  const html = await page.text();
  if (page.status !== 200 || !(page.headers.get('content-type') ?? '').startsWith('text/html')) fail(`GET /invite/<token> answered HTTP ${page.status} (${page.headers.get('content-type')})`);
  const hello = `Hello ${NAME}, you are invited to Tavio Generator.`;
  if (!html.includes(`<h1>${hello}</h1>`)) fail('the invite page does not greet the name');
  if (!html.includes(`<a class="button" href="${SERVER.url}/download">Download Tavio Generator</a>`)) fail('the invite page has no Download Tavio Generator button to /download');
  if (!html.includes("Then open Tavio Generator and paste this page's address.")) fail('the invite page does not say the next step');
  if (html.includes(facts.token)) fail('the invite page holds the token');
  if (/\btakes\b/i.test(html)) fail('the invite page says "Takes"');
  for (const [h, v] of [['cache-control', 'no-store'], ['referrer-policy', 'no-referrer'], ['x-frame-options', 'DENY']]) {
    if (page.headers.get(h) !== v) fail(`the invite page's ${h} is ${page.headers.get(h)}`);
  }
  notes.push(`GET /invite/<token>: HTTP 200, "${hello}", a "Download Tavio Generator" button to /download, "Then open Tavio Generator and paste this page's address.", no token in the page, no-store / no-referrer / DENY`);
  const bad = await fetch(`${SERVER.url}/invite/${randomBytes(24).toString('base64url')}`);
  const badHtml = await bad.text();
  if (bad.status !== 404 || !badHtml.includes('This invite link does not work any more. Ask your manager for a new one.')) fail(`a made-up token's page answered HTTP ${bad.status}`);
  notes.push('a made-up token: HTTP 404 "This invite link does not work any more. Ask your manager for a new one."');
  // the installer
  const dl = await fetch(`${SERVER.url}/download`);
  const bytes = Buffer.from(await dl.arrayBuffer());
  const name = attachmentName(dl.headers.get('content-disposition'));
  if (dl.status !== 200 || name !== facts.installerName) fail(`GET /download answered HTTP ${dl.status} with ${dl.headers.get('content-disposition')}`);
  if (!bytes.equals(facts.installer)) fail(`/download gave ${bytes.length} bytes that are not the installer of the releases folder`);
  notes.push(`GET /download: HTTP 200, attachment "${name}", ${bytes.length} bytes, byte for byte the releases folder's file`);
  // nothing published: latest.json moved away for a moment (the server reads it on each request)
  const latest = join(releases, 'latest.json');
  renameSync(latest, `${latest}.off`);
  try {
    const none = await fetch(`${SERVER.url}/download`);
    const noneHtml = await none.text();
    if (none.status !== 404 || !noneHtml.includes('No installer has been published yet.') || !(none.headers.get('content-type') ?? '').startsWith('text/html')) fail(`with no latest.json, /download answered HTTP ${none.status}`);
    notes.push('with latest.json moved away: HTTP 404, the page "No installer has been published yet."');
  } finally {
    renameSync(`${latest}.off`, latest);
  }
  const again = await fetch(`${SERVER.url}/download`);
  await again.arrayBuffer();
  if (again.status !== 200) fail(`with latest.json back, /download answered HTTP ${again.status}`);
  notes.push('latest.json back: HTTP 200 again');
  return notes.join('; ');
}, { needs: ['b'] });

// d
await step('d', async () => {
  const B = facts.B = await startApp('b', dataB, 9224);
  if (!(await B.wait(SIGN_IN_SCREEN, 20000))) fail('B: the sign-in screen did not show');
  await B.act(clickExpr('.auth-switch'), 'Join with an invite link');
  if (!(await B.wait(`document.querySelector('#authLink') !== null`, 5000))) fail('the join form did not open');
  if (!(await B.ev(`document.querySelector('#authName') !== null`))) fail('the join form has no name field before a link is pasted');
  await B.act(typeInput('#authLink', facts.inviteUrl), 'invite link');
  const greeted = `document.querySelector('.auth-welcome b')?.textContent === ${JSON.stringify(`Welcome, ${NAME}`)} && document.querySelector('#authName') === null && document.querySelector('#authConfirmPassword') !== null`;
  if (!(await B.wait(greeted, 10000))) fail('the join screen did not greet the invite\'s name');
  const welcome = await B.ev(`document.querySelector('.auth-welcome span')?.textContent ?? ''`);
  if (welcome !== `You join 127.0.0.1:8787 as ${people.sara.email}.`) fail(`the join screen says "${welcome}"`);
  await sleep(300);
  const shot = await maskedShot(B, SHOTS[1], facts.token);
  await B.act(typeInput('#authNewPassword', people.sara.password), 'password');
  await B.act(typeInput('#authConfirmPassword', people.sara.password), 'password again');
  await B.act(clickExpr('.auth-panel button[type=submit]'), 'Join');
  if (!(await B.wait(`document.querySelector('.who')?.textContent.includes(${JSON.stringify(NAME)}) && document.querySelector('.p-grid .empty') !== null`, 20000))) fail('B: the projects page did not show after joining');
  await sleep(1000);
  if (await B.ev(`document.querySelector('.mg-top') !== null || [...document.querySelectorAll('.topbar button')].some((b) => b.textContent.trim() === 'Manage')`)) fail('B shows a Manage button');
  const settings = settingsOf(dataB);
  if (settings.user?.role !== 'editor' || settings.user?.name !== NAME) fail(`B's settings: role ${settings.user?.role}, name ${settings.user?.name}`);
  facts.idSara = settings.user.id;
  const [u] = rows(`SELECT u.name, u.role, i.used_at IS NOT NULL AS used FROM users u JOIN invites i ON i.email = u.email WHERE u.email = ${quoted(people.sara.email)}`);
  if (!u || u.name !== NAME || u.role !== 'editor' || !u.used) fail(`the server's account: ${JSON.stringify(u)}`);
  const title = windowTitle(B);
  if (title !== APP) fail(`window B's title is "${title}"`);
  facts.bTexts.push(['B, the projects page after joining', await B.text()]);
  return `window B (port 9224, its own data folder): Join with an invite link, the link pasted: "Welcome, ${NAME}" / "${welcome}", no name field, "Choose a password" and "Type it again"; ${shot}; a password twice and Join: the projects page with "${NAME}" in the top bar, no Manage button; the server's account is named "${NAME}", role editor, the invite used; window title "${title}"`;
}, { needs: ['b'] });

// e
await step('e', async () => {
  const A = facts.A;
  await showTab(A, 'Keys');
  await A.act(clickText('.mg .p-head button', 'Add key'), 'Add key');
  if (!(await A.wait(`document.querySelector('#mgKeyLabel') !== null && document.querySelector('#mgKeyText') !== null`, 5000))) fail('the Add key dialog did not open');
  const provider = await A.ev(`[...document.querySelectorAll('.mg-dlg [role="radio"]')].find((r) => r.getAttribute('aria-checked') === 'true')?.textContent.trim() ?? ''`);
  if (provider !== 'Revana') fail(`the provider chosen in the dialog is "${provider}"`);
  if ((await A.ev(`document.querySelector('#mgKeyText').type`)) !== 'password') fail('the key field is not a password field');
  await A.act(typeInput('#mgKeyLabel', KEY_LABEL), 'label');
  await A.act(typeInput('#mgKeyText', STANDIN.key), 'key'); // the stand-in's own test key (tools/dev/lib.mjs)
  await A.act(clickExpr('.mg-dlg button[type=submit]'), 'Add key');
  if (!(await A.wait(`document.querySelector('.toast')?.textContent === 'Key added.'`, 15000))) fail(`no "Key added." (toast: "${await A.ev(`document.querySelector('.toast')?.textContent ?? ''`)}")`);
  if (!(await A.wait(`document.querySelector('#mgKeyLabel') === null`, 5000))) fail('the Add key dialog stayed open');
  const [acc] = rows(`SELECT id, provider, base_url, enabled, last_fault, key_last4 FROM provider_accounts WHERE label = ${quoted(KEY_LABEL)}`);
  if (!acc) fail(`the server has no account "${KEY_LABEL}"`);
  if (acc.base_url.replace(/\/+$/, '') !== STANDIN.api) fail(`the account was made at ${acc.base_url}, not the stand-in`);
  if (!(acc.provider === 'revana' && acc.enabled && acc.last_fault === null && acc.key_last4 === STANDIN.key.slice(-4))) fail(`the server's account: ${JSON.stringify({ ...acc, key_last4: undefined })}`);
  facts.keyId = uuid(acc.id);
  const [snap] = rows(`SELECT balance_usd::float8 AS balance_usd FROM provider_balance_snapshots WHERE provider_account_id = ${quoted(acc.id)} ORDER BY at DESC LIMIT 1`);
  if (!snap) fail('the server read no balance for the new key');
  const masked = `••••${STANDIN.key.slice(-4)}`;
  const row = await rowUntil(A, 'Keys', () => keyRow(A, KEY_LABEL), (r) => r.masked === masked && r.cells[KEY_COLUMNS.balance].includes(usdText(snap.balance_usd)), 15000, `the "${KEY_LABEL}" row`);
  if (row.cells[KEY_COLUMNS.provider] !== 'Revana' || row.cells[KEY_COLUMNS.status] !== 'On' || row.cells[KEY_COLUMNS.people] !== '0' || row.isDefault) fail(`the "${KEY_LABEL}" row: ${JSON.stringify(row.cells)}`);
  const route = routeEntries(takesServer(['route', 'list', '--model', MODEL])).map((r) => r.label);
  if (route.length !== 3 || route[2] !== KEY_LABEL) fail(`the route of ${MODEL} after Add key: ${route.join(', ')}`);
  await sleep(300);
  const shot = await A.shot(SHOTS[2]);
  // Change key of the person (the People tab reads its list again when it is shown: wait for the new person)
  const listed = await rowUntil(A, 'People', () => personRow(A, NAME), () => true, 15000, `${NAME} on the People tab`);
  if (listed.cells[PEOPLE_COLUMNS.key] !== 'Team default' || listed.cells[PEOPLE_COLUMNS.role] !== 'Editor') fail(`${NAME}'s row before Change key: ${JSON.stringify(listed.cells)}`);
  await personMenu(A, NAME);
  await A.act(clickExact(`${MENU_FOR(NAME)} .opt`, 'Change key'), 'Change key');
  if (!(await A.wait(`document.querySelector(${JSON.stringify(`${MENU_FOR(NAME)} h5`)})?.textContent === ${JSON.stringify(`Key for ${NAME}`)}`, 5000))) fail('the key list did not open');
  const choices = await A.json(`JSON.stringify([...document.querySelectorAll(${JSON.stringify(`${MENU_FOR(NAME)} .opt`)})].map((o) => ({ label: o.querySelector('span')?.textContent ?? '', on: o.classList.contains('on') })))`);
  if (!(choices[0]?.label === 'Team default' && choices[0].on && choices.some((c) => c.label === KEY_LABEL))) fail(`the key list: ${JSON.stringify(choices)}`);
  await A.act(`(() => { const o = [...document.querySelectorAll(${JSON.stringify(`${MENU_FOR(NAME)} .opt`)})].find((x) => x.querySelector('span')?.textContent === ${JSON.stringify(KEY_LABEL)}); if (!o) return false; o.click(); return true; })()`, KEY_LABEL);
  const person = await rowUntil(A, 'People', () => personRow(A, NAME), (r) => r.cells[PEOPLE_COLUMNS.key] === KEY_LABEL, 15000, `${NAME}'s row`);
  const [u] = rows(`SELECT provider_account_id FROM users WHERE email = ${quoted(people.sara.email)}`);
  if (u?.provider_account_id !== facts.keyId) fail(`the server has ${NAME} on ${u?.provider_account_id}`);
  return `Keys > Add key: Revana chosen, the key typed into a password field; "Key added."; the row "${KEY_LABEL}": ${row.cells[KEY_COLUMNS.provider]}, ${row.masked}, status ${row.cells[KEY_COLUMNS.status]}, balance ${row.cells[KEY_COLUMNS.balance].replace(/\s+/g, ' ')}, ${row.cells[KEY_COLUMNS.people]} people; the server made the account at the stand-in (${acc.base_url}), read a balance of ${usdText(snap.balance_usd)} and put it last in the route (${route.join(', ')}); ${shot}; People > More > Change key: the list offers Team default (ticked) and the keys; "${KEY_LABEL}" chosen: the row's key is "${person.cells[PEOPLE_COLUMNS.key]}" and the server has the person on it`;
}, { needs: ['d'] });

// f
await step('f', async () => {
  const A = facts.A;
  const B = facts.B;
  await B.act(clickExpr('#pNew'), 'New project');
  if (!(await B.wait(`document.querySelector('input[aria-label="Project name"]') !== null`, 5000))) fail('the New project form did not open');
  await B.act(typeInput('input[aria-label="Project name"]', PROJECT), 'project name');
  await B.act(clickText('.np-foot button', 'Create project'), 'Create project');
  if (!(await B.wait(`document.querySelector('#prompt') !== null && document.querySelector('#projSwitch')?.textContent.includes(${JSON.stringify(PROJECT)})`, 15000))) fail(`the project page of "${PROJECT}" did not open`);
  await setDuration(B, 5);
  const g = await generate(B, PROMPT);
  await waitDone(B, g.tile.id, 90000, 'the video');
  const doneS = secs(Date.now() - g.t0);
  const t = await tileById(B, g.tile.id);
  if (!t.sel) fail('the finished video is not selected');
  const play = await playing(B);
  const row = await sentRow(dataB, g.tile.id);
  const sr = serverRow(row.server_id);
  if (sr.state !== 2 || sr.account !== KEY_LABEL || sr.provider !== 'revana') fail(`the server row: state ${sr.state}, account ${sr.account}, provider ${sr.provider}`);
  if (sr.params?.duration !== 5 || sr.params?.resolution !== '480p') fail(`the server row was asked for ${JSON.stringify(sr.params)}`);
  const led = ledgerFor(row.server_id);
  if (!(led.holds.length === 1 && led.releases.length === 1 && led.settles.length === 1 && sameList(led.releases, led.holds))) fail(`ledger: ${led.seq.join('; ')}`);
  if (!led.rows.every((r) => r.provider_account_id === facts.keyId)) fail(`a ledger row is not on "${KEY_LABEL}": ${led.seq.join('; ')}`);
  const settle = led.settles[0];
  const saraToday = sumUsd(settlesToday(`user_id = (SELECT id FROM users WHERE email = ${quoted(people.sara.email)})`));
  const keyToday = sumUsd(settlesToday(`provider_account_id = ${quoted(facts.keyId)}`));
  const teamToday = sumUsd(settlesToday('true'));
  if (!(sameUsd(saraToday, settle) && sameUsd(keyToday, settle) && sameUsd(teamToday, settle))) fail(`settle ${settle}, but today: the person ${saraToday}, the key ${keyToday}, the team ${teamToday}`);
  // the manager's answers
  const pa = await api('GET', '/v1/admin/people', { token: facts.adminToken });
  const ka = await api('GET', '/v1/admin/keys', { token: facts.adminToken });
  const ps = pa.json?.people?.find((p) => p.email === people.sara.email);
  const ks = ka.json?.keys?.find((k) => k.label === KEY_LABEL);
  if (!(pa.status === 200 && ps && sameUsd(ps.spent_today_usd, Math.round(settle * 100) / 100) && sameUsd(pa.json.team.spent_today_usd, Math.round(settle * 100) / 100))) fail(`GET /v1/admin/people: HTTP ${pa.status}, the person ${ps?.spent_today_usd}, the team ${pa.json?.team?.spent_today_usd}`);
  if (!(ka.status === 200 && ks && sameUsd(ks.spent_today_usd, Math.round(settle * 100) / 100) && ks.people === 1)) fail(`GET /v1/admin/keys: HTTP ${ka.status}, the key ${ks?.spent_today_usd}, ${ks?.people} people`);
  // window A, refreshed (each tab reads its list again when shown)
  const want = usdText(settle);
  const key = await rowUntil(A, 'Keys', () => keyRow(A, KEY_LABEL), (r) => r.cells[KEY_COLUMNS.today] === want, 20000, `the "${KEY_LABEL}" row's Today`);
  const person = await rowUntil(A, 'People', () => personRow(A, NAME), (r) => r.cells[PEOPLE_COLUMNS.today] === want, 20000, `${NAME}'s Today`);
  const strip = await A.json(`JSON.stringify([...document.querySelectorAll('.mg-strip .mg-stat')].map((s) => [s.querySelector('small')?.textContent, s.querySelector('b')?.textContent]))`);
  if (strip[0]?.[0] !== 'Today' || strip[0][1] !== want) fail(`the team strip: ${JSON.stringify(strip)}`);
  await sleep(300);
  const shot = await A.shot(SHOTS[3]);
  facts.video = { localId: g.tile.id, serverId: row.server_id, shortId: sr.short_id, settle };
  facts.bTexts.push(['B, the project page with the finished video selected', await B.text()]);
  return `B made "${PROJECT}"; Duration 5s, Quality 480p; done ${doneS} s after the press, selected, ${play}; the server: state 2 on "${sr.account}" (${sr.provider}), asked for 5 s at 480p; ledger ${led.seq.join(', ')}, every row on "${KEY_LABEL}"; today's settle rows: the person ${want}, the key ${want}, the team ${want}; GET /v1/admin/people and /v1/admin/keys say the same (the key has 1 person); window A refreshed: Keys shows "${KEY_LABEL}" Today ${key.cells[KEY_COLUMNS.today]}, People shows ${NAME} Today ${person.cells[PEOPLE_COLUMNS.today]} and the team strip Today ${strip[0][1]}; ${shot}`;
}, { needs: ['e'] });

// g
await step('g', async () => {
  const B = facts.B;
  const { localId, serverId, shortId } = facts.video;
  const RIGHT_CLICK = `(() => { const tile = document.querySelector('.tile[data-id="${localId}"]'); if (!tile) return 'no tile'; const r = tile.getBoundingClientRect(); const x = Math.round(r.left + r.width / 2); const y = Math.round(r.top + r.height / 2); const at = document.elementFromPoint(x, y); if (!at || !tile.contains(at)) return 'the tile is covered'; at.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, view: window, button: 2, buttons: 2, clientX: x, clientY: y })); return 'ok'; })()`;
  const selBefore = await B.ev(`document.querySelector('.tile.sel')?.dataset.id ?? null`);
  const clicked = await B.ev(RIGHT_CLICK);
  if (clicked !== 'ok') fail(`the right-click: ${clicked}`);
  if (!(await B.wait(`document.querySelector('.tile-menu[role="menu"]') !== null`, 5000))) fail('no menu after the right-click');
  const menu = await B.json(`JSON.stringify((() => { const m = document.querySelector('.tile-menu[role="menu"]'); return { items: [...m.querySelectorAll('[role="menuitem"]')].map((b) => ({ text: b.textContent.trim(), disabled: b.disabled })), hint: m.querySelector('.hint')?.textContent ?? null, text: m.innerText }; })())`);
  if (!(menu.items.length === 2 && menu.items[0].text === 'Download' && !menu.items[0].disabled && menu.items[1].text === 'Reuse' && !menu.items[1].disabled && menu.hint === null)) fail(`the menu: ${JSON.stringify(menu)}`);
  if ((await B.ev(`document.querySelector('.tile.sel')?.dataset.id ?? null`)) !== selBefore) fail('the right-click changed the selection');
  facts.bTexts.push(['B, the right-click menu', menu.text]);
  await sleep(300);
  const shot = await B.shot(SHOTS[4]);
  if (!(await B.ev(`document.querySelector('.tile-menu[role="menu"]') !== null`))) fail('the menu closed while its picture was taken');
  const downloads = join(dataB, 'downloads');
  const before = new Set(filesUnder(downloads));
  await B.act(clickExact('.tile-menu [role="menuitem"]', 'Download'), 'Download');
  const offered = `(() => { const t = document.querySelector('.toast'); return t !== null && !t.hidden && t.textContent.startsWith('Saved to ') && t.querySelector('.toast-act')?.textContent === 'Show in folder'; })()`;
  if (!(await B.wait(offered, 30000))) fail(`no "Saved to ..." toast with Show in folder (toast: "${await B.ev(`document.querySelector('.toast')?.textContent ?? ''`)}")`);
  const toast = await B.json(`JSON.stringify((() => { const t = document.querySelector('.toast'); return { text: [...t.childNodes].filter((n) => n.nodeType === 3).map((n) => n.nodeValue).join(''), action: t.querySelector('.toast-act')?.textContent ?? null }; })())`);
  if (await B.ev(`document.querySelector('.tile-menu') !== null`)) fail('the menu stayed open after Download');
  facts.bTexts.push(['B, the toast after the download', `${toast.text} ${toast.action}`]);
  const added = await waitNode(() => {
    const f = filesUnder(downloads).filter((p) => !before.has(p) && !/[\\/]\.tmp-/.test(p));
    return f.some((p) => p.toLowerCase().endsWith('.mp4')) ? f : null;
  }, 15000);
  if (!added || added.length !== 1) fail(`the downloads folder got: ${(added ?? []).map((p) => relative(downloads, p)).join(', ') || 'nothing'}`);
  const file = added[0];
  const local = localRow(dataB, localId);
  if (local.short_id !== shortId) fail(`the local row's short id is ${local.short_id}, the server's ${shortId}`);
  const offsetMin = -new Date().getTimezoneOffset();
  const wantRel = join(APP, PROJECT, downloadName(local.created_at, offsetMin, shortId));
  if (relative(downloads, file) !== wantRel) fail(`the download is ${relative(downloads, file)}, not ${wantRel}`);
  const hex = serverId.replaceAll('-', '');
  const original = join(sp.media, 'original', hex.slice(0, 2), `${serverId}.mp4`);
  const got = readFileSync(file);
  if (!existsSync(original) || !got.equals(readFileSync(original))) fail('the downloaded .mp4 is not the server original');
  if (toast.text !== `Saved to ${dirname(file)}`) fail(`the toast says "${toast.text}"`);
  const marked = localRow(dataB, localId);
  if (!(marked.downloaded === 1 && marked.download_path === file)) fail(`the local row: downloaded ${marked.downloaded}, path ${marked.download_path}`);
  return `a right-click (a contextmenu event at the tile's middle, sent in the page) on the finished tile: a menu with Download (enabled) and Reuse, the selection unchanged; ${shot}; Download: the menu closed and the toast says "Saved to <downloads>\\${APP}\\${PROJECT}" with a "${toast.action}" button (not pressed: it opens Explorer); the file is <downloads>\\${wantRel} (the server's short id ${shortId}, the video's time in this computer's zone), ${got.length} bytes, byte for byte the server original; the local row is marked downloaded with that path (downloads folder: dev-data/walk4/b/downloads, through --downloads)`;
}, { needs: ['f'] });

// h
await step('h', async () => {
  const A = facts.A;
  const B = facts.B;
  await rowUntil(A, 'People', () => personRow(A, NAME), (r) => r.cells[PEOPLE_COLUMNS.status] === 'Active', 15000, `${NAME} on the People tab`);
  await personMenu(A, NAME);
  await A.act(clickExact(`${MENU_FOR(NAME)} .opt`, 'Switch off'), 'Switch off');
  const question = `Switch off ${NAME}? They cannot sign in until you switch them on.`;
  if (!(await A.wait(`document.querySelector('.mg-confirm p')?.textContent === ${JSON.stringify(question)}`, 5000))) fail('the one-line question did not show');
  const t0 = Date.now();
  await A.act(clickExact('.mg-confirm .btn', 'Switch off'), 'Switch off (confirm)');
  const person = await rowUntil(A, 'People', () => personRow(A, NAME), (r) => r.cells[PEOPLE_COLUMNS.status] === 'Switched off' && r.off, 15000, `${NAME}'s status`);
  if (!(await B.wait(SIGN_IN_SCREEN, 90000))) fail("B's app did not show the sign-in screen within 90 s");
  const signS = secs(Date.now() - t0);
  const [u] = rows(`SELECT u.disabled, (SELECT count(*) FROM sessions s WHERE s.user_id = u.id AND s.revoked_at IS NULL)::int AS live FROM users u WHERE u.email = ${quoted(people.sara.email)}`);
  if (!(u?.disabled === true && u.live === 0)) fail(`the server's account: ${JSON.stringify(u)}`);
  facts.bTexts.push(['B, the sign-in screen after the switch', await B.text()]);
  return `People > More > Switch off, "${question}" > Switch off: the row says "${person.cells[PEOPLE_COLUMNS.status]}"; window B showed the sign-in screen ${signS} s after the press; the server: switched off, no session left`;
}, { needs: ['f'] });

// i
await step('i', async () => {
  const bad = [];
  const notes = [];
  const look = (where, text, column = '') => {
    const r = wordCheck(text, column);
    for (const h of r.bad) bad.push(`${where}: "${h.word}" in ${JSON.stringify(h.context)}`);
    notes.push(...r.notes);
  };
  const B = facts.B;
  const texts = [...facts.bTexts];
  if (B && !B.exitedAt) texts.push(['B, now', await B.text()]);
  for (const [where, text] of texts) look(where, text);
  const dbPath = accountDb(dataB);
  if (!dbPath) fail("B's local database is not there");
  let cells = 0;
  let tables = 0;
  const d = new DatabaseSync(dbPath, { readOnly: true });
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
          look(`db B ${t}.${col} rowid ${r.__rowid ?? '?'}`, v, `${t}.${col}`);
        }
      }
    }
  } finally { d.close(); }
  if (bad.length) fail(`${bad.length} hit(s): ${bad.slice(0, 6).join('; ')}`);
  // the manager's page does show money
  const A = facts.A;
  const aText = await A.text();
  const want = usdText(facts.video?.settle);
  if (!(aText.includes('Team spend') || (await A.ev(`document.querySelector('.mg-strip[aria-label="Team spend"]') !== null`)))) fail("A's Manage page has no team spend");
  if (!aText.includes(want) || !aText.includes('$')) fail(`A's Manage page does not show ${want}`);
  const money = (aText.match(/\$[0-9,]+\.[0-9]{2}/g) ?? []).length;
  return `none of ${WORDS4.join(' ')} in ${texts.length} texts of window B (${texts.map((x) => x[0].replace(/^B, /, '')).join('; ')}) or in ${cells} text cells of ${tables} tables (sqlite_master included) of B's local database; ${notesPhrase(notes)}; window A's Manage page shows ${money} dollar figures, ${want} among them`;
}, { needs: ['g', 'h'] });

// j: sign out (removes each app's Credential Manager entry), close each window, the keychain, the stack, the database, the folder
await step('j', async () => {
  const notes = [];
  for (const app of apps.filter((a) => !a.exitedAt)) {
    let out = 'not asked';
    try { out = await app.invoke('sign_out'); } catch { /* page gone */ }
    notes.push(`app ${app.label}: sign_out ${String(out).startsWith('ERR') ? 'answered an error' : 'done'}, ${await stopApp(app)}`);
  }
  if (facts.adminToken) await api('DELETE', '/v1/sessions/current', { token: facts.adminToken }).catch(() => null);
  const removed = [];
  for (const id of [facts.idAdmin, facts.idSara].filter(Boolean)) {
    const t = credTarget(SERVER.url, id, APP);
    if (cmdkeyList().includes(t)) { run('cmdkey', [`/delete:${t}`]); removed.push(id === facts.idAdmin ? 'A' : 'B'); }
  }
  const left = ours();
  if (left.length) fail(`${left.length} Credential Manager entr(y/ies) for ${SERVER.url} left`);
  notes.push(removed.length ? `the entries of ${removed.join(' and ')} were still there after sign-out and were removed with cmdkey` : 'sign-out removed every entry');
  notes.push(`no Credential Manager entry for ${SERVER.url} (cmdkey /list)`);
  const stack = stopStack();
  notes.push(`stack: ${stack.notes}`);
  await sleep(500);
  const running = [...apps.filter((a) => !a.exitedAt).map((a) => `app ${a.label} (PID ${a.pid})`), ...stack.pids.filter(([pid, image]) => aliveAs(pid, image)).map(([pid, image]) => `${image} (PID ${pid})`)];
  if (running.length) fail(`still running: ${running.join(', ')}`);
  notes.push('no process this run started is running');
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`);
  if (psql(`SELECT count(*) FROM pg_database WHERE datname = '${DB}'`) !== '0') fail(`${DB} is still there`);
  notes.push(`${DB} dropped`);
  for (let i = 0; i < 20 && existsSync(W); i++) {
    try { rmSync(W, { recursive: true, force: true }); } catch { await sleep(500); }
  }
  if (existsSync(W)) fail(`could not remove ${W}`);
  notes.push('dev-data/walk4 removed');
  const pgStatus = run('node', [pgTool, 'status']).stdout.trim();
  if (!pgStatus.startsWith('running')) fail(`Postgres is ${pgStatus}`);
  notes.push(`Postgres ${pgStatus} (left running)`);
  return notes.join('; ');
});
console.log(`screenshots: ${shotLog.join('; ') || 'none'}`);

const bad = STEPS.filter((s) => results.get(s.id) !== true).length;
console.log(bad === 0 ? 'ALL PASS' : `${bad} FAILED`);
process.exit(bad === 0 ? 0 : 1);
