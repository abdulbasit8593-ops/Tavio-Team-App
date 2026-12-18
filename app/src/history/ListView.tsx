import { forwardRef, memo, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties, ReactElement } from 'react';
import { clock } from '../lib/format';
import type { AppInfo, Row } from '../lib/ipc';
import { mediaUrl, refThumbUrl } from '../lib/mediaUrl';
import { failText, metaTags, refName } from '../lib/record';
import { cachedRow, loadRows } from '../lib/rowCache';
import { thumbUrl } from '../lib/thumbs';
import { FLAG, STATUS, positionOf, statusKind } from '../lib/tileIndex';
import type { TileIndex } from '../lib/tileIndex';
import { useUi } from '../state/ui';
import { Icon } from '../ui/Icon';
import { dayLabel } from '../wall/useWall';
import { DAY_HEIGHT, OVERSCAN, ROW_PAD, keepListAnchor, layoutList, sectionOf, visibleRows } from './listLayout';

export interface ListHandle {
  scrollEl(): HTMLElement;
  /** Scrolls just far enough to show the row of this video. */
  reveal(id: number): void;
}

export interface ListViewProps {
  info: AppInfo;
  index: TileIndex;
  /** Bumped when the index was patched in place: only forces a re-render. */
  rev: number;
  /** The identity of the list; a new index with the same key keeps the scroll anchor, a new key starts at the top. */
  listKey: string;
  cols: number;
  selectedId: number | null;
  onSelect(id: number): void;
}

const MAX_REFS = 5;
const ROWS_FAILED = 'Could not load the details of some videos.';

/** The prompt with its @ mentions marked. */
function marked(prompt: string) {
  return prompt.split(/(@[A-Za-z][A-Za-z0-9]*)/).map((part, k) => (k % 2 === 1 ? <mark key={k}>{part}</mark> : part));
}

/** A reference thumbnail; a missing picture leaves a plain tile. */
function Mini({ src, title }: { src: string | null; title: string }) {
  const [bad, setBad] = useState(false);
  return src && !bad ? (
    <img className="mini" src={src} alt="" title={title} draggable={false} onError={() => setBad(true)} />
  ) : (
    <span className="mini" title={title} style={{ background: 'var(--fill-hi)' }} />
  );
}

interface RowViewProps {
  id: number;
  i: number;
  y: number;
  rowH: number;
  status: number;
  progress: number;
  createdAt: number;
  thumb: string;
  poster: string | null;
  flags: number;
  selected: boolean;
  row: Row | undefined;
  info: AppInfo;
  onClick(): void;
}

function RowView(p: RowViewProps) {
  const [failedKey, setFailedKey] = useState<string | null>(null);
  const tryKey = `${p.poster}|${p.status}|${p.flags}`;
  const kind = statusKind(p.status);
  const done = kind === 'done';
  const row = p.row;
  const style = {
    position: 'absolute',
    left: 0,
    right: 0,
    top: 0,
    boxSizing: 'border-box',
    contain: 'layout paint style',
    transform: `translateY(${p.y}px)`,
    height: p.rowH,
    '--rh': `${p.rowH - ROW_PAD}px`,
  } as CSSProperties;
  return (
    <div
      className={p.selected ? 'row sel' : 'row'}
      role="button"
      tabIndex={0}
      data-id={p.id}
      data-i={p.i}
      onClick={p.onClick}
      onKeyDown={(e) => { if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey) p.onClick(); }} // Ctrl+Enter is Generate
      style={style}
    >
      <span className="r-thumb" style={done && p.thumb ? { backgroundImage: `url("${p.thumb}")`, backgroundSize: '100% 100%' } : undefined}>
        {done && p.poster && failedKey !== tryKey && (
          <img src={p.poster} alt="" decoding="async" draggable={false} onError={() => setFailedKey(tryKey)} />
        )}
        {kind === 'running' || kind === 'queued' ? (
          <span className="ring sm" style={{ '--p': kind === 'running' ? p.progress : 0 } as CSSProperties} />
        ) : kind === 'failed' ? (
          <Icon name="alert" />
        ) : null}
      </span>
      <span className="r-main">
        {row && (
          <>
            <span className="r-prompt">{marked(row.prompt)}</span>
            <span className="r-meta">
              {metaTags(row, false).map((t) => <span key={t} className="tag">{t}</span>)}
              {kind === 'failed' && <span className="tag bad" title={failText(row).long}>{failText(row).short}</span>}
              {row.refs.slice(0, MAX_REFS).map((u, k) => {
                if (u.role === 'audio' || u.file.kind === 'audio') {
                  return <span key={k} className="mini aud" title={refName(u)}><Icon name="music" /></span>;
                }
                return <Mini key={k} src={refThumbUrl(p.info, u.file)} title={refName(u)} />;
              })}
            </span>
          </>
        )}
      </span>
      <span className="r-time">{kind === 'running' ? <b className="pct">{p.progress}%</b> : clock(p.createdAt)}</span>
    </div>
  );
}

// onClick is left out of the comparison on purpose (the list passes closures over the fixed index).
const RowItem = memo(
  RowView,
  (a, b) =>
    a.id === b.id && a.i === b.i && a.y === b.y && a.rowH === b.rowH && a.status === b.status && a.progress === b.progress &&
    a.createdAt === b.createdAt && a.thumb === b.thumb && a.poster === b.poster && a.flags === b.flags && a.selected === b.selected &&
    a.row === b.row && a.info === b.info,
);

const SAME: [number, number] = [0, 0];

export const ListView = forwardRef<ListHandle, ListViewProps>(function ListView(props, ref) {
  const { info, index, cols, selectedId, listKey } = props;
  const scrollRef = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(0);
  const [win, setWin] = useState<[number, number]>(SAME);
  const [, setTick] = useState(0);
  const winRef = useRef<[number, number]>(SAME);
  const heightRef = useRef(0);
  const frame = useRef(0);
  const onSelect = useRef(props.onSelect);
  onSelect.current = props.onSelect;
  const warned = useRef(false);
  const alive = useRef(true);
  // Rows seen while a changed row is being read again: they stay on screen instead of flickering.
  const shown = useRef(new Map<number, Row>());

  const tz = -new Date().getTimezoneOffset();
  const layout = useMemo(() => layoutList(index, cols, tz), [index, cols, tz]);
  const modelRef = useRef({ index, layout });
  const listKeyRef = useRef(listKey);

  const refresh = useCallback(() => {
    const el = scrollRef.current;
    const m = modelRef.current;
    const h = heightRef.current;
    const next: [number, number] = h > 0 && el ? visibleRows(m.layout, el.scrollTop - OVERSCAN, el.scrollTop + h + OVERSCAN) : SAME;
    const cur = winRef.current;
    if (cur[0] !== next[0] || cur[1] !== next[1]) {
      winRef.current = next;
      setWin(next);
    }
  }, []);

  useLayoutEffect(() => {
    const el = scrollRef.current!;
    const measure = () => {
      if (el.clientHeight !== heightRef.current) {
        heightRef.current = el.clientHeight;
        setHeight(el.clientHeight);
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // New layout: keep the row at the top where it was (or start over for another list), then re-window.
  useLayoutEffect(() => {
    const el = scrollRef.current!;
    const before = modelRef.current;
    const sameList = listKeyRef.current === listKey;
    listKeyRef.current = listKey;
    modelRef.current = { index, layout };
    if (before.layout !== layout || !sameList) {
      el.scrollTop = sameList ? keepListAnchor(before.index, before.layout, index, layout, el.scrollTop) : 0;
    }
    refresh();
  }, [index, layout, listKey, height, refresh]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      if (frame.current) cancelAnimationFrame(frame.current);
    };
  }, []);

  const onScroll = useCallback(() => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      refresh();
    });
  }, [refresh]);

  const [a, b] = height > 0 ? [Math.min(win[0], index.count), Math.min(win[1], index.count)] : SAME;

  // One rows() call for the window's rows that are not known yet; a patched index (rev) asks again for the dropped ones.
  useEffect(() => {
    const ids: number[] = [];
    for (let i = a; i < b; i++) if (cachedRow(index.id[i]) === undefined) ids.push(index.id[i]);
    if (ids.length === 0) return;
    loadRows(ids).then(
      () => {
        warned.current = false;
        if (alive.current) setTick((t) => t + 1);
      },
      (e) => {
        console.error('rows failed', e);
        if (!warned.current) {
          warned.current = true;
          useUi.getState().say(ROWS_FAILED);
        }
      },
    );
  }, [a, b, index, props.rev]);

  useImperativeHandle(ref, () => ({
    scrollEl: () => scrollRef.current!,
    reveal(id) {
      const el = scrollRef.current;
      const m = modelRef.current;
      const pos = positionOf(m.index, id);
      if (!el || pos < 0) return;
      const s = sectionOf(m.layout, pos);
      const top = m.layout.sectionStart[s] === pos ? m.layout.sectionY[s] : m.layout.y[pos];
      if (top < el.scrollTop) el.scrollTop = Math.max(0, top);
      else if (m.layout.y[pos] + m.layout.rowH > el.scrollTop + el.clientHeight) el.scrollTop = m.layout.y[pos] + m.layout.rowH - el.clientHeight;
    },
  }), []);

  const headings: { s: number; label: string }[] = [];
  if (b > a) {
    const now = Date.now();
    for (let s = sectionOf(layout, a); s <= sectionOf(layout, b - 1); s++) {
      headings.push({ s, label: dayLabel(index.createdAt[layout.sectionStart[s]], now, tz) });
    }
  }

  if (shown.current.size > 100) shown.current.clear();
  const items: ReactElement[] = [];
  for (let i = a; i < b; i++) {
    const id = index.id[i];
    let row = cachedRow(id);
    if (row) shown.current.set(id, row);
    else row = shown.current.get(id);
    items.push(
      <RowItem
        key={id}
        id={id}
        i={i}
        y={layout.y[i]}
        rowH={layout.rowH}
        status={index.status[i]}
        progress={index.progress[i]}
        createdAt={index.createdAt[i]}
        thumb={index.status[i] === STATUS.done ? thumbUrl(index.thumb(i)) : ''}
        poster={index.flags[i] & FLAG.poster ? mediaUrl(info, 'poster', index.posterHex(i)) : null}
        flags={index.flags[i]}
        selected={id === selectedId}
        row={row}
        info={info}
        onClick={() => onSelect.current(id)}
      />,
    );
  }

  return (
    <div
      ref={scrollRef}
      className="list"
      onScroll={onScroll}
      style={{ position: 'relative', height: '100%', overflowY: 'auto', overflowX: 'hidden' }}
    >
      <div style={{ height: layout.height, width: 1, pointerEvents: 'none' }} />
      {headings.map(({ s, label }) => (
        <h3
          key={`d${s}`}
          className="day"
          style={{ position: 'absolute', left: 0, right: 0, top: 0, height: DAY_HEIGHT, margin: 0, padding: '16px 4px 8px', boxSizing: 'border-box', transform: `translateY(${layout.sectionY[s]}px)`, pointerEvents: 'none' }}
        >
          {label}
        </h3>
      ))}
      {items}
    </div>
  );
});
