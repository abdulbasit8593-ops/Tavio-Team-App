import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import type { Ref } from 'react';
import type { AppInfo } from '../lib/ipc';
import { plural } from '../lib/format';
import { filterCount, useHistory } from '../state/history';
import type { FilterState } from '../state/history';
import { useUi } from '../state/ui';
import { autoCols, useView } from '../state/view';
import { Icon } from '../ui/Icon';
import { Pop } from '../ui/Pop';
import { Wall } from '../wall/Wall';
import type { WallHandle } from '../wall/Wall';
import { DATES, FilterMenu, applyFilter, clearFilters } from './FilterMenu';
import { ListView } from './ListView';
import type { ListHandle } from './ListView';
import { TileMenu, useTileMenu } from './TileMenu';
import { ViewMenu } from './ViewMenu';

/** The narrowest a column may get. */
const MIN_COL = 96;

type ChipKey = 'q' | 'date' | 'hideFailed' | 'downloaded';

function chipsOf(f: FilterState): { key: ChipKey; label: string }[] {
  const chips: { key: ChipKey; label: string }[] = [];
  if (f.q.trim() !== '') chips.push({ key: 'q', label: `Search: ${f.q.trim()}` });
  if (f.date !== 'any') chips.push({ key: 'date', label: DATES.find(([k]) => k === f.date)![1] });
  if (f.hideFailed) chips.push({ key: 'hideFailed', label: 'Failed hidden' });
  if (f.downloaded) chips.push({ key: 'downloaded', label: 'Downloaded' });
  return chips;
}

const REMOVE: Record<ChipKey, Partial<FilterState>> = {
  q: { q: '' },
  date: { date: 'any' },
  hideFailed: { hideFailed: false },
  downloaded: { downloaded: false },
};

/** The History panel: header (count, Filter, View), the active filters as chips, then the wall or an empty state. */
export function HistoryPanel(props: {
  info: AppInfo;
  /** Gives the page the wall's handle (keys, scrolling). */
  wallRef?: Ref<WallHandle>;
  /** Gives the page the list's handle when the layout is List. */
  listRef?: Ref<ListHandle>;
  /** A tile was chosen (default: select it in the history store). */
  onSelect?(id: number): void;
}) {
  const { info, wallRef, listRef, onSelect } = props;
  const index = useHistory((s) => s.index);
  const rev = useHistory((s) => s.rev);
  const listKey = useHistory((s) => s.listKey);
  const selectedId = useHistory((s) => s.selectedId);
  const loadError = useHistory((s) => s.loadError);
  const filter = useHistory((s) => s.filter);
  const layout = useView((s) => s.layout);
  const userCols = useView((s) => s.cols);
  const split = useView((s) => s.split);
  const [filterOpen, setFilterOpen] = useState(false);
  const [viewOpen, setViewOpen] = useState(false);
  const [day, setDay] = useState<string | null>(null);
  const [feedW, setFeedW] = useState(0);
  const feedRef = useRef<HTMLDivElement>(null);
  // Right-click on a video (any layout): Download and Reuse.
  const menu = useTileMenu();

  useLayoutEffect(() => {
    const el = feedRef.current;
    if (!el) return;
    const measure = () => setFeedW(el.getBoundingClientRect().width);
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const select = useCallback((id: number) => {
    if (onSelect) onSelect(id);
    else useHistory.getState().select(id);
  }, [onSelect]);

  const n = filterCount(filter);
  const chips = chipsOf(filter);
  // Until the slider is moved the columns follow the width; the wall never gets columns narrower than MIN_COL, nor fewer than 2.
  const wanted = userCols ?? autoCols(feedW);
  // In List the slider sets the row height, so the width does not limit it.
  const cols = layout === 'list' ? Math.max(2, Math.min(wanted, 7)) : Math.max(2, Math.min(wanted, Math.floor(feedW / MIN_COL)));
  const retry = () => {
    const id = useHistory.getState().projectId;
    if (id === null) return;
    void useHistory.getState().open(id).catch((e) => {
      console.error('open failed', e);
      useUi.getState().say('Could not load the videos of this project.');
    });
  };

  return (
    <section className="history" aria-label="History">
      <header className="h-bar">
        <span className="h-title">History</span>
        <span className="h-count" id="hCount">{index ? plural(index.count) : ''}</span>
        <span className="grow" />
        <Pop
          label="Filter"
          side="bottom-end"
          open={filterOpen}
          onOpenChange={setFilterOpen}
          trigger={
            <button type="button" className={filterOpen ? 'pill open' : 'pill'} id="filterBtn">
              <Icon name="filter" />
              Filter
              {n > 0 && <span className="n">{n}</span>}
            </button>
          }
        >
          <FilterMenu />
        </Pop>
        <Pop
          label="View"
          side="bottom-end"
          open={viewOpen}
          onOpenChange={setViewOpen}
          trigger={
            <button type="button" className={viewOpen ? 'pill open' : 'pill'} id="viewBtn">
              <Icon name="masonry" />
              View
            </button>
          }
        >
          <ViewMenu cols={wanted} />
        </Pop>
      </header>
      {n > 0 && (
        <div className="f-chips" id="fChips">
          {chips.map((c) => (
            <button key={c.key} type="button" className="xchip" aria-label={`Remove filter: ${c.label}`} onClick={() => applyFilter(REMOVE[c.key])}>
              {c.label}
              <Icon name="x" />
            </button>
          ))}
          <button type="button" className="link" onClick={clearFilters}>Clear filters</button>
        </div>
      )}
      <div className="feed">
        <div ref={feedRef} className="wallbox" onContextMenu={menu.onContextMenu}>
          {loadError !== null ? (
            <div className="empty">
              <b>{loadError}</b>
              <button type="button" className="link" onClick={retry}>Try again</button>
            </div>
          ) : index !== null && index.count === 0 ? (
            n > 0 ? (
              <div className="empty">
                <b>No videos match these filters.</b>
                <button type="button" className="link" onClick={clearFilters}>Clear filters</button>
              </div>
            ) : (
              <div className="empty">
                <b>No videos in this project yet.</b>
                <span>Write a prompt on the left and press Generate. Your videos appear here.</span>
              </div>
            )
          ) : index !== null ? (
            <>
              {!split && layout === 'masonry' && day !== null && <div className="daychip">{day}</div>}
              {layout === 'list' ? (
                <ListView
                  ref={listRef}
                  info={info}
                  index={index}
                  rev={rev}
                  listKey={listKey}
                  cols={cols}
                  selectedId={selectedId}
                  onSelect={select}
                />
              ) : (
                <Wall
                  ref={wallRef}
                  info={info}
                  index={index}
                  rev={rev}
                  listKey={listKey}
                  cols={cols}
                  split={split}
                  selectedId={selectedId}
                  onSelect={select}
                  onDayInView={setDay}
                />
              )}
            </>
          ) : null}
        </div>
      </div>
      {menu.at && <TileMenu at={menu.at} onClose={menu.close} />}
    </section>
  );
}
