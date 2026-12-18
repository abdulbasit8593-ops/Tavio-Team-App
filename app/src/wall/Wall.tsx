import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { AppInfo } from '../lib/ipc';
import { anchorAt } from '../lib/masonry';
import { bustKey, mediaUrl } from '../lib/mediaUrl';
import type { Transport } from '../lib/mediaUrl';
import { HoverPool } from '../player/hoverPool';
import { rows } from '../lib/ipc';
import { thumbUrl } from '../lib/thumbs';
import { FLAG, STATUS, positionOf } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';
import { Tile } from './Tile';
import { HEADER_HEIGHT, buildWall, dayLabel, keepAnchor, sameWindow, sectionAt, windowFor } from './useWall';
import type { WallModel } from './useWall';

export interface WallHandle {
  scrollEl(): HTMLElement;
  layer(): HTMLElement;
  model(): WallModel;
  visible(): number[];
  hoverPool(): HoverPool;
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
  transport?: Transport;
  /** Cache-busting media URLs: `true` per video, a number per run and video (see `bustKey`). */
  bust?: boolean | number;
  /** Called with the day of the first visible video when it changes (only when `split` is false). */
  onDayInView?(label: string): void;
  /** Connect pointer hover to the hover pool (default true). */
  pointerHover?: boolean;
}

const NONE: number[] = [];

export const Wall = forwardRef<WallHandle, WallProps>(function Wall(props, ref) {
  const { info, index, cols, split, selectedId, transport, bust, listKey } = props;
  const pointerHover = props.pointerHover ?? true;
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
  const onDay = useRef(props.onDayInView);
  onDay.current = props.onDayInView;
  const splitRef = useRef(split);
  splitRef.current = split;
  const dayRef = useRef<string | null>(null);
  const hoverCtx = useRef({ info, transport, bust, pointerHover });
  hoverCtx.current = { info, transport, bust, pointerHover };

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
    // The day chip of a continuous wall names the day of the first visible video.
    const m = modelRef.current;
    if (onDay.current && !splitRef.current && el && sizeRef.current.width > 0 && m.index.count > 0) {
      const first = anchorAt(m.layout, el.scrollTop).index;
      const label = dayLabel(m.index.createdAt[first], Date.now(), -new Date().getTimezoneOffset());
      if (label !== dayRef.current) {
        dayRef.current = label;
        onDay.current(label);
      }
    }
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

  // New layout: keep the video at the top where it was (or start over for another list), then re-window.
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
    refresh();
  }, [model, size, listKey, refresh]);

  // The pool lives as long as the wall; its videos go in the layer, never inside a tile.
  useLayoutEffect(() => {
    const pool = new HoverPool(layerRef.current!);
    poolRef.current = pool;
    return () => { pool.dispose(); poolRef.current = null; };
  }, []);

  const enterTile = useCallback((id: number) => {
    const pool = poolRef.current;
    const ctx = hoverCtx.current;
    const m = modelRef.current;
    const ix = m.index;
    const i = positionOf(ix, id);
    if (!pool || !ctx.pointerHover || i < 0) return;
    if (ix.status[i] !== STATUS.done || !(ix.flags[i] & FLAG.preview)) return;
    hovered.current = id;
    pool.enter({
      key: id,
      rect: { x: m.layout.x[i], y: m.layout.y[i], w: m.colWidth, h: m.layout.h[i] },
      url: async () => {
        const hex = (await rows([id]))[0]?.preview;
        return hex ? mediaUrl(ctx.info, 'preview', hex, ctx.transport, bustKey(ctx.bust, id)) : null;
      },
    });
  }, []);

  const leaveTile = useCallback((id: number) => {
    if (hovered.current === id) hovered.current = null;
    poolRef.current?.leave(id);
  }, []);

  useEffect(() => () => { if (frame.current) cancelAnimationFrame(frame.current); }, []);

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

  useImperativeHandle(ref, () => ({
    scrollEl: () => scrollRef.current!,
    layer: () => layerRef.current!,
    model: () => modelRef.current,
    visible: () => winRef.current,
    hoverPool: () => poolRef.current!,
    positionOf: (id) => positionOf(modelRef.current.index, id),
  }), []);

  const { layout, colWidth } = model;
  const items = size.width > 0 ? win.filter((i) => i < index.count) : NONE;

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
    <div
      ref={scrollRef}
      onScroll={onScroll}
      style={{ position: 'relative', height: '100%', overflowY: 'auto', overflowX: 'hidden' }}
    >
      <div style={{ height: layout.height, width: 1, pointerEvents: 'none' }} />
      {headers.map(({ s, label }) => (
        <div
          key={`h${s}`}
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            height: HEADER_HEIGHT,
            lineHeight: `${HEADER_HEIGHT}px`,
            transform: `translateY(${layout.sectionY[s]}px)`,
            padding: '0 4px',
            color: 'var(--text-2)',
            fontSize: 13,
            fontWeight: 600,
            pointerEvents: 'none',
          }}
        >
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
            poster={index.flags[i] & FLAG.poster ? mediaUrl(info, 'poster', index.posterHex(i), transport, bustKey(bust, id)) : null}
            status={index.status[i]}
            flags={index.flags[i]}
            progress={index.progress[i]}
            durationDs={index.durationDs[i]}
            resolution={index.resolution[i]}
            reason={index.reason[i]}
            selected={id === selectedId}
            onClick={() => onSelect.current(id)}
            onEnter={() => enterTile(id)}
            onLeave={() => leaveTile(id)}
          />
        );
      })}
      <div ref={layerRef} style={{ position: 'absolute', left: 0, top: 0, width: '100%', height: layout.height, pointerEvents: 'none' }} />
    </div>
  );
});
