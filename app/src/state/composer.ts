import { create } from 'zustand';
import { models, refFiles } from '../lib/ipc';
import type { RefFile, Row } from '../lib/ipc';
import { emptyDraft, fromWire, isAdding, shapeOf, sideOf, usable } from '../lib/manifest';
import type { Draft, Held, Manifest, ModelView, ParamDef, ParamValue, Side, Way } from '../lib/manifest';
import { loadPref, savePref } from '../lib/prefs';
import { readSettings } from '../lib/record';
import { asRefused, promptWithout } from './incoming';
import type { FormFiles } from './incoming';
import { useUi } from './ui';

type Slot = 'start' | 'end' | 'source';
type Target = 'auto' | 'refs' | Slot;

/**
 * The form of the side that is not shown (the pictures' form while videos are made, and the other way round), as it
 * was left: its model by id, and everything typed, attached and set there. Plain data, like `draft`.
 */
export interface Parked {
  side: Side;
  model: string;
  draft: Draft;
}

/**
 * The fields of this store that are one Make form, all plain data: who keeps a form apart (a tab) saves these and puts
 * them back. `model` says the side that is shown (`sideOf(model.manifest)`), `draft` holds the way picked (`tab` and
 * `mode`), the text, the files and the settings, and `parked` is the other side's form. The rest of the store (the
 * list of models, whether it was read) belongs to the app, not to a form.
 */
export const FORM_KEYS = ['model', 'draft', 'parked'] as const;

interface ComposerState {
  /** Every model the managers chose for this person, as the app core sent them; empty until `init` has read them. */
  models: ModelView[];
  /** True once `init` has read the list of models. The list may be empty: the managers have chosen none yet. */
  loaded: boolean;
  /** The model the form is drawn from: one of `models`. Its kind is the side of the form that is shown. */
  model: ModelView | null;
  /** Set when the model could not be loaded; the composer shows it with a Try again button. */
  loadError: boolean;
  /** The form that is shown: the way picked, the text, the files and the settings of the side `model` belongs to. */
  draft: Draft;
  /** The other side's form, kept while this one is shown; null until that side was opened. */
  parked: Parked | null;
  /** Counts up whenever Reuse fills the composer, so the screen can flash it. */
  flash: number;
  /**
   * One quiet line for the form, set when a manager's change moved it: a setting the form held is no longer allowed,
   * or its model is no longer offered. It goes when the person next picks a setting or a model.
   */
  notice: string | null;
  init(): Promise<void>;
  /**
   * The managers changed what is offered (`models-changed`): the list is read again and the open form follows. A
   * model that was switched off leaves, a new one appears, a setting that is no longer allowed leaves its choices; a
   * value the form held and can no longer have moves to an allowed one (`notice` says so). The prompt and the files
   * stay. What was already sent is not touched.
   */
  modelsChanged(): Promise<void>;
  /** Switches to another of `models`: the prompt and the files stay, and each setting keeps its value where the new model accepts it. */
  pickModel(id: string): void;
  /**
   * Shows the other side of the form (videos, pictures). The form that is shown is put aside as it is and comes back
   * untouched when its side is picked again. Nothing happens for a side with no model.
   */
  pickSide(side: Side): void;
  /** Picks a way of making of the model (from a prompt, from frames, an edit): the files of each way stay where they are. */
  pickWay(way: Way): void;
  setTab(tab: 'create' | 'edit'): void;
  setMode(mode: 'refs' | 'frames'): void;
  setPrompt(text: string): void;
  /**
   * Puts the values the person locked (`state/locks.ts`) into the form's settings where its model accepts them, so
   * the form holds what its locks show. A locked value the model cannot have is left out: the form keeps its own,
   * and the lock goes on showing the locked one. Nothing else of the form moves.
   */
  hold(held: Held): void;
  setParam(id: string, value: ParamValue): void;
  addFiles(files: RefFile[], target: Target): string | null;
  /**
   * Puts files that are on their way in (`state/incoming.ts`) into the form, each in the place its file will have,
   * by the same rules as `addFiles`. A file that has no place (the limit is reached, the wrong kind for the way of
   * making) is not dropped: it stays among the references as an entry that says why. Returns the keys of the entries
   * that hold a place: their files are then fetched.
   */
  takeIn(files: RefFile[], target: Target): string[];
  /** Changes the files of the form with a plain function of them (a file that arrived, a small picture that was made). */
  applyForm(alter: (form: FormFiles) => FormFiles): void;
  removeRef(index: number): void;
  clearSlot(slot: Slot): void;
  updateFile(file: RefFile): void;
  loadFrom(row: Row): void;
}

/** What is kept of one side's form: the model and the files by id only. */
interface SavedForm {
  model: string | null;
  /** The side the form belongs to; absent in a draft saved before the form had sides. */
  side: Side | null;
  tab: Draft['tab'];
  mode: Draft['mode'];
  refs: number[];
  start: number | null;
  end: number | null;
  source: number | null;
  prompt: string;
  params: Record<string, ParamValue>;
}

/** What is kept of the draft: the form that is shown and, under `parked`, the other side's. */
interface SavedDraft extends SavedForm {
  parked: SavedForm | null;
}

/** A real reference: a file the app core has (not one on its way in, nor one that was refused). */
const isReal = (f: RefFile | null): f is RefFile => f !== null && f.state === undefined;

const SAVE_MS = 300;
let saveTimer: ReturnType<typeof setTimeout> | undefined;

function savedForm(draft: Draft, model: string | null, side: Side | null): SavedForm {
  return {
    model,
    side,
    tab: draft.tab,
    mode: draft.mode,
    // only real files: one that is on its way in, or that was refused, has no id to find it by
    refs: draft.refs.filter(isReal).map((f) => f.id),
    start: isReal(draft.start) ? draft.start.id : null,
    end: isReal(draft.end) ? draft.end.id : null,
    source: isReal(draft.source) ? draft.source.id : null,
    prompt: draft.prompt,
    params: draft.params,
  };
}

/** Keeps both sides of the form, as they are when the timer runs. */
function save(): void {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    const { draft, model, parked } = useComposer.getState();
    const saved: SavedDraft = {
      ...savedForm(draft, model?.manifest.id ?? null, model ? sideOf(model.manifest) : null),
      parked: parked ? savedForm(parked.draft, parked.model, parked.side) : null,
    };
    savePref('draft', saved);
  }, SAVE_MS);
}

const isId = (v: unknown): v is number => typeof v === 'number' && Number.isInteger(v);
const isValue = (v: unknown): v is ParamValue => ['string', 'number', 'boolean'].includes(typeof v);

/** One side's saved form if it has the right shape, else null; nothing in it is trusted. */
function readForm(raw: unknown): SavedForm | null {
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  const params: Record<string, ParamValue> = {};
  if (r.params && typeof r.params === 'object' && !Array.isArray(r.params)) {
    for (const [k, v] of Object.entries(r.params)) if (isValue(v)) params[k] = v;
  }
  return {
    model: typeof r.model === 'string' ? r.model : null,
    side: r.side === 'video' || r.side === 'image' ? r.side : null,
    tab: r.tab === 'edit' ? 'edit' : 'create',
    mode: r.mode === 'frames' ? 'frames' : 'refs',
    refs: Array.isArray(r.refs) ? r.refs.filter(isId) : [],
    start: isId(r.start) ? r.start : null,
    end: isId(r.end) ? r.end : null,
    source: isId(r.source) ? r.source : null,
    prompt: typeof r.prompt === 'string' ? r.prompt : '',
    params,
  };
}

/** The saved draft, with the other side's form when one was kept. */
function readSaved(): SavedDraft | null {
  const raw: unknown = loadPref<unknown>('draft', null);
  const top = readForm(raw);
  if (top === null) return null;
  const parked = readForm((raw as Record<string, unknown>).parked);
  // a kept form with no side or no model cannot be given back to a side
  return { ...top, parked: parked !== null && parked.side !== null && parked.model !== null ? parked : null };
}

/** The ids of every file a saved form names. */
function fileIds(f: SavedForm): number[] {
  return [...f.refs, ...[f.start, f.end, f.source].filter(isId)];
}

/** A saved form with its files put back (a file that is gone leaves its place). */
function draftOf(f: SavedForm, found: Map<number, RefFile>): Draft {
  const one = (id: number | null) => (id === null ? null : (found.get(id) ?? null));
  return {
    tab: f.tab,
    mode: f.mode,
    refs: f.refs.map((id) => found.get(id)).filter((x): x is RefFile => x !== undefined),
    start: one(f.start),
    end: one(f.end),
    source: one(f.source),
    prompt: f.prompt,
    params: f.params,
  };
}

function paramDef(m: Manifest | undefined, id: string): ParamDef | undefined {
  return m?.params.find((p) => p.id === id);
}

/** Whether `value` is one the parameter accepts (the rules re-check it on Generate). */
function fits(p: ParamDef, value: ParamValue): boolean {
  if (p.only !== undefined && !p.only.includes(value)) return false; // the managers allow only these
  if (p.kind === 'enum') return typeof value === 'string' && p.options.includes(value);
  if (p.kind === 'bool') return typeof value === 'boolean';
  if (typeof value === 'string') return p.kind === 'int_or_auto' && value === 'auto';
  if (p.values !== undefined && p.values.length > 0 && !p.values.includes(value)) return false; // the model makes only these
  return typeof value === 'number' && Number.isInteger(value) && (p.min === undefined || value >= p.min) && (p.max === undefined || value <= p.max);
}

const limit = (m: Manifest | undefined, kind: string): { max: number; plural: string } | null => {
  const def = m?.inputs.find((i) => i.role === kind);
  return def ? { max: def.max, plural: def.plural } : null;
};

const EDIT_SENTENCE = 'Edit video takes one source video and reference images.';

/**
 * Where each file of a drop goes, by the rules of the way of making the form is on: `d` is changed in place (its
 * `refs` must be a copy). `no` is told each file that has no place, with the sentence that says why.
 */
function placeFiles(d: Draft, m: Manifest | undefined, files: RefFile[], target: Target, no: (f: RefFile, sentence: string) => void): void {
  const addRef = (f: RefFile) => {
    const lim = limit(m, f.kind);
    const have = d.refs.filter((r) => usable(r) && r.kind === f.kind).length;
    if (lim && have >= lim.max) no(f, `That is the limit: ${lim.max} ${lim.plural} for one ${m?.kind === 'image' ? 'picture' : 'video'}.`);
    else d.refs.push(f);
  };

  if (target === 'start' || target === 'end' || target === 'source') {
    const kind = target === 'source' ? 'video' : 'image';
    const first = files.find((f) => f.kind === kind);
    for (const f of files) {
      if (f === first) d[target] = f;
      else if (first) no(f, 'Only one file fits here, so the first was used.');
      else no(f, target === 'source' ? 'The source must be a video.' : 'A frame must be an image.');
    }
  } else if (target === 'refs') {
    for (const f of files) {
      if (d.tab === 'edit' && f.kind !== 'image') no(f, EDIT_SENTENCE);
      else addRef(f);
    }
  } else if (d.tab === 'edit') {
    for (const f of files) {
      if (f.kind === 'video' && !usable(d.source)) d.source = f;
      else if (f.kind === 'image') addRef(f);
      else no(f, EDIT_SENTENCE);
    }
  } else if (d.mode === 'frames') {
    for (const f of files) {
      if (f.kind !== 'image') no(f, 'Frames take images only.');
      else if (!usable(d.start)) d.start = f;
      else if (!(m?.inputs.some((i) => i.role === 'end') ?? true)) no(f, 'This model takes a start frame only. Remove it first to use another picture.');
      else if (!usable(d.end)) d.end = f;
      else no(f, 'Both frames are set. Remove one first.');
    }
  } else {
    for (const f of files) addRef(f);
  }
}
/** What the form says when a manager's change moved one of its settings, or its model. */
export const MANAGERS_CHANGED = 'Your managers changed what can be picked here.';

/** The model's defaults, with each of `from`'s settings the model accepts over them. */
function keptParams(m: Manifest, from: Record<string, ParamValue>): Record<string, ParamValue> {
  const params = { ...emptyDraft(m).params };
  for (const [k, v] of Object.entries(from)) {
    const def = paramDef(m, k);
    if (def && fits(def, v)) params[k] = v;
  }
  return params;
}

/** The draft with its tab and its switch moved to ones the model has (a model with no edit mode has no Edit tab). */
function fitted(d: Draft, m: Manifest): Draft {
  const s = shapeOf(m);
  const tab = d.tab === 'edit' ? (s.edit || !s.create ? 'edit' : 'create') : s.create || !s.edit ? 'create' : 'edit';
  const mode = d.mode === 'frames' ? (s.frames ? 'frames' : 'refs') : s.frames && !s.refs && !s.text ? 'frames' : 'refs';
  // a model that takes a start frame only shows no place for an end frame: one left from another model is let go,
  // so it is never sent unseen
  const end = d.end !== null && !m.inputs.some((i) => i.role === 'end') ? null : d.end;
  return tab === d.tab && mode === d.mode && end === d.end ? d : { ...d, tab, mode, end };
}

export const useComposer = create<ComposerState>((set, get) => {
  /** Replaces the draft and schedules the save. */
  const change = (draft: Draft, extra: Partial<ComposerState> = {}) => {
    set({ draft, ...extra });
    save();
  };
  const manifest = () => get().model?.manifest;
  /**
   * Turns the form to the side of `next`, on that model: the form that is shown is put aside as it is, and the one
   * that was put aside for that side comes back (a new one the first time). Returns the draft to show.
   */
  const turnTo = (next: ModelView): Draft => {
    const { model, draft, parked } = get();
    const back = parked && parked.side === sideOf(next.manifest) ? parked.draft : emptyDraft(next.manifest);
    set({ model: next, parked: model ? { side: sideOf(model.manifest), model: model.manifest.id, draft } : parked });
    return fitted({ ...back, params: keptParams(next.manifest, back.params) }, next.manifest);
  };

  return {
    models: [],
    loaded: false,
    model: null,
    loadError: false,
    draft: emptyDraft({ id: '', name: '', prompt_max_chars: 0, modes: [], inputs: [], params: [] }),
    parked: null,
    flash: 0,
    notice: null,

    async modelsChanged() {
      const old = get().model;
      // Nothing was offered until now (or the list was never read): the form is built as at the start.
      if (old === null) return get().init();
      let all: ModelView[];
      try {
        all = (await models()).map(fromWire);
      } catch (e) {
        // the form keeps the list it has; the next change, or opening the page again, reads it once more
        console.error('models failed', e);
        return;
      }
      if (JSON.stringify(all) === JSON.stringify(get().models)) return;
      // The same model as it is offered now; when it is gone, the first one that makes the same thing, else the first.
      const same = all.find((m) => m.manifest.id === old.manifest.id);
      const next = same ?? all.find((m) => sideOf(m.manifest) === sideOf(old.manifest)) ?? all[0] ?? null;
      if (!next) {
        set({ models: [], model: null, loaded: true, notice: null });
        return;
      }
      if (sideOf(next.manifest) !== sideOf(old.manifest)) {
        // The side that was shown has no model left: its form is put aside as it is, and the other side is shown.
        set({ models: all, loaded: true, notice: MANAGERS_CHANGED });
        change(turnTo(next));
        return;
      }
      const d = get().draft;
      const params = keptParams(next.manifest, d.params);
      // What the form held and can no longer have: its model, or the value of one of the model's settings.
      const moved = !same || next.manifest.params.some((p) => d.params[p.id] !== undefined && params[p.id] !== d.params[p.id]);
      set({ models: all, model: next, loaded: true, notice: moved ? MANAGERS_CHANGED : get().notice });
      change(fitted({ ...d, params }, next.manifest));
    },

    async init() {
      set({ loadError: false, notice: null });
      let all: ModelView[];
      try {
        all = (await models()).map(fromWire);
      } catch {
        useUi.getState().say('Could not load the model.');
        set({ loadError: true });
        return;
      }
      const saved = readSaved();
      // The model used last time when it is still offered, else the first one of its side, else the first one.
      const last = all.find((m) => m.manifest.id === saved?.model);
      const model = last ?? all.find((m) => sideOf(m.manifest) === saved?.side) ?? all[0] ?? null;
      if (!model) {
        // No model is chosen for this person: the form says so and what to do, instead of a failure.
        set({ models: [], model: null, loaded: true });
        return;
      }
      const base = emptyDraft(model.manifest);
      if (!saved) {
        set({ models: all, model, loaded: true, draft: fitted(base, model.manifest), parked: null });
        return;
      }
      const ids = [...new Set([...fileIds(saved), ...(saved.parked ? fileIds(saved.parked) : [])])];
      let found = new Map<number, RefFile>();
      if (ids.length > 0) {
        try {
          found = new Map((await refFiles(ids)).map((f) => [f.id, f]));
        } catch {
          useUi.getState().say('Could not bring back the saved files.');
        }
      }
      // Each saved form goes back to its own side. (A draft saved before the form had sides belongs to its model's.)
      const side = sideOf(model.manifest);
      const topSide: Side = saved.side ?? (last ? sideOf(last.manifest) : side);
      const other = saved.parked;
      const mine = topSide === side ? saved : other !== null && other.side === side ? other : null;
      const rest = topSide === side ? (other !== null && other.side !== side ? other : null) : saved;
      const shown = mine ? draftOf(mine, found) : base;
      set({
        models: all,
        model,
        loaded: true,
        draft: fitted({ ...shown, params: keptParams(model.manifest, shown.params) }, model.manifest),
        parked: rest !== null && rest.model !== null ? { side: side === 'video' ? 'image' : 'video', model: rest.model, draft: draftOf(rest, found) } : null,
      });
    },

    pickModel(id) {
      const now = get().model;
      const next = get().models.find((m) => m.manifest.id === id);
      if (!next || next === now) return;
      set({ notice: null });
      // A model of the other side brings that side's own form with it.
      if (now && sideOf(now.manifest) !== sideOf(next.manifest)) {
        change(turnTo(next));
        return;
      }
      const d = get().draft;
      set({ model: next });
      change(fitted({ ...d, params: keptParams(next.manifest, d.params) }, next.manifest));
    },

    pickSide(side) {
      const { model, models: all, parked } = get();
      if (!model || sideOf(model.manifest) === side) return;
      const offered = all.filter((m) => sideOf(m.manifest) === side);
      // The model that side was left on when it is still offered, else its first one.
      const next = offered.find((m) => parked?.side === side && m.manifest.id === parked.model) ?? offered[0];
      if (!next) return;
      set({ notice: null });
      change(turnTo(next));
    },

    pickWay(way) {
      const d = get().draft;
      change(way === 'edit' ? { ...d, tab: 'edit' } : { ...d, tab: 'create', mode: way === 'frames' ? 'frames' : 'refs' });
    },

    setTab(tab) {
      change({ ...get().draft, tab });
    },
    setMode(mode) {
      change({ ...get().draft, mode });
    },
    setPrompt(prompt) {
      change({ ...get().draft, prompt });
    },
    hold(held) {
      const m = manifest();
      if (!m) return;
      const d = get().draft;
      const params = { ...d.params };
      let moved = false;
      for (const [id, value] of Object.entries(held)) {
        const def = paramDef(m, id);
        if (!def || params[id] === value || !fits(def, value)) continue;
        params[id] = value;
        moved = true;
      }
      if (moved) change({ ...d, params });
    },
    setParam(id, value) {
      const d = get().draft;
      change({ ...d, params: { ...d.params, [id]: value } }, { notice: null });
    },

    addFiles(files, target) {
      const d = { ...get().draft, refs: [...get().draft.refs] };
      let refusal: string | null = null;
      placeFiles(d, manifest(), files, target, (_file, sentence) => {
        refusal ??= sentence;
      });
      change(d);
      return refusal;
    },

    takeIn(files, target) {
      const d = { ...get().draft, refs: [...get().draft.refs] };
      const m = manifest();
      // a file with no place stays among the references and says why
      const no = (file: RefFile, sentence: string) => {
        d.refs.push(asRefused(file, sentence));
      };
      if (target === 'start' || target === 'end' || target === 'source') {
        // one file fits there: the rule needs the whole drop at once
        placeFiles(d, m, files.filter(isAdding), target, no);
        d.refs.push(...files.filter((f) => f.state === 'refused'));
      } else {
        // one after the other, so a file that is refused stands where it was chosen, between the others
        for (const f of files) {
          if (f.state === 'refused') d.refs.push(f);
          else placeFiles(d, m, [f], target, no);
        }
      }
      change(d);
      const placed = [...d.refs, d.start, d.end, d.source];
      return files.flatMap((f) => (isAdding(f) && f.key !== undefined && placed.includes(f) ? [f.key] : []));
    },

    applyForm(alter) {
      const { model, draft, parked } = get();
      const next = alter({ model, draft, parked });
      if (next.draft === draft && next.parked === parked) return;
      change(next.draft, { parked: next.parked });
    },

    removeRef(index) {
      const d = get().draft;
      if (index < 0 || index >= d.refs.length) return;
      // The mentions behind the removed file move up one, so each still names the same file (`promptWithout`).
      change({ ...d, refs: d.refs.filter((_, i) => i !== index), prompt: promptWithout(d, manifest(), index) });
    },

    clearSlot(slot) {
      change({ ...get().draft, [slot]: null });
    },

    updateFile(file) {
      const d = get().draft;
      const swap = (f: RefFile | null) => (f && f.id === file.id ? file : f);
      const swapped = (x: Draft): Draft => ({ ...x, refs: x.refs.map((f) => swap(f)!), start: swap(x.start), end: swap(x.end), source: swap(x.source) });
      // the file may sit in the form that is put aside too (its length was read after the side was changed)
      const parked = get().parked;
      change(swapped(d), parked ? { parked: { ...parked, draft: swapped(parked.draft) } } : {});
    },

    loadFrom(row) {
      let d = get().draft;
      // An item made with another of the offered models brings that model back with it; one of the other side (a
      // picture while videos are made) turns the form to its side first, so the form that was shown is kept.
      const now = get().model;
      const made = get().models.find((x) => x.manifest.id === row.model);
      const switched = made !== undefined && made !== now;
      if (switched && now && sideOf(now.manifest) !== sideOf(made.manifest)) d = turnTo(made);
      else if (switched) set({ model: made });
      const m = manifest();
      const byOrd = (a: { ord: number }, b: { ord: number }) => a.ord - b.ord;
      const KINDS = ['image', 'video', 'audio'];
      const uses = [...row.refs].sort(byOrd);
      const slot = (role: string) => uses.find((u) => u.role === role)?.file ?? null;
      const refs = uses.filter((u) => KINDS.includes(u.role)).sort((a, b) => a.ord - b.ord || KINDS.indexOf(a.role) - KINDS.indexOf(b.role));

      const params = m && switched ? keptParams(m, d.params) : { ...d.params };
      const s = readSettings(row);
      let dropped = false;
      const caps = get().model?.caps ?? [];
      const put = (id: string, value: ParamValue | null) => {
        const def = paramDef(m, id);
        if (value === null || !def) return;
        if (fits(def, value) && (def.needs === undefined || caps.includes(def.needs))) params[id] = value;
        else if (value !== def.default) dropped = true;
      };
      put('duration', s.duration);
      // A stored Auto from a mode that locks the ratio was the lock, not the editor's choice: the composer keeps its own.
      const ratio = s.aspect_ratio !== null && s.aspect_ratio.toLowerCase() === 'auto' ? 'auto' : s.aspect_ratio;
      const ratioLocked = paramDef(m, 'aspect_ratio')?.lock?.modes.includes(row.mode) ?? false;
      put('aspect_ratio', ratio === 'auto' && ratioLocked ? null : ratio);
      put('resolution', s.resolution);
      put('sound', s.sound);
      let stored: unknown = null;
      try {
        stored = JSON.parse(row.params_json);
      } catch {
        // a damaged record restores only its columns
      }
      if (stored !== null && typeof stored === 'object' && !Array.isArray(stored)) {
        const own = stored as Record<string, unknown>;
        for (const def of m?.params ?? []) {
          if (['duration', 'aspect_ratio', 'resolution', 'sound'].includes(def.id) || !(def.id in own)) continue;
          if (isValue(own[def.id])) put(def.id, own[def.id] as ParamValue);
          else dropped = true;
        }
      }
      if (dropped) useUi.getState().say('Some settings of that item are not available now, so the form kept its own.');

      const next: Draft = {
        ...d,
        tab: row.mode === 'edit' ? 'edit' : 'create',
        mode: row.mode === 'frames' ? 'frames' : row.mode === 'edit' ? d.mode : 'refs',
        refs: refs.map((u) => u.file),
        start: slot('start'),
        end: slot('end'),
        source: slot('source'),
        prompt: row.prompt,
        params,
      };
      change(m ? fitted(next, m) : next, { flash: get().flash + 1 });
    },
  };
});
