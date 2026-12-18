import type { Transport } from '../lib/mediaUrl';

export const BUDGETS = { flingP95Ms: 20, flingOver50MsShare: 0.01, jumpPostersP95Ms: 300, indexMs: 150, layoutMs: 50,
  openP95Ms: 200, seekP95Ms: 150, hoverP95Ms: 250, maxVideos: 4, patchP95Ms: 20, patchOver50MsShare: 0.01, patchTiles: 50,
  arriveP95Ms: 100 } as const;

export interface TransportSamples { open: number[]; seek: number[]; hover: number[] }

export interface Measured {
  machine: Record<string, string | number>;
  items: number;
  indexMs: number;
  layoutMs: number;
  fling: number[];
  jumpsThumbMissing: number;
  jumpPosters: number[];
  transports: Record<Transport, TransportSamples>;
  maxVideos: number;
  videoInTile: boolean;
  /** Every animation frame's time while running tiles were patched in place (B7). */
  patch: number[];
  /** The smallest number of records one patch tick changed. */
  patchTiles: number;
  /** Whether a tile element on screen was replaced during the patching. */
  patchRemounted: boolean;
  /** Whether the wall's scroll position moved during the patching. */
  patchScrollMoved: boolean;
  /** Per arrival (B8): ms from the start of the history store's refresh to the first frame after the store changed. */
  arrive: number[];
  /** Whether the first tile on screen left the screen or moved by more than 1 px on any arrival. */
  arriveAnchorMoved: boolean;
  /** Whether the selected video changed during the arrivals. */
  arriveSelectionChanged: boolean;
}

export interface Verdict { id: 'B1' | 'B2' | 'B3' | 'B4' | 'B5' | 'B6' | 'B7' | 'B8'; pass: boolean; detail: string }

const BUDGET_COUNT = 8;

/** Nearest-rank percentile: the smallest sample with at least p % of the samples at or below it. NaN when empty. */
export function percentile(samples: number[], p: number): number {
  if (samples.length === 0) return NaN;
  const sorted = [...samples].sort((a, b) => a - b);
  const rank = Math.max(1, Math.ceil((p / 100) * sorted.length));
  return sorted[Math.min(rank, sorted.length) - 1];
}

const ms = (v: number) => (Number.isFinite(v) ? `${Math.round(v * 10) / 10} ms` : 'no samples');
// NaN (no samples) never passes: `NaN <= x` is false.
const within = (v: number, max: number) => v <= max;

export function evaluate(m: Measured, transport: Transport): Verdict[] {
  const t = m.transports[transport];

  const flingP95 = percentile(m.fling, 95);
  const over50 = m.fling.length > 0 ? m.fling.filter((d) => d > 50).length / m.fling.length : NaN;
  const postersP95 = percentile(m.jumpPosters, 95);
  const openP95 = percentile(t.open, 95);
  const seekP95 = percentile(t.seek, 95);
  const hoverP95 = percentile(t.hover, 95);
  const patchP95 = percentile(m.patch, 95);
  const patchOver50 = m.patch.length > 0 ? m.patch.filter((d) => d > 50).length / m.patch.length : NaN;
  const arriveP95 = percentile(m.arrive, 95);

  return [
    {
      id: 'B1',
      pass: within(flingP95, BUDGETS.flingP95Ms) && within(over50, BUDGETS.flingOver50MsShare),
      detail: `fling frame p95 ${ms(flingP95)} (max ${BUDGETS.flingP95Ms}), ${Number.isFinite(over50) ? (over50 * 100).toFixed(2) : '-'} % over 50 ms (max ${BUDGETS.flingOver50MsShare * 100} %), ${m.fling.length} frames`,
    },
    {
      id: 'B2',
      pass: m.jumpsThumbMissing === 0 && within(postersP95, BUDGETS.jumpPostersP95Ms),
      detail: `${m.jumpsThumbMissing} tiles without a placeholder, posters p95 ${ms(postersP95)} (max ${BUDGETS.jumpPostersP95Ms}), ${m.jumpPosters.length} jumps`,
    },
    {
      id: 'B3',
      pass: within(m.indexMs, BUDGETS.indexMs) && within(m.layoutMs, BUDGETS.layoutMs),
      detail: `index ${ms(m.indexMs)} (max ${BUDGETS.indexMs}), layout ${ms(m.layoutMs)} (max ${BUDGETS.layoutMs}), ${m.items} items`,
    },
    {
      id: 'B4',
      pass: within(openP95, BUDGETS.openP95Ms),
      detail: `${transport} open p95 ${ms(openP95)} (max ${BUDGETS.openP95Ms}), ${t.open.length} opens`,
    },
    {
      id: 'B5',
      pass: within(seekP95, BUDGETS.seekP95Ms),
      detail: `${transport} seek p95 ${ms(seekP95)} (max ${BUDGETS.seekP95Ms}), ${t.seek.length} seeks`,
    },
    {
      id: 'B6',
      pass: within(hoverP95, BUDGETS.hoverP95Ms) && m.maxVideos <= BUDGETS.maxVideos && !m.videoInTile,
      detail: `${transport} hover p95 ${ms(hoverP95)} (max ${BUDGETS.hoverP95Ms}), ${t.hover.length} hovers, at most ${m.maxVideos} videos (max ${BUDGETS.maxVideos}), video in a tile: ${m.videoInTile ? 'yes' : 'no'}`,
    },
    {
      id: 'B7',
      pass: within(patchP95, BUDGETS.patchP95Ms) && within(patchOver50, BUDGETS.patchOver50MsShare) &&
        m.patchTiles >= BUDGETS.patchTiles && !m.patchRemounted && !m.patchScrollMoved,
      detail: `patch frame p95 ${ms(patchP95)} (max ${BUDGETS.patchP95Ms}), ${Number.isFinite(patchOver50) ? (patchOver50 * 100).toFixed(2) : '-'} % over 50 ms (max ${BUDGETS.patchOver50MsShare * 100} %), ${m.patch.length} frames, at least ${m.patchTiles} tiles per tick (min ${BUDGETS.patchTiles}), tile remounted: ${m.patchRemounted ? 'yes' : 'no'}, scroll moved: ${m.patchScrollMoved ? 'yes' : 'no'}`,
    },
    {
      id: 'B8',
      pass: within(arriveP95, BUDGETS.arriveP95Ms) && !m.arriveAnchorMoved && !m.arriveSelectionChanged,
      detail: `arrival p95 ${ms(arriveP95)} (max ${BUDGETS.arriveP95Ms}), ${m.arrive.length} arrivals, anchor moved: ${m.arriveAnchorMoved ? 'yes' : 'no'}${m.arriveSelectionChanged ? ', selection changed: yes' : ''}`,
    },
  ];
}

/** 'scheme' when it passes all eight (the spec's first choice, stable URLs); otherwise more passing verdicts wins;
 *  on a tie the lower open p95; then 'scheme'. */
export function pickTransport(m: Measured): Transport {
  const passed = (t: Transport) => evaluate(m, t).filter((v) => v.pass).length;
  const s = passed('scheme');
  if (s === BUDGET_COUNT) return 'scheme';
  const l = passed('loopback');
  if (s !== l) return s > l ? 'scheme' : 'loopback';
  const so = percentile(m.transports.scheme.open, 95);
  const lo = percentile(m.transports.loopback.open, 95);
  return lo < so ? 'loopback' : 'scheme';
}
