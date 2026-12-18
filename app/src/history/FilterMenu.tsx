import { useRef, useState } from 'react';
import { Opt, Tog } from '../ui/Pop';
import { Icon } from '../ui/Icon';
import { useHistory } from '../state/history';
import type { FilterState } from '../state/history';
import { useUi } from '../state/ui';

export const DATES: readonly (readonly [FilterState['date'], string])[] = [
  ['any', 'All time'],
  ['today', 'Today'],
  ['d7', 'Last 7 days'],
  ['d30', 'Last 30 days'],
];

/** The search is applied this long after the last key (ms). */
const SEARCH_PAUSE = 150;

const FAILED = 'Could not apply the filter.';

function failed(e: unknown): void {
  console.error('filter failed', e);
  useUi.getState().say(FAILED);
}

/** Changes the filter; a failure is said in the toast, never thrown. */
export function applyFilter(patch: Partial<FilterState>): void {
  void Promise.resolve()
    .then(() => useHistory.getState().setFilter(patch))
    .catch(failed);
}

/** Clears every filter; a failure is said in the toast, never thrown. */
export function clearFilters(): void {
  void Promise.resolve()
    .then(() => useHistory.getState().clearFilter())
    .catch(failed);
}

/** The Filter menu: search prompts, Date, Hide failed and Downloaded. */
export function FilterMenu() {
  const filter = useHistory((s) => s.filter);
  const [text, setText] = useState(filter.q);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const type = (value: string) => {
    setText(value);
    clearTimeout(timer.current);
    // Not cancelled on close: a search typed just before the menu closes still applies.
    timer.current = setTimeout(() => applyFilter({ q: value }), SEARCH_PAUSE);
  };

  return (
    <>
      <label className="search wide">
        <Icon name="search" />
        <input id="fq" type="search" placeholder="Search prompts" aria-label="Search prompts" value={text} onChange={(e) => type(e.target.value)} />
      </label>
      <h5>Date</h5>
      {DATES.map(([key, label]) => (
        <Opt key={key} on={filter.date === key} onSelect={() => applyFilter({ date: key })}>{label}</Opt>
      ))}
      <div className="pop-sep" />
      <Tog on={filter.hideFailed} label="Hide failed" onChange={(on) => applyFilter({ hideFailed: on })} />
      <Tog on={filter.downloaded} label="Downloaded" onChange={(on) => applyFilter({ downloaded: on })} />
    </>
  );
}
