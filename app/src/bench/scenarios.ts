// The scripted steps of the bench run. Every wait ends after TIMEOUT_MS at the latest; a timed-out
// sample counts as TIMEOUT_MS, so a slow machine fails the budget instead of hanging the run.
import { visibleItems } from '../lib/masonry';
import { FLAG, STATUS } from '../lib/tileIndex';
import type { WallHandle } from '../wall/Wall';
import type { WallModel } from '../wall/useWall';

export const SEED = 20261111;
export const TIMEOUT_MS = 5000;
export const FLING_MS = 10_000;
export const FLING_PX_PER_S = 12_000;
export const JUMPS = 40;
export const OPENS = 36;
/** Seeks run on every third open: 12 of the 36. */
export const SEEK_EVERY = 3;
export const SEEKS_PER_VIDEO = 10;
export const HOVERS = 60;
export const HOVER_GAP_MS = 400;
export const HOVER_HOLD_MS = 300;
/** B7: ticks that move every running video of the progress project on, PATCH_EVERY_MS apart, on a wall of PATCH_COLS columns. */
export const PATCH_TICKS = 60;
export const PATCH_EVERY_MS = 100;
export const PATCH_COLS = 7;
/** Percent a tick moves each running video on. */
export const PATCH_STEP = 3;
/** B8: new finished videos that arrive at the top of the big project while the wall is scrolled down. */
export const ARRIVALS = 20;

export const TIMEOUT = Symbol('timeout');
export type Timed = number | typeof TIMEOUT;

const now = () => performance.now();

export type Rng = () => number;

/** mulberry32: the one generator every pick of a run comes from. */
export function seeded(seed: number): Rng {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function shuffle<T>(items: T[], rng: Rng): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rng() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/**
 * Calls `start` with a `done` callback and resolves with the first value given to it, or with TIMEOUT
 * after `ms`. The cleanup `start` returns runs exactly once either way.
 */
export function within<T>(ms: number, start: (done: (v: T) => void) => (() => void) | void): Promise<T | typeof TIMEOUT> {
  return new Promise((resolve, reject) => {
    let settled = false;
    let cleanup: (() => void) | void;
    const finish = (v: T | typeof TIMEOUT) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (cleanup) cleanup();
      resolve(v);
    };
    const timer = setTimeout(() => finish(TIMEOUT), ms);
    try {
      cleanup = start(finish);
    } catch (e) {
      settled = true;
      clearTimeout(timer);
      reject(e);
      return;
    }
    // `done` was called synchronously, before the cleanup existed.
    if (settled && cleanup) cleanup();
  });
}

export const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Resolves after `n` animation frames (or after the timeout, when frames stall). */
export async function frames(n: number): Promise<void> {
  await within<void>(TIMEOUT_MS, (done) => {
    let left = n;
    let raf = 0;
    const tick = () => {
      if (--left <= 0) done();
      else raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });
}

/** Counts timed-out waits per step, for the report. */
export class Tally {
  readonly timeouts: Record<string, number> = {};
  ms(step: string, r: Timed): number {
    if (r !== TIMEOUT) return r;
    this.timeouts[step] = (this.timeouts[step] ?? 0) + 1;
    return TIMEOUT_MS;
  }
}

export function machine(): Record<string, string | number> {
  const n = navigator as Navigator & { deviceMemory?: number };
  return {
    hardwareConcurrency: n.hardwareConcurrency ?? 'unknown',
    deviceMemory: n.deviceMemory ?? 'unknown',
    screen: `${screen.width}x${screen.height}`,
    devicePixelRatio: window.devicePixelRatio,
    window: `${window.innerWidth}x${window.innerHeight}`,
    userAgent: n.userAgent,
  };
}

// ---- wall ----

/** Items inside the scroll viewport (no overscan). */
export function onScreen(model: WallModel, el: HTMLElement): number[] {
  return visibleItems(model.layout, el.scrollTop, el.scrollTop + el.clientHeight).filter((i) => i < model.index.count);
}

/** The rendered tile of item `i`, or null while the wall has not rendered it. */
function tileOf(el: HTMLElement, i: number): HTMLElement | null {
  return el.querySelector<HTMLElement>(`.tile[data-i="${i}"]`);
}

/** Fling: for FLING_MS, scroll FLING_PX_PER_S x dt every frame, wrapping to the top; returns every frame's dt. */
export async function fling(el: HTMLElement): Promise<number[]> {
  const dts: number[] = [];
  el.scrollTop = 0;
  await frames(2);
  await within<void>(FLING_MS + TIMEOUT_MS, (done) => {
    let raf = 0;
    let first = -1;
    let last = -1;
    let pos = 0;
    const step = (ts: number) => {
      if (first < 0) {
        first = ts;
      } else {
        const dt = ts - last;
        dts.push(dt);
        pos += (FLING_PX_PER_S * dt) / 1000;
        if (pos >= el.scrollHeight - el.clientHeight) pos = 0;
        el.scrollTop = pos;
      }
      last = ts;
      if (ts - first >= FLING_MS) done();
      else raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  });
  return dts;
}

/**
 * Jumps: JUMPS times scroll to a random place, wait two frames, count the on-screen tiles that should show
 * a placeholder but do not, then time (from the jump) until every on-screen poster has loaded.
 */
export async function jumps(wall: WallHandle, rng: Rng, tally: Tally): Promise<{ missing: number; posters: number[] }> {
  let missing = 0;
  const posters: number[] = [];
  for (let j = 0; j < JUMPS; j++) {
    const el = wall.scrollEl();
    const target = Math.floor(rng() * Math.max(0, el.scrollHeight - el.clientHeight));
    const t0 = now();
    el.scrollTop = target;
    await frames(2);

    const model = wall.model();
    const ix = model.index;
    const items = onScreen(model, el);
    for (const i of items) {
      if (ix.thumb(i).length === 0) continue; // no placeholder exists for this item (a failed video)
      const t = tileOf(el, i);
      if (!t || !t.style.backgroundImage) missing++;
    }

    const withPoster = items.filter((i) => ix.flags[i] & FLAG.poster);
    const loaded = () => withPoster.every((i) => {
      const img = tileOf(el, i)?.querySelector('img');
      return !!img && img.complete && img.naturalWidth > 0;
    });
    const r = await within<number>(TIMEOUT_MS, (done) => {
      let raf = 0;
      const tick = () => {
        if (loaded()) done(now() - t0);
        else raf = requestAnimationFrame(tick);
      };
      tick();
      return () => cancelAnimationFrame(raf);
    });
    posters.push(tally.ms('jumpPosters', r));
  }
  return { missing, posters };
}

/** `count` distinct done items with the given media flag, drawn with `rng`. */
export function pickDone(model: WallModel, flag: number, count: number, rng: Rng): number[] {
  const ix = model.index;
  const picked = new Set<number>();
  let tries = 0;
  while (picked.size < count && tries < count * 1000) {
    tries++;
    const i = Math.floor(rng() * ix.count);
    if (ix.status[i] === STATUS.done && ix.flags[i] & flag) picked.add(i);
  }
  return [...picked];
}

/**
 * Patching (B7): PATCH_TICKS times, PATCH_EVERY_MS apart, `tick` moves the running videos on and merges their
 * records into the wall in place, resolving to how many records changed. Meanwhile every animation frame's time
 * is recorded (until the last tick and at least PATCH_TICKS x PATCH_EVERY_MS). Afterwards: whether any tile
 * element that was on screen before was replaced (found by its video id), and whether the scroll position moved.
 * A tick that does not answer within TIMEOUT_MS counts as changing nothing.
 */
export async function patching(el: HTMLElement, tick: () => Promise<number>, tally: Tally): Promise<{
  frames: number[]; tiles: number; perTick: number[]; tickMs: number[]; remounted: boolean; scrollMoved: boolean; textChanged: number; onScreen: number;
}> {
  const top = el.scrollTop;
  const before = [...el.querySelectorAll<HTMLElement>('.tile')];
  if (before.length === 0) throw new Error('patching: no tile on screen');
  const pctBefore = new Map(before.map((t) => [t, t.querySelector('.pct')?.textContent ?? null]));

  const dts: number[] = [];
  let stopped = false;
  let raf = 0;
  let last = -1;
  const frame = (ts: number) => {
    if (last >= 0) dts.push(ts - last);
    last = ts;
    if (!stopped) raf = requestAnimationFrame(frame);
  };
  raf = requestAnimationFrame(frame);

  const perTick: number[] = [];
  const tickMs: number[] = [];
  const t0 = now();
  try {
    for (let k = 0; k < PATCH_TICKS; k++) {
      const wait = t0 + k * PATCH_EVERY_MS - now();
      if (wait > 0) await sleep(wait);
      const ts = now();
      const r = await within<number | Error>(TIMEOUT_MS, (done) => {
        tick().then(done, (e: unknown) => done(e instanceof Error ? e : new Error(String(e))));
      });
      if (r instanceof Error) throw r;
      if (r === TIMEOUT) {
        tickMs.push(tally.ms('patchTick', r));
        perTick.push(0);
      } else {
        tickMs.push(now() - ts);
        perTick.push(r);
      }
    }
    const rest = t0 + PATCH_TICKS * PATCH_EVERY_MS - now();
    if (rest > 0) await sleep(rest);
    await frames(2); // the last merge is on screen
  } finally {
    stopped = true;
    cancelAnimationFrame(raf);
  }

  const remounted = before.some((t) => el.querySelector(`.tile[data-id="${t.dataset.id}"]`) !== t);
  let textChanged = 0;
  for (const [t, pct] of pctBefore) if (pct !== null && t.querySelector('.pct')?.textContent !== pct) textChanged++;
  return {
    frames: dts,
    tiles: perTick.length > 0 ? Math.min(...perTick) : 0,
    perTick,
    tickMs,
    remounted,
    scrollMoved: el.scrollTop !== top,
    textChanged,
    onScreen: before.length,
  };
}

export interface ArrivalSteps {
  /** Adds a new finished video to the open project (`bench_arrive`); its id. */
  arrive(): Promise<number>;
  /** The history store's refresh, as the change events call it. */
  refresh(ids: number[]): Promise<void>;
  /** Calls `cb` whenever the store holds a new index; returns the unsubscribe. */
  onIndexChange(cb: () => void): () => void;
  /** The selected video's id. */
  selected(): number | null;
}

/** Viewport y of a rendered tile: its top edge relative to the scroll box's top edge. */
function viewY(el: HTMLElement, tile: HTMLElement): number {
  return tile.getBoundingClientRect().top - el.getBoundingClientRect().top;
}

function onScreenEl(el: HTMLElement, tile: HTMLElement): boolean {
  const box = el.getBoundingClientRect();
  const r = tile.getBoundingClientRect();
  return r.bottom > box.top && r.top < box.bottom;
}

/**
 * Arrivals (B8): with the wall scrolled to a random place at least two screens below the top (and at least one screen
 * above the end), `n` times: note the first tile on screen and its viewport y, add a video (`arrive`), time from the
 * start of `refresh([id])` to the first animation frame after the store changed, wait two frames, then the anchor moved
 * when that tile is no longer on screen or its viewport y changed by more than 1 px. A refresh that changes nothing
 * within TIMEOUT_MS counts as TIMEOUT_MS. Also reports whether the selection changed.
 */
export async function arrivals(wall: WallHandle, rng: Rng, steps: ArrivalSteps, tally: Tally, n = ARRIVALS): Promise<{
  times: number[]; anchorMoved: boolean; selectionChanged: boolean; moves: number[]; startTop: number; listed: number;
}> {
  const el = wall.scrollEl();
  const screen = el.clientHeight;
  const room = el.scrollHeight - el.clientHeight - 3 * screen;
  if (room < 0) throw new Error('arrivals: the wall is shorter than four screens');
  el.scrollTop = 2 * screen + Math.floor(rng() * room);
  await frames(2);
  const startTop = el.scrollTop;
  const selected = steps.selected();
  const times: number[] = [];
  const moves: number[] = [];
  let anchorMoved = false;
  let listed = 0;
  for (let k = 0; k < n; k++) {
    const model = wall.model();
    const first = onScreen(model, el)[0];
    if (first === undefined) throw new Error('arrivals: no tile on screen');
    const anchorId = model.index.id[first];
    const tile = el.querySelector<HTMLElement>(`.tile[data-id="${anchorId}"]`);
    if (!tile) throw new Error('arrivals: the first tile on screen is not rendered');
    const y0 = viewY(el, tile);

    const id = await steps.arrive();
    const t0 = now();
    const shown = within<number>(TIMEOUT_MS, (done) => {
      let raf = 0;
      const off = steps.onIndexChange(() => {
        if (!raf) raf = requestAnimationFrame(() => done(now() - t0));
      });
      return () => { off(); cancelAnimationFrame(raf); };
    });
    await steps.refresh([id]);
    times.push(tally.ms('arrive', await shown));
    await frames(2);

    if (wall.positionOf(id) >= 0) listed++;
    const after = el.querySelector<HTMLElement>(`.tile[data-id="${anchorId}"]`);
    const move = after && onScreenEl(el, after) ? viewY(el, after) - y0 : NaN;
    moves.push(Math.round(move * 100) / 100);
    if (!(Math.abs(move) <= 1)) anchorMoved = true;
  }
  return { times, anchorMoved, selectionChanged: steps.selected() !== selected, moves, startTop, listed };
}

// ---- player ----

type FrameVideo = HTMLVideoElement & {
  requestVideoFrameCallback?(cb: () => void): number;
  cancelVideoFrameCallback?(handle: number): void;
};

export function hasFrameCallback(v: HTMLVideoElement): boolean {
  return typeof (v as FrameVideo).requestVideoFrameCallback === 'function';
}

/** Time from setting `src` to the first presented frame (rVFC, or `playing` plus one animation frame). */
export function timeOpen(video: HTMLVideoElement, url: string): Promise<Timed> {
  const v = video as FrameVideo;
  return within<number>(TIMEOUT_MS, (done) => {
    let handle = 0;
    let raf = 0;
    const onPlaying = () => { raf = requestAnimationFrame(() => done(now() - t0)); };
    const t0 = now();
    v.src = url;
    if (v.requestVideoFrameCallback) handle = v.requestVideoFrameCallback(() => done(now() - t0));
    else v.addEventListener('playing', onPlaying, { once: true });
    v.play().catch(() => {});
    return () => {
      if (handle) v.cancelVideoFrameCallback?.(handle);
      v.removeEventListener('playing', onPlaying);
      cancelAnimationFrame(raf);
    };
  });
}

/**
 * Untimed: opens `url` and waits until the whole file is buffered (or the timeout), so the file has been read
 * from disk once before any timed open. Returns whether the whole file was buffered.
 */
export async function prime(video: HTMLVideoElement, url: string): Promise<boolean> {
  const r = await within<boolean>(TIMEOUT_MS, (done) => {
    const check = () => {
      const b = video.buffered;
      if (Number.isFinite(video.duration) && b.length > 0 && b.end(b.length - 1) >= video.duration - 0.05) done(true);
    };
    const events = ['progress', 'loadeddata', 'canplaythrough'] as const;
    events.forEach((e) => video.addEventListener(e, check));
    const timer = setInterval(check, 50);
    video.src = url;
    video.play().catch(() => {});
    return () => {
      events.forEach((e) => video.removeEventListener(e, check));
      clearInterval(timer);
    };
  });
  video.pause();
  return r === true;
}

/**
 * Time from assigning `currentTime` to the first frame presented after `seeked`. A paused video presents
 * no further frames, so it (and an engine without rVFC) uses `seeked` plus one animation frame.
 */
export function timeSeek(video: HTMLVideoElement, time: number): Promise<Timed> {
  const v = video as FrameVideo;
  const byFrame = !!v.requestVideoFrameCallback && !v.paused;
  return within<number>(TIMEOUT_MS, (done) => {
    let seeked = false;
    let handle = 0;
    let raf = 0;
    const onSeeked = () => {
      seeked = true;
      if (!byFrame) raf = requestAnimationFrame(() => done(now() - t0));
    };
    const onFrame = () => {
      if (seeked) done(now() - t0);
      else handle = v.requestVideoFrameCallback!(onFrame);
    };
    v.addEventListener('seeked', onSeeked);
    const t0 = now();
    if (byFrame) handle = v.requestVideoFrameCallback!(onFrame);
    v.currentTime = time;
    return () => {
      if (handle) v.cancelVideoFrameCallback?.(handle);
      v.removeEventListener('seeked', onSeeked);
      cancelAnimationFrame(raf);
    };
  });
}

// ---- hovers ----

/**
 * HOVERS on-screen done tiles with a preview, entered HOVER_GAP_MS apart and left after HOVER_HOLD_MS, through
 * the wall's own pool. A hover whose first frame did not show before the leave counts as TIMEOUT_MS (`missed`).
 */
export async function hovers(
  wall: WallHandle,
  rng: Rng,
  previewUrl: (id: number) => Promise<string | null>,
): Promise<{ times: number[]; missed: number }> {
  const pool = wall.hoverPool();
  const el = wall.scrollEl();
  const times: number[] = [];
  let missed = 0;
  const seen = { key: -1, ms: null as number | null };
  const before = pool.onFirstFrame;
  pool.onFirstFrame = (key, ms) => {
    if (key === seen.key && seen.ms === null) seen.ms = ms;
  };
  try {
    el.scrollTop = Math.floor(rng() * Math.max(0, el.scrollHeight - el.clientHeight));
    await frames(2);
    const used = new Set<number>();
    let queue: number[] = [];
    let emptyScreens = 0;
    while (times.length < HOVERS) {
      const model = wall.model();
      const ix = model.index;
      if (queue.length === 0) {
        queue = shuffle(
          onScreen(model, el).filter((i) => !used.has(i) && ix.status[i] === STATUS.done && ix.flags[i] & FLAG.preview),
          rng,
        );
        if (queue.length === 0) {
          if (++emptyScreens > 50) throw new Error('hovers: no done tiles with a preview on screen');
          const max = el.scrollHeight - el.clientHeight;
          el.scrollTop = el.scrollTop + el.clientHeight > max ? 0 : el.scrollTop + el.clientHeight;
          await frames(2);
          continue;
        }
      }
      const i = queue.shift()!;
      used.add(i);
      const id = ix.id[i];
      seen.key = id;
      seen.ms = null;
      pool.enter({
        key: id,
        rect: { x: model.layout.x[i], y: model.layout.y[i], w: model.colWidth, h: model.layout.h[i] },
        url: () => previewUrl(id),
      });
      await sleep(HOVER_HOLD_MS);
      pool.leave(id);
      if (seen.ms === null) {
        missed++;
        times.push(TIMEOUT_MS);
      } else {
        times.push(seen.ms);
      }
      await sleep(HOVER_GAP_MS - HOVER_HOLD_MS);
    }
  } finally {
    pool.onFirstFrame = before;
  }
  return { times, missed };
}

/** Keeps the largest number of <video> elements in the page and whether one ever sat inside a tile. */
export function watchVideos(): { stop(): { max: number; inTile: boolean } } {
  let max = 0;
  let inTile = false;
  let raf = 0;
  let stopped = false;
  const check = () => {
    max = Math.max(max, document.querySelectorAll('video').length);
    if (document.querySelector('.tile video')) inTile = true;
  };
  const tick = () => {
    check();
    if (!stopped) raf = requestAnimationFrame(tick);
  };
  const timer = setInterval(check, 50); // keeps sampling when frames stall
  tick();
  return {
    stop() {
      stopped = true;
      cancelAnimationFrame(raf);
      clearInterval(timer);
      check();
      return { max, inTile };
    },
  };
}
