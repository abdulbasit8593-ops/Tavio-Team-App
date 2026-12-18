import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Composer } from '../composer/Composer';
import { plural } from '../lib/format';
import { benchArrive, benchRemove, benchReport, benchTick, exitApp, listProjects, rows, tileIndex } from '../lib/ipc';
import type { AppInfo, Filter, Row } from '../lib/ipc';
import { mediaUrl } from '../lib/mediaUrl';
import type { Transport } from '../lib/mediaUrl';
import { FLAG, parseTileIndex, positionOf } from '../lib/tileIndex';
import type { PlayerHandle } from '../player/Player';
import { PreviewPanel } from '../preview/PreviewPanel';
import { fitPreview } from '../project/fitPreview';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { autoCols } from '../state/view';
import { buildWall } from '../wall/useWall';
import { Wall } from '../wall/Wall';
import type { WallHandle } from '../wall/Wall';
import { evaluate, pickTransport } from './budgets';
import type { Measured } from './budgets';
import {
  ARRIVALS, OPENS, PATCH_COLS, PATCH_EVERY_MS, PATCH_STEP, PATCH_TICKS, SEED, SEEK_EVERY, SEEKS_PER_VIDEO, TIMEOUT, TIMEOUT_MS, Tally,
  arrivals, fling, frames, hasFrameCallback, hovers, jumps, machine, patching, pickDone, prime, seeded, sleep, timeOpen, timeSeek, watchVideos, within,
} from './scenarios';

const PROJECT = 'Speed proof';
const PROGRESS_PROJECT = 'Progress proof';
const TRANSPORTS: Transport[] = ['scheme', 'loopback'];
/** The whole run ends by then, whatever happens. */
const WATCHDOG_MS = 15 * 60 * 1000;
/** The narrowest a column may get (as in the history panel). */
const MIN_COL = 96;
const NO_FILTER: Filter = { query: '', since: null, hide_failed: false, downloaded_only: false };

// StrictMode mounts twice in development; the run must start once.
let started = false;

const now = () => performance.now();

/** Columns the history panel gives a wall of this width when the slider was never moved. */
const wallCols = (width: number) => Math.max(2, Math.min(autoCols(width), Math.floor(width / MIN_COL)));

/**
 * The bench runs on the project page's own parts: the `#app` grid with the composer, the history wall fed by the
 * live history store (in-place merges and all) and the preview panel, whose player is the one the opens and seeks
 * time. Only what the run needs differs from the history panel: media URLs carry this run's number and pointer
 * hover is off (the run drives the hover pool itself), so a mouse resting on the window changes nothing.
 */
export function Bench({ info }: { info: AppInfo }) {
  const index = useHistory((s) => s.index);
  const rev = useHistory((s) => s.rev);
  const listKey = useHistory((s) => s.listKey);
  const selectedId = useHistory((s) => s.selectedId);
  const projectId = useHistory((s) => s.projectId);
  const [cols, setCols] = useState(4);
  const [phase, setPhase] = useState('Starting');
  // One number per run: every media URL of this run differs from those of earlier runs (no cache hits).
  const [runId] = useState(() => Date.now());
  const appRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const composerRef = useRef<HTMLElement>(null);
  const wallRef = useRef<WallHandle>(null);
  const playerRef = useRef<PlayerHandle>(null);

  // The preview is as wide as the project page makes it when the editor never dragged it.
  useLayoutEffect(() => {
    const app = appRef.current!;
    const fit = () => app.style.setProperty('--insp-w', `${fitPreview(app.clientWidth, app.clientHeight, null)}px`);
    fit();
    window.addEventListener('resize', fit);
    return () => window.removeEventListener('resize', fit);
  }, []);

  useEffect(() => {
    if (started) return;
    started = true;

    const measured: Measured = {
      machine: machine(), items: 0, indexMs: NaN, layoutMs: NaN, fling: [], jumpsThumbMissing: 0, jumpPosters: [],
      transports: { scheme: { open: [], seek: [], hover: [] }, loopback: { open: [], seek: [], hover: [] } },
      maxVideos: 0, videoInTile: false, patch: [], patchTiles: 0, patchRemounted: false, patchScrollMoved: false,
      arrive: [], arriveAnchorMoved: false, arriveSelectionChanged: false,
    };
    const tally = new Tally();
    const notes = {
      seed: SEED,
      page: 'project page grid: composer, history wall from the live history store, preview panel (its player is timed)',
      cols: 0,
      frameMethod: '',
      hoverMissed: { scheme: 0, loopback: 0 } as Record<Transport, number>,
      timeouts: tally.timeouts,
      runId,
      primedFiles: 0,
      primedWhole: 0,
      openTimes: 'warm disk cache: every proxy file the opens use was read once, untimed, before the first timed open',
      patch: {
        project: PROGRESS_PROJECT,
        cols: 0,
        items: 0,
        running: 0,
        ticks: PATCH_TICKS,
        everyMs: PATCH_EVERY_MS,
        step: PATCH_STEP,
        path: 'bench_tick, then the history store refresh (tiles_for, mergeTiles, rev + 1) the change events use',
        tilesOnScreen: 0,
        tilesWithNewText: 0,
        structuralMerges: 0,
        perTick: [] as number[],
        tickMs: [] as number[],
      },
      arrivals: {
        project: PROJECT,
        count: ARRIVALS,
        path: 'bench_arrive (a copy of the newest finished video, created now), then the history store refresh (tiles_for, structural mergeTiles, new index) the change events use; timed from the start of refresh to the first animation frame after the store changed',
        startTop: 0,
        listed: 0,
        moves: [] as number[],
        timesMs: [] as number[],
        removed: 0,
        removeError: null as string | null,
      },
      startedAt: new Date().toISOString(),
      durationMs: 0,
    };
    const t0 = now();
    let bust = runId;

    // B8's videos are deleted again, whatever happens, so the data stays at its seeded size.
    const arrived: number[] = [];
    const removeArrived = async () => {
      if (arrived.length === 0) return;
      const ids = [...arrived];
      await benchRemove(ids);
      arrived.splice(0, ids.length);
      notes.arrivals.removed += ids.length;
    };

    // The preview plays the selected video on its own; the bench never makes a sound.
    const mute = (e: Event) => {
      if (e.target instanceof HTMLVideoElement) e.target.muted = true;
    };
    document.addEventListener('loadstart', mute, true);
    document.addEventListener('play', mute, true);

    const step = async (label: string) => {
      setPhase(label);
      await frames(2); // let the label render before anything is timed
    };

    /** Waits until the wall shows the store's current index at `c` columns. */
    const waitForWall = async (c: number): Promise<WallHandle> => {
      const r = await within<WallHandle>(TIMEOUT_MS, (done) => {
        let raf = 0;
        const tick = () => {
          const w = wallRef.current;
          const m = w?.model();
          if (w && m && m.index === useHistory.getState().index && m.cols === c && w.visible().length > 0) done(w);
          else raf = requestAnimationFrame(tick);
        };
        tick();
        return () => cancelAnimationFrame(raf);
      });
      if (r === TIMEOUT) throw new Error('the wall did not render within 5 s');
      return r;
    };

    /** Opens a project in the history store (scroll position 0) and waits for its wall at `c` columns. */
    const show = async (id: number, c: number): Promise<WallHandle> => {
      setCols(c);
      await useHistory.getState().open(id);
      const error = useHistory.getState().loadError;
      if (error !== null) throw new Error(error);
      return waitForWall(c);
    };

    const video = (): HTMLVideoElement => {
      const v = playerRef.current?.video();
      if (!v) throw new Error('the player has no video element');
      v.muted = true;
      return v;
    };

    /** Selects a finished video and waits for the preview panel's player to show it. */
    const showInPreview = async (id: number) => {
      const old = useHistory.getState().selectedId === id ? null : playerRef.current?.video() ?? null;
      useHistory.getState().select(id);
      const r = await within<HTMLVideoElement>(TIMEOUT_MS, (done) => {
        let raf = 0;
        const tick = () => {
          const v = playerRef.current?.video();
          if (v && v !== old && v.isConnected) done(v);
          else raf = requestAnimationFrame(tick);
        };
        tick();
        return () => cancelAnimationFrame(raf);
      });
      if (r === TIMEOUT) throw new Error('the preview showed no player within 5 s');
    };

    const run = async () => {
      const rng = seeded(SEED);

      // 1. Focus, load the project, time the index and the layout.
      await step('Loading');
      await getCurrentWindow().setFocus().catch(() => {});
      window.focus();
      await useComposer.getState().init();
      const projects = await listProjects(false);
      const project = projects.find((p) => p.name === PROJECT);
      if (!project) throw new Error(`no project named "${PROJECT}"`);
      const progressProject = projects.find((p) => p.name === PROGRESS_PROJECT);
      if (!progressProject) throw new Error(`no project named "${PROGRESS_PROJECT}"`);
      const width = boxRef.current!.clientWidth;
      const c = wallCols(width);
      notes.cols = c;
      const tz = -new Date().getTimezoneOffset();
      const ti = now();
      const buf = await tileIndex(project.id, NO_FILTER);
      measured.indexMs = now() - ti;
      const tl = now();
      const parsed = parseTileIndex(buf);
      buildWall(parsed, width, c, true, tz);
      measured.layoutMs = now() - tl;
      measured.items = parsed.count;
      let wall = await show(project.id, c);
      await sleep(500);

      // 2. Fling.
      await step('Fling');
      measured.fling = await fling(wall.scrollEl());

      // 3. Jumps.
      await step('Jumps');
      const j = await jumps(wall, rng, tally);
      measured.jumpsThumbMissing = j.missing;
      measured.jumpPosters = j.posters;

      // 4. Patching: the progress project's running videos move on in place, through the store's refresh.
      await step('Patching');
      const patchWall = await show(progressProject.id, PATCH_COLS);
      const el = patchWall.scrollEl();
      el.scrollTop = 0;
      await frames(2);
      await sleep(500);
      notes.patch.cols = patchWall.model().cols;
      notes.patch.items = patchWall.model().index.count;
      const p = await patching(el, async () => {
        const ids = await benchTick(progressProject.id, PATCH_STEP);
        notes.patch.running = Math.max(notes.patch.running, ids.length);
        const before = useHistory.getState().index;
        if (!before) throw new Error('patching: the history store has no index');
        // mergeTiles writes into the same arrays: keep the old values first.
        const was = ids.map((id) => {
          const pos = positionOf(before, id);
          return pos >= 0 ? before.progress[pos] : -1;
        });
        await useHistory.getState().refresh(ids);
        const after = useHistory.getState().index;
        if (!after) throw new Error('patching: the history store lost its index');
        if (after !== before) notes.patch.structuralMerges++;
        let changed = 0;
        ids.forEach((id, k) => {
          const pos = positionOf(after, id);
          if (pos >= 0 && after.progress[pos] !== was[k]) changed++;
        });
        return changed;
      }, tally);
      measured.patch = p.frames;
      measured.patchTiles = p.tiles;
      measured.patchRemounted = p.remounted;
      measured.patchScrollMoved = p.scrollMoved;
      notes.patch.tilesOnScreen = p.onScreen;
      notes.patch.tilesWithNewText = p.textChanged;
      notes.patch.perTick = p.perTick;
      notes.patch.tickMs = p.tickMs.map((t) => Math.round(t * 10) / 10);

      // Back to the big project for the rest.
      wall = await show(project.id, c);
      await sleep(500);

      // 5. Opens, seeks and hovers, per transport, on the preview panel's player.
      const opens = pickDone(wall.model(), FLAG.proxy, OPENS, rng);
      const ids = opens.map((i) => wall.model().index.id[i]);
      const byId = new Map<number, Row>((await rows(ids)).map((r) => [r.id, r]));
      await showInPreview(ids[0]);
      notes.frameMethod = hasFrameCallback(video()) ? 'requestVideoFrameCallback' : 'events + animation frame';
      // Seek points, drawn once as fractions of each video's length, so both transports seek the same places.
      const seekAt = Array.from({ length: Math.ceil(ids.length / SEEK_EVERY) }, () =>
        Array.from({ length: SEEKS_PER_VIDEO }, () => rng()));
      const watch = watchVideos();
      try {
        // Untimed: read every distinct proxy file once, so both transports open from the same warm disk cache.
        await step('Priming');
        const files = [...new Set(ids.map((id) => byId.get(id)?.proxy).filter((h): h is string => !!h))];
        for (const hex of files) {
          if (await prime(video(), mediaUrl(info, 'proxy', hex, info.default_transport, ++bust))) notes.primedWhole++;
          notes.primedFiles++;
        }

        for (const transport of TRANSPORTS) {
          const out = measured.transports[transport];
          await step(`Opens and seeks (${transport})`);
          for (let k = 0; k < ids.length; k++) {
            const row = byId.get(ids[k]);
            if (!row?.proxy) throw new Error(`video ${ids[k]} has no proxy`);
            const v = video();
            v.pause();
            out.open.push(tally.ms(`open.${transport}`, await timeOpen(v, mediaUrl(info, 'proxy', row.proxy, transport, ++bust))));
            if (k % SEEK_EVERY !== 0) continue;
            const length = row.duration_ms / 1000;
            for (const f of seekAt[k / SEEK_EVERY]) {
              out.seek.push(tally.ms(`seek.${transport}`, await timeSeek(v, f * length)));
            }
          }
          video().pause();

          await step(`Hovers (${transport})`);
          const h = await hovers(wall, rng, async (id) => {
            const hex = (await rows([id]))[0]?.preview;
            return hex ? mediaUrl(info, 'preview', hex, transport, ++bust) : null;
          });
          out.hover = h.times;
          notes.hoverMissed[transport] = h.missed;
        }
      } finally {
        const seen = watch.stop();
        measured.maxVideos = seen.max;
        measured.videoInTile = seen.inTile;
      }

      // 6. Arrivals, last: new finished videos arrive at the top of the big project while the wall is scrolled down.
      await step('Arrivals');
      try {
        const a = await arrivals(wall, rng, {
          arrive: async () => {
            const id = await benchArrive(project.id);
            arrived.push(id);
            return id;
          },
          refresh: (ids) => useHistory.getState().refresh(ids),
          onIndexChange: (cb) => useHistory.subscribe((s, prev) => { if (s.index !== prev.index) cb(); }),
          selected: () => useHistory.getState().selectedId,
        }, tally);
        measured.arrive = a.times;
        measured.arriveAnchorMoved = a.anchorMoved;
        measured.arriveSelectionChanged = a.selectionChanged;
        notes.arrivals.startTop = a.startTop;
        notes.arrivals.listed = a.listed;
        notes.arrivals.moves = a.moves;
        notes.arrivals.timesMs = a.times.map((t) => Math.round(t * 10) / 10);
      } finally {
        await removeArrived();
      }
    };

    const watchdog = sleep(WATCHDOG_MS).then(() => {
      throw new Error(`the run did not finish within ${WATCHDOG_MS / 60000} minutes`);
    });

    const finish = async (error: string | null) => {
      // Only left over when the run stopped inside the arrivals (the watchdog).
      await removeArrived().catch((e: unknown) => { notes.arrivals.removeError = String(e); });
      notes.durationMs = Math.round(now() - t0);
      const verdicts = { scheme: evaluate(measured, 'scheme'), loopback: evaluate(measured, 'loopback') };
      const picked = pickTransport(measured);
      const pass = error === null && verdicts[picked].every((v) => v.pass);
      setPhase(error ? `Error: ${error}` : `Done: ${pass ? 'all budgets met' : 'some budgets missed'}`);
      let written = false;
      try {
        const r = await within<boolean>(TIMEOUT_MS, (done) => {
          benchReport({ measured, verdicts, picked, notes, ...(error === null ? {} : { error }) })
            .then(() => done(true), (e) => { console.error('bench_report failed', e); done(false); });
        });
        written = r === true;
      } finally {
        await exitApp(pass && written ? 0 : 1);
      }
    };

    Promise.race([run(), watchdog]).then(
      () => finish(null),
      (e: unknown) => finish(e instanceof Error ? `${e.message}${e.stack ? `\n${e.stack}` : ''}` : String(e)),
    );
  }, [info, runId]);

  return (
    <div id="app" ref={appRef}>
      <header className="topbar">
        <span style={{ color: 'var(--text-2)', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>Bench: {phase}</span>
      </header>
      <Composer info={info} projectId={projectId ?? 0} asideRef={composerRef} />
      <section className="history" aria-label="History">
        <header className="h-bar">
          <span className="h-title">History</span>
          <span className="h-count">{index ? plural(index.count) : ''}</span>
        </header>
        <div className="feed">
          <div ref={boxRef} className="wallbox">
            {index && (
              <Wall
                ref={wallRef}
                info={info}
                index={index}
                rev={rev}
                listKey={listKey}
                cols={cols}
                split
                selectedId={selectedId}
                onSelect={() => {}}
                pointerHover={false}
                bust={runId}
              />
            )}
          </div>
        </div>
      </section>
      <PreviewPanel info={info} playerRef={playerRef} />
    </div>
  );
}
