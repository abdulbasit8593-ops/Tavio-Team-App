import type { TileIndex } from '../lib/tileIndex';
import { FLAG, STATUS, parseTileIndex } from '../lib/tileIndex';

function mulberry32(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** n values between 0.4 and 2.4 from a seeded generator. */
export function seededAspects(n: number, seed: number): number[] {
  const rnd = mulberry32(seed);
  return Array.from({ length: n }, () => 0.4 + rnd() * 2);
}

export interface FakeRecord {
  id: number;
  createdAt: number;
  aspect?: number;
  durationDs?: number;
  status?: number;
  flags?: number;
  resolution?: number;
  progress?: number;
  reason?: number;
  posterHex?: string;
  thumb?: number[];
}

/** The same bytes as the Rust encoder (crates/core/src/tile.rs), records in the order given. */
export function encodeTiles(records: FakeRecord[]): ArrayBuffer {
  const out = new Uint8Array(16 + records.length * 64);
  const view = new DataView(out.buffer);
  view.setUint32(0, 0x58494b54, true);
  view.setUint32(4, 1, true);
  view.setUint32(8, records.length, true);
  view.setUint32(12, 64, true);
  records.forEach((r, i) => {
    const o = 16 + i * 64;
    const thumb = r.thumb && r.thumb.length <= 28 ? r.thumb : [];
    view.setUint32(o, r.id, true);
    view.setUint32(o + 4, r.createdAt, true);
    view.setFloat32(o + 8, r.aspect ?? 0.5625, true);
    view.setUint16(o + 12, r.durationDs ?? 0, true);
    out[o + 14] = r.status ?? STATUS.queued;
    out[o + 15] = r.flags ?? 0;
    out[o + 16] = r.resolution ?? 0;
    out[o + 17] = r.progress ?? 0;
    out[o + 18] = thumb.length;
    out[o + 19] = r.reason ?? 0;
    const hex = r.posterHex ?? '';
    for (let k = 0; k < 16; k++) out[o + 20 + k] = parseInt(hex.substr(k * 2, 2) || '00', 16);
    out.set(thumb, o + 36);
  });
  return out.buffer;
}

/** ids 1..n, all done, with poster flags, created one minute apart (newest first). */
export function fakeIndex(aspects: number[]): TileIndex {
  const base = 1_794_000_000;
  return parseTileIndex(
    encodeTiles(
      aspects.map((aspect, i) => ({
        id: i + 1,
        createdAt: base - i * 60,
        aspect,
        durationDs: 100,
        status: STATUS.done,
        flags: FLAG.poster,
        progress: 100,
        posterHex: (i + 1).toString(16).padStart(32, '0'),
      })),
    ),
  );
}
