import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, RefFile, RefUse, Row } from '../lib/ipc';
import type { Manifest } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';
import { clearRows } from '../lib/rowCache';
import { parseTileIndex } from '../lib/tileIndex';
import { encodeTiles } from '../test/fakeIndex';
import { failLong } from '../lib/record';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;

const ipc = vi.hoisted(() => ({ rows: vi.fn(), download: vi.fn() }));
vi.mock('../lib/ipc', () => ipc);

import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { PreviewPanel } from './PreviewPanel';

const PROXY = 'ab'.repeat(16);

function file(id: number, kind: string, thumb: string | null = null): RefFile {
  return { id, hash: 'h' + id, kind, ext: kind === 'image' ? 'png' : 'mp4', name: `f${id}`, bytes: 1, width: 1, height: 1, duration_ms: 0, thumb };
}
const use = (role: string, ord: number, f: RefFile): RefUse => ({ role, ord, file: f });

function row(over: Partial<Row>): Row {
  return {
    id: 9, project_id: 1, created_at: 1_700_000_000, status: 2, progress: 100, mode: 'refs', prompt: 'A cat', params_json: '{}',
    width: 720, height: 1280, duration_ms: 10_000, resolution: 1, has_audio: true, downloaded: false, error_code: null, error_reason: null,
    poster: 'cd'.repeat(16), preview: null, proxy: PROXY, model: 'seedance-2.5', download_path: null, refs: [],
    ...over,
  };
}

function select(id: number, status: number, progress = 0) {
  useHistory.setState({
    index: parseTileIndex(encodeTiles([{ id, createdAt: 1_700_000_000, status, progress }])),
    rev: 0,
    selectedId: id,
  });
}

const refresh = vi.fn().mockResolvedValue(undefined);

beforeEach(() => {
  ipc.rows.mockReset();
  ipc.download.mockReset();
  refresh.mockClear();
  clearRows();
  useHistory.setState({ index: null, rev: 0, selectedId: null, refresh });
  useUi.setState({ toast: null, refPreview: null });
  useComposer.setState({ model: { manifest, caps: [] }, draft: emptyDraft(manifest), flash: 0 });
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const panel = () => render(<PreviewPanel info={info} playerRef={{ current: null }} />);

test('each state has its own stage', async () => {
  const { container, unmount } = panel();
  expect(screen.getByText('Nothing selected')).toBeTruthy();
  expect(screen.getByText('Pick a video from the history to watch it here.')).toBeTruthy();
  unmount();

  ipc.rows.mockResolvedValue([row({ status: 1, progress: 42, proxy: null })]);
  select(9, 1, 42);
  const running = panel();
  expect(await screen.findByText('42% Generating')).toBeTruthy();
  expect(screen.getByText('You can send the next prompt while this one runs.')).toBeTruthy();
  expect(running.container.querySelector('#reuseBtn')).toBeTruthy();
  expect(running.container.querySelector('#dlBtn')).toBeNull();
  running.unmount();

  clearRows();
  ipc.rows.mockResolvedValue([row({ status: 3, proxy: null, error_code: 'content_policy', error_reason: 'real_person' })]);
  select(9, 3);
  const failed = panel();
  expect((await screen.findAllByText('Refused', undefined, { timeout: 3000 })).length).toBe(2);
  expect(screen.getAllByText(failLong(4)).length).toBe(2); // the stage and the record say the same sentence
  expect(failed.container.querySelector('#reuseBtn')).toBeTruthy();
  expect(failed.container.querySelector('#dlBtn')).toBeNull();
  failed.unmount();

  clearRows();
  ipc.rows.mockResolvedValue([row({})]);
  select(9, 2);
  const done = panel();
  await waitFor(() => expect(done.container.querySelector('video')).toBeTruthy());
  expect(done.container.querySelector('video')!.getAttribute('src')).toMatch(new RegExp(`/proxy/${PROXY}\\.mp4$`));
  expect(done.container.querySelector('#reuseBtn')).toBeTruthy();
  expect(done.container.querySelector('#dlBtn')).toBeTruthy();
  expect(done.container.querySelectorAll('.st-actions button')).toHaveLength(2);
  expect(done.container.querySelector('img.amb')).toBeTruthy();
  expect(screen.getByText('0:00 / 0:10')).toBeTruthy();
  expect(HTMLMediaElement.prototype.play).toHaveBeenCalled(); // starts on selection
  expect(container).toBeTruthy();
});

test('a failed load says so instead of staying blank', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.rows.mockRejectedValue('boom');
  select(9, 2);
  panel();
  expect(await screen.findByText('Could not load this video.')).toBeTruthy();
});

test('a video that finishes while selected turns into the player', async () => {
  ipc.rows.mockResolvedValue([row({ status: 1, progress: 90, proxy: null })]);
  select(9, 1, 90);
  const { container } = panel();
  expect(await screen.findByText('90% Generating')).toBeTruthy();
  expect(container.querySelector('video')).toBeNull();

  // a merge drops the row from the cache and bumps rev (what the real store does)
  ipc.rows.mockResolvedValue([row({})]);
  const { dropRows } = await import('../lib/rowCache');
  await act(async () => {
    dropRows([9]);
    useHistory.setState({ index: parseTileIndex(encodeTiles([{ id: 9, createdAt: 1_700_000_000, status: 2, progress: 100 }])), rev: 1 });
  });
  await waitFor(() => expect(container.querySelector('video')).toBeTruthy());
  expect(screen.queryByText(/Generating/)).toBeNull();
});

test('the record shows what was entered', async () => {
  ipc.rows.mockResolvedValue([
    row({
      prompt: 'Make @Image1 wave at @Image2',
      params_json: '{"resolution":"720p","duration":8,"aspect_ratio":"16:9","sound":true,"web_search":true,"return_last_frame":false}',
      refs: [use('image', 0, file(1, 'image')), use('image', 1, file(2, 'image', 'ef'.repeat(16)))],
    }),
  ]);
  select(9, 2);
  const { container } = panel();
  await screen.findByText('Not in Drive yet');
  expect(container.querySelectorAll('mark')).toHaveLength(2);
  for (const t of ['720p', '8s', '16:9', 'Sound on', 'From references', 'Web search']) expect(screen.getByText(t)).toBeTruthy();
  expect(screen.queryByText('Save the last frame')).toBeNull(); // off: no tag
  expect(screen.getByText('References')).toBeTruthy();
  const refs = container.querySelector('.d-refs') as HTMLElement;
  expect(within(refs).getAllByRole('button').map((b) => b.textContent)).toEqual(['@Image1', '@Image2']);
  expect(container.querySelector('.d-meta svg')).toBeTruthy();

  fireEvent.click(within(refs).getByRole('button', { name: '@Image2' }));
  expect(useUi.getState().refPreview?.label).toBe('@Image2');
  expect(screen.getByText('@Image2', { selector: '.st-label' })).toBeTruthy();
  expect(container.querySelector('video')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: 'Back to the video' }));
  expect(useUi.getState().refPreview).toBeNull();
  await waitFor(() => expect(container.querySelector('video')).toBeTruthy());

  // Escape also goes back
  fireEvent.click(within(refs).getByRole('button', { name: '@Image1' }));
  expect(useUi.getState().refPreview?.label).toBe('@Image1');
  fireEvent.keyDown(window, { key: 'Escape' });
  expect(useUi.getState().refPreview).toBeNull();
});

test('audio references show the music icon and do nothing; a download shows its path', async () => {
  ipc.rows.mockResolvedValue([
    row({ downloaded: true, download_path: 'C:\\x\\9.mp4', refs: [use('audio', 0, file(3, 'audio'))] }),
  ]);
  select(9, 2);
  const { container } = panel();
  await screen.findByText('Downloaded to C:\\x\\9.mp4');
  expect(container.querySelector('.d-ref .aud')).toBeTruthy();
  expect(container.querySelector('button.d-ref')).toBeNull();
  expect(container.querySelector('#dlBtn')!.classList.contains('done')).toBe(true);
  expect(screen.queryByText('Not in Drive yet')).not.toBeNull(); // done video, still not in Drive
});

test('a failed video says why in the record', async () => {
  ipc.rows.mockResolvedValue([row({ status: 3, proxy: null, error_code: 'timeout' })]);
  select(9, 3);
  panel();
  expect((await screen.findAllByText(failLong(2))).length).toBe(2); // the stage and the record
  expect(screen.getAllByText('Timed out').length).toBe(2); // the stage and the tag
});

test('another video leaves the reference preview', async () => {
  ipc.rows.mockResolvedValue([row({})]);
  select(9, 2);
  panel();
  await screen.findByText('Not in Drive yet');
  act(() => useUi.getState().showRef({ src: 'http://x/y.png', label: '@Image1' }));
  expect(screen.getByText('@Image1')).toBeTruthy();
  ipc.rows.mockResolvedValue([row({ id: 10 })]);
  act(() => useHistory.setState({ selectedId: 10 }));
  await waitFor(() => expect(useUi.getState().refPreview).toBeNull());
});

test('reuse and download', async () => {
  ipc.rows.mockResolvedValue([row({ prompt: 'Make a dog run' })]);
  select(9, 2);
  const { container } = panel();
  await waitFor(() => expect(container.querySelector('#reuseBtn')).toBeTruthy());

  fireEvent.click(container.querySelector('#reuseBtn')!);
  expect(useComposer.getState().draft.prompt).toBe('Make a dog run');
  expect(useUi.getState().toast).toBe('Prompt and settings are back in the composer.');

  let finish!: (p: string) => void;
  ipc.download.mockReturnValueOnce(new Promise<string>((r) => { finish = r; }));
  fireEvent.click(container.querySelector('#dlBtn')!);
  fireEvent.click(container.querySelector('#dlBtn')!); // a second press while the first runs is ignored
  expect(ipc.download).toHaveBeenCalledTimes(1);
  expect(ipc.download).toHaveBeenCalledWith(9);
  await act(async () => finish('C:\\Temp\\Downloads\\Tavio Generator\\Clinic story\\2026-11-12_1432_g9.mp4'));
  expect(useUi.getState().toast).toBe('Saved to C:\\Temp\\Downloads\\Tavio Generator\\Clinic story');
  expect(useUi.getState().toastAction?.label).toBe('Show in folder');
  expect(refresh).toHaveBeenCalledWith([9]);

  vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.download.mockRejectedValueOnce('This video is not on this computer yet.');
  await act(async () => { fireEvent.click(container.querySelector('#dlBtn')!); });
  expect(useUi.getState().toast).toBe('This video is not on this computer yet.');
});

test('an old row with settings missing still shows and reuses', async () => {
  ipc.rows.mockResolvedValue([row({ params_json: '{"seed":1}', resolution: 0, duration_ms: 8000, mode: 'refs' })]);
  select(9, 2);
  const { container } = panel();
  await screen.findByText('8s');
  expect(screen.queryByText('Sound on')).toBeNull();
  expect(screen.queryByText('No sound')).toBeNull();
  fireEvent.click(container.querySelector('#reuseBtn')!);
  expect(useUi.getState().toast).toBe('Prompt and settings are back in the composer.');
  expect(useComposer.getState().draft.prompt).toBe('A cat');
});
