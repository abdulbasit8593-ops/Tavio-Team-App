// "Show me": an AI agent asked the app to open a page with filters set (the `ui-show` event from the app core).
// The keys each page reads are listed in docs/v2/MCP.md ("The filters each page reads") and in the `ui_show` tool's
// own description, so an agent knows them: keep the three in step.
import { useEffect, useRef } from 'react';
import { create } from 'zustand';
import { listen } from '../lib/invoke';
import { useNav } from './nav';
import type { Page } from './nav';
import { useTabs } from './tabs';

/** The project an agent named, as this computer knows it. */
export interface ShownProject {
  id: number;
  server_id: string;
  name: string;
}

export interface Shown {
  page: Page;
  /** The agent's filters for that page, as they came. Each page reads the ones it knows. */
  filters: Record<string, unknown>;
  /** The project the agent named with the page, if any. */
  project: ShownProject | null;
  /** The tab it was opened in: the line "Shown by your agent" is that tab's, not every tab's that shows such a page. */
  tab: string;
  /** When it was shown: a page applies the filters once per showing. */
  at: number;
}

interface ShowEvent {
  page: Page;
  project?: ShownProject | null;
  filters?: Record<string, unknown> | null;
}

interface ShownState {
  shown: Shown | null;
  /** The person closed the "Shown by your agent" line. */
  dismiss(): void;
}

export const useShown = create<ShownState>((set) => ({
  shown: null,
  dismiss() {
    set({ shown: null });
  },
}));

/** Starts following `ui-show`; resolves to the function that stops. Call once, from the frame. */
export function followUiShow(): Promise<() => void> {
  return listen<ShowEvent>('ui-show', (e) => {
    const { page, project, filters } = e.payload;
    useShown.setState({ shown: { page, filters: filters ?? {}, project: project ?? null, tab: useTabs.getState().active, at: Date.now() } });
    if (page === 'project' && project) {
      void useNav.getState().openProject(project.id).catch((err) => console.error('ui-show: project_open failed', err));
    } else {
      useNav.getState().go(page);
    }
  });
}

// The newest showing a page has taken: its filters are applied once, so a page that is opened again later by hand
// (or drawn again) starts plain.
let taken = 0;

/**
 * Hands `take` each showing of `page` by an agent, once: when the page opens because of it, and when the agent shows
 * the open page again. The page sets its filters from `shown.filters` (and `shown.project`).
 */
export function useShownFilters(page: Page, take: (shown: Shown) => void): void {
  const shown = useShown((s) => s.shown);
  const latest = useRef(take);
  latest.current = take;
  useEffect(() => {
    if (!shown || shown.page !== page || shown.at <= taken) return;
    taken = shown.at;
    latest.current(shown);
  }, [shown, page]);
}

/** A filter as text: the words or the number an agent wrote. Anything else, and an empty text, is none. */
export function textOf(v: unknown): string | null {
  if (typeof v === 'number' && Number.isFinite(v)) return String(v);
  return typeof v === 'string' && v.trim() !== '' ? v.trim() : null;
}

/** A filter as an amount: a number, or a number written as text ("300", "$300"). */
export function amountOf(v: unknown): number | null {
  const n = typeof v === 'number' ? v : typeof v === 'string' ? Number(v.replace(/[$,\s]/g, '')) : NaN;
  return Number.isFinite(n) && n > 0 ? n : null;
}

/** A filter as yes or no: true, "true", "yes", "on"; false, "false", "no", "off". Anything else is not said. */
export function flagOf(v: unknown): boolean | null {
  const word = typeof v === 'string' ? v.trim().toLowerCase() : v;
  if (word === true || word === 'true' || word === 'yes' || word === 'on') return true;
  if (word === false || word === 'false' || word === 'no' || word === 'off') return false;
  return null;
}

/**
 * The one of `list` an agent named: by its id or short id, else by its whole name or email (any case), else the only
 * one whose name has the words. Nobody when nothing fits or the words fit several.
 */
export function named<T extends { id: string; name: string; email?: string; short?: string }>(list: readonly T[], wanted: string): T | null {
  const w = wanted.trim().toLowerCase();
  if (w === '') return null;
  const exact =
    list.find((x) => x.id.toLowerCase() === w || x.short?.toLowerCase() === w) ??
    list.find((x) => x.name.toLowerCase() === w || x.email?.toLowerCase() === w);
  if (exact) return exact;
  const close = list.filter((x) => x.name.toLowerCase().includes(w));
  return close.length === 1 ? close[0] : null;
}
