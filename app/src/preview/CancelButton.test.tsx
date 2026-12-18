// The Cancel button on the preview stage: only while the video is queued; a click asks the app (the Tauri command
// `cancel_generation`) to cancel it, and a refusal shows the app's sentence in the toast. The real `lib/ipc` runs here,
// over a mocked `invoke`, so the command name and its arguments are checked too.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, Row } from '../lib/ipc';
import type { Manifest } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';
import { clearRows } from '../lib/rowCache';
import { parseTileIndex } from '../lib/tileIndex';
import { encodeTiles } from '../test/fakeIndex';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { PreviewPanel } from './PreviewPanel';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'server' };
const manifest = seedance as unknown as Manifest;

function row(status: number): Row {
  return {
    id: 9, project_id: 1, created_at: 1_700_000_000, status, progress: status === 0 ? 0 : 40, mode: 'text', prompt: 'A cat', params_json: '{}',
    width: 720, height: 1280, duration_ms: 5_000, resolution: 0, has_audio: true, downloaded: false, error_code: status === 4 ? 'cancelled' : null,
    error_reason: status === 4 ? 'cancelled' : null, poster: status === 2 ? 'cd'.repeat(16) : null, preview: null, proxy: status === 2 ? 'ab'.repeat(16) : null,
    model: 'seedance-2.5', download_path: null, refs: [],
  };
}

/** What the app answers: the row of video 9, and `cancel` for `cancel_generation`. */
let shown: Row = row(0);
let cancel: () => Promise<void> = async () => {};

const refresh = vi.fn().mockResolvedValue(undefined);

function select(status: number) {
  shown = row(status);
  useHistory.setState({
    index: parseTileIndex(encodeTiles([{ id: 9, createdAt: 1_700_000_000, status, progress: shown.progress }])),
    rev: 0,
    selectedId: 9,
  });
}

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'rows') return [shown];
    if (cmd === 'cancel_generation') return cancel();
    throw new Error(`unexpected command ${cmd}`);
  });
  cancel = async () => {};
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

test('Cancel shows only while the video is queued', async () => {
  select(0);
  const queued = panel();
  expect(await screen.findByText('Queued')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Cancel' })).toBeTruthy();
  queued.unmount();

  // being sent, made, downloaded or processed: past the queue
  for (const status of [1, 5, 6, 7]) {
    clearRows();
    select(status);
    const running = panel();
    expect(await screen.findByText('40% Generating')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
    running.unmount();
  }

  // finished, failed and cancelled videos have no Cancel either
  for (const [status, sign] of [[3, 'Failed'], [4, 'Cancelled']] as const) {
    clearRows();
    select(status);
    const over = panel();
    expect((await screen.findAllByText(sign)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
    over.unmount();
  }
  clearRows();
  select(2);
  const done = panel();
  await waitFor(() => expect(done.container.querySelector('video')).toBeTruthy());
  expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
});

test('a click asks the app to cancel the video, then reads it again', async () => {
  select(0);
  panel();
  fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
  await waitFor(() => expect(refresh).toHaveBeenCalledWith([9]));
  expect(invoke).toHaveBeenCalledWith('cancel_generation', { id: 9 });
  expect(invoke.mock.calls.filter(([cmd]) => cmd === 'cancel_generation')).toHaveLength(1);
  expect(useUi.getState().toast).toBeNull();
});

test('a second press while the first runs is ignored', async () => {
  // a double click: the second press must not ask again (it would come back refused, with a sentence that is not true)
  let answer!: () => void;
  cancel = () => new Promise<void>((r) => { answer = r; });
  select(0);
  panel();
  const button = await screen.findByRole('button', { name: 'Cancel' });
  fireEvent.click(button);
  fireEvent.click(button);
  expect(invoke.mock.calls.filter(([cmd]) => cmd === 'cancel_generation')).toHaveLength(1);
  await act(async () => answer());
  await waitFor(() => expect(refresh).toHaveBeenCalledWith([9]));
  expect(useUi.getState().toast).toBeNull();
});

test('a refusal shows its sentence in the toast', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  cancel = () => Promise.reject('This video is already being made.');
  select(0);
  panel();
  const button = await screen.findByRole('button', { name: 'Cancel' });
  await act(async () => {
    fireEvent.click(button);
  });
  await waitFor(() => expect(useUi.getState().toast).toBe('This video is already being made.'));
  // the stage is read again either way, so it shows what the video is now
  expect(refresh).toHaveBeenCalledWith([9]);

  // a refusal without words gets a plain sentence
  cancel = () => Promise.reject(new Error('the IPC broke'));
  useUi.setState({ toast: null });
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  });
  await waitFor(() => expect(useUi.getState().toast).toBe('Could not cancel this video.'));
});
