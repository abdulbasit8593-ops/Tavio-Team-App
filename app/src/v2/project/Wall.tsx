// The gallery wall: the masonry layout of the tile index, drawing only the tiles in view, with the hover pool that
// plays a finished video under the pointer. The logic is the first wall's, kept as it was measured (lib/masonry,
// wall/useWall, player/hoverPool); only the look changed (project.css).
import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { rows } from '../../lib/ipc';
import type { AppInfo } from '../../lib/ipc';
import { anchorAt } from '../../lib/masonry';
import { cachedRow, loadRows } from '../../lib/rowCache';
import { thumbUrl } from '../../lib/thumbs';
import { FLAG, STATUS, isPictureSize, positionOf } from '../../lib/tileIndex';
import type { TileIndex } from '../../lib/tileIndex';
import { HoverPool } from '../../player/hoverPool';
import { HEADER_HEIGHT, buildWall, dayLabel, keepAnchor, sameWindow, sectionAt, windowFor } from '../../wall/useWall';
import type { WallModel } from '../../wall/useWall';
import { mediaSrc, ownSrc, tileWhere } from './media';
import { Tile } from './Tile';

export interface WallHandle {
  scrollEl(): HTMLElement;
  model(): WallModel;
  positionOf(id: number): number;
}

export interface WallProps {
  info: AppInfo;
  index: TileIndex;
  /** Bumped when the index was patched in place: only forces a re-render. */
  rev: number;
  /** The identity of the list; a new index with the same key keeps the scroll anchor, a new key starts at the top. */
  listKey: string;
  cols: number;
  split: boolean;
  selectedId: number | null;
  onSelect(id: number): void;
  /**
   * For a wall whose items are not the app's own rows (the Library): the stored name of an item's hover clip. Left
   * out, the wall reads it from the item's row.
   */
  previewOf?(id: number): string | null;
  /**
   * For a wall whose items are not the app's own rows (the Library): where the full file of an item is that is not on
   * this laptop, in words for the tile's small mark ("In Olivia Owner's Google Drive"). Left out, the wall reads it
   * from the item's row.
   */
  whereOf?(id: number): string | null;
  /** Called when the scroll comes near the end of the wall (the Library reads its next page then). */
  onNearEnd?(): void;
  /** A word written on every tile, which is then dimmed: "Removed" while the gallery lists the removed items. */
  mark?: string;
}

const NONE: number[] = [];
/** How close to the end of the wall "near the end" is (px). */
const NEAR_END = 1600;

export const Wall = forwardRef<WallHandle, WallProps>(function Wall(props, ref) {
  const { info, index, cols, split, selectedId, listKey } = props;
  const scrollRef = useRef<HTMLDivElement>(null);
  const layerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [win, setWin] = useState<number[]>(NONE);
  const winRef = useRef<number[]>(NONE);
  const frame = useRef(0);
  const onSelect = useRef(props.onSelect);
  onSelect.current = props.onSelect;
  const poolRef = useRef<HoverPool | null>(null);
  const hovered = useRef<number | null>(null);
  const splitRef = useRef(split);
  splitRef.current = split;
  // On a wall that is not split by day, a chip names the day of the first visible item.
  const [day, setDay] = useState<string | null>(null);
  const dayRef = useRef<string | null>(null);
  const infoRef = useRef(info);
  infoRef.current = info;
  const previewOf = useRef(props.previewOf);
  previewOf.current = props.previewOf;
  const onNearEnd = useRef(props.onNearEnd);
  onNearEnd.current = props.onNearEnd;

  const tz = -new Date().getTimezoneOffset();
  // Until the width is known, lay out at a placeholder width; no tile is rendered from it.
  const model = useMemo(
    () => buildWall(index, size.width > 0 ? size.width : cols * 8, cols, split, tz),
    [index, size.width, cols, split, tz],
  );
  const modelRef = useRef(model);
  const sizeRef = useRef(size);
  const listKeyRef = useRef(listKey);

  const refresh = useCallback(() => {
    const el = scrollRef.current;
    const next = sizeRef.current.width > 0 && el ? windowFor(modelRef.current, el.scrollTop, el.clientHeight) : NONE;
    if (!sameWindow(winRef.current, next)) {
      winRef.current = next;
      setWin(next);
    }
    // The day chip of a continuous wall names the day of the first visible item.
    const m = modelRef.current;
    if (!splitRef.current && el && sizeRef.current.width > 0 && m.index.count > 0) {
      const first = anchorAt(m.layout, el.scrollTop).index;
      const label = dayLabel(m.index.createdAt[first], Date.now(), -new Date().getTimezoneOffset());
      if (label !== dayRef.current) {
        dayRef.current = label;
        setDay(label);
      }
    }
    if (el && onNearEnd.current && sizeRef.current.width > 0 && el.scrollTop + el.clientHeight >= m.layout.height - NEAR_END) onNearEnd.current();
  }, []);

  useLayoutEffect(() => {
    const el = scrollRef.current!;
    const measure = () => {
      const next = { width: el.clientWidth, height: el.clientHeight };
      if (next.width !== sizeRef.current.width || next.height !== sizeRef.current.height) {
        sizeRef.current = next;
        setSize(next);
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // New layout: keep the item at the top where it was (or start over for another list), then re-window.
  useLayoutEffect(() => {
    const el = scrollRef.current!;
    const before = modelRef.current;
    const sameList = listKeyRef.current === listKey;
    listKeyRef.current = listKey;
    modelRef.current = model;
    sizeRef.current = size;
    if ((before !== model || !sameList) && size.width > 0) {
      el.scrollTop = sameList ? keepAnchor(before, model, el.scrollTop) : 0;
    }
    // A new layout moves and resizes the tiles (the viewer opening beside the gallery does): the video playing under
    // the pointer would stay where its tile was, so it stops until the pointer comes again.
    if (before !== model && hovered.current !== null) {
      poolRef.current?.leave(hovered.current);
      hovered.current = null;
    }
    refresh();
  }, [model, size, listKey, refresh]);

  // The pool lives as long as the wall; its videos go in the layer, never inside a tile.
  useLayoutEffect(() => {
    const pool = new HoverPool(layerRef.current!);
    poolRef.current = pool;
    return () => {
      pool.dispose();
      poolRef.current = null;
    };
  }, []);

  const enterTile = useCallback((id: number) => {
    const pool = poolRef.current;
    const m = modelRef.current;
    const ix = m.index;
    const i = positionOf(ix, id);
    if (!pool || i < 0) return;
    if (ix.status[i] !== STATUS.done || !(ix.flags[i] & FLAG.preview)) return;
    // A picture's "preview" is the picture itself: there is nothing to play under the pointer.
    if (isPictureSize(ix.resolution[i])) return;
    hovered.current = id;
    pool.enter({
      key: id,
      rect: { x: m.layout.x[i], y: m.layout.y[i], w: m.colWidth, h: m.layout.h[i] },
      url: async () => {
        const own = previewOf.current;
        if (own) {
          const name = own(id);
          if (!name) return null;
          // a clip this laptop made: its own file, as the app core names it
          return name.startsWith('own/') ? `${infoRef.current.scheme_base}/${name}` : mediaSrc(infoRef.current, 'preview', name);
        }
        // An item made on this laptop plays from its own file; an older one from the hover clip the server made.
        const row = (await rows([id]))[0];
        if (!row) return null;
        return row.preview ? mediaSrc(infoRef.current, 'preview', row.preview) : ownSrc(infoRef.current, row);
      },
    });
  }, []);

  const leaveTile = useCallback((id: number) => {
    if (hovered.current === id) hovered.current = null;
    poolRef.current?.leave(id);
  }, []);

  useEffect(
    () => () => {
      if (frame.current) cancelAnimationFrame(frame.current);
    },
    [],
  );

  const onScroll = useCallback(() => {
    if (hovered.current !== null) {
      poolRef.current?.leave(hovered.current);
      hovered.current = null;
    }
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      refresh();
    });
  }, [refresh]);

  useImperativeHandle(
    ref,
    () => ({
      scrollEl: () => scrollRef.current!,
      model: () => modelRef.current,
      positionOf: (id) => positionOf(modelRef.current.index, id),
    }),
    [],
  );

  const { layout, colWidth } = model;
  const items = size.width > 0 ? win.filter((i) => i < index.count) : NONE;

  // The tiles in view whose full file is on another laptop say whose under the pointer: the name is in the item's
  // row, which is read once for the tiles that come into view (only these: a person's own files need none).
  const whereOf = props.whereOf;
  const [, setNamed] = useState(0);
  const unnamed = whereOf ? NONE : items.filter((i) => (index.flags[i] & FLAG.elsewhere) !== 0 && cachedRow(index.id[i]) === undefined).map((i) => index.id[i]);
  const unnamedKey = unnamed.join(',');
  useEffect(() => {
    if (unnamedKey === '') return;
    let live = true;
    void loadRows(unnamedKey.split(',').map(Number)).then(
      () => (live ? setNamed((n) => n + 1) : undefined),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [unnamedKey]);
  const whereWords = (id: number): string | null => {
    if (whereOf) return whereOf(id);
    const row = cachedRow(id);
    return row ? tileWhere(row) : null;
  };

  const headers: { s: number; label: string }[] = [];
  if (split && layout.sectionY.length > 0) {
    const seen = new Set<number>();
    for (const i of items) {
      const s = sectionAt(layout, layout.y[i]);
      if (!seen.has(s)) {
        seen.add(s);
        headers.push({ s, label: dayLabel(index.createdAt[i], Date.now(), tz) });
      }
    }
  }

  return (
    <div className="pj-wall">
      {!split && day !== null ? <span className="pj-daychip">{day}</span> : null}
      <div ref={scrollRef} className="pj-scroll" onScroll={onScroll}>
        <div className="pj-sizer" style={{ height: layout.height }} />
        {headers.map(({ s, label }) => (
          <div key={`h${s}`} className="pj-day" style={{ height: HEADER_HEIGHT, transform: `translateY(${layout.sectionY[s]}px)` }}>
            {label}
          </div>
        ))}
        {items.map((i) => {
          const id = index.id[i];
          return (
            <Tile
              key={id}
              id={id}
              i={i}
              x={layout.x[i]}
              y={layout.y[i]}
              w={colWidth}
              h={layout.h[i]}
              thumb={thumbUrl(index.thumb(i))}
              poster={index.flags[i] & FLAG.poster ? mediaSrc(info, 'poster', index.posterHex(i)) : null}
              status={index.status[i]}
              flags={index.flags[i]}
              progress={index.progress[i]}
              durationDs={index.durationDs[i]}
              resolution={index.resolution[i]}
              reason={index.reason[i]}
              selected={id === selectedId}
              mark={props.mark}
              where={index.flags[i] & FLAG.elsewhere ? whereWords(id) : undefined}
              onClick={() => onSelect.current(id)}
              onEnter={() => enterTile(id)}
              onLeave={() => leaveTile(id)}
            />
          );
        })}
        <div ref={layerRef} className="pj-layer" style={{ height: layout.height }} />
      </div>
    </div>
  );
});
