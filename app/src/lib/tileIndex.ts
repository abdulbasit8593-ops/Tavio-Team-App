// Reads the binary tile index written by crates/core/src/tile.rs (little-endian,
// 16-byte header, then fixed 64-byte records). Structure of arrays: no object per item.

export const STATUS = { queued: 0, running: 1, done: 2, failed: 3, cancelled: 4, submitting: 5, downloading: 6, processing: 7 } as const;
/**
 * `waiting`: the take waits for its maker's laptop (the app there is closed or offline). `elsewhere`: the full file of
 * this finished take is not on this laptop but on the laptop that made it; with `inDrive`, its maker also sent it to
 * their own Google Drive.
 */
export const FLAG = { downloaded: 1, audio: 2, poster: 4, preview: 8, proxy: 16, waiting: 32, elsewhere: 64, inDrive: 128 } as const;

export interface TileIndex {
  count: number;
  id: Uint32Array;
  createdAt: Uint32Array;
  aspect: Float32Array;
  durationDs: Uint16Array;
  status: Uint8Array;
  flags: Uint8Array;
  resolution: Uint8Array;
  progress: Uint8Array;
  reason: Uint8Array;
  /** The whole blob; records are patched in it. */
  bytes: Uint8Array;
  posterHex(i: number): string;
  thumb(i: number): Uint8Array;
}

export type StatusKind = 'queued' | 'running' | 'done' | 'failed';

/** 1, 5, 6, 7 running; 2 done; 3, 4 failed; every other byte queued. */
export function statusKind(b: number): StatusKind {
  if (b === 1 || b === 5 || b === 6 || b === 7) return 'running';
  if (b === 2) return 'done';
  return b === 3 || b === 4 ? 'failed' : 'queued';
}

/**
 * The size bytes, by their label (`size_byte_for` in crates/core/src/manifest.rs). A video's are 0 to 9, a picture's
 * 10 to 29; 9 and 29 are "a size with no name of its own, or none" and have no label.
 */
const SIZE: Record<number, string> = {
  0: '480p', 1: '720p', 2: '1080p', 3: '360p', 4: '540p', 5: '512p', 6: '768p', 7: '2K', 8: '4K',
  10: '1K', 11: '1.5K', 12: '2K', 13: '4K', 14: '0.5K', 15: '3K', 16: '8K', 17: '1MP', 18: '2MP', 19: '3MP', 20: '4MP', 21: '768SQ',
};

/** Whether a size byte is a picture's (10 to 29): the one reliable mark that an item is a picture and not a video. */
export function isPictureSize(b: number): boolean {
  return b >= 10 && b <= 29;
}

/** The size as people read it ('720p', '2K'); '' for a size with no name of its own. */
export function resolutionLabel(b: number): string {
  return SIZE[b] ?? '';
}

const HEADER = 16;
const RECORD = 64;
const THUMB_MAX = 28;
const MAGIC = 0x58494b54; // "TKIX" read as little-endian
const HEX = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));

function bad(): never {
  throw new Error('bad tile index');
}

export function parseTileIndex(buf: ArrayBuffer): TileIndex {
  if (buf.byteLength < HEADER) bad();
  const view = new DataView(buf);
  if (view.getUint32(0, true) !== MAGIC) bad();
  if (view.getUint32(4, true) !== 1) bad();
  const count = view.getUint32(8, true);
  if (view.getUint32(12, true) !== RECORD) bad();
  if (buf.byteLength !== HEADER + count * RECORD) bad();

  const bytes = new Uint8Array(buf);
  const id = new Uint32Array(count);
  const createdAt = new Uint32Array(count);
  const aspect = new Float32Array(count);
  const durationDs = new Uint16Array(count);
  const status = new Uint8Array(count);
  const flags = new Uint8Array(count);
  const resolution = new Uint8Array(count);
  const progress = new Uint8Array(count);
  const reason = new Uint8Array(count);

  for (let i = 0, o = HEADER; i < count; i++, o += RECORD) {
    if (bytes[o + 18] > THUMB_MAX) bad();
    id[i] = view.getUint32(o, true);
    createdAt[i] = view.getUint32(o + 4, true);
    aspect[i] = view.getFloat32(o + 8, true);
    durationDs[i] = view.getUint16(o + 12, true);
    status[i] = bytes[o + 14];
    flags[i] = bytes[o + 15];
    resolution[i] = bytes[o + 16];
    progress[i] = bytes[o + 17];
    reason[i] = bytes[o + 19];
  }

  return {
    count, id, createdAt, aspect, durationDs, status, flags, resolution, progress, reason, bytes,
    posterHex(i) {
      const o = HEADER + i * RECORD + 20;
      let s = '';
      for (let k = 0; k < 16; k++) s += HEX[bytes[o + k]];
      return s;
    },
    thumb(i) {
      const o = HEADER + i * RECORD;
      return bytes.subarray(o + 36, o + 36 + bytes[o + 18]);
    },
  };
}

const idMaps = new WeakMap<TileIndex, Map<number, number>>();

/** Position of a video in the index, -1 when absent. The id map is built once per index object. */
export function positionOf(index: TileIndex, id: number): number {
  let m = idMaps.get(index);
  if (!m) {
    m = new Map();
    for (let i = 0; i < index.count; i++) m.set(index.id[i], i);
    idMaps.set(index, m);
  }
  return m.get(id) ?? -1;
}

export interface Merge {
  index: TileIndex;
  changed: number[];
  structural: boolean;
}

function recordAt(index: TileIndex, i: number): Uint8Array {
  const o = HEADER + i * RECORD;
  return index.bytes.subarray(o, o + RECORD);
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  for (let k = 0; k < RECORD; k++) if (a[k] !== b[k]) return false;
  return true;
}

function writeFields(index: TileIndex, i: number): void {
  const o = HEADER + i * RECORD;
  const b = index.bytes;
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  index.createdAt[i] = view.getUint32(o + 4, true);
  index.aspect[i] = view.getFloat32(o + 8, true);
  index.durationDs[i] = view.getUint16(o + 12, true);
  index.status[i] = b[o + 14];
  index.flags[i] = b[o + 15];
  index.resolution[i] = b[o + 16];
  index.progress[i] = b[o + 17];
  index.reason[i] = b[o + 19];
}

/**
 * `patch` is a tile index of the records that came back for `ids`. A record whose id is present and whose aspect is
 * unchanged is overwritten in place (same index object). Otherwise (new id, removed id = asked but not in the patch,
 * or a changed aspect) a new index is built, newest first (createdAt desc, id desc), and `structural` is true.
 */
export function mergeTiles(index: TileIndex, ids: number[], patch: ArrayBuffer): Merge {
  const p = parseTileIndex(patch);
  const incoming = new Set<number>();
  for (let k = 0; k < p.count; k++) incoming.add(p.id[k]);

  let structural = false;
  for (let k = 0; k < p.count && !structural; k++) {
    const pos = positionOf(index, p.id[k]);
    if (pos < 0 || index.aspect[pos] !== p.aspect[k]) structural = true;
  }
  for (let k = 0; k < ids.length && !structural; k++) {
    if (!incoming.has(ids[k]) && positionOf(index, ids[k]) >= 0) structural = true;
  }

  if (!structural) {
    const changed: number[] = [];
    for (let k = 0; k < p.count; k++) {
      const pos = positionOf(index, p.id[k]);
      const next = recordAt(p, k);
      if (sameBytes(recordAt(index, pos), next)) continue;
      index.bytes.set(next, HEADER + pos * RECORD);
      writeFields(index, pos);
      changed.push(pos);
    }
    changed.sort((a, b) => a - b);
    return { index, changed, structural: false };
  }

  const asked = new Set(ids);
  const recs: { id: number; createdAt: number; rec: Uint8Array }[] = [];
  for (let i = 0; i < index.count; i++) {
    if (asked.has(index.id[i]) || incoming.has(index.id[i])) continue;
    recs.push({ id: index.id[i], createdAt: index.createdAt[i], rec: recordAt(index, i) });
  }
  for (let k = 0; k < p.count; k++) recs.push({ id: p.id[k], createdAt: p.createdAt[k], rec: recordAt(p, k) });
  recs.sort((a, b) => b.createdAt - a.createdAt || b.id - a.id);

  const out = new Uint8Array(HEADER + recs.length * RECORD);
  out.set(index.bytes.subarray(0, HEADER));
  new DataView(out.buffer).setUint32(8, recs.length, true);
  recs.forEach((r, i) => out.set(r.rec, HEADER + i * RECORD));
  const next = parseTileIndex(out.buffer);
  const changed: number[] = [];
  for (let k = 0; k < p.count; k++) changed.push(positionOf(next, p.id[k]));
  changed.sort((a, b) => a - b);
  return { index: next, changed, structural: true };
}
