import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent as ReactKeyboardEvent, MouseEvent as ReactMouseEvent } from 'react';
import { createPortal } from 'react-dom';
import { positionOf, statusKind } from '../lib/tileIndex';
import { downloadVideo, reuseVideo } from '../lib/videoActions';
import { useHistory } from '../state/history';
import { Icon } from '../ui/Icon';

/** Which video the menu is for, and where the pointer was. */
export interface MenuAt {
  id: number;
  x: number;
  y: number;
}

/** The core's own sentence for this (download.rs). */
const NOT_FINISHED = 'Only finished videos can be downloaded.';
const WHY_ID = 'tileMenuWhy';
/** The menu keeps this far from the window's edges. */
const EDGE = 8;
const NAV_KEYS = ['ArrowDown', 'ArrowUp', 'Home', 'End'];

/**
 * A right-click on a video of the history (a masonry tile or a list row: an element with `data-id` inside the element
 * that gets `onContextMenu`) opens the menu at the pointer for that video, whichever video is selected. Anywhere else
 * the browser keeps its own menu.
 */
export function useTileMenu() {
  const [at, setAt] = useState<MenuAt | null>(null);
  const onContextMenu = useCallback((e: ReactMouseEvent<HTMLElement>) => {
    const hit = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-id]') : null;
    if (!hit || !e.currentTarget.contains(hit)) return;
    const id = Number(hit.dataset.id);
    if (!Number.isInteger(id)) return;
    e.preventDefault();
    setAt({ id, x: e.clientX, y: e.clientY });
  }, []);
  const close = useCallback(() => setAt(null), []);
  return { at, onContextMenu, close };
}

/** The menu: Download (finished videos only; greyed with the reason otherwise) and Reuse, as on the preview. */
export function TileMenu({ at, onClose }: { at: MenuAt; onClose(): void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: at.x, top: at.y });
  // Where the focus was before the menu took it (read at the first render, before any effect moves it).
  const [before] = useState(() => document.activeElement);
  // Read live: a video that finishes while the menu is open can be downloaded at once.
  const status = useHistory((s) => {
    const i = s.index ? positionOf(s.index, at.id) : -1;
    return s.index && i >= 0 ? s.index.status[i] : null;
  });
  const finished = status !== null && statusKind(status) === 'done';

  // Inside the window, with the focus on the first item that can be chosen.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos({
      left: Math.max(EDGE, Math.min(at.x, window.innerWidth - r.width - EDGE)),
      top: Math.max(EDGE, Math.min(at.y, window.innerHeight - r.height - EDGE)),
    });
    el.querySelector<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')?.focus();
  }, [at]);

  // Escape closes the menu and nothing else (the reference preview behind it stays); so do a press elsewhere, a
  // scroll, a resize and leaving the window.
  useEffect(() => {
    const inside = (t: EventTarget | null) => t instanceof Node && ref.current !== null && ref.current.contains(t);
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
    };
    const onPress = (e: Event) => {
      if (!inside(e.target)) onClose();
    };
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointerdown', onPress, true);
    window.addEventListener('scroll', onPress, true);
    window.addEventListener('resize', onClose);
    window.addEventListener('blur', onClose);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointerdown', onPress, true);
      window.removeEventListener('scroll', onPress, true);
      window.removeEventListener('resize', onClose);
      window.removeEventListener('blur', onClose);
    };
  }, [onClose]);

  // When the menu goes, the focus goes back where it was (unless the editor put it somewhere else meanwhile).
  useEffect(
    () => () => {
      const now = document.activeElement;
      if ((now === null || now === document.body) && before instanceof HTMLElement && before.isConnected) before.focus();
    },
    [before],
  );

  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!NAV_KEYS.includes(e.key)) return;
    e.preventDefault();
    const items = [...(ref.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    if (items.length === 0) return;
    const from = items.indexOf(document.activeElement as HTMLButtonElement);
    const step = e.key === 'ArrowUp' ? -1 : 1;
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (from + step + items.length) % items.length;
    items[next].focus();
  };

  return createPortal(
    <div
      ref={ref}
      className="pop tile-menu"
      role="menu"
      aria-label="Video"
      style={{ left: pos.left, top: pos.top }}
      onKeyDown={onKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        role="menuitem"
        className="opt"
        disabled={!finished}
        aria-describedby={finished ? undefined : WHY_ID}
        onClick={() => {
          onClose();
          void downloadVideo(at.id);
        }}
      >
        <Icon name="download" />
        <span>Download</span>
      </button>
      {!finished && (
        <p className="hint" id={WHY_ID}>
          {NOT_FINISHED}
        </p>
      )}
      <button
        type="button"
        role="menuitem"
        className="opt"
        onClick={() => {
          onClose();
          void reuseVideo(at.id);
        }}
      >
        <Icon name="reuse" />
        <span>Reuse</span>
      </button>
    </div>,
    document.body,
  );
}
