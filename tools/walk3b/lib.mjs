// The step list and pure helpers of the phase 3b walk-through. No files, no processes.
// The word lists and the app-driving helpers are phase 3a's (tools/walk3a/lib.mjs), used unchanged.
export { WORDS, STRICT_WORDS, findWords, typeInput, credTarget, cmdkeyTargets, inviteToken, countBy } from '../walk3a/lib.mjs';

/** The fifteen steps, one PASS or FAIL line each: Task 24's fourteen, with the Cancel step (fast-mode plan, Step W) as 10. */
export const STEPS = [
  { id: 1, name: 'stack up on takes_walk3b with two providers: route list has the Revana shape first, the Kie shape second; admin and two invites' },
  { id: 2, name: 'A makes a 5 s 480p video: done and plays; ledger hold 0.45, release, settle 0.45' },
  { id: 3, name: 'person limit 1.00 a day: one more passes (0.90 today), the next tile says the sentence and has no ledger row; B still makes one' },
  { id: 4, name: 'team limit at spent + 0.50: one more passes for B, the next of A says the team sentence' },
  { id: 5, name: 'fallback: a busy first provider ends on kie (hold, release, hold, release, settle; audit rerouted); a time-out is never sent to kie' },
  { id: 6, name: 'kie first: "Save the last frame" under More after a models refresh; Download writes the .mp4 and _last.jpg' },
  { id: 7, name: 'a wrong key: the next video waits, last_fault "key refused"; the right key: done with no restart, last_fault null' },
  { id: 8, name: 'Postgres stopped: Server trouble, not Offline; Postgres back: the label goes; server stopped: Offline; server back' },
  { id: 9, name: 'B switched off with one queued request: sign-in screen, request cancelled and its hold released; switched on: B signs in and sees the videos' },
  { id: 10, name: 'Cancel: a video queued behind a #slow one is cancelled in the preview; the tile says Cancelled and the hold is released' },
  { id: 11, name: 'overview: spent today per person and for the team equal the settle rows; an editor\'s token is refused' },
  { id: 12, name: 'no cost, price or provider word in either window or either local database' },
  { id: 13, name: 'sign-in limit: the 31st wrong sign-in from one address is 429; the row removed, a right sign-in works' },
  { id: 14, name: 'npm run bench twice: the judged second run passes B1 to B8' },
  { id: 15, name: 'stack down, all tests pass, takes_walk3b dropped; nothing of this project runs but Postgres; no keychain entry left' },
];

/** The window pictures, in the order they are taken. */
export const SHOTS = ['01-done.png', '02-over-limit.png', '03-last-frame.png', '04-server-trouble.png', '05-switched-off.png', '06-cancelled.png'];

/** The refusals an editor reads (3b plan, Copy table); none holds a figure. */
export const SENTENCES = {
  personDay: 'You have reached your limit for today. Ask your manager.',
  personMonth: 'You have reached your limit for this month. Ask your manager.',
  teamDay: 'Your team has reached its limit for today. Ask your manager.',
  teamMonth: 'Your team has reached its limit for this month. Ask your manager.',
};

const KINDS = { hold: 'holds', release: 'releases', settle: 'settles' };

const amount = (v) => {
  const n = typeof v === 'number' ? v : Number(v);
  if (!Number.isFinite(n)) throw new Error(`not an amount: ${JSON.stringify(v)}`);
  return n;
};

/** Rows in ledger order: by `id` when the rows have one, else as given. */
const ordered = (rows) => (rows.every((r) => r.id !== undefined) ? [...rows].sort((a, b) => Number(a.id) - Number(b.id)) : [...rows]);

/**
 * Ledger rows (`usage_ledger`: generation_id, kind, amount_usd, and id for the order) grouped per generation into
 * `{ holds, releases, settles }`, each the amounts in ledger order. A kind other than those three is refused.
 */
export function ledgerOf(rows) {
  const out = {};
  for (const r of ordered(rows)) {
    const key = KINDS[r.kind];
    if (!key) throw new Error(`a ledger row of kind ${r.kind}`);
    const g = (out[r.generation_id] ??= { holds: [], releases: [], settles: [] });
    g[key].push(amount(r.amount_usd));
  }
  return out;
}

/** One generation's rows in ledger order as words: `hold revana 0.45`, `release revana 0.45 (rerouted)`. */
export function ledgerSeq(rows, generationId) {
  return ordered(rows.filter((r) => r.generation_id === generationId)).map(
    (r) => `${r.kind}${r.provider ? ` ${r.provider}` : ''} ${amount(r.amount_usd).toFixed(2)}${r.why ? ` (${r.why})` : ''}`,
  );
}

/** Two amounts in USD are the same to the micro-dollar (`numeric(12,6)`). */
export const sameUsd = (a, b) => Math.abs(amount(a) - amount(b)) < 5e-7;

/** The sum of amounts in USD, kept to six decimals like the ledger. */
export const sumUsd = (list) => Math.round(list.reduce((s, v) => s + amount(v) * 1e6, 0)) / 1e6;

/** HTTP answers as runs of the same status: `1-29: 401, 30-31: 429`. */
export function statusRuns(statuses) {
  if (statuses.length === 0) return 'none';
  const runs = [];
  let start = 0;
  for (let i = 1; i <= statuses.length; i++) {
    if (i === statuses.length || statuses[i] !== statuses[start]) {
      runs.push(`${start + 1 === i ? `${i}` : `${start + 1}-${i}`}: ${statuses[start]}`);
      start = i;
    }
  }
  return runs.join(', ');
}

/** The counter in a stand-in job id (`gen_000007`, `task_000123`); null for anything else. */
export function taskNumber(id) {
  const m = /^(?:gen|task)_(\d+)$/.exec(String(id ?? ''));
  return m ? Number(m[1]) : null;
}

/** `takes-server route list` lines (`1 standin revana on`) as objects; other lines are left out. */
export function routeLines(text) {
  const out = [];
  for (const line of String(text).split(/\r?\n/)) {
    const m = /^(\d+) (\S+) (\S+) (on|off)$/.exec(line.trim());
    if (m) out.push({ n: Number(m[1]), label: m[2], provider: m[3], on: m[4] === 'on' });
  }
  return out;
}
