// The right-click menu on a video of the history (masonry, split or not, and list): Download and Reuse.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, Row } from '../lib/ipc';
import type { Manifest } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';
import { STATUS } from '../lib/tileIndex';
import { encodeTiles } from '../test/fakeIndex';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;

const ipc = vi.hoisted(() => ({
  tileIndex: vi.fn(),
  tilesFor: vi.fn(),
  rows: vi.fn(),
  runningCount: vi.fn(),
  download: vi.fn(),
  showInFolder: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { clearRows } from '../lib/rowCache';
import { useComposer } from '../state/composer';
import { NO_FILTER, useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { useView } from '../state/view';
import { HistoryPanel } from './HistoryPanel';

// newest first: 4 queued, 3 failed, 2 running, 1 finished; wide videos, so all four fit on screen
const RECORDS = [
  { id: 4, createdAt: 1_794_000_040, status: STATUS.queued, aspect: 2 },
  { id: 3, createdAt: 1_794_000_030, status: STATUS.failed, aspect: 2 },
  { id: 2, createdAt: 1_794_000_020, status: STATUS.running, progress: 40, aspect: 2 },
  { id: 1, createdAt: 1_794_000_010, status: STATUS.done, progress: 100, aspect: 2 },
];
const NOT_FINISHED = 'Only finished videos can be downloaded.';

function row(id: number, over: Partial<Row> = {}): Row {
  return {
    id, project_id: 7, created_at: 1_794_000_000, status: 2, progress: 100, mode: 'refs', prompt: `prompt ${id}`, params_json: '{}',
    width: 1280, height: 640, duration_ms: 5000, resolution: 0, has_audio: false, downloaded: false, error_code: null, error_reason: null,
    poster: null, preview: null, proxy: null, model: 'seedance-2.5', download_path: null, refs: [], ...over,
  };
}

const initial = useHistory.getState();
const spies: { mockRestore(): void }[] = [];

beforeEach(async () => {
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.tileIndex.mockResolvedValue(encodeTiles(RECORDS));
  ipc.tilesFor.mockResolvedValue(encodeTiles([]));
  ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => row(id)));
  ipc.runningCount.mockResolvedValue(0);
  clearRows();
  localStorage.clear();
  useUi.setState({ toast: null, toastAction: null });
  useView.setState({ layout: 'masonry', cols: null, split: true, previewW: null });
  useComposer.setState({ model: { manifest, caps: [] }, draft: { ...emptyDraft(manifest), prompt: 'what I was typing' }, flash: 0 });
  useHistory.setState({ ...initial, projectId: null, index: null, filter: NO_FILTER, loadError: null });
  // jsdom has no layout: give the wall and the list a size so they show their videos
  spies.push(vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(600));
  spies.push(vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(800));
  await act(async () => { await useHistory.getState().open(7); });
  // another video is selected: the menu acts on the one under the pointer
  useHistory.getState().select(3);
});
afterEach(() => {
  cleanup();
  while (spies.length) spies.pop()!.mockRestore();
  vi.restoreAllMocks();
});

async function video(id: number): Promise<HTMLElement> {
  return waitFor(() => {
    const el = document.querySelector<HTMLElement>(`.wallbox [data-id="${id}"]`);
    if (!el) throw new Error(`no video ${id} on screen`);
    return el;
  });
}

async function openMenu(id: number): Promise<HTMLElement> {
  const el = await video(id);
  // a right-click on something inside the tile, as on the poster or the progress ring
  const target = el.firstElementChild instanceof HTMLElement ? el.firstElementChild : el;
  expect(fireEvent.contextMenu(target, { clientX: 120, clientY: 140 })).toBe(false); // the browser's own menu is not shown
  return screen.getByRole('menu');
}

const item = (menu: HTMLElement, name: string) => within(menu).getByRole('menuitem', { name }) as HTMLButtonElement;

test('a finished video offers Download for itself, not for the selected video, and the toast offers Show in folder', async () => {
  ipc.download.mockResolvedValue('C:\\Temp\\Downloads\\Tavio Generator\\Spring ads\\2026-11-12_1432_g1a.mp4');
  ipc.showInFolder.mockResolvedValue(undefined);
  render(<HistoryPanel info={info} />);
  const menu = await openMenu(1);
  expect(within(menu).getAllByRole('menuitem').map((b) => b.textContent)).toEqual(['Download', 'Reuse']);
  const dl = item(menu, 'Download');
  expect(dl.disabled).toBe(false);
  expect(within(menu).queryByText(NOT_FINISHED)).toBeNull();
  await act(async () => { fireEvent.click(dl); });
  expect(screen.queryByRole('menu')).toBeNull();
  expect(ipc.download).toHaveBeenCalledTimes(1);
  expect(ipc.download).toHaveBeenCalledWith(1);
  await waitFor(() => expect(useUi.getState().toast).toBe('Saved to C:\\Temp\\Downloads\\Tavio Generator\\Spring ads'));
  expect(useHistory.getState().selectedId).toBe(3);
  await act(async () => { useUi.getState().toastAction!.run(); });
  expect(ipc.showInFolder).toHaveBeenCalledWith(1);
});

test('a video that is not finished has Download greyed with the reason; nothing is downloaded', async () => {
  render(<HistoryPanel info={info} />);
  for (const id of [2, 3, 4]) {
    const menu = await openMenu(id);
    const dl = item(menu, 'Download');
    expect(dl.disabled).toBe(true);
    expect(within(menu).getByText(NOT_FINISHED)).toBeTruthy();
    expect(dl.getAttribute('aria-describedby')).toBe(within(menu).getByText(NOT_FINISHED).id);
    fireEvent.click(dl);
    expect(screen.getByRole('menu')).toBeTruthy();
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
  }
  expect(ipc.download).not.toHaveBeenCalled();
});

test('Reuse runs the Reuse action for the video under the pointer, finished or not', async () => {
  ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => row(id, { prompt: id === 2 ? 'A cat runs' : `prompt ${id}` })));
  render(<HistoryPanel info={info} />);
  const menu = await openMenu(2);
  await act(async () => { fireEvent.click(item(menu, 'Reuse')); });
  expect(screen.queryByRole('menu')).toBeNull();
  await waitFor(() => expect(useComposer.getState().draft.prompt).toBe('A cat runs'));
  expect(useUi.getState().toast).toBe('Prompt and settings are back in the composer.');
  expect(useHistory.getState().selectedId).toBe(3);
});

test('Escape, a press elsewhere, a scroll and choosing nothing all close it; a press inside does not', async () => {
  render(<HistoryPanel info={info} />);
  let menu = await openMenu(1);
  // the first item has the focus, and the arrow keys move between items
  expect(document.activeElement).toBe(item(menu, 'Download'));
  fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
  expect(document.activeElement).toBe(item(menu, 'Reuse'));
  fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
  expect(document.activeElement).toBe(item(menu, 'Download'));
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  expect(screen.queryByRole('menu')).toBeNull();

  menu = await openMenu(1);
  fireEvent.pointerDown(menu);
  expect(screen.getByRole('menu')).toBeTruthy();
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole('menu')).toBeNull();

  await openMenu(1);
  fireEvent.scroll(document.querySelector('.wallbox > div')!);
  expect(screen.queryByRole('menu')).toBeNull();

  // a right-click on another video moves the menu to it
  await openMenu(1);
  menu = await openMenu(2);
  expect(screen.getAllByRole('menu')).toHaveLength(1);
  expect(item(menu, 'Download').disabled).toBe(true);
  expect(ipc.download).not.toHaveBeenCalled();
});

test('Escape closes only the menu: the reference preview behind it stays', async () => {
  render(<HistoryPanel info={info} />);
  const onKey = vi.fn();
  window.addEventListener('keydown', onKey);
  await openMenu(1);
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  expect(screen.queryByRole('menu')).toBeNull();
  expect(onKey).not.toHaveBeenCalled();
  window.removeEventListener('keydown', onKey);
});

test('a right-click beside the videos keeps the browser menu', async () => {
  render(<HistoryPanel info={info} />);
  await video(1);
  expect(fireEvent.contextMenu(document.querySelector('.wallbox')!)).toBe(true);
  expect(fireEvent.contextMenu(document.querySelector('.h-bar')!)).toBe(true);
  expect(screen.queryByRole('menu')).toBeNull();
});

test('the list view has the same menu', async () => {
  useView.setState({ layout: 'list' });
  ipc.download.mockResolvedValue('D:\\Downloads\\Tavio Generator\\Spring ads\\2026-11-12_1432_g1a.mp4');
  render(<HistoryPanel info={info} />);
  await waitFor(() => expect(document.querySelector('.wallbox .row')).toBeTruthy());
  let menu = await openMenu(2);
  expect(item(menu, 'Download').disabled).toBe(true);
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  menu = await openMenu(1);
  await act(async () => { fireEvent.click(item(menu, 'Download')); });
  expect(ipc.download).toHaveBeenCalledWith(1);
});

test('the continuous wall (no split by date) has it too', async () => {
  useView.setState({ split: false });
  ipc.download.mockResolvedValue('D:\\Downloads\\Tavio Generator\\Spring ads\\2026-11-12_1432_g1a.mp4');
  render(<HistoryPanel info={info} />);
  const menu = await openMenu(1);
  await act(async () => { fireEvent.click(item(menu, 'Download')); });
  expect(ipc.download).toHaveBeenCalledWith(1);
});
