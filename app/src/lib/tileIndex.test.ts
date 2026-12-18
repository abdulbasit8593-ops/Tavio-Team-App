import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encodeTiles } from '../test/fakeIndex';
import type { FakeRecord } from '../test/fakeIndex';
import { mergeTiles, parseTileIndex, positionOf, resolutionLabel, statusKind } from './tileIndex';

const file = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), '../../../fixtures/tile_index_v1.bin'));
const golden = file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength) as ArrayBuffer;

test('reads the index the Rust encoder wrote', () => {
  const t = parseTileIndex(golden);
  expect(t.count).toBe(3);
  expect(Array.from(t.id)).toEqual([1, 2, 3]);
  expect(Array.from(t.createdAt)).toEqual([1794000000, 1793990000, 1793900000]);
  expect(t.aspect[0]).toBeCloseTo(0.5625, 6);
  expect(t.aspect[1]).toBeCloseTo(16 / 9, 5);
  expect(Array.from(t.durationDs)).toEqual([100, 50, 150]);
  expect(Array.from(t.status)).toEqual([2, 1, 3]);
  expect(t.flags[0]).toBe(30);
  expect(Array.from(t.resolution)).toEqual([0, 1, 0]);
  expect(t.progress[1]).toBe(42);
  expect(t.posterHex(0)).toBe('000102030405060708090a0b0c0d0e0f');
  expect(Array.from(t.thumb(0))).toEqual(Array.from({ length: 21 }, (_, i) => i + 1));
  expect(t.thumb(1).length).toBe(0);
});

test('rejects damaged input', () => {
  expect(() => parseTileIndex(new ArrayBuffer(3))).toThrow('bad tile index');
  const bad = golden.slice(0);
  new Uint8Array(bad)[0] = 88;
  expect(() => parseTileIndex(bad)).toThrow('bad tile index');
  expect(() => parseTileIndex(golden.slice(0, 100))).toThrow('bad tile index');
});

const rec = (id: number, createdAt: number, more: Partial<FakeRecord> = {}): FakeRecord => ({ id, createdAt, ...more });
const base = () => parseTileIndex(encodeTiles([rec(3, 300, { status: 1, progress: 10 }), rec(2, 200), rec(1, 100)]));

test('progress is patched in place', () => {
  const ix = base();
  const m = mergeTiles(ix, [3], encodeTiles([rec(3, 300, { status: 1, progress: 55 })]));
  expect(m.index).toBe(ix);
  expect(m.structural).toBe(false);
  expect(m.changed).toEqual([0]);
  expect(ix.progress[0]).toBe(55);
});
test('a finished video with the same shape is patched in place, poster included', () => {
  const ix = base();
  const m = mergeTiles(ix, [3], encodeTiles([rec(3, 300, { status: 2, progress: 100, flags: 4, posterHex: 'ab'.repeat(16) })]));
  expect(m.index).toBe(ix);
  expect(ix.posterHex(0)).toBe('ab'.repeat(16));
  expect(statusKind(ix.status[0])).toBe('done');
});
test('a new shape, a new id and a removed id are structural', () => {
  const ix = base();
  expect(mergeTiles(ix, [3], encodeTiles([rec(3, 300, { aspect: 1.7778 })])).structural).toBe(true);
  const added = mergeTiles(ix, [4], encodeTiles([rec(4, 250)]));
  expect(Array.from(added.index.id)).toEqual([3, 4, 2, 1]);
  expect(added.index).not.toBe(ix);
  expect(added.changed).toEqual([1]);
  expect(Array.from(mergeTiles(ix, [2], encodeTiles([])).index.id)).toEqual([3, 1]);
});
test('equal times order by id, newest id first', () => {
  expect(Array.from(mergeTiles(base(), [9], encodeTiles([rec(9, 200)])).index.id)).toEqual([3, 9, 2, 1]);
});
test('unknown bytes parse', () => {
  const ix = parseTileIndex(encodeTiles([rec(1, 1, { status: 9, resolution: 7, reason: 2 })]));
  expect(statusKind(ix.status[0])).toBe('queued');
  expect(resolutionLabel(ix.resolution[0])).toBe('');
  expect(ix.reason[0]).toBe(2);
});
test('positionOf finds ids and answers -1 for absent ones', () => {
  const ix = base();
  expect(positionOf(ix, 2)).toBe(1);
  expect(positionOf(ix, 99)).toBe(-1);
});
test('a removed id that was never in the index changes nothing', () => {
  const ix = base();
  const m = mergeTiles(ix, [77], encodeTiles([]));
  expect(m.index).toBe(ix);
  expect(m.structural).toBe(false);
  expect(m.changed).toEqual([]);
});
test('a structural merge keeps the unchanged records byte for byte', () => {
  const ix = parseTileIndex(encodeTiles([rec(3, 300, { thumb: [1, 2, 3], posterHex: 'cd'.repeat(16) }), rec(1, 100)]));
  const m = mergeTiles(ix, [2], encodeTiles([rec(2, 200)]));
  expect(Array.from(m.index.id)).toEqual([3, 2, 1]);
  expect(Array.from(m.index.thumb(0))).toEqual([1, 2, 3]);
  expect(m.index.posterHex(0)).toBe('cd'.repeat(16));
});

test('a structural merge of one new record among 50,000 keeps the order and the other records byte for byte', () => {
  const n = 50_000;
  // Newest first; every tenth pair shares a time (ordered by id, newest id first).
  const records = Array.from({ length: n }, (_, k) => rec(n - k, 2_000_000 - Math.floor(k / 2) * 10, {
    aspect: 0.4 + (k % 7) * 0.3, status: k % 5 === 0 ? 3 : 2, flags: k % 3, thumb: [k % 256, (k * 7) % 256], posterHex: (k % 251).toString(16).padStart(32, '0'),
  }));
  const ix = parseTileIndex(encodeTiles(records));
  const old = ix.bytes.slice();
  for (const [id, createdAt, at] of [[60_001, 3_000_000, 0], [60_002, 2_000_000 - 12_340, 2468], [60_003, 1_000, n]] as const) {
    const m = mergeTiles(ix, [id], encodeTiles([rec(id, createdAt, { status: 2, aspect: 1.7778 })]));
    expect(m.structural).toBe(true);
    expect(m.index.count).toBe(n + 1);
    expect(m.changed).toEqual([at]);
    expect(m.index.id[at]).toBe(id);
    for (let i = 1; i <= n; i++) {
      const a = m.index.createdAt[i - 1];
      const b = m.index.createdAt[i];
      expect(a > b || (a === b && m.index.id[i - 1] > m.index.id[i])).toBe(true);
    }
    // Every old record, in its old order, byte for byte, around the new one.
    const out = m.index.bytes;
    expect(Array.from(out.subarray(0, 16)).slice(12)).toEqual(Array.from(old.subarray(12, 16)));
    const before = out.subarray(16, 16 + at * 64);
    const after = out.subarray(16 + (at + 1) * 64);
    expect(sameAll(before, old.subarray(16, 16 + at * 64))).toBe(true);
    expect(sameAll(after, old.subarray(16 + at * 64))).toBe(true);
    expect(positionOf(m.index, 1)).toBe(at === n ? n - 1 : n);
  }
  expect(sameAll(ix.bytes, old)).toBe(true); // the old index is left as it was
});
const sameAll = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, k) => v === b[k]);

test('statusKind folds the server states', () => {
  expect([0, 1, 2, 3, 4, 5, 6, 7, 8, 200].map(statusKind)).toEqual(
    ['queued', 'running', 'done', 'failed', 'failed', 'running', 'running', 'running', 'queued', 'queued']);
});
