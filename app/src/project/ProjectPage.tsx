import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { onGensChanged } from '../lib/events';
import { rows } from '../lib/ipc';
import type { AppInfo } from '../lib/ipc';
import { mediaUrl } from '../lib/mediaUrl';
import { positionOf } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';
import { Prefetcher } from '../player/prefetch';
import type { PlayerHandle } from '../player/Player';
import { PreviewPanel } from '../preview/PreviewPanel';
import { Composer } from '../composer/Composer';
import { HistoryPanel } from '../history/HistoryPanel';
import type { ListHandle } from '../history/ListView';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { useView } from '../state/view';
import { GAP, neighbour } from '../wall/useWall';
import type { WallHandle } from '../wall/Wall';
import { fitPreview } from './fitPreview';
import { Splitter } from './Splitter';

type Dir = 'left' | 'right' | 'up' | 'down';
const KEYS: Record<string, Dir> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };

/** The running count may be asked at most this often (ms). */
const COUNT_EVERY = 500;

function countRunning(): void {
  useUi.getState().refreshRunning().catch((e) => {
    console.error('running_count failed', e);
    useUi.getState().say('Could not count the videos being made.');
  });
}

/** Keys typed into a field or a menu are not ours. */
function typing(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : null;
  if (!el) return false;
  if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable) return true;
  return el.closest('.pop, [role="menu"], [role="listbox"], [role="dialog"]') !== null;
}

/** The project page: the composer (Task 16), the live history wall and the preview, in the `#app` grid. */
export function ProjectPage({ info, projectId }: { info: AppInfo; projectId: number }) {
  const jumpTop = useHistory((s) => s.jumpTop);
  const previewW = useView((s) => s.previewW);

  const composerRef = useRef<HTMLElement>(null);
  const wallRef = useRef<WallHandle>(null);
  const listRef = useRef<ListHandle>(null);
  const playerRef = useRef<PlayerHandle>(null);
  const prefetchHostRef = useRef<HTMLDivElement>(null);
  const prefetchRef = useRef<Prefetcher | null>(null);
  const warmSeq = useRef(0);
  const [appSize, setAppSize] = useState({ w: 0, h: 0 });

  useEffect(() => {
    void useHistory.getState().open(projectId);
  }, [projectId]);

  // The composer's model and saved draft are read once.
  useEffect(() => {
    void useComposer.getState().init();
  }, []);

  // Live changes: ids of this project go to the store once per frame (a resync reads the list again); the running
  // count at most twice a second.
  useEffect(() => {
    let dead = false;
    let stop: (() => void) | undefined;
    const pending = new Set<number>();
    let frame = 0;
    let lastCount = 0;
    let countTimer: ReturnType<typeof setTimeout> | undefined;

    const flush = () => {
      frame = 0;
      if (pending.size === 0) return;
      const ids = [...pending];
      pending.clear();
      void useHistory.getState().refresh(ids);
    };
    const scheduleCount = () => {
      if (countTimer !== undefined) return;
      countTimer = setTimeout(() => {
        countTimer = undefined;
        lastCount = Date.now();
        countRunning();
      }, Math.max(0, lastCount + COUNT_EVERY - Date.now()));
    };

    // Ids waiting for the next frame belong to the project they came for.
    const unwatch = useHistory.subscribe((s, prev) => {
      if (s.projectId !== prev.projectId) pending.clear();
    });

    countRunning();
    lastCount = Date.now();
    onGensChanged((c) => {
      if (c.project_id === useHistory.getState().projectId) {
        if (c.resync) {
          // Too much changed to patch: read the open list again.
          void useHistory.getState().resync();
        } else {
          for (const id of c.ids) pending.add(id);
          if (frame === 0) frame = requestAnimationFrame(flush);
        }
      }
      scheduleCount();
    }).then(
      (un) => {
        if (dead) {
          un();
          return;
        }
        stop = un;
        // Changes made between the first read and now were not heard: read the open list once more.
        void useHistory.getState().resync();
      },
      (e) => {
        console.error('listening for changes failed', e);
        useUi.getState().say('Could not follow the videos being made.');
      },
    );
    return () => {
      dead = true;
      unwatch();
      stop?.();
      if (frame !== 0) cancelAnimationFrame(frame);
      clearTimeout(countTimer);
    };
  }, []);

  // The grid's size decides the preview width (`--insp-w` on #app).
  useLayoutEffect(() => {
    const app = composerRef.current?.parentElement;
    if (!app) return;
    const measure = () => setAppSize({ w: app.clientWidth, h: app.clientHeight });
    measure();
    window.addEventListener('resize', measure);
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    ro?.observe(app);
    return () => {
      window.removeEventListener('resize', measure);
      ro?.disconnect();
      app.style.removeProperty('--insp-w');
    };
  }, []);

  const inspW = fitPreview(appSize.w, appSize.h, previewW);
  useLayoutEffect(() => {
    composerRef.current?.parentElement?.style.setProperty('--insp-w', `${inspW}px`);
  }, [inspW]);

  useEffect(() => {
    const host = prefetchHostRef.current;
    if (!host) return;
    const pf = new Prefetcher(host);
    prefetchRef.current = pf;
    return () => {
      pf.dispose();
      prefetchRef.current = null;
    };
  }, []);

  // After Generate the wall goes back to the top (the wall's own anchor runs first, as a child).
  const jumped = useRef(jumpTop);
  useLayoutEffect(() => {
    if (jumped.current === jumpTop) return;
    jumped.current = jumpTop;
    const el = (wallRef.current ?? listRef.current)?.scrollEl();
    if (el) el.scrollTop = 0;
  }, [jumpTop]);

  const reveal = useCallback((id: number) => {
    listRef.current?.reveal(id);
    const wall = wallRef.current;
    const i = wall?.positionOf(id) ?? -1;
    if (!wall || i < 0) return;
    const el = wall.scrollEl();
    const { y, h } = wall.model().layout;
    if (y[i] < el.scrollTop) el.scrollTop = Math.max(0, y[i] - GAP);
    else if (y[i] + h[i] > el.scrollTop + el.clientHeight) el.scrollTop = y[i] + h[i] - el.clientHeight + GAP;
  }, []);

  const select = useCallback((id: number) => {
    useHistory.getState().select(id);
    reveal(id);
  }, [reveal]);

  // Warm the proxy of the item at `after` in the index (nothing when there is none).
  const warmAt = useCallback(async (ix: TileIndex, after: number | null) => {
    const pf = prefetchRef.current;
    if (!pf) return;
    const seq = ++warmSeq.current;
    if (after === null) {
      pf.warm(null);
      return;
    }
    const hex = (await rows([ix.id[after]]).catch(() => []))[0]?.proxy;
    // A later key press owns the prefetcher: only the newest request may re-point it.
    if (warmSeq.current !== seq) return;
    pf.warm(hex ? mediaUrl(info, 'proxy', hex) : null);
  }, [info]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || typing(e.target)) return;
      if (e.key === ' ') {
        // A focused button keeps its own Space.
        if (e.target instanceof HTMLElement && e.target.closest('button')) return;
        const v = playerRef.current?.video();
        if (!v) return;
        e.preventDefault();
        if (v.paused) void v.play().catch(() => {});
        else v.pause();
        return;
      }
      const dir = KEYS[e.key];
      const sel = useHistory.getState().selectedId;
      if (!dir || sel === null) return;
      if (useView.getState().layout === 'list') {
        // In List, Up and Down move by one row.
        const ix = useHistory.getState().index;
        if (!ix || (dir !== 'up' && dir !== 'down')) return;
        e.preventDefault();
        const from = positionOf(ix, sel);
        const step = dir === 'up' ? -1 : 1;
        const next = from < 0 || from + step < 0 || from + step >= ix.count ? null : from + step;
        if (next === null) return;
        select(ix.id[next]);
        void warmAt(ix, from + 2 * step >= 0 && from + 2 * step < ix.count ? from + 2 * step : null);
        return;
      }
      const wall = wallRef.current;
      if (!wall) return;
      e.preventDefault();
      const model = wall.model();
      const from = positionOf(model.index, sel);
      const next = from < 0 ? null : neighbour(model, from, dir);
      if (next === null) return;
      select(model.index.id[next]);
      void warmAt(model.index, neighbour(model, next, dir));
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [select, warmAt]);

  return (
    <>
      <Composer info={info} projectId={projectId} asideRef={composerRef} />
      <HistoryPanel info={info} wallRef={wallRef} listRef={listRef} onSelect={select} />
      <PreviewPanel info={info} playerRef={playerRef} />
      <Splitter
        onWidth={(w) => useView.getState().set({ previewW: w })}
        onFit={() => useView.getState().set({ previewW: null })}
      />
      <div
        ref={prefetchHostRef}
        aria-hidden
        style={{ position: 'absolute', width: 0, height: 0, overflow: 'hidden', pointerEvents: 'none' }}
      />
    </>
  );
}
