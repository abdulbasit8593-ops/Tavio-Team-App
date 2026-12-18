// Phase 2 walk-through. Run from the repository root: node tools/walk/walk.mjs
// Seeds a fresh small data set in dev-data/walk on every run (screenshots in dev-data/walk/screens), starts the release app with the simulator and a debugging port, drives the
// screens through the Chrome DevTools Protocol, saves window-only screenshots, checks closing the app while a
// request is running, and prints one PASS or FAIL line per step. Exit code 0 only when everything passed.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { STEPS, cdpCall, evalExpr, pageLoaded, waitUntil, clickExpr, clickText, typeExpr, walkPaths } from './lib.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const seedExe = join(root, 'target', 'release', 'takes-seed.exe');
const { walkDir, db, store, downloads, shots, profile } = walkPaths(root);
const shotScript = join(here, 'shot.ps1');
const PORT = 9223;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function fail(msg) {
  console.error(`FAIL ${msg}`);
  process.exit(1);
}
if (!existsSync(exe)) fail(`no app at ${exe} (build it with: npm run tauri build -- --no-bundle, in app/)`);

// 1. A fresh small data set on every run (Q37): data grown by earlier runs must not change any step.
rmSync(walkDir, { recursive: true, force: true });
if (existsSync(walkDir)) fail(`could not remove ${walkDir} (is a copy of the app still running on it?)`);
{
  mkdirSync(walkDir, { recursive: true });
  const args = ['--db', db, '--media', store, '--samples', join(root, 'dev-data', 'samples', 'samples.json'), '--items', '300'];
  const r = existsSync(seedExe)
    ? spawnSync(seedExe, args, { cwd: root, stdio: 'inherit' })
    : spawnSync('cargo', ['run', '--release', '-p', 'takes-devtools', '--bin', 'takes-seed', '--', ...args], { cwd: root, stdio: 'inherit' });
  if (r.status !== 0) fail('the seed failed');
}
rmSync(downloads, { recursive: true, force: true });
// A fresh web view profile every run: no saved drafts, tabs or view choices from an earlier run.
mkdirSync(downloads, { recursive: true });
mkdirSync(shots, { recursive: true });

// 2. Start the app.
const app = spawn(exe, ['--simulate', '--data', walkDir, '--db', db, '--media', store, '--downloads', downloads], {
  cwd: root,
  stdio: 'ignore',
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: profile, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
});
let appExited = false;
const exited = new Promise((r) => app.on('exit', (code) => { appExited = true; r(code); }));
app.on('error', (e) => fail(`could not start the app: ${e.message}`));
// Only the process started here (its PID) is ever stopped.
const stopApp = () => { if (!appExited) app.kill(); };
process.on('exit', stopApp);

// Removes the temporary web view profile once the app has exited (WebView2 may release its files late).
async function removeProfile() {
  for (let i = 0; i < 8; i++) {
    try { rmSync(profile, { recursive: true, force: true }); if (!existsSync(profile)) return; } catch { /* retry */ }
    await sleep(250);
  }
}

// 3. Connect to its page.
async function connect() {
  const end = Date.now() + 60000;
  while (Date.now() < end) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      const page = list.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
      if (page) {
        const sock = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((ok, no) => { sock.onopen = ok; sock.onerror = () => no(new Error('ws')); });
        return sock;
      }
    } catch { /* not up yet */ }
    await sleep(500);
  }
  return fail('the app page never appeared on the debugging port');
}
const ws = await connect();
const call = (m, p) => cdpCall(ws, m, p);
const ev = async (expression) => {
  const m = evalExpr(expression);
  const r = await call(m.method, m.params);
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
  return r.result.value;
};
if (!(await pageLoaded(ev))) fail('the app page never loaded');
await ev(waitUntil(`document.querySelector('.brand') !== null`, 30000));

async function shot(file) {
  const out = join(shots, file);
  const r = spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', shotScript, '-ProcessId', String(app.pid), '-Out', out], { encoding: 'utf8' });
  if (r.status === 0) return 'PrintWindow';
  // A black or failed PrintWindow picture: the page capture instead (the app's page only).
  const png = await call('Page.captureScreenshot', { format: 'png' });
  writeFileSync(out, Buffer.from(png.data, 'base64'));
  return `Page.captureScreenshot (PrintWindow: ${(r.stdout + r.stderr).trim().split('\n')[0]})`;
}

function countFiles(dir, ext) {
  if (!existsSync(dir)) return 0;
  let n = 0;
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) n += countFiles(p, ext);
    else if (name.toLowerCase().endsWith(ext)) n++;
  }
  return n;
}

let bad = 0;
const report = (ok, name, note = '') => {
  if (!ok) bad++;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${note ? ` - ${note}` : ''}`);
};

// 4. The steps.
for (const step of STEPS) {
  const notes = [];
  try {
    for (const expr of step.run) {
      const v = await ev(expr);
      if (v === false) throw new Error(`an action found nothing to act on: ${expr.slice(0, 120)}`);
    }
    const need = step.count ?? 1;
    const within = step.within ?? 10000;
    const test = `document.querySelectorAll(${JSON.stringify(step.expect)}).length >= ${need}${step.check ? ` && (${step.check})` : ''}`;
    if (!(await ev(waitUntil(test, within)))) throw new Error(`expected ${need} x ${step.expect}${step.check ? ' and the check' : ''} within ${within} ms`);
    await sleep(400); // let the layout settle before a picture
    if (step.files) {
      const dir = join(root, step.files.dir);
      const end = Date.now() + 15000;
      while (countFiles(dir, step.files.ext) < step.files.count && Date.now() < end) await sleep(250);
      const n = countFiles(dir, step.files.ext);
      if (n !== step.files.count) throw new Error(`${n} ${step.files.ext} file(s) under ${step.files.dir}, wanted ${step.files.count}`);
      notes.push(`${n} ${step.files.ext} under ${step.files.dir}`);
    }
    for (const expr of step.prep ?? []) await ev(expr);
    if (step.prep) await sleep(300);
    if (step.shot) notes.push(`${step.shot} by ${await shot(step.shot)}`);
    if (step.gone) {
      const t0 = Date.now();
      const ok = await ev(waitUntil(`document.querySelector(${JSON.stringify(step.gone.selector)}) === null`, step.gone.within));
      if (!ok) throw new Error(`${step.gone.selector} still on screen after ${step.gone.within} ms`);
      notes.push(`${step.gone.selector} gone after ${((Date.now() - t0) / 1000).toFixed(1)} s`);
    }
    for (const expr of step.after ?? []) await ev(expr);
    report(true, step.name, notes.join('; '));
  } catch (e) {
    let seen = '';
    try { seen = await ev(`'; page shows: ' + document.body.innerText.replace(/[ \t\r\n]+/g, ' ').slice(0, 240) + ' | tiles ' + document.querySelectorAll('.tile').length + ', rows ' + document.querySelectorAll('.row').length`); } catch { /* page gone */ }
    report(false, step.name, e.message + seen);
  }
}

// 5. Close the app while a request is running: the process must end within a few seconds and leave no half-written row.
try {
  await ev(clickText('.c-tabs button', 'Create video'));
  await ev(typeExpr('#prompt', 'A close-while-running request'));
  await ev(clickExpr('#genBtn'));
  await ev(clickExpr('#genBtn'));
  const running = await ev(waitUntil(`document.querySelector('.tile.run') !== null`, 3000));
  if (!running) throw new Error('no request was running when the app was closed');
  const t0 = Date.now();
  // Close the window (the same as the user's close button) of this process only.
  spawnSync('powershell.exe', ['-NoProfile', '-Command', `$p = Get-Process -Id ${app.pid} -ErrorAction SilentlyContinue; if ($p) { [void]$p.CloseMainWindow() }`]);
  const code = await Promise.race([exited, sleep(8000).then(() => 'timeout')]);
  const took = ((Date.now() - t0) / 1000).toFixed(1);
  if (code === 'timeout') throw new Error('the app did not end within 8 s of closing the window');
  await sleep(300);
  const d = new DatabaseSync(db, { readOnly: true });
  const integrity = d.prepare('pragma integrity_check').get().integrity_check;
  const rows = d.prepare('select state, proxy_hash, error_code from generations').all();
  const half = rows.filter((r) => r.state > 3 || (r.state === 2 && !r.proxy_hash) || (r.state === 3 && r.error_code == null));
  const inflight = rows.filter((r) => r.state < 2).length;
  d.close();
  if (integrity !== 'ok') throw new Error(`integrity_check says ${integrity}`);
  if (half.length) throw new Error(`${half.length} half-written row(s)`);
  report(true, 'close while a request is running', `process ended after ${took} s (exit ${code}); ${rows.length} rows, ${inflight} still queued or running, none half-written, integrity ok`);
} catch (e) {
  report(false, 'close while a request is running', e.message);
}

try { ws.close(); } catch { /* ignore */ }
stopApp();
if (!appExited) await Promise.race([exited, sleep(5000)]);
await removeProfile();
console.log(bad === 0 ? 'ALL PASS' : `${bad} FAILED`);
process.exit(bad === 0 ? 0 : 1);
