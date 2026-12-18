import { daySections } from '../lib/masonry';
import { positionOf } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';

/** The thumbnail height of a row by column count. */
export const ROW_HEIGHT: Record<number, number> = { 2: 150, 3: 128, 4: 108, 5: 92, 6: 76, 7: 60 };
/** The row's padding (8 px above and below). */
export const ROW_PAD = 16;
export const ROW_GAP = 2;
export const DAY_HEIGHT = 44;
/** Rows this far outside the viewport are in the DOM. */
export const OVERSCAN = 600;

export interface ListLayout {
  /** Top of each row. */
  y: Float64Array;
  rowH: number;
  /** Position where each day starts. */
  sectionStart: Uint32Array;
  /** Top of each day heading. */
  sectionY: Float64Array;
  height: number;
}

/** A day heading before each day's rows; every row is `ROW_HEIGHT[cols] + ROW_PAD` high with `ROW_GAP` between rows. */
export function layoutList(index: TileIndex, cols: number, tzOffsetMin: number): ListLayout {
  const thumb = ROW_HEIGHT[Math.max(2, Math.min(7, Math.round(cols)))];
  const rowH = thumb + ROW_PAD;
  const sectionStart = daySections(index.createdAt, index.count, tzOffsetMin);
  const y = new Float64Array(index.count);
  const sectionY = new Float64Array(sectionStart.length);
  let cursor = 0;
  let s = 0;
  for (let i = 0; i < index.count; i++) {
    if (s < sectionStart.length && sectionStart[s] === i) {
      sectionY[s++] = cursor;
      cursor += DAY_HEIGHT;
    }
    y[i] = cursor;
    cursor += rowH + ROW_GAP;
  }
  return { y, rowH, sectionStart, sectionY, height: index.count === 0 ? 0 : cursor - ROW_GAP };
}

/** First row that reaches below `top` and one past the last row that starts above `bottom`. */
export function visibleRows(l: ListLayout, top: number, bottom: number): [number, number] {
  const n = l.y.length;
  let lo = 0;
  let hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (l.y[mid] + l.rowH > top) hi = mid;
    else lo = mid + 1;
  }
  const first = lo;
  hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (l.y[mid] >= bottom) hi = mid;
    else lo = mid + 1;
  }
  return [first, Math.max(first, lo)];
}

/** The day a row belongs to (the last day starting at or before its position). */
export function sectionOf(l: ListLayout, pos: number): number {
  const s = l.sectionStart;
  let lo = 0;
  let hi = s.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >>> 1;
    if (s[mid] <= pos) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/**
 * Scroll position in the new list that keeps the row at the top of the old one where it was, found by id. 0 stays 0.
 * When that row is gone, the next older row that still exists anchors.
 */
export function keepListAnchor(before: TileIndex, lb: ListLayout, after: TileIndex, la: ListLayout, scrollTop: number): number {
  if (scrollTop <= 0 || before.count === 0 || after.count === 0) return 0;
  let a = visibleRows(lb, scrollTop, scrollTop + 1)[0];
  if (a >= before.count) a = before.count - 1;
  for (let i = a; i < before.count; i++) {
    const pos = positionOf(after, before.id[i]);
    if (pos >= 0) {
      const offset = i === a ? Math.min(scrollTop - lb.y[a], la.rowH - 1) : 0;
      return Math.max(0, la.y[pos] + offset);
    }
  }
  return Math.max(0, la.y[after.count - 1]);
}
