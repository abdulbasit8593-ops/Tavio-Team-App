import { beforeEach, expect, test, vi } from 'vitest';
import type { Row } from './ipc';

const ipc = vi.hoisted(() => ({ rows: vi.fn() }));
vi.mock('./ipc', () => ipc);

import { cachedRow, clearRows, loadRows } from './rowCache';

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const row = (id: number, prompt: string) => ({ id, prompt }) as unknown as Row;

beforeEach(() => {
  ipc.rows.mockReset();
  clearRows();
});

test('loaded rows are cached and asked for once', async () => {
  ipc.rows.mockResolvedValue([row(1, 'a cat')]);
  await Promise.all([loadRows([1]), loadRows([1])]);
  expect(ipc.rows).toHaveBeenCalledTimes(1);
  expect(cachedRow(1)?.prompt).toBe('a cat');
});

test('a rows answer that arrives after clearRows is dropped', async () => {
  const old = deferred<Row[]>();
  ipc.rows.mockReturnValueOnce(old.promise);
  const first = loadRows([1]);
  clearRows();
  // the next account asks for the same local id: a new call, not the old one
  const fresh = deferred<Row[]>();
  ipc.rows.mockReturnValueOnce(fresh.promise);
  const second = loadRows([1]);
  expect(ipc.rows).toHaveBeenCalledTimes(2);
  old.resolve([row(1, 'account A')]);
  await first;
  expect(cachedRow(1)).toBeUndefined();
  fresh.resolve([row(1, 'account B')]);
  await second;
  expect(cachedRow(1)?.prompt).toBe('account B');
});

test('a call that fails after clearRows leaves the new call alone', async () => {
  const old = deferred<Row[]>();
  ipc.rows.mockReturnValueOnce(old.promise);
  const first = loadRows([2]);
  clearRows();
  const fresh = deferred<Row[]>();
  ipc.rows.mockReturnValueOnce(fresh.promise);
  const second = loadRows([2]);
  old.reject('gone');
  await first;
  // still on the way: a third ask waits for it instead of calling again
  const third = loadRows([2]);
  expect(ipc.rows).toHaveBeenCalledTimes(2);
  fresh.resolve([row(2, 'account B')]);
  await Promise.all([second, third]);
  expect(cachedRow(2)?.prompt).toBe('account B');
});
