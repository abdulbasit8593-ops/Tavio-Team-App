// Files on their way into the Make form.
//
// The moment files are chosen, dropped or pasted, each one stands in the form as an entry of its own (a `RefFile`
// with `state: 'adding'`, a negative id and a `key`), in the chosen order and in the very place its file will have:
// so the names the prompt uses (`@Image1` ...) are right from the start and never jump. When the app core has a file,
// the entry is replaced by the real file, in place. A file that cannot be taken becomes an entry that says why
// (`state: 'refused'`): it is shown, never counted, named or sent, and stays until the person removes it.
//
// Everything here is a plain function of a form's own data, so it works the same on the form that is shown and on the
// form of a tab that is not open (`v2/tabs.ts` keeps those): a file always lands in the form it was given to.
import type { RefFile } from '../lib/ipc';
import { mentionWords, taggedAt } from '../lib/manifest';
import type { Draft, Manifest, ModelView } from '../lib/manifest';
import { renumber } from '../lib/mentions';
import type { Parked } from './composer';

/** What of a Make form holds files: the form that is shown (with its model) and the other side's form that is put aside. */
export interface FormFiles {
  model: ModelView | null;
  draft: Draft;
  parked: Parked | null;
}

const SLOTS = ['start', 'end', 'source'] as const;

// The entries made in this run of the page. One that a kept form brings back from an earlier run is stale: nothing
// is on its way for it any more.
const RUN = `${Date.now().toString(36)}${Math.floor(Math.random() * 1679616).toString(36)}`;
const thisRun = new Set<string>();
let made = 0;

function entry(name: string, kind: string, state: 'adding' | 'refused', why?: string): RefFile {
  made += 1;
  const key = `${RUN}-${made}`;
  thisRun.add(key);
  const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '';
  return { id: -made, key, state, ...(why === undefined ? {} : { why }), hash: '', kind, ext, name, bytes: 0, width: 0, height: 0, duration_ms: 0, thumb: null };
}

/** The entry of a file that is on its way in: it holds the file's place, and its name, until the app core has the file. */
export function incoming(name: string, kind: 'image' | 'video' | 'audio'): RefFile {
  return entry(name, kind, 'adding');
}

/** The entry of a file that cannot be taken: it only says why. `kind` is '' for a file of no kind the app knows. */
export function refusedEntry(name: string, kind: string, why: string): RefFile {
  return entry(name, kind, 'refused', why);
}

/** An entry that is on its way, turned into one that says why it was not taken. */
export function asRefused(f: RefFile, why: string): RefFile {
  if (f.key !== undefined) return { ...f, state: 'refused', why };
  // a real file that turned out unusable after it was in: its entry gets a key of its own
  return { ...entry(f.name, f.kind, 'refused', why), ext: f.ext };
}

/**
 * The prompt as it reads once the reference at `index` of `d.refs` is no longer one: each later mention of its kind
 * moves up one, so it still names the same file, and a mention of the reference itself becomes one that names nothing
 * (`@Image0`, which stops Generate). The same as when a person removes a reference.
 */
export function promptWithout(d: Draft, m: Manifest | undefined, index: number): string {
  // numbered as in References, whether that way of making is the one that is on or not
  const was = taggedAt({ ...d, mode: 'refs' }, mentionWords(m)).find((t) => t.index === index);
  if (!was?.named) return d.prompt;
  const word = m?.inputs.find((i) => i.role === was.role)?.mention ?? was.tag.replace(/[0-9]+$/, '');
  return renumber(d.prompt, word, Number(was.tag.slice(word.length)));
}

/** `d` with its entry at `index` of the references refused: it keeps its place, loses its number, and says why. */
function refuseAt(d: Draft, m: Manifest | undefined, index: number, why: string): Draft {
  return { ...d, prompt: promptWithout(d, m, index), refs: d.refs.map((f, i) => (i === index ? asRefused(f, why) : f)) };
}

/** `d` with the entry `key` settled: replaced by the real file, or refused with the sentence. Null: `d` has no such entry. */
function settleDraft(d: Draft, m: Manifest | undefined, key: string, next: RefFile | string): Draft | null {
  const at = d.refs.findIndex((f) => f.key === key && f.state === 'adding');
  if (at >= 0) return typeof next === 'string' ? refuseAt(d, m, at, next) : { ...d, refs: d.refs.map((f, i) => (i === at ? next : f)) };
  for (const slot of SLOTS) {
    const f = d[slot];
    if (f !== null && f.key === key && f.state === 'adding') return { ...d, [slot]: typeof next === 'string' ? asRefused(f, next) : next };
  }
  return null;
}

/** Runs `change` on the form that is shown and on the one that is put aside; the first that has something to change wins. */
function onEither(form: FormFiles, models: ModelView[], change: (d: Draft, m: Manifest | undefined) => Draft | null): FormFiles {
  const shown = change(form.draft, form.model?.manifest);
  if (shown !== null) return { ...form, draft: shown };
  const parked = form.parked;
  if (parked === null) return form;
  const put = change(parked.draft, models.find((x) => x.manifest.id === parked.model)?.manifest);
  return put === null ? form : { ...form, parked: { ...parked, draft: put } };
}

/**
 * The form with the entry `key` settled: `next` is the real file (it takes the entry's place), or the sentence that
 * says why the file could not be taken. A form that no longer has the entry (the person removed it meanwhile, or put
 * another item into the form) is returned as it is.
 */
export function settled(form: FormFiles, models: ModelView[], key: string, next: RefFile | string): FormFiles {
  return onEither(form, models, (d, m) => settleDraft(d, m, key, next));
}

/** The form with a file's new facts (its small picture, its length) wherever the file is in it. */
export function updated(form: FormFiles, file: RefFile): FormFiles {
  const swap = (f: RefFile | null) => (f !== null && f.state === undefined && f.id === file.id ? file : f);
  const one = (d: Draft): Draft => ({ ...d, refs: d.refs.map((f) => swap(f)!), start: swap(d.start), end: swap(d.end), source: swap(d.source) });
  return { ...form, draft: one(form.draft), parked: form.parked ? { ...form.parked, draft: one(form.parked.draft) } : null };
}

/**
 * The form with a file that is already in it refused after all (it was shown at once, and then could not be read):
 * every entry of it says why, in its place.
 */
export function refusedLater(form: FormFiles, models: ModelView[], id: number, why: string): FormFiles {
  const is = (f: RefFile | null) => f !== null && f.state === undefined && f.id === id;
  const one = (d: Draft, m: Manifest | undefined): Draft | null => {
    let next = d;
    for (let at = next.refs.findIndex(is); at >= 0; at = next.refs.findIndex(is)) next = refuseAt(next, m, at, why);
    for (const slot of SLOTS) {
      const f = next[slot];
      if (f !== null && is(f)) next = { ...next, [slot]: asRefused(f, why) };
    }
    return next === d ? null : next;
  };
  const shown = one(form.draft, form.model?.manifest) ?? form.draft;
  const parked = form.parked;
  const put = parked ? one(parked.draft, models.find((x) => x.manifest.id === parked.model)?.manifest) : null;
  return { ...form, draft: shown, parked: parked && put ? { ...parked, draft: put } : parked };
}

/**
 * The form without what an earlier run of the page left in it: an entry that was on its way when the app was closed
 * (nothing brings its file any more) and the entries that only said why a file was not taken. The mentions behind a
 * dropped entry move up, as when a reference is removed.
 */
export function swept(form: FormFiles, models: ModelView[]): FormFiles {
  const stale = (f: RefFile | null) => f !== null && f.state !== undefined && (f.key === undefined || !thisRun.has(f.key));
  const one = (d: Draft, m: Manifest | undefined): Draft => {
    let next = d;
    for (let at = next.refs.findIndex(stale); at >= 0; at = next.refs.findIndex(stale)) {
      next = { ...next, prompt: promptWithout(next, m, at), refs: next.refs.filter((_, i) => i !== at) };
    }
    for (const slot of SLOTS) if (stale(next[slot])) next = { ...next, [slot]: null };
    return next;
  };
  const parked = form.parked;
  return {
    ...form,
    draft: one(form.draft, form.model?.manifest),
    parked: parked ? { ...parked, draft: one(parked.draft, models.find((x) => x.manifest.id === parked.model)?.manifest) } : null,
  };
}

/** Whether the form has a file with this id (as a real reference). */
export function holds(form: FormFiles, id: number): boolean {
  const is = (f: RefFile | null) => f !== null && f.state === undefined && f.id === id;
  const one = (d: Draft) => d.refs.some(is) || SLOTS.some((s) => is(d[s]));
  return one(form.draft) || (form.parked !== null && one(form.parked.draft));
}
