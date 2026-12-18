import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo, RefFile, Row } from '../lib/ipc';
import { clock } from '../lib/format';
import { FLAG, STATUS, parseTileIndex } from '../lib/tileIndex';
import { encodeTiles } from '../test/fakeIndex';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };

const ipc = vi.hoisted(() => ({ rows: vi.fn() }));
vi.mock('../lib/ipc', () => ipc);

import { failLong } from '../lib/record';
import { clearRows } from '../lib/rowCache';
import { useUi } from '../state/ui';
import { ListView } from './ListView';

const file = (id: number, kind: string, thumb: string | null): RefFile => ({ id, hash: `h${id}`, kind, ext: 'png', name: `f${id}`, bytes: 1, width: 1, height: 1, duration_ms: 0, thumb });

function row(id: number, over: Partial<Row> = {}): Row {
  return {
    id, project_id: 1, created_at: 1000, status: 2, progress: 100, mode: 'refs', prompt: `prompt ${id}`, params_json: '{}',
    width: 0, height: 0, duration_ms: 0, resolution: 0, has_audio: false, downloaded: false, error_code: null, error_reason: null,
    poster: null, preview: null, proxy: null, model: 'm', download_path: null, refs: [], ...over,
  };
}

const BASE = 1_794_000_000;
function makeIndex(n: number, over: (i: number) => object = () => ({})) {
  return parseTileIndex(encodeTiles(Array.from({ length: n }, (_, i) => ({
    id: n - i, createdAt: BASE - i * 60, status: STATUS.done, flags: FLAG.poster, progress: 100, posterHex: (n - i).toString(16).padStart(32, '0'), ...over(i),
  }))));
}

function mount(index = makeIndex(500), extra: Partial<Parameters<typeof ListView>[0]> = {}) {
  return render(<ListView info={info} index={index} rev={0} listKey="k" cols={4} selectedId={null} onSelect={() => {}} {...extra} />);
}

beforeEach(() => {
  ipc.rows.mockReset();
  ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => row(id)));
  clearRows();
  useUi.setState({ toast: null });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 800 });
});
afterEach(() => {
  cleanup();
  delete (HTMLElement.prototype as { clientHeight?: number }).clientHeight;
});

test('a row shows the prompt, the settings, the references and the time', async () => {
  const index = makeIndex(5);
  ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => id === 5 ? row(5, {
    prompt: '@Image1 waves',
    params_json: '{"duration":10,"aspect_ratio":"9:16","resolution":"480p"}',
    refs: [
      { role: 'image', ord: 0, file: file(1, 'image', 'aa') },
      { role: 'image', ord: 1, file: file(2, 'image', 'bb') },
      { role: 'audio', ord: 0, file: file(3, 'audio', null) },
    ],
  }) : row(id)));
  mount(index);
  const r = await waitFor(() => {
    const el = document.querySelector('.row[data-id="5"]') as HTMLElement;
    expect(el.querySelector('mark')).not.toBeNull();
    return el;
  });
  expect(r.querySelector('mark')?.textContent).toBe('@Image1');
  expect(r.querySelector('.r-prompt')?.textContent).toBe('@Image1 waves');
  expect(Array.from(r.querySelectorAll('.tag')).map((t) => t.textContent)).toEqual(['480p', '10s', '9:16']);
  expect(r.querySelectorAll('img.mini')).toHaveLength(2);
  expect((r.querySelector('img.mini') as HTMLImageElement).src).toBe('http://media.localhost/poster/aa.webp');
  expect(r.querySelectorAll('.mini.aud')).toHaveLength(1);
  expect(r.querySelector('.r-time')?.textContent).toBe(clock(BASE));
  expect(r.querySelector('video')).toBeNull();
  // the poster is an image
  expect((r.querySelector('.r-thumb img') as HTMLImageElement).src).toContain('/poster/');
});

test('until its row is loaded a row shows the thumbnail and the time only', async () => {
  let release: (v: Row[]) => void = () => {};
  ipc.rows.mockImplementation(() => new Promise<Row[]>((res) => { release = res; }));
  mount(makeIndex(3));
  const r = document.querySelector('.row[data-id="3"]') as HTMLElement;
  expect(r.querySelector('.r-thumb')).not.toBeNull();
  expect(r.querySelector('.r-time')?.textContent).toBe(clock(BASE));
  expect(r.querySelector('.r-prompt')?.textContent ?? '').toBe('');
  expect(r.querySelectorAll('.tag')).toHaveLength(0);
  await act(async () => { release([row(3, { prompt: 'hello', params_json: '{"resolution":"480p"}' })]); });
  await waitFor(() => expect(r.querySelector('.r-prompt')?.textContent).toBe('hello'));
});

test('rows() is asked once for the window, not per row', async () => {
  mount(makeIndex(500));
  await waitFor(() => expect(ipc.rows).toHaveBeenCalledTimes(1));
  expect(ipc.rows.mock.calls[0][0].length).toBeLessThanOrEqual(30);
  expect(ipc.rows.mock.calls[0][0].length).toBeGreaterThan(5);
  // only the window is in the DOM
  const n = document.querySelectorAll('.row').length;
  expect(n).toBeGreaterThan(5);
  expect(n).toBeLessThanOrEqual(30);
  expect(document.querySelectorAll('video')).toHaveLength(0);
  await act(async () => {});
  expect(ipc.rows).toHaveBeenCalledTimes(1);
});

test('scrolling asks for the rows that came into the window, and not for the ones already cached', async () => {
  mount(makeIndex(500));
  await waitFor(() => expect(ipc.rows).toHaveBeenCalledTimes(1));
  const scroller = document.querySelector('.list') as HTMLElement;
  scroller.scrollTop = 126 * 100;
  await act(async () => { fireEvent.scroll(scroller); await new Promise((r) => setTimeout(r, 50)); });
  await waitFor(() => expect(ipc.rows).toHaveBeenCalledTimes(2));
  const first = new Set<number>(ipc.rows.mock.calls[0][0]);
  for (const id of ipc.rows.mock.calls[1][0]) expect(first.has(id)).toBe(false);
});

test('running rows show the percent, failed rows a red tag, and a click selects', async () => {
  const index = makeIndex(3, (i) => (i === 0 ? { status: STATUS.running, progress: 42, flags: 0 } : i === 1 ? { status: STATUS.failed, flags: 0 } : {}));
  ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => id === 2 ? row(2, { status: 3, error_code: 'timeout', error_reason: 'timeout', params_json: '{"resolution":"480p"}' }) : row(id)));
  const onSelect = vi.fn();
  mount(index, { onSelect, selectedId: 1 });
  const run = document.querySelector('.row[data-id="3"]') as HTMLElement;
  expect(run.querySelector('.r-time .pct')?.textContent).toBe('42%');
  expect(run.querySelector('.ring.sm')).not.toBeNull();
  const failed = document.querySelector('.row[data-id="2"]') as HTMLElement;
  expect(failed.querySelector('svg.i')).not.toBeNull();
  await waitFor(() => expect(failed.querySelector('.tag.bad')?.textContent).toBe('Timed out'));
  expect(failed.querySelector('.tag.bad')?.getAttribute('title')).toBe(failLong(2)); // the tile's sentence
  expect(document.querySelector('.row[data-id="1"]')?.classList.contains('sel')).toBe(true);
  fireEvent.click(failed);
  expect(onSelect).toHaveBeenCalledWith(2);
});

test('day headings stand above their rows', async () => {
  const index = parseTileIndex(encodeTiles([
    { id: 3, createdAt: BASE, status: 2 },
    { id: 2, createdAt: BASE - 60, status: 2 },
    { id: 1, createdAt: BASE - 86400 * 3, status: 2 },
  ]));
  mount(index);
  expect(document.querySelectorAll('.day')).toHaveLength(2);
});

test('a failed rows() call tells the editor once and keeps the rows', async () => {
  ipc.rows.mockRejectedValue(new Error('boom'));
  const spy = vi.spyOn(console, 'error').mockImplementation(() => {});
  mount(makeIndex(5));
  await waitFor(() => expect(useUi.getState().toast).not.toBeNull());
  expect(screen.getAllByText(clock(BASE)).length).toBeGreaterThan(0);
  spy.mockRestore();
});
