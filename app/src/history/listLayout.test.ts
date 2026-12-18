import { expect, test } from 'vitest';
import { encodeTiles } from '../test/fakeIndex';
import { parseTileIndex } from '../lib/tileIndex';
import { DAY_HEIGHT, ROW_HEIGHT, keepListAnchor, layoutList, sectionOf, visibleRows } from './listLayout';

const rec = (id: number, createdAt: number) => ({ id, createdAt, status: 2 });
const DAY = 86400;

test('rows stack under day headings', () => {
  const ix = parseTileIndex(encodeTiles([rec(3, DAY * 2 + 10), rec(2, DAY * 2 + 5), rec(1, DAY + 5)]));
  const l = layoutList(ix, 4, 0);
  expect(l.rowH).toBe(108 + 16);
  expect(Array.from(l.y)).toEqual([44, 44 + 126, 44 + 126 * 2 + 44]);
  expect(Array.from(l.sectionStart)).toEqual([0, 2]);
  expect(Array.from(l.sectionY)).toEqual([0, 44 + 126 * 2]);
  expect(l.height).toBe(44 + 126 * 2 + 44 + 124);
  expect(visibleRows(l, 0, 100)).toEqual([0, 1]);
  expect(layoutList(parseTileIndex(encodeTiles([])), 4, 0).height).toBe(0);
});

test('the row height follows the column count', () => {
  expect(ROW_HEIGHT).toEqual({ 2: 150, 3: 128, 4: 108, 5: 92, 6: 76, 7: 60 });
  const ix = parseTileIndex(encodeTiles([rec(1, 10)]));
  expect(layoutList(ix, 2, 0).rowH).toBe(166);
  expect(layoutList(ix, 7, 0).rowH).toBe(76);
  // columns outside 2..7 are clamped
  expect(layoutList(ix, 1, 0).rowH).toBe(166);
  expect(layoutList(ix, 9, 0).rowH).toBe(76);
});

test('the window is found by binary search and stays small on 50,000 rows', () => {
  const recs = Array.from({ length: 50000 }, (_, i) => rec(50000 - i, 2_000_000 - i * 600));
  const ix = parseTileIndex(encodeTiles(recs));
  const l = layoutList(ix, 4, 0);
  const [a, b] = visibleRows(l, 100_000, 101_000);
  expect(b - a).toBeLessThanOrEqual(10);
  expect(l.y[a] + l.rowH).toBeGreaterThan(100_000);
  expect(l.y[a - 1] + l.rowH).toBeLessThanOrEqual(100_000);
  expect(l.y[b - 1]).toBeLessThan(101_000);
  expect(l.y[b]).toBeGreaterThanOrEqual(101_000);
  expect(visibleRows(l, l.height + 10, l.height + 500)).toEqual([50000, 50000]);
  expect(visibleRows(l, 0, 0)).toEqual([0, 0]);
});

test('sectionOf names the day a row belongs to', () => {
  const ix = parseTileIndex(encodeTiles([rec(3, DAY * 2 + 10), rec(2, DAY * 2 + 5), rec(1, DAY + 5)]));
  const l = layoutList(ix, 4, 0);
  expect([0, 1, 2].map((p) => sectionOf(l, p))).toEqual([0, 0, 1]);
  expect(DAY_HEIGHT).toBe(44);
});

test('the scroll anchor is kept by id when the list changes', () => {
  const before = parseTileIndex(encodeTiles([rec(3, 300), rec(2, 200), rec(1, 100)]));
  const lb = layoutList(before, 4, 0);
  // a new video 4 arrives at the top
  const after = parseTileIndex(encodeTiles([rec(4, 400), rec(3, 300), rec(2, 200), rec(1, 100)]));
  const la = layoutList(after, 4, 0);
  const top = lb.y[1] + 10;
  expect(keepListAnchor(before, lb, after, la, top)).toBe(la.y[2] + 10);
  expect(keepListAnchor(before, lb, after, la, 0)).toBe(0);
  // the anchor row left: the next older one anchors
  const gone = parseTileIndex(encodeTiles([rec(3, 300), rec(1, 100)]));
  const lg = layoutList(gone, 4, 0);
  expect(keepListAnchor(before, lb, gone, lg, lb.y[1] + 10)).toBe(lg.y[1]);
});
