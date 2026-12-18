// The model manifest as the app sends it (mirrors crates/core/src/manifest.rs; a Rust Option field is optional here),
// the rules checker `normalize` (the same checks, order and sentences as the Rust one; both run
// fixtures/composer_cases_v1.json) and the composer's draft with what is derived from it.
import type { GenerateRequest, RefFile } from './ipc';

/** A parameter value as it travels in JSON. */
export type ParamValue = string | number | boolean;

export interface ModeDef {
  id: string;
  tab: string;
  inputs: string[];
  required: string[];
  /** The words on this way's button when the usual ones do not fit ("Upscale a video", "Picture and voice"). */
  label?: string;
}

export interface InputDef {
  role: string;
  kind: string;
  max: number;
  label: string;
  plural: string;
  mention?: string;
  hint?: string;
  requires?: string;
  max_total_ms?: number;
  /** Names the total in the refs_too_long sentence, e.g. "Reference videos". */
  total_label?: string;
  min_ms?: number;
  max_ms?: number;
}

export interface Lock {
  modes: string[];
  value: ParamValue;
  hint: string;
}

export interface ParamDef {
  id: string;
  label: string;
  kind: string;
  place: string;
  default: ParamValue;
  min?: number;
  max?: number;
  options: string[];
  presets: ParamValue[];
  /** A number that can only be one of these (5 or 10 seconds and nothing between); absent: any from `min` to `max`. */
  values?: ParamValue[];
  unit?: string;
  hint?: string;
  needs?: string;
  lock?: Lock;
  /** The only values the managers allow (set by the server); absent: every value the kind accepts. */
  only?: ParamValue[];
}

export interface Manifest {
  id: string;
  name: string;
  /** The type of generation the model makes: 'video' or 'image'. Absent (an older server) means video. */
  kind?: string;
  prompt_max_chars: number;
  /** The model can work without a prompt (an upscaler). */
  prompt_optional?: boolean;
  modes: ModeDef[];
  inputs: InputDef[];
  params: ParamDef[];
}

export interface ModelView {
  manifest: Manifest;
  /** The provider features switched on for this start-up. */
  caps: string[];
}

/** The model as `models` sends it: Rust writes every unset Option as null, and this file tests for absent. */
export function fromWire<T>(value: T): T {
  if (Array.isArray(value)) return value.map(fromWire) as T;
  if (value !== null && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) if (v !== null) out[k] = fromWire(v);
    return out as T;
  }
  return value;
}

// ---------------------------------------------------------------- the rules

export interface RefMeta {
  role: string;
  kind: string;
  duration_ms: number;
}

export interface RuleRequest {
  mode: string;
  prompt: string;
  params: Record<string, unknown>;
  refs: RefMeta[];
}

export type RuleResult =
  | { ok: { mode: string; params: Record<string, ParamValue> } }
  | { problem: { code: string; message: string } };

const problem = (code: string, message: string): RuleResult => ({ problem: { code, message } });

/** 20480 -> "20,480". */
function thousands(n: number): string {
  const digits = String(n);
  let out = '';
  for (let i = 0; i < digits.length; i++) {
    if (i > 0 && (digits.length - i) % 3 === 0) out += ',';
    out += digits[i];
  }
  return out;
}

/** The digits of every `@<word><n>` mention of `word`, in order, as written; a mention with no digits is plain text. */
function mentionDigits(prompt: string, word: string): string[] {
  const needle = `@${word}`;
  const out: string[] = [];
  let rest = prompt;
  for (let at = rest.indexOf(needle); at >= 0; at = rest.indexOf(needle)) {
    rest = rest.slice(at + needle.length);
    const digits = /^[0-9]*/.exec(rest)![0];
    if (digits !== '') out.push(digits);
  }
  return out;
}

function checkValue(p: ParamDef, v: unknown): boolean {
  if (p.only !== undefined && !p.only.some((o) => o === v)) return false;
  switch (p.kind) {
    case 'int_or_auto':
    case 'int':
      if (typeof v === 'string') return p.kind === 'int_or_auto' && v === 'auto';
      if (typeof v === 'number') {
        const listed = p.values === undefined || p.values.length === 0 || p.values.includes(v);
        return Number.isInteger(v) && (p.min === undefined || v >= p.min) && (p.max === undefined || v <= p.max) && listed;
      }
      return false;
    case 'enum':
      return typeof v === 'string' && p.options.includes(v);
    case 'bool':
      return typeof v === 'boolean';
    default:
      return false;
  }
}

/** Checks a request against a manifest and returns the parameters to send, or the first problem. */
export function normalize(m: Manifest, caps: string[], req: RuleRequest): RuleResult {
  const mode = m.modes.find((d) => d.id === req.mode);
  // a picture model makes a picture: the sentences say so, as the app core's own checker does
  const made = m.kind === 'image' ? 'picture' : 'video';
  if (!mode) return problem('bad_mode', `This model cannot make that kind of ${made}.`);
  if (req.prompt.trim() === '' && m.prompt_optional !== true) return problem('prompt_empty', 'Write a prompt first.');
  if ([...req.prompt].length > m.prompt_max_chars) {
    return problem('prompt_too_long', `The prompt is too long. The limit is ${thousands(m.prompt_max_chars)} characters.`);
  }
  const input = (role: string) => m.inputs.find((i) => i.role === role);
  const count = (role: string) => req.refs.filter((r) => r.role === role).length;
  const defs = mode.inputs.map(input).filter((i): i is InputDef => i !== undefined);

  for (const r of req.refs) {
    const allowed = mode.inputs.includes(r.role) && input(r.role)?.kind === r.kind;
    if (!allowed) {
      // A real frames + references mix: a create mode with inputs given a file that belongs to another create mode.
      const mix =
        mode.tab === 'create' &&
        mode.inputs.length > 0 &&
        m.modes.some((o) => o.id !== mode.id && o.tab === 'create' && o.inputs.includes(r.role));
      return problem('mixed_inputs', mix ? 'Frames and references cannot be used together.' : 'That file cannot be used here.');
    }
  }
  for (const role of mode.required) {
    if (count(role) === 0) {
      if (role === 'source') return problem('source_missing', 'Add the video you want to edit.');
      if (role === 'start') return problem('start_missing', 'Add a start frame.');
      if (role === 'image') return problem('image_missing', 'Add a picture first.');
      if (role === 'audio') return problem('audio_missing', 'Add a sound file first.');
      return problem(`${role}_missing`, 'A required input is missing.');
    }
  }
  for (const def of defs) {
    if (def.requires !== undefined && count(def.role) > 0 && count(def.requires) === 0) {
      return problem('end_without_start', 'Add a start frame before the end frame.');
    }
  }
  for (const def of defs) {
    if (count(def.role) > def.max) return problem('too_many', `That is the limit: ${def.max} ${def.plural} for one ${made}.`);
  }
  for (const def of defs) {
    if (def.max_total_ms === undefined) continue;
    const total = req.refs.filter((r) => r.role === def.role).reduce((sum, r) => sum + r.duration_ms, 0);
    if (total > def.max_total_ms) {
      const name = def.total_label ?? def.plural;
      return problem('refs_too_long', `${name} can be ${Math.floor(def.max_total_ms / 1000)} seconds in total.`);
    }
  }
  for (const def of defs) {
    if (def.min_ms === undefined && def.max_ms === undefined) continue;
    const lo = def.min_ms ?? 0;
    const hi = def.max_ms ?? 4294967295;
    const outside = req.refs.some((r) => r.role === def.role && r.duration_ms !== 0 && (r.duration_ms < lo || r.duration_ms > hi));
    if (outside) {
      return problem('source_length', `The ${def.label.toLowerCase()} must be ${Math.floor(lo / 1000)} to ${Math.floor(hi / 1000)} seconds long.`);
    }
  }
  // Every mention word is checked, in every mode: a role the mode does not allow has no references.
  for (const def of m.inputs) {
    if (def.mention === undefined) continue;
    const have = count(def.role);
    for (const digits of mentionDigits(req.prompt, def.mention)) {
      const n = Number(digits); // a number too big for exact digits is far beyond `have` all the same
      if (n === 0 || n > have) return problem('bad_mention', `The prompt mentions @${def.mention}${digits}, but there is no such reference.`);
    }
  }

  const params: Record<string, ParamValue> = {};
  for (const p of m.params) {
    if (p.needs !== undefined && !caps.includes(p.needs)) continue;
    if (p.lock && p.lock.modes.includes(mode.id)) {
      params[p.id] = p.lock.value;
      continue;
    }
    if (!Object.prototype.hasOwnProperty.call(req.params, p.id)) {
      params[p.id] = p.default;
    } else if (checkValue(p, req.params[p.id])) {
      params[p.id] = req.params[p.id] as ParamValue;
    } else {
      return problem('bad_value', `${p.label} has a value this model does not accept.`);
    }
  }
  return { ok: { mode: mode.id, params } };
}

// ---------------------------------------------------------------- the draft

export interface Draft {
  tab: 'create' | 'edit';
  mode: 'refs' | 'frames';
  refs: RefFile[];
  start: RefFile | null;
  end: RefFile | null;
  source: RefFile | null;
  prompt: string;
  params: Record<string, ParamValue>;
}

/** Tab create, mode refs, nothing attached, every parameter at its default. */
export function emptyDraft(m: Manifest): Draft {
  const params: Record<string, ParamValue> = {};
  for (const p of m.params) params[p.id] = p.default;
  return { tab: 'create', mode: 'refs', refs: [], start: null, end: null, source: null, prompt: '', params };
}

/** What a model's form offers, by the modes it has: the Create and Edit tabs and, on Create, text only, references and frames. */
export function shapeOf(m: Manifest): { create: boolean; edit: boolean; text: boolean; refs: boolean; frames: boolean } {
  const has = (id: string) => m.modes.some((d) => d.id === id);
  const [text, refs, frames] = [has('text'), has('refs'), has('frames')];
  return { create: text || refs || frames, edit: has('edit'), text, refs, frames };
}

/** A side of the Make form: videos, or pictures. Each has its own models and its own form. */
export type Side = 'video' | 'image';

/** The side a model belongs to; a manifest that does not say what it makes (an older server) is a video model's. */
export function sideOf(m: Manifest): Side {
  return m.kind === 'image' ? 'image' : 'video';
}

/** A way of making: from a prompt (with references where the model takes them), from frames, or by editing. */
export type Way = 'new' | 'frames' | 'edit';

/** The ways of making a model offers, read from its modes, in the order the form shows them. */
export function waysOf(m: Manifest): Way[] {
  const s = shapeOf(m);
  const out: Way[] = [];
  if (s.text || s.refs) out.push('new');
  if (s.frames) out.push('frames');
  if (s.edit) out.push('edit');
  return out;
}

/** The way the form is on. */
export function wayOf(d: Draft): Way {
  return d.tab === 'edit' ? 'edit' : d.mode === 'frames' ? 'frames' : 'new';
}

/**
 * A way's name on its button, in plain words, from what the model really has: "Prompt and references" when its
 * references mode takes files (else "Prompt only"), "Start and end frame" when it has an end frame (else "Start
 * frame"), "Edit a video" (a picture model with an edit mode would say "Edit a picture").
 */
export function wayName(m: Manifest, way: Way): string {
  const own = (id: string) => m.modes.find((d) => d.id === id)?.label;
  if (way === 'edit') return own('edit') ?? `Edit a ${sideOf(m) === 'image' ? 'picture' : 'video'}`;
  if (way === 'frames') return own('frames') ?? (m.inputs.some((i) => i.role === 'end') ? 'Start and end frame' : 'Start frame');
  // a model that makes from files only (no prompt alone) names that way itself: "References", "Upscale a picture"
  const named = m.modes.some((d) => d.id === 'text') ? undefined : own('refs');
  return named ?? ((m.modes.find((d) => d.id === 'refs')?.inputs.length ?? 0) > 0 ? 'Prompt and references' : 'Prompt only');
}

/**
 * The mode a request names for this model. A model that cannot make from a prompt alone has no `text` mode: with no
 * file attached yet the request is still one of the way that is shown (`refs`, or `frames`), so the rules can say
 * which file is missing ("Add a start frame.") and not that the model cannot make "that kind of video".
 */
export function requestMode(m: Manifest, d: Draft): string {
  const mode = effectiveMode(d);
  if (mode !== 'text' || m.modes.some((x) => x.id === 'text')) return mode;
  const shown = d.mode === 'frames' ? 'frames' : 'refs';
  return m.modes.some((x) => x.id === shown) ? shown : mode;
}

/**
 * Whether an entry of the form is a file to use: a real reference, or one that is still on its way in. A file that
 * could not be taken stays in the form only to say why (`RefFile.state`): it is never counted, named or sent.
 */
export function usable(f: RefFile | null): f is RefFile {
  return f !== null && f.state !== 'refused';
}

/** How many files the form holds now, on their way in or in (one that was refused is not counted). */
export function heldCount(d: Draft): number {
  return d.refs.filter(usable).length + [d.start, d.end, d.source].filter(usable).length;
}

/** Whether a file is still on its way into the form (the app core does not have it yet). */
export function isAdding(f: RefFile | null): boolean {
  return f !== null && f.state === 'adding';
}

/**
 * What the model is asked to make, from what is filled in. Frames with either frame set is a frames request (an end frame
 * alone is never dropped: Generate stops with start_missing); with neither it is a text request.
 */
export function effectiveMode(d: Draft): 'text' | 'refs' | 'frames' | 'edit' {
  if (d.tab === 'edit') return 'edit';
  if (d.mode === 'frames') return usable(d.start) || usable(d.end) ? 'frames' : 'text';
  return d.refs.some(usable) ? 'refs' : 'text';
}

export interface Tagged {
  file: RefFile;
  role: 'image' | 'video' | 'audio';
  /** What the reference is called: `Image1` (written `@Image1` in the prompt), or `Image 1` when the prompt cannot name it. */
  tag: string;
  /** Whether the prompt can name it with an @. */
  named: boolean;
}

const WORD = { image: 'Image', video: 'Video', audio: 'Audio' } as const;

/** The word a prompt uses for each kind of reference (`Image` gives `@Image1`); null: that kind is not named in the prompt. */
export type MentionWords = Record<'image' | 'video' | 'audio', string | null>;

/** A model's own words (Kling 4.0 says `@image_1`; a picture model names nothing). Without a model: the usual words. */
export function mentionWords(m: Manifest | undefined): MentionWords {
  const word = (role: 'image' | 'video' | 'audio') => (m ? (m.inputs.find((i) => i.role === role)?.mention ?? null) : WORD[role]);
  return { image: word('image'), video: word('video'), audio: word('audio') };
}

/** The references the prompt can mention, with the index of each in `draft.refs`. */
export function taggedAt(d: Draft, words: MentionWords = WORD): (Tagged & { index: number })[] {
  if (d.tab === 'create' && d.mode === 'frames') return []; // frames use only the start and end frame
  const seen = { image: 0, video: 0, audio: 0 };
  const out: (Tagged & { index: number })[] = [];
  d.refs.forEach((file, index) => {
    if (!usable(file)) return; // it only says why it was not taken: it has no name and no number
    const role = file.kind;
    if (role !== 'image' && role !== 'video' && role !== 'audio') return;
    if (d.tab === 'edit' && role !== 'image') return;
    seen[role] += 1;
    const word = words[role];
    out.push({ file, role, tag: word === null ? `${WORD[role]} ${seen[role]}` : `${word}${seen[role]}`, named: word !== null, index });
  });
  return out;
}

/** The references the current tab uses (edit: images only), numbered per kind in order. */
export function tagged(d: Draft, words: MentionWords = WORD): Tagged[] {
  return taggedAt(d, words).map(({ file, role, tag, named }) => ({ file, role, tag, named }));
}

/** What the effective mode sends, in order: source | start, end | references. */
export function picks(d: Draft): { role: string; file: RefFile }[] {
  switch (effectiveMode(d)) {
    case 'edit':
      return [...(usable(d.source) ? [{ role: 'source', file: d.source }] : []), ...tagged(d).map((t) => ({ role: t.role as string, file: t.file }))];
    case 'frames':
      return [...(usable(d.start) ? [{ role: 'start', file: d.start }] : []), ...(usable(d.end) ? [{ role: 'end', file: d.end }] : [])];
    case 'refs':
      return tagged(d).map((t) => ({ role: t.role as string, file: t.file }));
    default:
      return [];
  }
}

export interface CellView {
  param: ParamDef;
  value: ParamValue;
  text: string;
  locked: boolean;
  lockHint: string | null;
  /**
   * The person's own lock is on this setting (the lock beside it is closed; `state/locks.ts`). `value` is then the
   * value they locked, whatever the form holds. Only a value the way of making fixes (`locked`) stands before it:
   * that rule keeps its place, and the person's value waits in `heldText` until the way changes back.
   */
  held: boolean;
  /** The value the person locked, in words; null when the setting is not locked by the person. */
  heldText: string | null;
  /**
   * Set when the model cannot have the value the person locked (or the managers do not allow it): the line under
   * the control, and why Generate is off. The value stays the locked one all the same.
   */
  heldProblem: string | null;
}

/**
 * The settings a person locked on one side of the Make form: the locked value of each, by the setting's id. Kept in
 * `state/locks.ts`; here it is only laid over the form when its controls are drawn and when its request is made.
 */
export type Held = Readonly<Record<string, ParamValue>>;
const NOT_HELD: Held = {};

function valueText(p: ParamDef, v: ParamValue): string {
  if (v === 'auto') return 'Auto';
  if (typeof v === 'boolean') return v ? 'On' : 'Off';
  return typeof v === 'number' && p.unit ? `${v}${p.unit}` : String(v);
}

/** "Kling 4.0 cannot make 480p. Unlock to change it, or pick another model.": a locked value the model cannot have. */
function heldProblem(m: Manifest, p: ParamDef, v: ParamValue): string {
  const what = v === 'auto' ? `an automatic ${p.label.toLowerCase()}` : typeof v === 'number' && p.unit === 's' ? `${v} seconds` : valueText(p, v);
  // a setting the managers limited lists what they allow: the model itself may well have the value
  const why = p.only !== undefined ? `Your managers do not allow ${what} with ${m.name}.` : `${m.name} cannot make ${what}.`;
  return `${why} Unlock to change it, or pick another model.`;
}

/** The composer's controls, drawn from the manifest: cells, the More list and the prompt row. */
export function cellViews(v: ModelView, d: Draft, held: Held = NOT_HELD): { cells: CellView[]; more: CellView[]; moreText: string; prompt: CellView[] } {
  const mode = requestMode(v.manifest, d);
  const view = (param: ParamDef): CellView => {
    const lock = param.lock && param.lock.modes.includes(mode) ? param.lock : null;
    const mine = Object.prototype.hasOwnProperty.call(held, param.id) ? held[param.id] : undefined;
    const value = lock ? lock.value : (mine ?? d.params[param.id] ?? param.default);
    return {
      param,
      value,
      text: valueText(param, value),
      locked: lock !== null,
      lockHint: lock ? lock.hint : null,
      held: mine !== undefined,
      heldText: mine !== undefined ? valueText(param, mine) : null,
      heldProblem: mine !== undefined && lock === null && !checkValue(param, mine) ? heldProblem(v.manifest, param, mine) : null,
    };
  };
  const shown = v.manifest.params.filter((p) => p.needs === undefined || v.caps.includes(p.needs));
  const more = shown.filter((p) => p.place === 'more').map(view);
  const changed = more.filter((c) => c.value !== c.param.default).length;
  return {
    cells: shown.filter((p) => p.place === 'cell').map(view),
    more,
    moreText: changed === 0 ? 'Default' : `${changed} on`,
    prompt: shown.filter((p) => p.place === 'prompt').map(view),
  };
}

const A_KIND: Record<string, string> = { image: 'a picture', video: 'a video', audio: 'a sound file' };
const KINDS: Record<string, string> = { image: 'pictures', video: 'videos', audio: 'sound files' };

/**
 * The file a way of making cannot take, named, with what can be used in its place: "dog.mp4 is a video. This model
 * takes pictures only." (a picture model given a video, say after the type of generation was changed). Null when
 * every file fits, or when the trouble is another one (frames mixed with references has its own sentence).
 */
export function unusableFile(m: Manifest, modeId: string, chosen: { role: string; file: RefFile }[]): string | null {
  const mode = m.modes.find((d) => d.id === modeId);
  if (!mode) return null;
  const takes = (role: string, kind: string) => mode.inputs.includes(role) && m.inputs.find((i) => i.role === role)?.kind === kind;
  const bad = chosen.find((p) => !takes(p.role, p.file.kind));
  if (!bad) return null;
  // the kinds of file this way of making takes, each once, in the manifest's order
  const kinds = [...new Set(m.inputs.filter((i) => mode.inputs.includes(i.role)).map((i) => i.kind))].map((k) => KINDS[k] ?? `${k} files`);
  const what = A_KIND[bad.file.kind] ?? 'a file of another kind';
  const instead =
    kinds.length === 0 ? 'This model takes no files here.' : `This model takes ${kinds.length === 1 ? kinds[0] : `${kinds.slice(0, -1).join(', ')} and ${kinds[kinds.length - 1]}`} only.`;
  return `${bad.file.name} is ${what}. ${instead}`;
}

/**
 * What a person locked on one side of the Make form besides its settings: the model, and the way of making (the lock
 * at the right of the headings "Model" and "How to make it"). Kept in `state/locks.ts`, which also puts the form back
 * on them whenever something moved it; here they only stop a request that would go out with another model or way.
 */
export interface Pins {
  /** The locked model, with the name it had when it was locked (it may no longer be offered). */
  model?: { id: string; name: string };
  /** The locked way of making. */
  way?: Way;
}
const NO_PINS: Pins = {};

/** A way of making as what a model can or cannot do: "edit a video", "make from a start frame". */
function wayWords(side: Side, way: Way): string {
  if (way === 'edit') return `edit a ${side === 'image' ? 'picture' : 'video'}`;
  return way === 'frames' ? 'make from a start frame' : 'make from a prompt';
}

/**
 * Why nothing can be sent while a locked model or a locked way of making cannot be kept; null when both hold. The
 * locked model is no longer offered (a manager switched it off), or the model has no such way of making. The form
 * is never sent with another model or way in their place.
 */
export function pinStop(v: ModelView, d: Draft, pins: Pins = NO_PINS): string | null {
  if (pins.model !== undefined && pins.model.id !== v.manifest.id) {
    return `Your locked model, ${pins.model.name}, is not offered now. Unlock the model to use another one.`;
  }
  if (pins.way !== undefined && wayOf(d) !== pins.way) {
    return `${v.manifest.name} cannot ${wayWords(sideOf(v.manifest), pins.way)}. You locked this way of making: unlock "How to make it" to change it, or pick another model.`;
  }
  return null;
}

/**
 * For the list of models: "Cannot make your locked 480p" under a model that cannot have one of the values the person
 * locked (or where the managers do not allow it), and "Cannot edit a video (your locked way of making)" under one
 * that has no such way of making; null for a model that can keep every lock.
 */
export function heldMiss(v: ModelView, held: Held, pins: Pins = NO_PINS): string | null {
  const missing = v.manifest.params
    .filter((p) => (p.needs === undefined || v.caps.includes(p.needs)) && Object.prototype.hasOwnProperty.call(held, p.id) && !checkValue(p, held[p.id]))
    .map((p) => valueText(p, held[p.id]));
  const said = missing.length === 0 ? [] : [`Cannot make your locked ${missing.join(' and ')}`];
  if (pins.way !== undefined && !waysOf(v.manifest).includes(pins.way)) said.push(`Cannot ${wayWords(sideOf(v.manifest), pins.way)} (your locked way of making)`);
  return said.length === 0 ? null : said.join('. ');
}

/**
 * The first of the person's locked values the model cannot have, as its sentence; null when every lock can be kept.
 * While it is set nothing is sent: Generate is off and says this.
 */
export function heldStop(v: ModelView, d: Draft, held: Held, pins: Pins = NO_PINS): string | null {
  // a locked model or way that cannot be kept comes first: the settings below belong to the model that is shown
  const pinned = pinStop(v, d, pins);
  if (pinned !== null) return pinned;
  const { cells, more, prompt } = cellViews(v, d, held);
  return [...cells, ...more, ...prompt].find((c) => c.heldProblem !== null)?.heldProblem ?? null;
}

/**
 * The request to send, or the sentence that says what to fix (the Rust rules run again in `generate`). A setting the
 * person locked (`held`) goes out with its locked value, whatever the form holds; when the model cannot have that
 * value nothing is sent, and no other value ever goes in its place. The same for a locked model or way of making
 * (`pins`): a form that is not on them is not sent.
 */
export function toRequest(v: ModelView, d: Draft, projectId: number, held: Held = NOT_HELD, pins: Pins = NO_PINS): { req: GenerateRequest } | { problem: string } {
  const stop = heldStop(v, d, held, pins);
  if (stop !== null) return { problem: stop };
  const params = { ...d.params };
  for (const p of v.manifest.params) if (Object.prototype.hasOwnProperty.call(held, p.id)) params[p.id] = held[p.id];
  const mode = requestMode(v.manifest, d);
  // A way of making that takes no references at all shows no list of them (an upscaler takes its one video and
  // nothing else): a reference left in the form from another model is not part of its request, and cannot stop it.
  const takes = v.manifest.modes.find((x) => x.id === mode)?.inputs ?? [];
  const listsRefs = takes.some((r) => r === 'image' || r === 'video' || r === 'audio');
  const chosen = picks(d).filter((x) => listsRefs || !['image', 'video', 'audio'].includes(x.role));
  // Generate waits for the files that are on their way in (`useGenerate`): this only holds when one took too long
  if (chosen.some((p) => isAdding(p.file))) return { problem: 'A file is still being added. Wait a moment, then press Generate again.' };
  const r = normalize(v.manifest, v.caps, {
    mode,
    prompt: d.prompt,
    params,
    refs: chosen.map((p) => ({ role: p.role, kind: p.file.kind, duration_ms: p.file.duration_ms })),
  });
  // "That file cannot be used here." names no file: the form knows which one it is and what would fit
  if ('problem' in r && r.problem.message === 'That file cannot be used here.') {
    return { problem: unusableFile(v.manifest, mode, chosen) ?? r.problem.message };
  }
  if ('problem' in r) return { problem: r.problem.message };
  return {
    req: {
      project_id: projectId,
      model: v.manifest.id,
      mode: r.ok.mode,
      prompt: d.prompt,
      params: r.ok.params,
      refs: chosen.map((p) => ({ role: p.role, ref_id: p.file.id })),
    },
  };
}
