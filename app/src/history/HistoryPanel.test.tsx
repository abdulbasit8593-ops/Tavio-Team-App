import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo } from '../lib/ipc';
import { encodeTiles } from '../test/fakeIndex';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };

const ipc = vi.hoisted(() => ({
  tileIndex: vi.fn(),
  tilesFor: vi.fn(),
  rows: vi.fn(),
  runningCount: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { NO_FILTER, useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { useView } from '../state/view';
import { HistoryPanel } from './HistoryPanel';

const records = (n: number) => Array.from({ length: n }, (_, i) => ({ id: n - i, createdAt: 1000 + n - i, status: 2 }));
const blob = (n: number) => encodeTiles(records(n));

async function show(n: number) {
  ipc.tileIndex.mockResolvedValue(blob(n));
  await act(async () => { await useHistory.getState().open(7); });
}

const lastFilter = () => ipc.tileIndex.mock.calls[ipc.tileIndex.mock.calls.length - 1][1];
const initial = useHistory.getState();

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.tilesFor.mockResolvedValue(encodeTiles([]));
  ipc.rows.mockResolvedValue([]);
  useUi.setState({ toast: null });
  useView.setState({ layout: 'masonry', cols: null, split: true, previewW: null });
  localStorage.clear();
  useHistory.setState({ ...initial, projectId: null, index: null, filter: NO_FILTER, loadError: null });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test('the count, the filter badge and the chips', async () => {
  await show(64);
  render(<HistoryPanel info={info} />);
  expect(screen.getByText('64 videos')).toBeTruthy();
  expect(document.querySelector('#filterBtn .n')).toBeNull();
  expect(document.querySelector('.f-chips')).toBeNull();

  await act(async () => { await useHistory.getState().setFilter({ hideFailed: true, date: 'd7' }); });
  expect(document.querySelector('#filterBtn .n')?.textContent).toBe('2');
  expect(screen.getByRole('button', { name: 'Remove filter: Last 7 days' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Remove filter: Failed hidden' })).toBeTruthy();
  expect(screen.getByText('Clear filters')).toBeTruthy();

  await userEvent.click(screen.getByRole('button', { name: 'Remove filter: Failed hidden' }));
  expect(useHistory.getState().filter.hideFailed).toBe(false);
  expect(useHistory.getState().filter.date).toBe('d7');
  expect(document.querySelector('#filterBtn .n')?.textContent).toBe('1');

  await userEvent.click(screen.getByText('Clear filters'));
  expect(useHistory.getState().filter).toEqual(NO_FILTER);
  await waitFor(() => expect(document.querySelector('.f-chips')).toBeNull());
});

test('a search chip names the words, and a blank search shows no chip', async () => {
  await show(3);
  render(<HistoryPanel info={info} />);
  await act(async () => { await useHistory.getState().setFilter({ q: 'dog', downloaded: true }); });
  expect(screen.getByText('Search: dog')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Remove filter: Downloaded' })).toBeTruthy();
  await act(async () => { await useHistory.getState().setFilter({ q: '  ', downloaded: false }); });
  expect(document.querySelector('.f-chips')).toBeNull();
});

test('the filter menu picks a date and flips the switches', async () => {
  await show(3);
  render(<HistoryPanel info={info} />);
  await userEvent.click(document.getElementById('filterBtn')!);
  expect(screen.getByText('All time').closest('.opt')?.className).toContain('on');
  await userEvent.click(screen.getByText('Last 30 days'));
  expect(useHistory.getState().filter.date).toBe('d30');
  await waitFor(() => expect(screen.getByText('Last 30 days', { selector: '.opt span' }).closest('.opt')?.className).toContain('on'));
  await userEvent.click(screen.getByRole('switch', { name: 'Hide failed' }));
  expect(useHistory.getState().filter.hideFailed).toBe(true);
  await userEvent.click(screen.getByRole('switch', { name: 'Downloaded' }));
  expect(useHistory.getState().filter.downloaded).toBe(true);
  expect(lastFilter()).toMatchObject({ hide_failed: true, downloaded_only: true });
});

test('searching waits for a pause in typing', async () => {
  await show(3);
  render(<HistoryPanel info={info} />);
  await userEvent.click(document.getElementById('filterBtn')!);
  const box = screen.getByRole('searchbox', { name: 'Search prompts' });
  const calls = ipc.tileIndex.mock.calls.length;
  vi.useFakeTimers();
  fireEvent.change(box, { target: { value: 'd' } });
  fireEvent.change(box, { target: { value: 'do' } });
  fireEvent.change(box, { target: { value: 'dog' } });
  await act(async () => { vi.advanceTimersByTime(149); });
  expect(ipc.tileIndex).toHaveBeenCalledTimes(calls);
  await act(async () => { vi.advanceTimersByTime(1); });
  expect(ipc.tileIndex).toHaveBeenCalledTimes(calls + 1);
  expect(lastFilter()).toMatchObject({ query: 'dog' });
  expect(useHistory.getState().filter.q).toBe('dog');
});

test('view choices are kept', async () => {
  await show(3);
  render(<HistoryPanel info={info} />);
  await userEvent.click(document.getElementById('viewBtn')!);
  expect(screen.getByRole('switch', { name: 'Split by date' })).toBeTruthy();
  await userEvent.click(screen.getByText('List'));
  expect(useView.getState().layout).toBe('list');
  expect(JSON.parse(localStorage.getItem('takes.view')!).layout).toBe('list');
  expect(screen.queryByRole('switch', { name: 'Split by date' })).toBeNull();
  await userEvent.click(screen.getByText('Masonry'));
  expect(useView.getState().layout).toBe('masonry');
  expect(screen.getByRole('switch', { name: 'Split by date' }).getAttribute('aria-checked')).toBe('true');
  await userEvent.click(screen.getByRole('switch', { name: 'Split by date' }));
  expect(useView.getState().split).toBe(false);

  // No width in jsdom: the columns follow it (2), so the slider reads 9 - 2 = 7 (right is larger cards).
  const slider = screen.getByRole('slider', { name: 'Card size' });
  slider.focus();
  expect(slider.getAttribute('aria-valuenow')).toBe('7');
  expect(useView.getState().cols).toBeNull();
  await userEvent.keyboard('{ArrowLeft}');
  expect(slider.getAttribute('aria-valuenow')).toBe('6');
  expect(useView.getState().cols).toBe(3);
  expect(JSON.parse(localStorage.getItem('takes.view')!).cols).toBe(3);
  await userEvent.keyboard('{ArrowLeft}{ArrowLeft}{ArrowLeft}{ArrowLeft}');
  expect(useView.getState().cols).toBe(7);
  await userEvent.keyboard('{ArrowRight}');
  expect(useView.getState().cols).toBe(6);
});

test('empty states', async () => {
  await show(0);
  const { rerender } = render(<HistoryPanel info={info} />);
  expect(screen.getByText('No videos in this project yet.')).toBeTruthy();
  expect(screen.getByText('Write a prompt on the left and press Generate. Your videos appear here.')).toBeTruthy();
  expect(screen.getByText('0 videos')).toBeTruthy();

  await act(async () => { await useHistory.getState().setFilter({ hideFailed: true }); });
  rerender(<HistoryPanel info={info} />);
  expect(screen.getByText('No videos match these filters.')).toBeTruthy();
  await userEvent.click(document.querySelector('.empty .link')!);
  expect(useHistory.getState().filter).toEqual(NO_FILTER);
  await waitFor(() => expect(screen.getByText('No videos in this project yet.')).toBeTruthy());
});

test('a failed load shows the error and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.tileIndex.mockRejectedValueOnce('no such project');
  await act(async () => { await useHistory.getState().open(7); });
  render(<HistoryPanel info={info} />);
  expect(screen.getByText('Could not load the videos of this project.')).toBeTruthy();
  ipc.tileIndex.mockResolvedValue(blob(2));
  await userEvent.click(screen.getByText('Try again'));
  await waitFor(() => expect(screen.getByText('2 videos')).toBeTruthy());
  err.mockRestore();
});

test('a filter that cannot be applied says so instead of failing silently', async () => {
  await show(3);
  useHistory.setState({ setFilter: () => Promise.reject(new Error('boom')) });
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  render(<HistoryPanel info={info} />);
  await userEvent.click(document.getElementById('filterBtn')!);
  await userEvent.click(screen.getByRole('switch', { name: 'Hide failed' }));
  await waitFor(() => expect(useUi.getState().toast).toBe('Could not apply the filter.'));
  err.mockRestore();
});

test('without Split by date a chip names the day in view; with it, headers do', async () => {
  const w = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(600);
  const h = vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(500);
  await show(3);
  useView.setState({ split: false });
  const { container } = render(<HistoryPanel info={info} />);
  await waitFor(() => expect(container.querySelector('.daychip')?.textContent).toMatch(/Jan/));
  useView.setState({ split: true });
  await waitFor(() => expect(container.querySelector('.daychip')).toBeNull());
  w.mockRestore();
  h.mockRestore();
});
