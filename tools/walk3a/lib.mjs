// The step list and pure helpers of the phase 3a walk-through. No files, no processes.

/** The thirteen steps, one PASS or FAIL line each. */
export const STEPS = [
  { id: 1, name: 'stack up on takes_walk3a; admin, stand-in route and two invites made with takes-server' },
  { id: 2, name: 'app A starts on its own data folder: the sign-in screen shows' },
  { id: 3, name: 'A joins with the invite: name shown, no project, keychain entry, no token on disk' },
  { id: 4, name: 'Generate: queued, running with a percentage, done within 60 s, selected and playing' },
  { id: 5, name: 'a #fail prompt fails with the real-person sentence' },
  { id: 6, name: 'Download: one .mp4, byte for byte the server original' },
  { id: 7, name: 'server stopped: queued and Offline; server back: done and Offline gone' },
  { id: 8, name: 'app closed while a video runs; the server finishes it; app back without sign-in, video plays' },
  { id: 9, name: 'editor B: own data folder, joins, added to Walk 3a with 0 videos, makes 1; overview counts each' },
  { id: 10, name: 'no cost and no provider word in either window or either local database' },
  { id: 11, name: 'S1 first sync at size: 50,000 rows into a fresh data folder' },
  { id: 12, name: 'npm run bench: B1 to B8 pass (after one warm-up run)' },
  { id: 13, name: 'all tests pass; stack down leaves none of this project\'s processes running' },
];

/** The screenshots, in the order they are taken. */
export const SHOTS = ['01-sign-in.png', '02-generating.png', '03-done.png', '04-refused.png', '05-offline.png', '06-second-editor.png'];

/** The token of an invite link: its last path part. */
export function inviteToken(link) {
  const parts = new URL(link).pathname.split('/').filter(Boolean);
  if (parts.length === 0) throw new Error('That is not an invite link.');
  return parts[parts.length - 1];
}

/** How many rows have each value of `key`. */
export function countBy(rows, key) {
  const out = {};
  for (const r of rows) out[r[key]] = (out[r[key]] ?? 0) + 1;
  return out;
}

/** Words that must never reach an editor (step 10). */
export const WORDS = ['$', 'revana', 'kie', 'standin', 'cost', 'price'];

/** Words that fail step 10 wherever they appear, even inside a longer word ("providercost", "priceless"). */
export const STRICT_WORDS = ['cost', 'price'];

const isWordChar = (c) => c !== undefined && /[\p{L}\p{N}_]/u.test(c);

/**
 * Every case-insensitive occurrence of each word in `text`: { word, index, context, boundary }. `boundary` is true
 * when the match counts as the word: it stands on its own (no letter, digit or _ right before or after it), or it is
 * `$` or one of `STRICT_WORDS`, which always count.
 */
export function findWords(text, words) {
  if (typeof text !== 'string' || text === '') return [];
  const low = text.toLowerCase();
  const hits = [];
  for (const word of words) {
    const w = word.toLowerCase();
    for (let i = low.indexOf(w); i >= 0; i = low.indexOf(w, i + 1)) {
      const boundary =
        STRICT_WORDS.includes(w) || !/[a-z0-9]/i.test(w) || (!isWordChar(text[i - 1]) && !isWordChar(text[i + w.length]));
      hits.push({ word, index: i, context: text.slice(Math.max(0, i - 20), i + w.length + 20), boundary });
    }
  }
  return hits;
}

/** Types into a React input (the native setter, then an input event); returns whether the input existed. */
export function typeInput(selector, text) {
  return `(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
}

/** The Windows Credential Manager target the app's keychain entry gets: `<server>|<user id>.<app name>`. */
export function credTarget(server, userId, appName) {
  return `${server}|${userId}.${appName}`;
}

/** The targets listed by `cmdkey /list` (the part after `target=`). */
export function cmdkeyTargets(output) {
  const out = [];
  for (const line of String(output).split(/\r?\n/)) {
    const m = /^\s*Target:\s*(?:[^:=]*:)?target=(.*?)\s*$/i.exec(line);
    if (m) out.push(m[1]);
  }
  return out;
}
