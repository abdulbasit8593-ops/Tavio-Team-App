import { buildWall, keepAnchor, neighbour, sameWindow, windowFor } from './useWall';
import { anchorAt, visibleItems } from '../lib/masonry';
import { mergeTiles, positionOf } from '../lib/tileIndex';
import { encodeTiles, fakeIndex, seededAspects } from '../test/fakeIndex';

const index5 = fakeIndex([0.5, 1, 1, 2, 1]);
const index2000 = fakeIndex(seededAspects(2000, 1));

test('column width and neighbours', () => {
  const m = buildWall(index5, 204, 2, false, 0);
  expect(m.colWidth).toBe(100);
  expect(neighbour(m, 0, 'right')).toBe(1);
  expect(neighbour(m, 0, 'left')).toBeNull();
  expect(neighbour(m, 4, 'right')).toBeNull();
  expect(neighbour(m, 0, 'down')).toBe(3);
  expect(neighbour(m, 1, 'down')).toBe(2);
  expect(neighbour(m, 2, 'up')).toBe(1);
  expect(neighbour(m, 1, 'up')).toBeNull();
});
test('the window is compared by content', () => {
  expect(sameWindow([1, 2, 3], [1, 2, 3])).toBe(true);
  expect(sameWindow([1, 2, 3], [1, 2, 4])).toBe(false);
  expect(sameWindow([1, 2], [1, 2, 3])).toBe(false);
});
test('the window reaches 600 px past both edges', () => {
  const m = buildWall(index2000, 916, 5, false, 0);
  expect(windowFor(m, 5000, 900)).toEqual(visibleItems(m.layout, 4400, 6500));
});

test('the top video stays put when one is inserted above it', () => {
  const before = buildWall(index2000, 916, 5, false, 0);
  const a = anchorAt(before.layout, 5000);
  const topId = before.index.id[a.index];
  const merged = mergeTiles(before.index, [9999], encodeTiles([{ id: 9999, createdAt: before.index.createdAt[0] + 60 }])).index;
  const after = buildWall(merged, 916, 5, false, 0);
  expect(keepAnchor(before, after, 5000)).toBeCloseTo(after.layout.y[positionOf(merged, topId)] + a.offset, 0);
  expect(keepAnchor(before, after, 0)).toBe(0);
});
test('when the top video is gone the next older one anchors', () => {
  const before = buildWall(index2000, 916, 5, false, 0);
  const a = anchorAt(before.layout, 5000);
  const topId = before.index.id[a.index];
  const nextId = before.index.id[a.index + 1];
  const merged = mergeTiles(before.index, [topId], encodeTiles([])).index;
  const after = buildWall(merged, 916, 5, false, 0);
  expect(positionOf(merged, topId)).toBe(-1);
  expect(keepAnchor(before, after, 5000)).toBeCloseTo(after.layout.y[positionOf(merged, nextId)], 0);
});

describe('a video arriving above the screen', () => {
  const index1000 = fakeIndex(seededAspects(1000, 7));
  const VIEWPORT = 900;
  /** The lowest-index item on screen and its viewport y. */
  const firstOnScreen = (m: ReturnType<typeof buildWall>, scrollTop: number) => {
    const i = Math.min(...visibleItems(m.layout, scrollTop, scrollTop + VIEWPORT));
    return { id: m.index.id[i], y: m.layout.y[i] - scrollTop };
  };
  const arrive = (index: typeof index1000) =>
    mergeTiles(index, [5000], encodeTiles([{ id: 5000, createdAt: index.createdAt[0] + 3600, aspect: 0.5625 }])).index;

  for (const split of [false, true]) {
    it(`keeps the first visible tile in place when a video arrives above it${split ? ' (split by day)' : ''}`, () => {
      const before = buildWall(index1000, 916, 5, split, 0);
      for (const scrollTop of [1800, 7321.5, 20000]) {
        const x = firstOnScreen(before, scrollTop);
        const after = buildWall(arrive(index1000), 916, 5, split, 0);
        expect(positionOf(after.index, 5000)).toBe(0);
        const next = keepAnchor(before, after, scrollTop);
        expect(next).toBeGreaterThan(scrollTop);
        const pos = positionOf(after.index, x.id);
        expect(Math.abs(after.layout.y[pos] - next - x.y)).toBeLessThanOrEqual(1);
        // Still on screen (masonry may reflow a neighbour into view above it, which is allowed).
        expect(visibleItems(after.layout, next, next + VIEWPORT)).toContain(pos);
      }
    });
  }
  it('does not move when the wall is at the very top', () => {
    const before = buildWall(index1000, 916, 5, true, 0);
    const after = buildWall(arrive(index1000), 916, 5, true, 0);
    expect(keepAnchor(before, after, 0)).toBe(0);
    expect(visibleItems(after.layout, 0, VIEWPORT)).toContain(positionOf(after.index, 5000));
  });
});
