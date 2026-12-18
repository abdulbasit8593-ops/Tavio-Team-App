import { anchorAt, daySections, layoutMasonry, scrollTopFor, visibleItems } from '../lib/masonry';
import type { MasonryLayout } from '../lib/masonry';
import { positionOf } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';

export const GAP = 4;
export const OVERSCAN = 600;
export const HEADER_HEIGHT = 34;

export interface WallModel {
  index: TileIndex;
  layout: MasonryLayout;
  cols: number;
  colWidth: number;
}

export function buildWall(index: TileIndex, width: number, cols: number, split: boolean, tzOffsetMin: number): WallModel {
  const colWidth = (width - GAP * (cols - 1)) / cols;
  const layout = layoutMasonry({
    count: index.count,
    aspect: index.aspect,
    cols,
    colWidth,
    gap: GAP,
    sectionStart: split ? daySections(index.createdAt, index.count, tzOffsetMin) : undefined,
    headerHeight: HEADER_HEIGHT,
  });
  return { index, layout, cols, colWidth };
}

/** Items to render: those on screen plus OVERSCAN px above and below. */
export function windowFor(model: WallModel, scrollTop: number, viewport: number): number[] {
  return visibleItems(model.layout, scrollTop - OVERSCAN, scrollTop + viewport + OVERSCAN);
}

export function sameWindow(a: number[], b: number[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

export function neighbour(model: WallModel, from: number, dir: 'left' | 'right' | 'up' | 'down'): number | null {
  const count = model.index.count;
  if (from < 0 || from >= count) return null;
  if (dir === 'left') return from > 0 ? from - 1 : null;
  if (dir === 'right') return from + 1 < count ? from + 1 : null;
  const items = model.layout.colItems[model.layout.col[from]];
  let lo = 0;
  let hi = items.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (items[mid] < from) lo = mid + 1;
    else hi = mid;
  }
  const k = dir === 'up' ? lo - 1 : lo + 1;
  return k >= 0 && k < items.length ? items[k] : null;
}

/**
 * Scroll position in `after` that keeps the video at the top of `before` where it was, found by id. 0 stays 0.
 * When that video is gone, the next older video that still exists anchors.
 */
export function keepAnchor(before: WallModel, after: WallModel, scrollTop: number): number {
  if (scrollTop <= 0 || before.index.count === 0 || after.index.count === 0) return 0;
  const anchor = anchorAt(before.layout, scrollTop);
  for (let i = anchor.index; i < before.index.count; i++) {
    const pos = positionOf(after.index, before.index.id[i]);
    if (pos >= 0) return scrollTopFor(after.layout, { index: pos, offset: i === anchor.index ? anchor.offset : 0 });
  }
  return scrollTopFor(after.layout, { index: after.index.count - 1, offset: 0 });
}

/** Index of the section a y position belongs to (the last section starting at or above it). */
export function sectionAt(layout: MasonryLayout, y: number): number {
  const s = layout.sectionY;
  let lo = 0;
  let hi = s.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >>> 1;
    if (s[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** "Today", "Yesterday" or "Mon, Nov 9" for a creation time (unix seconds). */
export function dayLabel(createdAt: number, nowMs: number, tzOffsetMin: number): string {
  const day = Math.floor((createdAt + tzOffsetMin * 60) / 86400);
  const today = Math.floor((nowMs / 1000 + tzOffsetMin * 60) / 86400);
  if (day === today) return 'Today';
  if (day === today - 1) return 'Yesterday';
  return new Date(day * 86400000).toLocaleDateString('en-US', { weekday: 'short', month: 'short', day: 'numeric', timeZone: 'UTC' });
}
