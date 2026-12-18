// The two checks of phase 2 that a page script cannot make (ruling P40): a real file drag onto the references card
// and onto the End slot, and the native file picker. Run from the repository root: node tools/walk/native.mjs
// It starts its own copy of the app on dev-data/walk (run tools/walk/walk.mjs once first to create it), drives the
// real mouse through tools/walk/native.ps1 (only ever over the app's own window) and prints PASS or FAIL lines.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cdpCall, evalExpr, waitUntil, clickExpr, clickText } from './lib.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const walkDir = join(root, 'dev-data', 'walk');
const profile = join(walkDir, 'webview-native');
const script = join(here, 'native.ps1');
const PORT = 9224;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const dropFile = join(root, 'dev-data', 'samples', 's01_p001.webp');
const pickFile = join(root, 'dev-data', 'samples', 's01_p002.webp');

if (!existsSync(join(walkDir, 'takes.db')) || !existsSync(dropFile) || !existsSync(pickFile)) {
  console.error('FAIL run tools/walk/walk.mjs first (dev-data/walk) and make sure dev-data/samples exists');
  process.exit(1);
}
rmSync(profile, { recursive: true, force: true });
mkdirSync(profile, { recursive: true });

const app = spawn(exe, ['--simulate', '--data', walkDir, '--db', join(walkDir, 'takes.db'), '--media', join(walkDir, 'store'), '--downloads', join(walkDir, 'downloads')], {
  cwd: root,
  stdio: 'ignore',
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: profile, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
});
let gone = false;
app.on('exit', () => { gone = true; });
const stop = () => { if (!gone) app.kill(); }; // only the process started here
process.on('exit', stop);

// Removes the temporary web view profile once the app has exited (WebView2 may release its files late).
async function removeProfile() {
  for (let i = 0; i < 8; i++) {
    try { rmSync(profile, { recursive: true, force: true }); if (!existsSync(profile)) return; } catch { /* retry */ }
    await sleep(250);
  }
}

let ws;
for (const end = Date.now() + 60000; Date.now() < end && !ws; await sleep(500)) {
  try {
    const page = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
    if (page) {
      ws = new WebSocket(page.webSocketDebuggerUrl);
      await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error('ws')); });
    }
  } catch { ws = undefined; }
}
if (!ws) { console.error('FAIL no page on the debugging port'); process.exit(1); }
const ev = async (expression) => {
  const m = evalExpr(expression);
  const r = await cdpCall(ws, m.method, m.params);
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
  return r.result.value;
};

let bad = 0;
const report = (ok, name, note = '') => { if (!ok) bad++; console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${note ? ` - ${note}` : ''}`); };
const TIMEOUT = 30000;
// One helper call with a time limit. On a timeout the helper is killed, a held mouse button is released and the
// result says so (status 1), so the step fails instead of blocking the script.
const run = (file, args) => {
  const r = spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', file, '-ProcessId', String(app.pid), ...args], { encoding: 'utf8', timeout: TIMEOUT });
  if (r.error) {
    spawnSync('powershell.exe', ['-NoProfile', '-Command', "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);' -Name M -Namespace W; [W.M]::mouse_event(4,0,0,0,[UIntPtr]::Zero)"], { timeout: 10000 });
    return { status: 1, stdout: r.stdout ?? '', stderr: `${r.stderr ?? ''} the helper timed out after ${TIMEOUT / 1000} s` };
  }
  return r;
};
const ps = (...args) => run(script, args);
const centre = (sel) => ev(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);

// A page call that gives up after 10 s (a stuck drag can leave the page unresponsive).
const evT = (x) => Promise.race([ev(x), sleep(10000).then(() => { throw new Error('the page did not answer within 10 s'); })]);
const why = (r) => [r.stdout.trim().split(/\r?\n/).join('; '), r.stderr.trim().split(/\r?\n/)[0]].join(' ').trim();

try {
  await ev(waitUntil(`document.querySelector('.brand') !== null`, 30000));
  await ev(clickExpr('button[aria-label="Open Joint drops UGC"]'));
  await ev(waitUntil(`document.querySelector('#composer') !== null`, 20000));
  await ev(clickText('.c-tabs button', 'Create video'));
  await ev(clickText('#modeSeg button', 'Frames'));
  await ev(waitUntil(`document.querySelector('[data-drop="start"]') !== null`, 5000));
  await sleep(500);

  // 0. P31: a popover that opens beside the composer (the Duration cell) sits to the right of it, 8 px away.
  await ev(clickText('.cells button', 'Duration'));
  const placed = await ev(waitUntil(`document.querySelector('.pop') !== null`, 5000));
  await sleep(400);
  const geo = placed ? await ev(`(() => { const c = document.getElementById('composer').getBoundingClientRect(); const p = document.querySelector('.pop').getBoundingClientRect(); return { gap: Math.round(p.left - c.right), top: Math.round(p.top), bottom: Math.round(p.bottom), vh: innerHeight, right: Math.round(p.right), vw: innerWidth }; })()`) : null;
  const inside = geo !== null && geo.top >= 0 && geo.bottom <= geo.vh && geo.right <= geo.vw;
  const sh = run(join(here, 'shot.ps1'), ['-Out', join(root, 'docs', 'phase2-screens', '08-popover.png')]);
  report(geo !== null && Math.abs(geo.gap - 8) <= 2 && inside && sh.status === 0, 'popover beside the composer', geo ? `gap ${geo.gap} px, inside the window: ${inside}, 08-popover.png` : 'no popover');
  await ev(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await sleep(300);

  // 1. The native file picker, opened once from the Start slot.
  await ev(clickExpr('[data-drop="start"]'));
  const p = ps('-Mode', 'pick', '-Path', pickFile);
  const ok1 = p.status === 0 && (await ev(waitUntil(`document.querySelector('[data-drop="start"].filled') !== null`, 10000)));
  report(ok1, 'native file picker (Start slot)', why(p));

  // 2. A real drag onto the End slot.
  const c2 = await centre('[data-drop="end"]');
  const d2 = ps('-Mode', 'drop', '-Path', dropFile, '-X', String(c2.x), '-Y', String(c2.y));
  let ok2 = false;
  try { ok2 = d2.status === 0 && (await evT(waitUntil(`document.querySelector('[data-drop="end"].filled') !== null`, 8000))); } catch (e) { d2.stderr += ` ${e.message}`; }
  report(ok2, 'real file drag onto the End slot', ok2 ? 'End filled' : why(d2));

  // 3. A real drag onto the references card.
  let ok3 = false;
  let d3 = { status: 1, stdout: '', stderr: '' };
  try {
    await evT(clickText('#modeSeg button', 'References'));
    await sleep(500);
    const before = await evT(`document.querySelectorAll('#refsCard .ref').length`);
    const c1 = await evT(`(() => { const r = document.querySelector('#refsCard').getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);
    d3 = ps('-Mode', 'drop', '-Path', dropFile, '-X', String(c1.x), '-Y', String(c1.y));
    ok3 = d3.status === 0 && (await evT(waitUntil(`document.querySelectorAll('#refsCard .ref').length > ${before}`, 8000)));
  } catch (e) { d3.stderr += ` ${e.message}`; }
  report(ok3, 'real file drag onto the references card', ok3 ? 'a reference was added' : why(d3));
} catch (e) {
  report(false, 'native checks', e.message);
}

try { ws.close(); } catch { /* ignore */ }
stop();
if (!gone) await Promise.race([new Promise((r) => app.on('exit', r)), sleep(5000)]);
await removeProfile();
console.log(bad === 0 ? 'ALL PASS' : `${bad} FAILED`);
process.exit(bad === 0 ? 0 : 1);
