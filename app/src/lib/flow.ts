// Google Flow on this laptop. Some models can be made with Google Flow instead of an API: then the take is made in the
// person's own Chrome, signed in to the company's Google account (one account for the whole team), by a small helper
// program the app starts hidden. This
// file is what the pages know of it: is the helper running, is Chrome connected, who is signed in, is the queue paused,
// which of this laptop's takes wait and why (the helper's own plain sentences), and the person's buttons.
//
// "Google Flow" is the one name of a way of making that every person may read, because the person has to act on it
// (Chrome, the extension, the sign-in). Nothing here carries a price, a key or the name of an API.
import { create } from 'zustand';
import { invoke, listen } from './invoke';

/** The helper's queue, as it says it. */
export interface FlowQueue {
  paused?: boolean;
  /** Why it is paused: FLOW_49 ("unusual activity"), FLOW_50 ("too much traffic"), FLOW_STOP, PAUSED_BY_YOU, ... */
  code?: string;
  text?: string;
  /** A person must do something (look at Flow, press Resume). False: it goes on by itself. */
  needs_you?: boolean;
  /** When a timed pause ends (ISO time). */
  until?: string | null;
  /** The buttons that make sense now: "resume", "pause", "wait". */
  actions?: string[];
  queued?: number;
  running?: number;
}

/** What the helper says of itself (`GET /api/status`). */
export interface FlowStatus {
  /** A take sent now would start. */
  ready?: boolean;
  /** What blocks work: NO_CHROME, SIGNED_OUT, a queue pause code, ... Missing: nothing. */
  code?: string;
  /** That, in one plain sentence. */
  text?: string;
  chrome_connected?: boolean;
  signed_in?: boolean | null;
  /** Who is signed in to Google Flow in Chrome. Only Settings is given it. */
  account?: { email?: string; name?: string; plan?: string; credits?: number | string } | null;
  queue?: FlowQueue;
  version?: string;
}

/** A take of this laptop that waits for something on Google Flow. */
export interface FlowWait {
  /** The item's id on this laptop. */
  id: number;
  code: string;
  /** The helper's own sentence. */
  text: string;
}

export interface FlowView {
  /** The helper program came with this app. */
  installed: boolean;
  running: boolean;
  /** Why the helper is not running, in a sentence; null while it runs or was never needed. */
  problem: string | null;
  status: FlowStatus | null;
  waits: FlowWait[];
  /** The items whose bigger file is being fetched from Google Flow now ("Get in 4K"). */
  getting?: { id: number; size: string }[];
  /** Settings only: the folder to pick in Chrome's "Load unpacked". */
  extension_dir?: string;
  extension_problem?: string;
}

/** A rule for one of Flow's warnings: wait for the person, pause some minutes, or reload the Flow tab and go on. */
export interface FlowRule {
  action: 'wait' | 'pause' | 'refresh';
  minutes: number;
}

export interface FlowSettings {
  settings: { flow49: FlowRule; flow50: FlowRule; [more: string]: unknown };
  limits?: { minutes?: number; actions?: string[] };
}

/** What is known now, without starting anything. `account`: with the Google address (Settings only). */
export const flowState = (account = false) => invoke<FlowView>('flow_state', { account });
/** Settings > Google Flow was opened: starts the helper when it is not running and answers with the account. */
export const flowOpen = () => invoke<FlowView>('flow_open');
/** A button: 'resume', 'pause' (with minutes), 'wait', 'show' (the Flow window comes to the front), 'check'. */
export const flowAct = (action: 'resume' | 'pause' | 'wait' | 'show' | 'check', minutes?: number) => invoke<string>('flow_act', { action, minutes });
export const flowSettings = () => invoke<FlowSettings>('flow_settings');
export const flowSettingsSet = (settings: Record<string, unknown>) => invoke<FlowSettings>('flow_settings_set', { settings });
/** Opens the extension's folder in Windows Explorer; answers its path. */
export const flowExtensionFolder = () => invoke<string>('flow_extension_folder');

/** The mark a model carries in the list every person gets when it is made with Google Flow. */
export const FLOW_CAP = 'google_flow';

/** The few words a tile has room for; the whole sentence is its tooltip. */
export function waitShort(w: Pick<FlowWait, 'code' | 'text'>): string {
  switch (w.code) {
    case 'SIGNED_OUT':
      return 'Sign in to Google Flow';
    case 'NO_CHROME':
      return 'Chrome is not connected';
    case 'NO_HELPER':
      return 'Google Flow cannot start';
    case 'FLOW_49':
      return 'Paused for the team: Google Flow saw unusual activity';
    case 'FLOW_50':
      return 'Paused for the team: Google Flow has too much traffic';
    case 'FLOW_STOP':
      return 'Paused: look at Google Flow';
    case 'PAUSED_BY_YOU':
      return 'Google Flow is paused';
    case 'MODEL_QUOTA':
      return "The team's limit for today is reached";
    case 'PAGE_CHANGED':
      return "Google Flow's page changed";
    case 'WRONG_ACCOUNT':
      return "Not the company's Google account";
    case 'STARTING':
    case 'CHECKING':
    case 'ACCOUNT_UNKNOWN':
      return 'Google Flow is starting';
    case 'RETRY':
      return 'Google Flow tries again soon';
    default:
      return 'Waiting for Google Flow';
  }
}

/** A size Google Flow can hand a finished item over in: a picture in 2K or 4K, a video in 1080p or 4K. */
export type BigSize = '2k' | '4k' | '1080p';

/** The size as people read it: "4K", "2K", "1080p". */
export const sizeLabel = (size: string): string => (size.endsWith('k') ? size.toUpperCase() : size);

/** What "Get in 4K" came to. */
export type BiggerAnswer =
  | { state: 'done'; size: string; file: string; repeat?: boolean }
  /** Google Flow asks credits for it. Nothing was spent: ask the person, then send it again with the yes. */
  | { state: 'credits'; size: string; credits: number | null; text: string }
  /** Google Flow's limit for these downloads is reached. `flow_says`: Google Flow's own words, when it gave any. */
  | { state: 'limit'; size: string; text: string; flow_says: string | null };

/** Every finished item this laptop made with Google Flow, with the sizes of its bigger files that are here. */
export const flowItems = () => invoke<{ items: { id: number; sizes: string[] }[] }>('flow_items');
/** Fetches the item from Google Flow in a bigger size; answers when Google Flow is done (a picture: about a minute). */
export const flowBigger = (id: number, size: BigSize, allowCredits = false) => invoke<BiggerAnswer>('flow_bigger', { id, size, allowCredits });
/** Opens Windows Explorer at the item's bigger file. */
export const flowBiggerShow = (id: number, size: string) => invoke<void>('flow_bigger_show', { id, size });

/** The sizes above the one an item was made in: what "Get in ..." offers. `made` is the item's own size ("1K", "720p"). */
export function biggerSizes(picture: boolean, made: string): BigSize[] {
  if (!picture) return ['1080p', '4k'];
  const m = made.toUpperCase();
  if (m === '4K') return [];
  return m === '2K' ? ['4k'] : ['2k', '4k'];
}

interface FlowState {
  view: FlowView | null;
  /** The waiting takes by their id on this laptop. */
  waits: Record<number, FlowWait>;
  /**
   * The finished items this laptop made with Google Flow, by their id: the sizes of the bigger files that are on
   * this laptop. An item that is not here was not made with Google Flow (or was made before its name at Google Flow was kept).
   */
  items: Record<number, string[]>;
  /** The items whose bigger file is being fetched now, by their id: the size. */
  getting: Record<number, string>;
  read(): Promise<void>;
  /** Reads `items` again: after an item was finished, and after a bigger file was saved. */
  readItems(): Promise<void>;
  set(view: FlowView): void;
}

const byId = (list: FlowWait[]): Record<number, FlowWait> => Object.fromEntries(list.map((w) => [w.id, w]));
const gettingOf = (view: FlowView): Record<number, string> => Object.fromEntries((view.getting ?? []).map((g) => [g.id, g.size]));

export const useFlow = create<FlowState>((set) => ({
  view: null,
  waits: {},
  items: {},
  getting: {},
  async read() {
    try {
      const view = await flowState(false);
      set({ view, waits: byId(view.waits ?? []), getting: gettingOf(view) });
    } catch (e) {
      console.error('reading Google Flow failed', e);
    }
  },
  async readItems() {
    try {
      const got = await flowItems();
      set({ items: Object.fromEntries(got.items.map((i) => [i.id, i.sizes])) });
    } catch {
      // nobody is signed in yet: no items
      set({ items: {} });
    }
  },
  set(view) {
    set({ view, waits: byId(view.waits ?? []), getting: gettingOf(view) });
  },
}));

// The app core says when anything a person would read changed.
void listen('flow-changed', () => void useFlow.getState().read());
void useFlow.getState().read();
// Which items were made with Google Flow is read again a moment after the gallery changed (an item was finished, a
// bigger file was saved): one read for a burst of changes.
let itemsSoon: ReturnType<typeof setTimeout> | undefined;
void listen('gens-changed', () => {
  clearTimeout(itemsSoon);
  itemsSoon = setTimeout(() => void useFlow.getState().readItems(), 400);
});
// another person signed in: their items
void listen('session-changed', () => void useFlow.getState().readItems());
void useFlow.getState().readItems();
