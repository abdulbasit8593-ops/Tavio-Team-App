// Helpers and the step list of the phase 2 walk-through. Pure: no files, no processes.
import path from 'node:path';

/**
 * Where the walk keeps everything (Q37): its data folder is removed and seeded again on every run, so data grown by
 * earlier runs can never change a step's outcome, and the screenshots go to dev-data/walk/screens, never over the
 * committed docs/phase2-screens/*.png.
 */
export function walkPaths(root) {
  const walkDir = path.win32.join(root, 'dev-data', 'walk');
  const at = (name) => path.win32.join(walkDir, name);
  return { walkDir, db: at('takes.db'), store: at('store'), downloads: at('downloads'), profile: at('webview'), shots: at('screens'), fresh: true };
}

/** One Chrome DevTools Protocol call over a WebSocket; resolves with the result of the message with the same id. */
let nextId = 1;
export function cdpCall(ws, method, params = {}) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    const onMessage = (ev) => {
      let msg;
      try { msg = JSON.parse(typeof ev.data === 'string' ? ev.data : String(ev.data)); } catch { return; }
      if (msg.id !== id) return;
      ws.removeEventListener('message', onMessage);
      ws.removeEventListener('close', onClose);
      if (msg.error) reject(new Error(`${method}: ${msg.error.message}`));
      else resolve(msg.result);
    };
    const onClose = () => {
      ws.removeEventListener('message', onMessage);
      reject(new Error(`${method}: the connection closed`));
    };
    ws.addEventListener('message', onMessage);
    ws.addEventListener('close', onClose);
    ws.send(JSON.stringify({ id, method, params }));
  });
}

/** The protocol message that evaluates an expression and waits for its promise. */
export function evalExpr(expression) {
  return { method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } };
}

/** A JS expression that resolves true as soon as `test` (a boolean expression) holds, false at the timeout. */
export function waitUntil(test, timeoutMs = 10000) {
  return `new Promise((resolve) => { const end = Date.now() + ${Number(timeoutMs)}; const tick = () => { let ok = false; try { ok = Boolean(${test}); } catch (e) { ok = false; } if (ok) resolve(true); else if (Date.now() > end) resolve(false); else setTimeout(tick, 50); }; tick(); })`;
}

/**
 * Resolves true once the page has left the about:blank it starts on, false at the timeout. The web view's debugging
 * target appears at about:blank and loads the app a moment later; that load destroys an evaluation still running in
 * about:blank, so one cut off by it is asked again. `ev` evaluates an expression in the page.
 */
export async function pageLoaded(ev, timeoutMs = 30000, everyMs = 100) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    try {
      if ((await ev(`location.href !== 'about:blank' && document.readyState !== 'loading'`)) === true) return true;
    } catch { /* cut off by the load: ask again */ }
    if (Date.now() > end) return false;
    await new Promise((r) => setTimeout(r, everyMs));
  }
}

/** A JS expression that resolves true when the selector matches, false at the timeout. */
export function waitFor(selector, timeoutMs = 10000) {
  return waitUntil(`document.querySelector(${JSON.stringify(selector)}) !== null`, timeoutMs);
}

/** A JS expression that clicks the first match and returns whether one existed. */
export function clickExpr(selector) {
  return `(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.click(); return true; })()`;
}

/** Clicks the first element matching the selector whose text contains `text`. */
export function clickText(selector, text) {
  return `(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.textContent.includes(${JSON.stringify(text)})); if (!el) return false; el.click(); return true; })()`;
}

/** Types into a React textarea (the native setter, then an input event). */
export function typeExpr(selector, text) {
  return `(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
}

/** Presses Escape on the page (closes an open menu). */
const ESC = `(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return true; })()`;

const count = (sel) => `document.querySelectorAll(${JSON.stringify(sel)}).length`;
const DONE_TILE = '.tile:not(.run):not(.fail)';

/**
 * The nine steps. Fields: name; run (expressions, each must return something truthy unless it is a pause);
 * expect (selector that must match); count (matches needed, default 1); within (ms, default 10000);
 * check (extra boolean expression that must become true within `within`); shot (file name or null);
 * prep (expressions run just before the shot); gone ({ selector, within }: nothing may match any more, tested after the shot);
 * files ({ dir, ext, count }: checked by walk.mjs on disk after the step); after (expressions run last).
 */
export const STEPS = [
  {
    name: 'projects page',
    run: [clickExpr('button.brand')],
    expect: '.pcard',
    shot: '01-projects.png',
  },
  {
    name: 'open Joint drops UGC',
    run: [clickExpr('button[aria-label="Open Joint drops UGC"]')],
    expect: '.tile',
    within: 20000,
    shot: '02-project.png',
  },
  {
    name: 'three generations run and finish',
    run: [typeExpr('#prompt', 'A woman holds a jar of cream, walk-through run'), clickExpr('#genBtn'), clickExpr('#genBtn'), clickExpr('#genBtn')],
    expect: '.tile.run',
    count: 3,
    within: 3000,
    shot: '03-generating.png',
    gone: { selector: '.tile.run', within: 60000 },
  },
  {
    name: 'a refused prompt fails',
    run: [`(window.__walk = { fail0: ${count('.tile.fail')} }, true)`, typeExpr('#prompt', 'A person on a street #fail'), clickExpr('#genBtn')],
    expect: '.tile.fail',
    within: 30000,
    check: `${count('.tile.fail')} > window.__walk.fail0`,
    shot: null,
  },
  {
    name: 'list view and back',
    run: [clickExpr('#viewBtn'), clickText('.pop .opt', 'List')],
    expect: '.row',
    shot: '04-list.png',
    after: [clickText('.pop .opt', 'Masonry'), ESC],
  },
  {
    name: 'filter hides failed',
    run: [clickExpr('#filterBtn'), clickExpr('button[aria-label="Hide failed"]')],
    expect: '.xchip',
    check: `[...document.querySelectorAll('.xchip')].some((c) => c.textContent.includes('Failed hidden')) && ${count('.tile.fail')} === 0`,
    shot: '05-filter.png',
    after: [ESC, clickText('button.link', 'Clear filters')],
  },
  {
    name: 'download a finished video',
    run: [clickExpr(DONE_TILE), clickExpr('#dlBtn')],
    expect: '#dlBtn.done',
    within: 20000,
    // the app names its Downloads folder after itself (productName in tauri.conf.json)
    files: { dir: 'dev-data/walk/downloads/Tavio Generator', ext: '.mp4', count: 1 },
    shot: '06-record.png',
    prep: [`(() => { const s = document.querySelector('.i-scroll'); if (s) s.scrollTop = s.scrollHeight; return true; })()`],
  },
  {
    name: 'reuse prompt and settings',
    run: [typeExpr('#prompt', 'placeholder'), clickExpr('#reuseBtn')],
    expect: '#prompt',
    check: `document.querySelector('#prompt').value !== 'placeholder' && document.querySelector('#prompt').value === document.querySelector('.d-prompt').textContent`,
    shot: null,
  },
  {
    name: 'edit video tab',
    run: [clickText('.c-tabs button', 'Edit video')],
    expect: '.cells .cell[disabled], .cells [disabled]',
    check: `[...document.querySelectorAll('.cells [disabled]')].some((c) => c.textContent.includes('Aspect ratio'))`,
    shot: '07-edit.png',
  },
];
