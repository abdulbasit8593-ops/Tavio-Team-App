// The step list and pure helpers of the manager walk-through (2026-11-14: the Manage page, invites by name, keys,
// routing by person, right-click Download, the name Tavio Generator). No files, no processes.
// The word check and the app-driving helpers are phase 3a's and 3b's, used unchanged.
import { findWords, WORDS } from '../walk3a/lib.mjs';

export { WORDS, STRICT_WORDS, findWords, typeInput, credTarget, cmdkeyTargets, inviteToken } from '../walk3a/lib.mjs';
export { ledgerOf, ledgerSeq, sameUsd, sumUsd } from '../walk3b/lib.mjs';

/**
 * `takes-server route list` lines (`3 Revana walk revana on`) as objects; a label may hold spaces (a manager names a
 * key in the app), the provider never does. Other lines are left out.
 */
export function routeEntries(text) {
  const out = [];
  for (const line of String(text).split(/\r?\n/)) {
    const m = /^(\d+) (.+) (\S+) (on|off)$/.exec(line.trim());
    if (m) out.push({ n: Number(m[1]), label: m[2], provider: m[3], on: m[4] === 'on' });
  }
  return out;
}

/** The ten steps (a to j of the plan), one PASS or FAIL line each. */
export const STEPS = [
  { id: 'a', name: 'stack up on takes_walk4 (stand-in addresses, a releases folder); an admin signs in in window A: the Manage button shows' },
  { id: 'b', name: 'Manage > People > Invite person (name as Slack shows it, Editor): the dialog shows the Slack message with both links' },
  { id: 'c', name: 'plain HTTP: the invite page greets the name with a Download button; /download gives the installer, and the 404 page when none is published' },
  { id: 'd', name: 'window B pastes the link: the join screen greets the name with no name field; a password signs in; no Manage button' },
  { id: 'e', name: 'Keys > Add key (Revana, "Revana walk"): listed with its last 4 and a balance; People > Change key puts the person on it' },
  { id: 'f', name: 'B makes a 5 s 480p video on "Revana walk"; A shows the person\'s and the key\'s Today spend equal to the ledger\'s settle' },
  { id: 'g', name: 'B right-clicks the finished tile: Download and Reuse; Download saves Tavio Generator/<project>/<date>_<time>_<short id>.mp4, byte for byte; the toast offers Show in folder' },
  { id: 'h', name: 'A switches the person off: window B shows the sign-in screen' },
  { id: 'i', name: 'no cost, price, key, $, provider or stand-in word in window B or its local database; A\'s Manage page shows money' },
  { id: 'j', name: 'clean up: both windows signed out and closed, no Credential Manager entry, stack stopped, takes_walk4 dropped, dev-data/walk4 removed' },
];

/** The window pictures (docs/manager-screens), in the order they are taken. */
export const SHOTS = ['01-invite.png', '02-join.png', '03-keys.png', '04-people.png', '05-tile-menu.png'];

/** Step i's words: phase 3a's list with the manager side's own (a key, a provider, the stand-in written with a dash). */
export const WORDS4 = [...WORDS, 'stand-in', 'key', 'provider'];

/**
 * A word hit that is SQL, not data: `key` in `PRIMARY KEY` or `FOREIGN KEY` of a table's definition (sqlite_master's
 * `sql` column). It says nothing about keys, so step i reports it as a note instead of failing.
 */
export function isSchemaSyntax(hit, column) {
  if (column !== 'sqlite_master.sql' || hit.word.toLowerCase() !== 'key') return false;
  return /\b(primary|foreign)\s+key\b/i.test(hit.context);
}

/**
 * Every hit of the step i words in `text`, split into the ones that fail and the notes, each note with why it does not
 * count: `inside` (part of a longer word) or `sql` (`isSchemaSyntax`).
 */
export function wordCheck(text, column = '') {
  const bad = [];
  const notes = [];
  for (const h of findWords(text, WORDS4)) {
    if (!h.boundary) notes.push({ ...h, why: 'inside', host: hostWord(text, h.index, h.word.length) });
    else if (isSchemaSyntax(h, column)) notes.push({ ...h, why: 'sql' });
    else bad.push(h);
  }
  return { bad, notes };
}

/** The notes of step i in one phrase: how many were SQL syntax and which words held the rest. */
export function notesPhrase(notes) {
  if (notes.length === 0) return 'no match inside a longer word either';
  const sql = notes.filter((n) => n.why === 'sql').length;
  const inside = notes.filter((n) => n.why !== 'sql');
  const words = [...new Set(inside.map((n) => n.host ?? n.context.trim()))];
  const parts = [];
  if (sql) parts.push(`${sql} "key" of PRIMARY KEY in table definitions`);
  if (inside.length) parts.push(`${inside.length} inside a longer word (${words.slice(0, 4).join(', ')})`);
  return `${notes.length} match(es) decided not to count: ${parts.join(', ')}`;
}

/** The whole word around a match (letters, digits and _), for the notes. */
export function hostWord(text, index, length) {
  let a = index;
  let b = index + length;
  while (a > 0 && /[\p{L}\p{N}_]/u.test(text[a - 1])) a--;
  while (b < text.length && /[\p{L}\p{N}_]/u.test(text[b])) b++;
  return text.slice(a, b);
}

/** Dollars as the Manage page writes them (lib/manage.ts `usd`): `$0.45`, `$1,040.05`, `—` for none. */
export function usdText(v) {
  if (v == null || !Number.isFinite(Number(v))) return '—';
  const n = Number(v);
  const text = Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return n < 0 ? `-$${text}` : `$${text}`;
}

/**
 * The name a download gets (app-core download.rs): `<YYYY-MM-DD>_<HHMM>_<id>.mp4`, the video's creation time
 * (seconds) at `offsetMin` minutes east of UTC, `<id>` the short id.
 */
export function downloadName(createdAtSec, offsetMin, id) {
  const d = new Date((Number(createdAtSec) + Number(offsetMin) * 60) * 1000);
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())}_${p(d.getUTCHours())}${p(d.getUTCMinutes())}_${id}.mp4`;
}

/** `text` with every copy of `token` replaced by dots (the pictures never show an invite token). */
export function maskToken(text, token) {
  if (!token) return String(text);
  return String(text).split(token).join('••••••••');
}

/**
 * What is wrong with the Slack message of an invite (an empty list when nothing): hello by name, the download link,
 * "open Tavio Generator and paste this link" with the invite link, how long the link works.
 */
export function inviteMessageProblems(message, { name, inviteUrl, downloadUrl }) {
  const lines = String(message).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const problems = [];
  if (lines[0] !== `Hello ${name}, you are invited to Tavio Generator.`) problems.push(`the first line is ${JSON.stringify(lines[0] ?? '')}`);
  if (!lines.some((l) => l.endsWith(downloadUrl) && /download/i.test(l))) problems.push('no line gives the download link');
  if (!lines.some((l) => l.includes('open Tavio Generator and paste this link') && l.endsWith(inviteUrl))) problems.push('no line says to open Tavio Generator and paste the invite link');
  if (!lines.some((l) => /^The link works for \d+ days?\.$/.test(l))) problems.push('no line says how long the link works');
  if (/\btakes\b/i.test(String(message).replace(/https?:\/\/\S+/g, ''))) problems.push('it says "Takes"');
  return problems;
}

/** The test releases folder's files: a dummy installer of the app's name and the `latest.json` that names it. */
export function releaseFiles(version, pubDate) {
  const installer = `Tavio_Generator_${version}_x64-setup.exe`;
  return {
    installer,
    latest: { version, notes: 'walk4 dummy installer', pub_date: pubDate, platforms: { 'windows-x86_64': { url: installer, signature: 'walk4-not-signed' } } },
  };
}

/** The file name of a `Content-Disposition: attachment; filename="..."` header, or null. */
export function attachmentName(header) {
  const m = /^\s*attachment\s*;\s*filename="([^"]+)"\s*$/i.exec(String(header ?? ''));
  return m ? m[1] : null;
}

/** The rows of the Manage page's People table as JSON (name, email and the cell texts, in the column order). */
export const PEOPLE_ROWS = `JSON.stringify([...document.querySelectorAll('table.mg-people tbody tr')].map((tr) => ({ name: tr.querySelector('.mg-who b')?.textContent ?? '', email: tr.querySelector('.mg-who small')?.textContent ?? '', off: tr.classList.contains('off'), cells: [...tr.children].map((td) => td.innerText.trim()) })))`;

/** The rows of the Keys table as JSON (label, masked key, default badge and the cell texts). */
export const KEY_ROWS = `JSON.stringify([...document.querySelectorAll('table.mg-keys tbody tr')].map((tr) => ({ label: tr.querySelector('.mg-who b')?.textContent ?? '', masked: tr.querySelector('.mg-who small')?.textContent ?? '', isDefault: tr.querySelector('.mg-badge') !== null, off: tr.classList.contains('off'), cells: [...tr.children].map((td) => td.innerText.trim()) })))`;

/** The People table's columns: Name, Role, Key, Today, This week, This month, All time, Status, actions. */
export const PEOPLE_COLUMNS = { role: 1, key: 2, today: 3, week: 4, month: 5, total: 6, status: 7 };

/** The Keys table's columns: Provider, Key, Status, Balance, People, Today, This week, This month, All time, actions. */
export const KEY_COLUMNS = { provider: 0, key: 1, status: 2, balance: 3, people: 4, today: 5, week: 6, month: 7, total: 8 };
