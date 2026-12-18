// "All / Pictures / Videos" above the gallery: which kind of item the gallery shows. It is kept for each tab and its
// project while the app is open, like the gallery's other filters (another tab has its own; opening another project
// in the tab starts on All).
//
// The list of a project comes from the app core as one packed block (lib/tileIndex.ts: a 16-byte header, then one
// record of a fixed size for each item). The kind is read from each record's size byte, the same mark the tiles use,
// so the shorter list is cut here from the block the gallery already has: nothing is read again.
import { create } from 'zustand';
import { isPictureSize, parseTileIndex } from '../../lib/tileIndex';
import type { TileIndex } from '../../lib/tileIndex';
import { openTabId } from '../tabs';

export type Kind = 'all' | 'image' | 'video';

interface KindState {
  /** The kind picked, by tab and project (`kindKey`); absent means All. */
  by: Record<string, Kind>;
  pick(key: string, kind: Kind): void;
}

export const useKind = create<KindState>((set, get) => ({
  by: {},
  pick(key, kind) {
    set({ by: { ...get().by, [key]: kind } });
  },
}));

/** Where the open tab keeps the kind for this project. */
export const kindKey = (projectId: number | null): string => `${openTabId()}:${projectId ?? ''}`;

/** The kind the open tab shows for this project. */
export const kindNow = (projectId: number | null): Kind => useKind.getState().by[kindKey(projectId)] ?? 'all';

const HEADER = 16;
// The list is patched in place when an item changes (`rev` counts those), so a cut list is good for one `rev` only.
const cut = new WeakMap<TileIndex, { rev: number; kind: Kind; out: TileIndex }>();

/** The list with only the pictures, or only the videos, in the same order; the list itself for All. */
export function onlyKind(index: TileIndex, kind: Kind, rev: number): TileIndex {
  if (kind === 'all' || index.count === 0) return index;
  const had = cut.get(index);
  if (had && had.rev === rev && had.kind === kind) return had.out;
  const record = (index.bytes.length - HEADER) / index.count;
  const keep: number[] = [];
  for (let i = 0; i < index.count; i++) if (isPictureSize(index.resolution[i]) === (kind === 'image')) keep.push(i);
  const bytes = new Uint8Array(HEADER + keep.length * record);
  bytes.set(index.bytes.subarray(0, HEADER));
  new DataView(bytes.buffer).setUint32(8, keep.length, true);
  keep.forEach((i, k) => bytes.set(index.bytes.subarray(HEADER + i * record, HEADER + (i + 1) * record), HEADER + k * record));
  const out = parseTileIndex(bytes.buffer);
  cut.set(index, { rev, kind, out });
  return out;
}
