// Masonry layout from stored aspect ratios, in typed arrays only (no object per item).

export interface MasonryInput {
  count: number;
  aspect: Float32Array;
  cols: number;
  colWidth: number;
  gap: number;
  sectionStart?: Uint32Array;
  headerHeight?: number;
}

export interface MasonryLayout {
  x: Float32Array;
  y: Float32Array;
  h: Float32Array;
  col: Uint8Array;
  colItems: Uint32Array[];
  sectionY: Float32Array;
  height: number;
}

export interface Anchor {
  index: number;
  offset: number;
}

const DEFAULT_ASPECT = 0.5625;

export function layoutMasonry(input: MasonryInput): MasonryLayout {
  const { count, aspect, cols, colWidth, gap } = input;
  const headerHeight = input.headerHeight ?? 0;
  const starts = input.sectionStart;
  const x = new Float32Array(count);
  const y = new Float32Array(count);
  const h = new Float32Array(count);
  const col = new Uint8Array(count);
  const sectionY = new Float32Array(starts ? starts.length : 0);
  const bottoms = new Float64Array(cols); // bottom edge of each column's last item
  const counts = new Uint32Array(cols);

  const sections = starts ? starts.length : 1;
  let sectionTop = 0;
  let height = 0;
  for (let s = 0; s < sections; s++) {
    const from = starts ? starts[s] : 0;
    const to = starts && s + 1 < starts.length ? starts[s + 1] : count;
    if (starts) {
      if (s > 0) {
        let tallest = bottoms[0];
        for (let c = 1; c < cols; c++) if (bottoms[c] > tallest) tallest = bottoms[c];
        sectionTop = tallest + gap;
      }
      sectionY[s] = sectionTop;
    }
    bottoms.fill(sectionTop + (starts ? headerHeight : 0) - gap);
    for (let i = from; i < to; i++) {
      let best = 0;
      for (let c = 1; c < cols; c++) if (bottoms[c] < bottoms[best] - 0.5) best = c;
      const a = aspect[i];
      const ih = Math.round(colWidth / (a > 0 && Number.isFinite(a) ? a : DEFAULT_ASPECT));
      const top = bottoms[best] + gap;
      x[i] = best * (colWidth + gap);
      y[i] = top;
      h[i] = ih;
      col[i] = best;
      bottoms[best] = top + ih;
      counts[best]++;
      if (bottoms[best] > height) height = bottoms[best];
    }
  }

  const colItems: Uint32Array[] = [];
  for (let c = 0; c < cols; c++) colItems.push(new Uint32Array(counts[c]));
  const fill = new Uint32Array(cols);
  for (let i = 0; i < count; i++) colItems[col[i]][fill[col[i]]++] = i;

  return { x, y, h, col, colItems, sectionY, height };
}

/** First position in a column whose item ends below `top` (binary search; items ascend in y). */
function firstEndingBelow(layout: MasonryLayout, items: Uint32Array, top: number): number {
  const { y, h } = layout;
  let lo = 0;
  let hi = items.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    const i = items[mid];
    if (y[i] + h[i] > top) hi = mid;
    else lo = mid + 1;
  }
  return lo;
}

/** Items with y < bottom and y + h > top, ascending. Binary search per column. */
export function visibleItems(layout: MasonryLayout, top: number, bottom: number): number[] {
  const { y } = layout;
  const out: number[] = [];
  for (const items of layout.colItems) {
    for (let k = firstEndingBelow(layout, items, top); k < items.length; k++) {
      const i = items[k];
      if (y[i] >= bottom) break;
      out.push(i);
    }
  }
  out.sort((a, b) => a - b);
  return out;
}

export function anchorAt(layout: MasonryLayout, scrollTop: number): Anchor {
  let index = -1;
  const at = visibleItems(layout, scrollTop, scrollTop + 1);
  if (at.length > 0) {
    index = at[0];
  } else {
    // scrollTop is in a gap or a heading: take the lowest-index first item below it.
    for (const items of layout.colItems) {
      const k = firstEndingBelow(layout, items, scrollTop);
      if (k < items.length && (index < 0 || items[k] < index)) index = items[k];
    }
    if (index < 0) index = layout.y.length - 1; // scrolled past the end: the last item
  }
  if (index < 0) return { index: 0, offset: 0 };
  return { index, offset: scrollTop - layout.y[index] };
}

export function scrollTopFor(layout: MasonryLayout, anchor: Anchor): number {
  const i = anchor.index;
  if (i < 0 || i >= layout.y.length) return 0;
  return Math.max(0, layout.y[i] + Math.min(anchor.offset, layout.h[i] - 1));
}

/** Index where each local day starts: a new section begins whenever the day changes. */
export function daySections(createdAt: Uint32Array, count: number, tzOffsetMin: number): Uint32Array {
  const starts: number[] = [];
  let prev = NaN;
  for (let i = 0; i < count; i++) {
    const day = Math.floor((createdAt[i] + tzOffsetMin * 60) / 86400);
    if (day !== prev) {
      starts.push(i);
      prev = day;
    }
  }
  return Uint32Array.from(starts);
}
