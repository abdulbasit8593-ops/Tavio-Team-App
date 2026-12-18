// A table that fits a small window. Each column says the least room it needs (`min`, in px) and, when it may give
// way, its turn (`drop`: the lowest number leaves first; a column without it always stays). `useRoom` measures the
// room the table has, and `fitColumns` takes columns away in their turn until the rest fits. So in a window of
// 1100 by 700 the important columns and the row's menu are in sight without scrolling sideways; what a hidden column
// said is still in the wider window (and, in History, in the row's side panel).
import { useCallback, useRef, useState } from 'react';
import type { TableColumn } from '@astryxdesign/core/Table';

/** A table column with the least room it needs and its turn to give way. */
export type FitColumn<T extends Record<string, unknown>> = TableColumn<T> & {
  /** The least width of the column (px): its fixed width, or the least width of a column that shares the rest. */
  min: number;
  /**
   * For a column that shares the room that is left (`proportional(n, ...)`): its `n`. Such columns keep their
   * shares, so together they need more than the sum of their least widths: the one that is tightest for its share
   * sets the size of one share for all of them.
   */
  share?: number;
  /** Its turn to give way when the table has too little room: 1 leaves first. Absent: the column always stays. */
  drop?: number;
};

/**
 * The width (px) of the element the ref is put on, kept up to date while the window or the page around it changes.
 * 0 until it was measured. The ref is a function, so an element that comes later (after the page has loaded) is
 * measured when it comes.
 */
export function useRoom(): [(el: HTMLElement | null) => void, number] {
  const [room, setRoom] = useState(0);
  const watch = useRef<ResizeObserver | null>(null);
  const ref = useCallback((el: HTMLElement | null) => {
    watch.current?.disconnect();
    watch.current = null;
    if (!el) return;
    // The table's own box, when it is there: a table lies edge to edge over the page's side padding, so it is wider
    // than the element around it, and its first and last column carry that padding inside their own width.
    const measure = () => setRoom(Math.floor((el.querySelector('.astryx-table-scroll-wrapper') ?? el).clientWidth));
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    watch.current = new ResizeObserver(measure);
    watch.current.observe(el);
  }, []);
  return [ref, room];
}

/**
 * The columns that fit into `room` px: while the least widths add up to more, the column whose turn is next gives
 * way. Columns that have no turn stay whatever the room is. Before the room was measured (0) every column is there.
 */
export function fitColumns<T extends Record<string, unknown>>(columns: FitColumn<T>[], room: number): TableColumn<T>[] {
  let kept = columns;
  if (room > 0) {
    const turns = columns.filter((c) => c.drop !== undefined).sort((a, b) => (a.drop ?? 0) - (b.drop ?? 0));
    const need = () => {
      const sharing = kept.filter((c) => c.share !== undefined && c.share > 0);
      const fixed = kept.filter((c) => !sharing.includes(c)).reduce((sum, c) => sum + c.min, 0);
      // the columns that share the rest keep their shares: one share is as wide as the tightest of them needs
      const oneShare = Math.max(0, ...sharing.map((c) => c.min / (c.share ?? 1)));
      return fixed + oneShare * sharing.reduce((sum, c) => sum + (c.share ?? 0), 0);
    };
    for (const next of turns) {
      if (need() <= room) break;
      kept = kept.filter((c) => c !== next);
    }
  }
  // the table gets plain columns: the extra fields are this file's own
  return kept.map(({ min: _min, drop: _drop, share: _share, ...column }) => column as TableColumn<T>);
}
