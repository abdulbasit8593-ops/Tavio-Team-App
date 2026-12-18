import { anchorAt, daySections, layoutMasonry, scrollTopFor, visibleItems } from './masonry';
import type { MasonryInput } from './masonry';
import { seededAspects } from '../test/fakeIndex';

test('shortest column, leftmost on ties', () => {
  const L = layoutMasonry({ count: 5, aspect: new Float32Array([0.5, 1, 1, 2, 1]), cols: 2, colWidth: 100, gap: 4 });
  expect(Array.from(L.col)).toEqual([0, 1, 1, 0, 1]);
  expect(Array.from(L.h)).toEqual([200, 100, 100, 50, 100]);
  expect(Array.from(L.x)).toEqual([0, 104, 104, 0, 104]);
  expect(Array.from(L.y)).toEqual([0, 0, 104, 204, 208]);
  expect(L.height).toBe(308);
  expect(L.colItems.map(c => Array.from(c))).toEqual([[0, 3], [1, 2, 4]]);
});

test('zero, NaN and negative sizes fall back to 9:16', () => {
  const L = layoutMasonry({ count: 3, aspect: new Float32Array([0, NaN, -1]), cols: 2, colWidth: 90, gap: 4 });
  expect(Array.from(L.h)).toEqual([160, 160, 160]);
  expect(L.height).toBe(324);
});

test('empty and single', () => {
  expect(layoutMasonry({ count: 0, aspect: new Float32Array(0), cols: 3, colWidth: 100, gap: 4 }).height).toBe(0);
  const L = layoutMasonry({ count: 1, aspect: new Float32Array([1]), cols: 3, colWidth: 100, gap: 4 });
  expect(L.height).toBe(100);
  expect(visibleItems(L, 0, 50)).toEqual([0]);
  expect(visibleItems(L, 100, 200)).toEqual([]);
});

test('a section starts below the tallest column of the one before', () => {
  const L = layoutMasonry({ count: 3, aspect: new Float32Array([0.5, 1, 1]), cols: 2, colWidth: 100, gap: 4, sectionStart: new Uint32Array([0, 2]), headerHeight: 30 });
  expect(Array.from(L.sectionY)).toEqual([0, 234]);
  expect(Array.from(L.y)).toEqual([30, 30, 264]);
  expect(Array.from(L.col)).toEqual([0, 1, 0]);
  expect(L.height).toBe(364);
});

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

const input: MasonryInput = { count: 2000, aspect: new Float32Array(seededAspects(2000, 7)), cols: 5, colWidth: 180, gap: 4 };
const L5 = layoutMasonry(input);

test('visible items agree with a brute-force check', () => {
  const rnd = mulberry32(99);
  for (let w = 0; w < 50; w++) {
    const top = Math.floor(rnd() * (L5.height + 400)) - 200;
    const bottom = top + 900;
    const expected: number[] = [];
    for (let i = 0; i < L5.y.length; i++) if (L5.y[i] < bottom && L5.y[i] + L5.h[i] > top) expected.push(i);
    expect(visibleItems(L5, top, bottom)).toEqual(expected);
  }
});

test('the anchored item is still on screen after a relayout', () => {
  const a = anchorAt(L5, 5000);
  const L4 = layoutMasonry({ ...input, cols: 4, colWidth: 226 });
  const top = scrollTopFor(L4, a);
  expect(visibleItems(L4, top, top + 800)).toContain(a.index);
  expect(scrollTopFor(L5, { index: 0, offset: -50 })).toBe(0);
});

test('day sections', () => {
  const day = 86400;
  const t = new Uint32Array([3 * day + 10, 3 * day + 5, 2 * day + 50, day + 1]);
  expect(Array.from(daySections(t, 4, 0))).toEqual([0, 2, 3]);
  expect(Array.from(daySections(t, 0, 0))).toEqual([]);
});
