// The project page: Make on the left, the gallery of everything made in the project in the middle, and the viewer of
// one item on the right once an item is picked. The stores, the checks and the fast gallery are those of the first
// project page (state/, lib/, wall/useWall, player/); this folder gives them the new look.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Layout, LayoutContent, LayoutPanel } from '@astryxdesign/core/Layout';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { ResizeHandle, useResizable } from '@astryxdesign/core/Resizable';
import { VStack } from '@astryxdesign/core/Stack';
import { onGensChanged, onProjectsChanged } from '../../lib/events';
import { followLibraryMarks } from '../../lib/library';
import { listProjects, rows } from '../../lib/ipc';
import type { AppInfo } from '../../lib/ipc';
import { isPictureSize, positionOf } from '../../lib/tileIndex';
import type { TileIndex } from '../../lib/tileIndex';
import { Prefetcher } from '../../player/prefetch';
import { filterCount, useHistory } from '../../state/history';
import { useUi } from '../../state/ui';
import { useView } from '../../state/view';
import { GAP, neighbour } from '../../wall/useWall';
import { keptView, noteViewing, startForm } from '../tabs';
import { useLookOnly } from './actions';
import { Gallery } from './Gallery';
import { kindNow, onlyKind } from './kindFilter';
import { LibraryAsk } from './LibraryAsk';
import type { ListHandle } from './ListView';
import { MakePanel } from './MakePanel';
import { mediaSrc, ownSrc } from './media';
import type { PlayerHandle } from './Player';
import { ProjectHeader } from './ProjectHeader';
import { ToastBridge, useToastPlace } from './ToastBridge';
import { ViewOnly } from './ViewOnly';
import { Viewer } from './Viewer';
import type { Big } from './Viewer';
import type { WallHandle } from './Wall';
import './project.css';

type Dir = 'left' | 'right' | 'up' | 'down';
const KEYS: Record<string, Dir> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };

/** The width of the Make form (px). */
const MAKE_WIDTH = 344;
/** The gallery keeps at least this width beside the viewer: two columns of tiles (px). */
const GALLERY_MIN = 336;
/**
 * The viewer is never narrower than this, and never wider than VIEWER_MAX (px): its widest button ("Use the prompt
 * and settings again", under an item that failed or still waits) is whole at this width.
 */
const VIEWER_MIN = 324;
const VIEWER_MAX = 640;

/**
 * Keys pressed in a field, the Make form, the left menu, a dialog, a menu or popover, or any control that uses the
 * arrows itself are not ours.
 */
function elsewhere(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : null;
  if (!el) return false;
  if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable) return true;
  return (
    el.closest(
      '[data-make], nav, dialog, [popover], [role="navigation"], [role="menu"], [role="listbox"], [role="dialog"], [role="radiogroup"], [role="tablist"], [role="slider"], [role="combobox"]',
    ) !== null
  );
}

export function ProjectPage({ info, projectId }: { info: AppInfo; projectId: number }) {
  const jumpTop = useHistory((s) => s.jumpTop);
  const selectedId = useHistory((s) => s.selectedId);
  // What this tab's gallery showed when the person left the tab (its filter, the picked item, the viewer open or
  // not): it is there again when they come back. Opened in any other way, the page starts plain.
  const [kept] = useState(() => keptView(projectId));
  // The viewer opens when an item is picked and closes with its button; until then the gallery has the whole width.
  const [viewing, setViewing] = useState(kept?.viewing ?? false);
  useEffect(() => {
    noteViewing(viewing);
    return () => noteViewing(false);
  }, [viewing]);
  const [big, setBig] = useState<Big | null>(null);
  // A project that was shared with this person to look at only: the Make form gives way to one line that says so.
  // (The app core and the server refuse a request for it all the same.)
  const [viewOnly, setViewOnly] = useState<{ maker: string | null } | null>(null);
  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    const read = () =>
      listProjects(false)
        .then(async (active) => active.find((p) => p.id === projectId) ?? (await listProjects(true)).find((p) => p.id === projectId))
        .then(
          (card) => {
            if (!live) return;
            const look = card && card.mine === false && card.access === 'view' ? { maker: card.owner_name ?? null } : null;
            setViewOnly(look);
            // the item menus read this: "Use as a reference" and "Use again" have no form to fill here
            useLookOnly.setState({ on: look !== null });
          },
          (e) => console.error('list_projects failed', e),
        );
    void read();
    void onProjectsChanged(() => void read()).then((un) => {
      if (live) stop = un;
      else un();
    });
    return () => {
      live = false;
      stop?.();
      useLookOnly.setState({ on: false });
    };
  }, [projectId]);
  // The width the three parts share. The viewer may take what the Make form and the gallery's two columns leave; when
  // even its smallest width does not fit (a small window with the left menu open), it takes the gallery's place.
  const [room, setRoom] = useState(0);
  const bodyRef = useRef<HTMLDivElement>(null);
  const space = room - MAKE_WIDTH;
  const alone = room > 0 && space < GALLERY_MIN + VIEWER_MIN;
  const viewer = useResizable({
    // wide enough for the viewer's three buttons in one row
    defaultSize: 416,
    minSize: VIEWER_MIN,
    maxSize: room > 0 ? Math.max(VIEWER_MIN, Math.min(VIEWER_MAX, space - GALLERY_MIN)) : VIEWER_MAX,
    autoSaveId: 'tavio.project.viewer',
  });
  // Toasts stand beside the open viewer, not over its Download and "Use as a reference" buttons.
  const aside = viewing && !alone ? viewer.size : 0;
  useEffect(() => {
    useToastPlace.setState({ aside });
    return () => useToastPlace.setState({ aside: 0 });
  }, [aside]);

  const wallRef = useRef<WallHandle>(null);
  const listRef = useRef<ListHandle>(null);
  const playerRef = useRef<PlayerHandle>(null);
  const prefetchHostRef = useRef<HTMLSpanElement>(null);
  const prefetchRef = useRef<Prefetcher | null>(null);
  const warmSeq = useRef(0);
  const viewingRef = useRef(viewing);
  viewingRef.current = viewing;

  useLayoutEffect(() => {
    const el = bodyRef.current;
    if (!el) return;
    const measure = () => setRoom(el.clientWidth);
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // The gallery of this tab's project: the list is one for the whole app, so it is read for this project each time
  // the page opens (another tab may have shown another project meanwhile).
  useEffect(() => {
    const history = useHistory.getState();
    let live = true;
    const back = async () => {
      if (kept && filterCount(kept.filter) > 0) {
        void history.open(projectId);
        await history.setFilter(kept.filter);
      } else {
        await history.open(projectId);
      }
      const now = useHistory.getState();
      if (!live || !kept || kept.selectedId === null || now.projectId !== projectId || now.index === null) return;
      if (positionOf(now.index, kept.selectedId) >= 0) now.select(kept.selectedId);
    };
    void back().catch((e) => console.error('opening the gallery failed', e));
    return () => {
      live = false;
    };
  }, [projectId, kept]);

  // Which items are in the team's library (the viewer and the menus say so), kept current while the page is open.
  useEffect(() => {
    if (info.mode !== 'server') return;
    let live = true;
    let stop: (() => void) | undefined;
    void followLibraryMarks().then((un) => {
      if (live) stop = un;
      else un();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [info.mode]);

  // The models the managers chose and this tab's Make form are read when the page opens, unless the tab has them
  // already (`startForm`). What a manager changes afterwards comes by itself (`models-changed`, heard by the app's
  // root whichever page is open): the form follows without a restart.
  useEffect(() => {
    void startForm();
  }, []);

  // Live changes: ids of this project go to the store once per frame (a resync reads the list again).
  useEffect(() => {
    let dead = false;
    let stop: (() => void) | undefined;
    const pending = new Set<number>();
    let frame = 0;

    const flush = () => {
      frame = 0;
      if (pending.size === 0) return;
      const ids = [...pending];
      pending.clear();
      void useHistory.getState().refresh(ids);
    };

    // Ids waiting for the next frame belong to the project they came for.
    const unwatch = useHistory.subscribe((s, prev) => {
      if (s.projectId !== prev.projectId) pending.clear();
    });

    onGensChanged((c) => {
      if (c.project_id !== useHistory.getState().projectId) return;
      if (c.resync) {
        // Too much changed to patch: read the open list again.
        void useHistory.getState().resync();
      } else {
        for (const id of c.ids) pending.add(id);
        if (frame === 0) frame = requestAnimationFrame(flush);
      }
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
        useUi.getState().say('Could not follow the items being made.');
      },
    );
    return () => {
      dead = true;
      unwatch();
      stop?.();
      if (frame !== 0) cancelAnimationFrame(frame);
    };
  }, []);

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

  // After Generate the gallery goes back to the top (the wall's own anchor runs first, as a child).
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

  const select = useCallback(
    (id: number) => {
      useHistory.getState().select(id);
      setViewing(true);
      reveal(id);
    },
    [reveal],
  );

  // The viewer opening makes the gallery narrower and lays it out again: the picked item is brought back into view.
  useEffect(() => {
    if (!viewing) return;
    let second = 0;
    const first = requestAnimationFrame(() => {
      second = requestAnimationFrame(() => {
        const id = useHistory.getState().selectedId;
        if (id !== null) reveal(id);
      });
    });
    return () => {
      cancelAnimationFrame(first);
      cancelAnimationFrame(second);
    };
  }, [viewing, reveal]);

  // A video shown large plays there: the one in the viewer stops, so only one is heard.
  const showBig = useCallback((next: Big) => {
    if (next.type === 'video') playerRef.current?.video()?.pause();
    setBig(next);
  }, []);

  // Warm the playable copy of the item at `after` in the index (nothing when there is none).
  const warmAt = useCallback(
    async (ix: TileIndex, after: number | null) => {
      const pf = prefetchRef.current;
      if (!pf) return;
      const seq = ++warmSeq.current;
      if (after === null) {
        pf.warm(null);
        return;
      }
      const next = (await rows([ix.id[after]]).catch(() => []))[0];
      // A later key press owns the prefetcher: only the newest request may re-point it.
      if (warmSeq.current !== seq) return;
      // a picture's own file is no video: only a video is warmed
      const own = next && !isPictureSize(next.resolution) ? ownSrc(info, next) : null;
      pf.warm(next?.proxy ? mediaSrc(info, 'proxy', next.proxy) : own);
    },
    [info],
  );

  // While the viewer is open: the arrows move through the gallery, Space plays and pauses, Escape closes the viewer.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!viewingRef.current || e.ctrlKey || e.metaKey || e.altKey || elsewhere(e.target)) return;
      if (e.key === 'Escape') {
        setViewing(false);
        return;
      }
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
        // In the list, Up and Down move by one row (of the rows that are shown: all, the pictures or the videos).
        const all = useHistory.getState().index;
        const ix = all ? onlyKind(all, kindNow(projectId), useHistory.getState().rev) : null;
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
  }, [select, warmAt, projectId]);

  return (
    <>
      <Layout
        header={<ProjectHeader projectId={projectId} />}
        content={
          <LayoutContent ref={bodyRef} padding={0} isScrollable={false}>
            <Layout
              height="fill"
              start={
                <LayoutPanel width={MAKE_WIDTH} hasDivider padding={0} isScrollable={false} label="Make">
                  {viewOnly ? <ViewOnly maker={viewOnly.maker} /> : <MakePanel info={info} projectId={projectId} onBig={showBig} />}
                </LayoutPanel>
              }
              content={
                <LayoutContent role="main" padding={0} isScrollable={false} className="relative">
                  <Gallery info={info} wallRef={wallRef} listRef={listRef} selectedId={viewing ? selectedId : null} onSelect={select} />
                  {viewing && alone ? (
                    // No room for both: the viewer lies over the gallery, which keeps its place underneath.
                    <VStack className="absolute inset-0 z-10 bg-surface">
                      <Viewer info={info} playerRef={playerRef} onClose={() => setViewing(false)} onBig={showBig} />
                    </VStack>
                  ) : null}
                </LayoutContent>
              }
              end={
                viewing && !alone ? (
                  <>
                    <ResizeHandle resizable={viewer.props} isReversed isAlwaysVisible={false} pillPlacement="center" label="Resize the viewer" />
                    <LayoutPanel resizable={viewer.props} hasDivider padding={0} isScrollable={false} label="Selected item">
                      <Viewer info={info} playerRef={playerRef} onClose={() => setViewing(false)} onBig={showBig} />
                    </LayoutPanel>
                  </>
                ) : undefined
              }
            />
          </LayoutContent>
        }
      />
      <span ref={prefetchHostRef} className="pj-prefetch" aria-hidden />
      <ToastBridge />
      {/* The questions "Save to the library" and "Take out of the library" ask, for a tile's menu and the viewer's. */}
      <LibraryAsk />
      {big ? (
        <Lightbox
          isOpen
          hasZoom
          hasAutoPlay
          media={{ src: big.src, alt: big.alt, type: big.type }}
          onOpenChange={(open) => {
            if (!open) setBig(null);
          }}
        />
      ) : null}
    </>
  );
}
