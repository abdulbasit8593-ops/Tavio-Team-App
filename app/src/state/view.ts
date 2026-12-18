import { create } from 'zustand';
import { loadPref, savePref } from '../lib/prefs';

export type Layout = 'masonry' | 'list';

export interface ViewChoices {
  layout: Layout;
  /** null: as many as fit (`autoCols`). */
  cols: number | null;
  /** Split the masonry wall by day. */
  split: boolean;
  /** The preview width the editor dragged to; null fits a 9:16 video. */
  previewW: number | null;
}

interface ViewState extends ViewChoices {
  set(patch: Partial<ViewChoices>): void;
}

const DEFAULTS: ViewChoices = { layout: 'masonry', cols: null, split: true, previewW: null };

function loaded(): ViewChoices {
  const saved = loadPref<Partial<ViewChoices> | null>('view', null);
  const v = { ...DEFAULTS, ...(saved && typeof saved === 'object' ? saved : {}) };
  return {
    layout: v.layout === 'list' ? 'list' : 'masonry',
    cols: typeof v.cols === 'number' ? Math.max(2, Math.min(7, Math.round(v.cols))) : null,
    split: v.split !== false,
    previewW: typeof v.previewW === 'number' && Number.isFinite(v.previewW) ? v.previewW : null,
  };
}

export const useView = create<ViewState>((set, get) => ({
  ...loaded(),
  set(patch) {
    set(patch);
    const { layout, cols, split, previewW } = get();
    savePref('view', { layout, cols, split, previewW });
  },
}));

/** Columns that fit the width: clamp(round(width / 240), 2, 7). */
export function autoCols(width: number): number {
  return Math.max(2, Math.min(7, Math.round(width / 240)));
}
