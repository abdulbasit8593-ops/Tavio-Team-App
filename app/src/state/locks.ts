// The locks of the Make form. A person closes the lock at the right of a heading (Model, How to make it, Aspect ratio,
// Quality, Duration): from then on that choice keeps its value, whatever else changes the form (another model,
// another way of making, another tab or project, an old take's settings put back, a manager's change, a start of the
// app), until the same lock is pressed again.
//
// Where a lock lives: with the person, on this laptop (`takes.locks.<the person's id>`, through lib/prefs.ts), apart
// for each side of the form (videos, pictures). A setting's lock is kept by the setting's id and holds the locked
// value; the model's lock holds the model, the way's lock the way of making (`picks`). A lock is not part of a Make
// form: every tab has its own form (v2/tabs.ts) and all of them are under the same locks at once.
//
// How a lock holds. A setting: the form's controls and its request are made with the locked values laid over the
// form (`cellViews` and `toRequest` in lib/manifest.ts take them), so nothing that fills the form can show or send
// another value; besides that, the form that is shown takes each locked value its model accepts (`settle`). The model
// and the way of making: whenever anything moved the form off them, `settle` puts the form back on them (the prompt,
// the files and the settings stay). When that cannot be done (the locked model is no longer offered, the model has no
// such way), the form says so in one line and nothing is sent (`pinStop` in lib/manifest.ts).
import { create } from 'zustand';
import type { Row } from '../lib/ipc';
import { sideOf, wayOf, waysOf } from '../lib/manifest';
import type { Held, ParamValue, Pins, Side, Way } from '../lib/manifest';
import { loadPref, savePref } from '../lib/prefs';
import { useComposer } from './composer';
import { useSession } from './session';

interface LocksState {
  /** Whose locks these are: the person's id, 'local' where nobody signs in. */
  who: string;
  /** The locked settings of the Video side. */
  video: Held;
  /** The locked settings of the Picture side. */
  image: Held;
  /** The locked model and the locked way of making, of each side. */
  picks: Record<Side, Pins>;
  /** Closes the lock of a setting on the value it has now; pressed on a closed lock, opens it. */
  toggle(side: Side, id: string, value: ParamValue): void;
  /** Closes the model's lock on the model that is shown; pressed on a closed lock, opens it. */
  toggleModel(side: Side, model: { id: string; name: string }): void;
  /** Closes the lock of "How to make it" on the way that is on; pressed on a closed lock, opens it. */
  toggleWay(side: Side, way: Way): void;
}

const personNow = (): string => useSession.getState().auth?.user?.id ?? 'local';

/** One side's kept locks when they have the right shape; nothing kept is trusted. */
function heldOf(raw: unknown): Held {
  const out: Record<string, ParamValue> = {};
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return out;
  for (const [id, v] of Object.entries(raw)) if (typeof v === 'string' || typeof v === 'number') out[id] = v;
  return out;
}

/** One side's kept model and way locks when they have the right shape. */
function pinsOf(raw: unknown): Pins {
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const r = raw as { model?: unknown; way?: unknown };
  const out: Pins = {};
  const m = r.model as { id?: unknown; name?: unknown } | null | undefined;
  if (m !== null && typeof m === 'object' && typeof m.id === 'string' && typeof m.name === 'string') out.model = { id: m.id, name: m.name };
  if (r.way === 'new' || r.way === 'frames' || r.way === 'edit') out.way = r.way;
  return out;
}

function kept(who: string): { video: Held; image: Held; picks: Record<Side, Pins> } {
  const raw = loadPref<{ video?: unknown; image?: unknown; picks?: { video?: unknown; image?: unknown } | null } | null>(`locks.${who}`, null);
  return { video: heldOf(raw?.video), image: heldOf(raw?.image), picks: { video: pinsOf(raw?.picks?.video), image: pinsOf(raw?.picks?.image) } };
}

export const useLocks = create<LocksState>((set, get) => ({
  who: personNow(),
  ...kept(personNow()),

  toggle(side, id, value) {
    const next: Record<string, ParamValue> = { ...get()[side] };
    if (Object.prototype.hasOwnProperty.call(next, id)) delete next[id];
    else next[id] = value;
    set(side === 'video' ? { video: next } : { image: next });
    keep();
  },

  toggleModel(side, model) {
    const { model: was, ...rest } = get().picks[side];
    set({ picks: { ...get().picks, [side]: was === undefined ? { ...rest, model } : rest } });
    keep();
  },

  toggleWay(side, way) {
    const { way: was, ...rest } = get().picks[side];
    set({ picks: { ...get().picks, [side]: was === undefined ? { ...rest, way } : rest } });
    keep();
  },
}));

/** Writes the person's locks to this laptop. */
function keep(): void {
  const { who, video, image, picks } = useLocks.getState();
  savePref(`locks.${who}`, { video, image, picks });
}

// Another person signs in on this laptop: their own locks are taken.
useSession.subscribe(() => {
  const who = personNow();
  if (who !== useLocks.getState().who) useLocks.setState({ who, ...kept(who) });
});

/**
 * The form that is shown goes back on the locked model and the locked way of making when something moved it off them
 * (another tab's form, an old take put back, a new form), and takes each locked value its model accepts.
 */
function settle(): void {
  const { model, models, draft, hold, pickModel, pickWay } = useComposer.getState();
  if (!model) return;
  const side = sideOf(model.manifest);
  const locks = useLocks.getState();
  const pins = locks.picks[side];
  // The locked model, while it is offered. The change comes back here, for the way and the settings.
  const wanted = pins.model;
  if (wanted !== undefined && wanted.id !== model.manifest.id && models.some((m) => m.manifest.id === wanted.id && sideOf(m.manifest) === side)) {
    pickModel(wanted.id);
    return;
  }
  // The locked way, while the model has it.
  if (pins.way !== undefined && wayOf(draft) !== pins.way && waysOf(model.manifest).includes(pins.way)) {
    pickWay(pins.way);
    return;
  }
  const held = locks[side];
  if (Object.keys(held).length > 0) hold(held);
}
// Once whatever changed the form or a lock has finished: one action may set the store several times, and the form
// is only whole again after the last of them.
let due = false;
function settleSoon(): void {
  if (due) return;
  due = true;
  queueMicrotask(() => {
    due = false;
    settle();
  });
}
useComposer.subscribe(settleSoon);
useLocks.subscribe(settleSoon);

/** The way of making an item was sent with. */
const wayOfMode = (mode: string): Way => (mode === 'edit' ? 'edit' : mode === 'frames' ? 'frames' : 'new');

/**
 * True when an item that was just put back into the form (Use again) was made with another value than one of the
 * person's locks holds (a setting, the model, the way of making): that lock stayed, so not all of the item is in the
 * form.
 */
export function lockKept(row: Row): boolean {
  const model = useComposer.getState().model;
  if (!model) return false;
  const pins = useLocks.getState().picks[sideOf(model.manifest)];
  if (pins.model !== undefined && pins.model.id !== row.model) return true;
  if (pins.way !== undefined && pins.way !== wayOfMode(row.mode)) return true;
  let own: unknown = null;
  try {
    own = JSON.parse(row.params_json);
  } catch {
    return false;
  }
  if (own === null || typeof own !== 'object') return false;
  const made = own as Record<string, unknown>;
  return Object.entries(useLocks.getState()[sideOf(model.manifest)]).some(([id, value]) => id in made && made[id] !== value);
}
