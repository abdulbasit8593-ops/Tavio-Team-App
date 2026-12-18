import { beforeEach, expect, test, vi } from 'vitest';
import { encodeTiles } from '../test/fakeIndex';
import type { FakeRecord } from '../test/fakeIndex';

const ipc = vi.hoisted(() => ({
  tileIndex: vi.fn(),
  tilesFor: vi.fn(),
  runningCount: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);
const tileIndexMock = ipc.tileIndex;
const tilesForMock = ipc.tilesFor;

import { NO_FILTER, filterCount, toIpcFilter, useHistory } from './history';
import { useUi } from './ui';

const rec = (id: number, createdAt: number, extra: Partial<FakeRecord> = {}): FakeRecord => ({ id, createdAt, ...extra });
const NO_IPC_FILTER = { query: '', since: null, hide_failed: false, downloaded_only: false };

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

beforeEach(async () => {
  tileIndexMock.mockReset();
  tilesForMock.mockReset();
  useUi.setState({ toast: null });
  tileIndexMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1 }), rec(4, 400, { status: 2 }), rec(3, 300, { status: 2 })]));
  await useHistory.getState().open(7);
});

test('opening selects the first finished video', async () => {
  expect(tileIndexMock).toHaveBeenCalledWith(7, NO_IPC_FILTER);
  expect(useHistory.getState().projectId).toBe(7);
  expect(useHistory.getState().index?.count).toBe(3);
  expect(useHistory.getState().selectedId).toBe(4);
  expect(useHistory.getState().rev).toBe(0);
});

test('opening a project with no finished video selects the first one, and an empty one nothing', async () => {
  tileIndexMock.mockResolvedValue(encodeTiles([rec(2, 200, { status: 1 }), rec(1, 100, { status: 3 })]));
  await useHistory.getState().open(8);
  expect(useHistory.getState().selectedId).toBe(2);
  tileIndexMock.mockResolvedValue(encodeTiles([]));
  await useHistory.getState().open(9);
  expect(useHistory.getState().selectedId).toBeNull();
  expect(useHistory.getState().index?.count).toBe(0);
});

test('progress refreshes in place and a new video replaces the index', async () => {
  const before = useHistory.getState().index;
  const keyBefore = useHistory.getState().listKey;
  tilesForMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1, progress: 40 })]));
  await useHistory.getState().refresh([5]);
  expect(tilesForMock).toHaveBeenCalledWith(7, NO_IPC_FILTER, [5]);
  expect(useHistory.getState().index).toBe(before);
  expect(useHistory.getState().index?.progress[0]).toBe(40);
  expect(useHistory.getState().rev).toBe(1);
  tilesForMock.mockResolvedValue(encodeTiles([rec(6, 600)]));
  await useHistory.getState().refresh([6]);
  expect(useHistory.getState().index).not.toBe(before);
  expect(Array.from(useHistory.getState().index!.id)).toEqual([6, 5, 4, 3]);
  expect(useHistory.getState().selectedId).toBe(4); // the selection stayed
  expect(useHistory.getState().listKey).toBe(keyBefore); // so the wall keeps its anchor
});

test('a selected video that leaves hands the selection to its neighbour', async () => {
  useHistory.getState().select(4);
  tilesForMock.mockResolvedValue(encodeTiles([]));
  await useHistory.getState().refresh([4]);
  expect(Array.from(useHistory.getState().index!.id)).toEqual([5, 3]);
  expect(useHistory.getState().selectedId).toBe(3); // now at position 1
});

test('a selected last video that leaves hands the selection to the new last one, or to nothing', async () => {
  useHistory.getState().select(3);
  tilesForMock.mockResolvedValue(encodeTiles([]));
  await useHistory.getState().refresh([3]);
  expect(useHistory.getState().selectedId).toBe(4);
  await useHistory.getState().refresh([5, 4]);
  expect(useHistory.getState().index?.count).toBe(0);
  expect(useHistory.getState().selectedId).toBeNull();
});

test('a damaged patch keeps the old index', async () => {
  const before = useHistory.getState().index;
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  tilesForMock.mockResolvedValue(new ArrayBuffer(3));
  await useHistory.getState().refresh([5]);
  expect(useHistory.getState().index).toBe(before);
  expect(useHistory.getState().index?.count).toBe(3);
  expect(err).toHaveBeenCalled();
  err.mockRestore();
});

test('a failed refresh says so and keeps the index', async () => {
  const before = useHistory.getState().index;
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  tilesForMock.mockRejectedValue('database is locked');
  await useHistory.getState().refresh([5]);
  expect(useHistory.getState().index).toBe(before);
  expect(useUi.getState().toast).toBe('Could not update the videos.');
  expect(err).toHaveBeenCalled();
  err.mockRestore();
});

test('a failed load shows an error state and says so', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  tileIndexMock.mockRejectedValue('no such project');
  await useHistory.getState().open(11);
  expect(useHistory.getState().index).toBeNull();
  expect(useHistory.getState().loadError).toBe('Could not load the videos of this project.');
  expect(useUi.getState().toast).toBe('Could not load the videos of this project.');
  expect(err).toHaveBeenCalled();
  err.mockRestore();
});

test('a filter reloads with a new list key and keeps a selection that is still listed', async () => {
  const keyBefore = useHistory.getState().listKey;
  useHistory.getState().select(3);
  tileIndexMock.mockResolvedValue(encodeTiles([rec(4, 400, { status: 2 }), rec(3, 300, { status: 2 })]));
  await useHistory.getState().setFilter({ hideFailed: true });
  expect(tileIndexMock).toHaveBeenLastCalledWith(7, { ...NO_IPC_FILTER, hide_failed: true });
  expect(useHistory.getState().filter.hideFailed).toBe(true);
  expect(useHistory.getState().listKey).not.toBe(keyBefore);
  expect(useHistory.getState().selectedId).toBe(3);

  tileIndexMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1 }), rec(4, 400, { status: 2 })]));
  await useHistory.getState().setFilter({ q: 'dog' });
  expect(useHistory.getState().selectedId).toBe(4); // 3 is no longer listed: the first finished video

  tileIndexMock.mockResolvedValue(encodeTiles([rec(5, 500, { status: 1 }), rec(4, 400, { status: 2 }), rec(3, 300, { status: 2 })]));
  await useHistory.getState().clearFilter();
  expect(useHistory.getState().filter).toEqual(NO_FILTER);
  expect(tileIndexMock).toHaveBeenLastCalledWith(7, NO_IPC_FILTER);
});

test('opening another project resets the filter', async () => {
  await useHistory.getState().setFilter({ downloaded: true });
  await useHistory.getState().open(8);
  expect(useHistory.getState().filter).toEqual(NO_FILTER);
  expect(tileIndexMock).toHaveBeenLastCalledWith(8, NO_IPC_FILTER);
});

test('a new video under a hiding filter clears the filter first', async () => {
  tileIndexMock.mockResolvedValue(encodeTiles([rec(4, 400, { status: 2, flags: 1 })]));
  await useHistory.getState().setFilter({ downloaded: true });
  const jumpBefore = useHistory.getState().jumpTop;
  tilesForMock.mockResolvedValue(encodeTiles([])); // the filter hides the new video
  tileIndexMock.mockResolvedValue(encodeTiles([rec(9, 900), rec(5, 500, { status: 1 }), rec(4, 400, { status: 2 }), rec(3, 300, { status: 2 })]));
  await useHistory.getState().showNew(9);
  expect(tileIndexMock).toHaveBeenLastCalledWith(7, NO_IPC_FILTER);
  expect(useHistory.getState().filter).toEqual(NO_FILTER);
  expect(useHistory.getState().selectedId).toBe(9);
  expect(useHistory.getState().jumpTop).toBe(jumpBefore + 1);
});

test('a new video that the list shows is merged without a reload', async () => {
  const keyBefore = useHistory.getState().listKey;
  const loads = tileIndexMock.mock.calls.length;
  const jumpBefore = useHistory.getState().jumpTop;
  tilesForMock.mockResolvedValue(encodeTiles([rec(9, 900)]));
  await useHistory.getState().showNew(9);
  expect(tileIndexMock.mock.calls.length).toBe(loads);
  expect(Array.from(useHistory.getState().index!.id)).toEqual([9, 5, 4, 3]);
  expect(useHistory.getState().selectedId).toBe(9);
  expect(useHistory.getState().jumpTop).toBe(jumpBefore + 1);
  expect(useHistory.getState().listKey).toBe(keyBefore);
});

test('a slow answer for another project is dropped', async () => {
  const slow = deferred<ArrayBuffer>();
  tileIndexMock.mockReturnValueOnce(slow.promise);
  const first = useHistory.getState().open(1);
  tileIndexMock.mockResolvedValueOnce(encodeTiles([rec(20, 2000, { status: 2 })]));
  await useHistory.getState().open(2);
  const second = useHistory.getState().index;
  slow.resolve(encodeTiles([rec(10, 1000, { status: 2 })]));
  await first;
  expect(useHistory.getState().projectId).toBe(2);
  expect(useHistory.getState().index).toBe(second);
  expect(useHistory.getState().selectedId).toBe(20);
});

test('a refresh that returns after the filter changed is dropped', async () => {
  const slow = deferred<ArrayBuffer>();
  tilesForMock.mockReturnValueOnce(slow.promise);
  const pending = useHistory.getState().refresh([6]);
  await vi.waitFor(() => expect(tilesForMock).toHaveBeenCalled());
  tileIndexMock.mockResolvedValue(encodeTiles([rec(4, 400, { status: 2 })]));
  await useHistory.getState().setFilter({ q: 'cat' });
  const filtered = useHistory.getState().index;
  slow.resolve(encodeTiles([rec(6, 600)]));
  await pending;
  expect(useHistory.getState().index).toBe(filtered);
  expect(Array.from(useHistory.getState().index!.id)).toEqual([4]);
});

test('refreshes apply in the order they were asked', async () => {
  const slow = deferred<ArrayBuffer>();
  tilesForMock.mockReturnValueOnce(slow.promise);
  tilesForMock.mockResolvedValueOnce(encodeTiles([rec(5, 500, { status: 2, progress: 100 })]));
  const a = useHistory.getState().refresh([5]);
  const b = useHistory.getState().refresh([5]);
  slow.resolve(encodeTiles([rec(5, 500, { status: 1, progress: 90 })]));
  await Promise.all([a, b]);
  expect(useHistory.getState().index?.status[0]).toBe(2);
  expect(useHistory.getState().index?.progress[0]).toBe(100);
});

test('date filters start at local midnight', () => {
  const now = new Date(2026, 10, 12, 15, 30).getTime();
  const midnight = new Date(2026, 10, 12).getTime() / 1000;
  expect(toIpcFilter({ ...NO_FILTER, date: 'today' }, now).since).toBe(midnight);
  expect(toIpcFilter({ ...NO_FILTER, date: 'd7' }, now).since).toBe(midnight - 6 * 86400);
  expect(toIpcFilter({ ...NO_FILTER, date: 'd30' }, now).since).toBe(midnight - 29 * 86400);
  expect(toIpcFilter({ ...NO_FILTER, q: '  dog ' }, now)).toEqual({ query: 'dog', since: null, hide_failed: false, downloaded_only: false });
  expect(filterCount({ q: ' ', date: 'd7', hideFailed: true, downloaded: false })).toBe(2);
  expect(filterCount(NO_FILTER)).toBe(0);
  expect(filterCount({ q: 'x', date: 'today', hideFailed: true, downloaded: true })).toBe(4);
});

test('a new video is not selected when another project opened meanwhile', async () => {
  const slow = deferred<ArrayBuffer>();
  tilesForMock.mockReturnValueOnce(slow.promise);
  const jumpBefore = useHistory.getState().jumpTop;
  const pending = useHistory.getState().showNew(9);
  await vi.waitFor(() => expect(tilesForMock).toHaveBeenCalled());
  tileIndexMock.mockResolvedValue(encodeTiles([rec(20, 2000, { status: 2 })]));
  await useHistory.getState().open(8);
  slow.resolve(encodeTiles([rec(9, 900)]));
  await pending;
  expect(useHistory.getState().projectId).toBe(8);
  expect(useHistory.getState().selectedId).toBe(20);
  expect(useHistory.getState().jumpTop).toBe(jumpBefore);
});

test('a new video that is not listed is not selected', async () => {
  const jumpBefore = useHistory.getState().jumpTop;
  tilesForMock.mockResolvedValue(encodeTiles([]));
  await useHistory.getState().showNew(9);
  expect(useHistory.getState().selectedId).toBe(4);
  expect(useHistory.getState().jumpTop).toBe(jumpBefore);
});

test('a resync swaps in a changed list under the same list key and leaves an unchanged one alone', async () => {
  const before = useHistory.getState().index;
  const keyBefore = useHistory.getState().listKey;
  await useHistory.getState().resync();
  expect(useHistory.getState().index).toBe(before);
  expect(useHistory.getState().rev).toBe(0);

  tileIndexMock.mockResolvedValue(encodeTiles([rec(6, 600), rec(5, 500, { status: 2 }), rec(3, 300, { status: 2 })]));
  useHistory.getState().select(4);
  await useHistory.getState().resync();
  expect(Array.from(useHistory.getState().index!.id)).toEqual([6, 5, 3]);
  expect(useHistory.getState().listKey).toBe(keyBefore);
  expect(useHistory.getState().rev).toBe(1);
  expect(useHistory.getState().selectedId).toBe(5); // 4 left: the video now at its old position
});

test('a refresh or a load that answers after reset writes nothing', async () => {
  const patch = deferred<ArrayBuffer>();
  tilesForMock.mockReturnValueOnce(patch.promise);
  const refreshing = useHistory.getState().refresh([5]);
  await Promise.resolve();
  await Promise.resolve();
  useHistory.getState().reset();
  patch.resolve(encodeTiles([rec(5, 500, { status: 1, progress: 40 })]));
  await refreshing;
  expect(useHistory.getState()).toMatchObject({ projectId: null, index: null, rev: 0, selectedId: null, listKey: '' });

  await useHistory.getState().open(7);
  const list = deferred<ArrayBuffer>();
  tileIndexMock.mockReturnValueOnce(list.promise);
  const opening = useHistory.getState().open(8);
  useHistory.getState().reset();
  list.resolve(encodeTiles([rec(9, 900, { status: 2 })]));
  await opening;
  expect(useHistory.getState()).toMatchObject({ projectId: null, index: null, selectedId: null });
});
