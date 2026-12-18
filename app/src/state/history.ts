import { create } from 'zustand';
import { tileIndex, tilesFor } from '../lib/ipc';
import type { Filter } from '../lib/ipc';
import { clearRows, dropRows } from '../lib/rowCache';
import { STATUS, mergeTiles, parseTileIndex, positionOf } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';
import { useUi } from './ui';

export interface FilterState {
  q: string;
  date: 'any' | 'today' | 'd7' | 'd30';
  hideFailed: boolean;
  downloaded: boolean;
  /** "Removed by me": the person's own removed items of the project, instead of the gallery. Absent means off. */
  removed?: boolean;
}

export const NO_FILTER: FilterState = { q: '', date: 'any', hideFailed: false, downloaded: false };

const LOAD_FAILED = 'Could not load the videos of this project.';
const REFRESH_FAILED = 'Could not update the videos.';

/** How many filters are on (an all-blank search does not count). */
export function filterCount(f: FilterState): number {
  return (f.q.trim() !== '' ? 1 : 0) + (f.date !== 'any' ? 1 : 0) + (f.hideFailed ? 1 : 0) + (f.downloaded ? 1 : 0) + (f.removed ? 1 : 0);
}

const DAYS_BACK = { today: 0, d7: 6, d30: 29 } as const;

/** since = local midnight of today minus 0, 6 or 29 days (unix seconds), null for 'any'; query = q trimmed. */
export function toIpcFilter(f: FilterState, nowMs: number): Filter {
  let since: number | null = null;
  if (f.date !== 'any') {
    const midnight = new Date(nowMs);
    midnight.setHours(0, 0, 0, 0);
    since = Math.floor(midnight.getTime() / 1000) - DAYS_BACK[f.date] * 86400;
  }
  return { query: f.q.trim(), since, hide_failed: f.hideFailed, downloaded_only: f.downloaded, ...(f.removed ? { removed_only: true } : {}) };
}

interface HistoryState {
  projectId: number | null;
  index: TileIndex | null;
  /** Bumped on every merge (the index may have been patched in place). */
  rev: number;
  /** The identity of the listed set: changes with the project or the filter, never with a merge. */
  listKey: string;
  filter: FilterState;
  selectedId: number | null;
  /** Bumped when the wall should scroll to the top (after Generate). */
  jumpTop: number;
  /** Set when the last load failed; the page shows it instead of the wall. */
  loadError: string | null;
  open(projectId: number): Promise<void>;
  setFilter(patch: Partial<FilterState>): Promise<void>;
  clearFilter(): Promise<void>;
  select(id: number | null): void;
  refresh(ids: number[]): Promise<void>;
  showNew(id: number): Promise<void>;
  /** Reads the open list again (changes may have been missed before listening started); keeps listKey. */
  resync(): Promise<void>;
  /** Forgets the project, its list and its filter (the account left); a load or refresh still on the way writes nothing. */
  reset(): void;
}

/** The first finished video, else the first one, else nothing. */
function firstPick(index: TileIndex): number | null {
  for (let i = 0; i < index.count; i++) if (index.status[i] === STATUS.done) return index.id[i];
  return index.count > 0 ? index.id[0] : null;
}

/** After a merge: the selection stays; a selected video that left hands over to the one now at its old position, else the last one, else nothing. */
function keptSelection(old: TileIndex, next: TileIndex, selectedId: number | null): number | null {
  if (selectedId === null || positionOf(next, selectedId) >= 0) return selectedId;
  const was = positionOf(old, selectedId);
  return next.count === 0 ? null : was >= 0 && was < next.count ? next.id[was] : next.id[next.count - 1];
}

function sameBlob(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

// Every open or filter change starts a new generation; an answer for an older one is dropped.
let gen = 0;
// The load in flight (refreshes wait for it, so they always read after it).
let loading: Promise<void> = Promise.resolve();
// Refreshes run one after another, so an older answer never lands after a newer one.
let refreshChain: Promise<void> = Promise.resolve();

export const useHistory = create<HistoryState>((set, get) => {
  /** Loads the whole index for the current project and filter. `keep` keeps the selection when it is still listed. */
  function load(keep: boolean): Promise<void> {
    const g = ++gen;
    const { projectId, filter } = get();
    if (projectId === null) return Promise.resolve();
    const run = (async () => {
      let index: TileIndex;
      try {
        index = parseTileIndex(await tileIndex(projectId, toIpcFilter(filter, Date.now())));
      } catch (e) {
        if (g !== gen) return;
        console.error('tile_index failed', e);
        set({ index: null, loadError: LOAD_FAILED });
        useUi.getState().say(LOAD_FAILED);
        return;
      }
      if (g !== gen) return;
      const sel = get().selectedId;
      const selectedId = keep && sel !== null && positionOf(index, sel) >= 0 ? sel : firstPick(index);
      set({ index, rev: 0, listKey: `${projectId}:${g}`, selectedId, loadError: null });
    })();
    loading = run;
    return run;
  }

  async function waitForLoads(): Promise<void> {
    let l: Promise<void>;
    do {
      l = loading;
      await l;
    } while (l !== loading);
  }

  async function doRefresh(ids: number[]): Promise<void> {
    await waitForLoads();
    const g = gen;
    const { projectId, filter, index } = get();
    if (projectId === null || index === null || ids.length === 0) return;
    let patch: ArrayBuffer;
    try {
      patch = await tilesFor(projectId, toIpcFilter(filter, Date.now()), ids);
    } catch (e) {
      if (g !== gen) return;
      console.error('tiles_for failed', e);
      useUi.getState().say(REFRESH_FAILED);
      return;
    }
    if (g !== gen) return;
    const cur = get();
    const old = cur.index!;
    let merged: ReturnType<typeof mergeTiles>;
    try {
      merged = mergeTiles(old, ids, patch);
    } catch (e) {
      // A damaged patch never empties the wall: keep what is shown.
      console.error('damaged tile patch', e);
      return;
    }
    dropRows(ids);
    set({ index: merged.index, rev: cur.rev + 1, selectedId: keptSelection(old, merged.index, cur.selectedId) });
  }

  /** Reads the whole list again and swaps it in like a merge (same listKey, selection rule); no change, no swap. */
  async function doResync(): Promise<void> {
    await waitForLoads();
    const g = gen;
    const { projectId, filter, index } = get();
    if (projectId === null || index === null) return;
    let next: TileIndex;
    try {
      next = parseTileIndex(await tileIndex(projectId, toIpcFilter(filter, Date.now())));
    } catch (e) {
      if (g !== gen) return;
      console.error('tile_index failed', e);
      useUi.getState().say(REFRESH_FAILED);
      return;
    }
    if (g !== gen) return;
    const cur = get();
    const old = cur.index!;
    if (sameBlob(old.bytes, next.bytes)) return;
    clearRows();
    set({ index: next, rev: cur.rev + 1, selectedId: keptSelection(old, next, cur.selectedId) });
  }

  /** Runs after every refresh asked before it. */
  function queue(work: () => Promise<void>): Promise<void> {
    const run = refreshChain.then(work);
    refreshChain = run.catch(() => {});
    return run;
  }

  return {
    projectId: null,
    index: null,
    rev: 0,
    listKey: '',
    filter: NO_FILTER,
    selectedId: null,
    jumpTop: 0,
    loadError: null,

    open(projectId) {
      set({ projectId, filter: NO_FILTER, index: null, selectedId: null, loadError: null });
      return load(false);
    },

    setFilter(patch) {
      set({ filter: { ...get().filter, ...patch } });
      return load(true);
    },

    clearFilter() {
      set({ filter: NO_FILTER });
      return load(true);
    },

    select(id) {
      set({ selectedId: id });
    },

    refresh(ids) {
      return queue(() => doRefresh(ids));
    },

    resync() {
      return queue(doResync);
    },

    reset() {
      ++gen;
      set({ projectId: null, index: null, rev: 0, listKey: '', filter: NO_FILTER, selectedId: null, loadError: null });
    },

    async showNew(id) {
      let g = gen;
      await get().refresh([id]);
      if (g !== gen) return; // another project or filter came first
      const listed = () => {
        const index = get().index;
        return index !== null && positionOf(index, id) >= 0;
      };
      if (!listed() && filterCount(get().filter) > 0) {
        const cleared = get().clearFilter();
        g = gen;
        await cleared;
        if (g !== gen) return;
      }
      if (!listed()) return;
      set({ selectedId: id, jumpTop: get().jumpTop + 1 });
    },
  };
});
