import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo } from '../lib/ipc';
import type { GensChanged } from '../lib/events';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import { encodeTiles } from '../test/fakeIndex';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };

const ipc = vi.hoisted(() => ({
  tileIndex: vi.fn(),
  tilesFor: vi.fn(),
  rows: vi.fn(),
  runningCount: vi.fn(),
  models: vi.fn(),
  refFiles: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

const events = vi.hoisted(() => ({
  listener: null as ((c: GensChanged) => void) | null,
  stop: vi.fn(),
}));
vi.mock('../lib/events', () => ({
  onGensChanged: (cb: (c: GensChanged) => void) => {
    events.listener = cb;
    return Promise.resolve(events.stop);
  },
}));

import { ProjectPage } from './ProjectPage';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { useView } from '../state/view';

const frames: FrameRequestCallback[] = [];

/** A row as the `rows` command returns it, with only the columns a test cares about changed. */
const fullRow = (over: Record<string, unknown>) => ({
  project_id: 7, created_at: 500, progress: 0, mode: 'refs', prompt: 'A prompt', params_json: '{}', width: 0, height: 0,
  duration_ms: 0, resolution: 0, has_audio: false, downloaded: false, error_code: null, error_reason: null,
  poster: null, preview: null, proxy: null, model: 'm', download_path: null, refs: [], ...over,
});

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  events.listener = null;
  events.stop.mockReset();
  frames.length = 0;
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal('cancelAnimationFrame', () => {});
  ipc.tileIndex.mockResolvedValue(encodeTiles([
    { id: 5, createdAt: 500, status: 1, progress: 10 },
    { id: 4, createdAt: 400, status: 2, flags: 16 },
    { id: 3, createdAt: 300, status: 2, flags: 16 },
  ]));
  ipc.tilesFor.mockResolvedValue(encodeTiles([]));
  ipc.rows.mockResolvedValue([]);
  ipc.runningCount.mockResolvedValue(1);
  ipc.models.mockResolvedValue([{ manifest: seedance, caps: [] }]);
  useUi.setState({ running: 0, toast: null });
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function runFrames() {
  const due = frames.splice(0);
  act(() => { for (const f of due) f(0); });
}

test('changes of the open project are refreshed once per frame; other projects only update the count', async () => {
  render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(useHistory.getState().projectId).toBe(7));
  await waitFor(() => expect(events.listener).not.toBeNull());
  await waitFor(() => expect(useUi.getState().running).toBe(1));

  ipc.tilesFor.mockResolvedValue(encodeTiles([{ id: 5, createdAt: 500, status: 1, progress: 60 }]));
  act(() => {
    events.listener!({ project_id: 7, ids: [5] });
    events.listener!({ project_id: 8, ids: [99] });
    events.listener!({ project_id: 7, ids: [5, 3] });
  });
  expect(frames).toHaveLength(1);
  runFrames();
  await waitFor(() => expect(useHistory.getState().index?.progress[0]).toBe(60));
  expect(ipc.tilesFor).toHaveBeenCalledTimes(1);
  expect(ipc.tilesFor.mock.calls[0][2]).toEqual([5, 3]);
  // The count is asked again (throttled), even for another project's change.
  ipc.runningCount.mockResolvedValue(2);
  await waitFor(() => expect(useUi.getState().running).toBe(2), { timeout: 2000 });
});

test('leaving the page stops listening', async () => {
  const { unmount } = render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(events.listener).not.toBeNull());
  await act(async () => {});
  unmount();
  expect(events.stop).toHaveBeenCalled();
});

test('the preview is as wide as fitPreview says, on #app', async () => {
  const app = document.createElement('div');
  app.id = 'app';
  document.body.appendChild(app);
  Object.defineProperty(app, 'clientWidth', { value: 1600 });
  Object.defineProperty(app, 'clientHeight', { value: 900 });
  render(<ProjectPage info={info} projectId={7} />, { container: app });
  expect(app.style.getPropertyValue('--insp-w')).toBe('497px');
  cleanup();
  expect(app.style.getPropertyValue('--insp-w')).toBe('');
  app.remove();
});

test('a failed load shows the error and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.tileIndex.mockRejectedValueOnce('no such project');
  render(<ProjectPage info={info} projectId={7} />);
  expect(await screen.findByText('Could not load the videos of this project.')).toBeTruthy();
  fireEvent.click(screen.getByText('Try again'));
  await waitFor(() => expect(screen.queryByText('Could not load the videos of this project.')).toBeNull());
  expect(useHistory.getState().index?.count).toBe(3);
  err.mockRestore();
});

test('an empty project says how to start', async () => {
  ipc.tileIndex.mockResolvedValue(encodeTiles([]));
  render(<ProjectPage info={info} projectId={7} />);
  expect(await screen.findByText('No videos in this project yet.')).toBeTruthy();
});

test('Space plays and pauses the preview, but not while typing', async () => {
  ipc.rows.mockResolvedValue([fullRow({ id: 4, status: 2, proxy: 'ab'.repeat(16) })]);
  const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  const pause = vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
  render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(document.querySelector('video[src*="/proxy/"]')).toBeTruthy());
  await waitFor(() => expect(play).toHaveBeenCalledTimes(1)); // a selected finished video plays at once
  fireEvent.keyDown(window, { key: ' ' });
  expect(play).toHaveBeenCalledTimes(2); // jsdom videos stay paused
  const input = document.createElement('input');
  document.body.appendChild(input);
  fireEvent.keyDown(input, { key: ' ' });
  expect(play).toHaveBeenCalledTimes(2);
  input.remove();
  play.mockRestore();
  pause.mockRestore();
});

test('a selected running video that finishes appears in the preview', async () => {
  ipc.tileIndex.mockResolvedValue(encodeTiles([{ id: 5, createdAt: 500, status: 1, progress: 90 }]));
  ipc.rows.mockResolvedValue([fullRow({ id: 5, status: 1, proxy: null })]);
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(useHistory.getState().selectedId).toBe(5));
  await waitFor(() => expect(events.listener).not.toBeNull());
  await waitFor(() => expect(ipc.rows).toHaveBeenCalledWith([5]));
  await waitFor(() => expect(ipc.tileIndex).toHaveBeenCalledTimes(2)); // the resync after listening has finished
  expect(document.querySelector('video[src*="/proxy/"]')).toBeNull();

  ipc.rows.mockResolvedValue([fullRow({ id: 5, status: 2, proxy: 'cd'.repeat(16) })]);
  ipc.tilesFor.mockResolvedValue(encodeTiles([{ id: 5, createdAt: 500, status: 2, progress: 100, flags: 16 | 4 }]));
  await act(async () => events.listener!({ project_id: 7, ids: [5] }));
  expect(frames.length).toBeGreaterThan(0); // the change is queued for a frame
  runFrames();
  await waitFor(() => expect(document.querySelector('video')?.getAttribute('src')).toContain('cd'.repeat(16)), { timeout: 3000 });
  vi.restoreAllMocks();
});

test('changes made before listening started are caught up once', async () => {
  let second!: (b: ArrayBuffer) => void;
  ipc.tileIndex
    .mockResolvedValueOnce(encodeTiles([{ id: 4, createdAt: 400, status: 2 }]))
    .mockReturnValueOnce(new Promise<ArrayBuffer>((r) => { second = r; }));
  render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(ipc.tileIndex).toHaveBeenCalledTimes(2));
  const keyBefore = useHistory.getState().listKey;
  expect(useHistory.getState().index?.count).toBe(1);
  await act(async () => second(encodeTiles([{ id: 6, createdAt: 600, status: 0 }, { id: 4, createdAt: 400, status: 2 }])));
  await waitFor(() => expect(useHistory.getState().index?.count).toBe(2));
  expect(useHistory.getState().listKey).toBe(keyBefore); // the wall keeps its place
  expect(useHistory.getState().selectedId).toBe(4);
  expect(ipc.tileIndex).toHaveBeenCalledTimes(2);
});

test('ids waiting for a frame are dropped when the project changes', async () => {
  const { rerender } = render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(events.listener).not.toBeNull());
  await waitFor(() => expect(useHistory.getState().index?.count).toBe(3));
  act(() => events.listener!({ project_id: 7, ids: [5] }));
  rerender(<ProjectPage info={info} projectId={8} />);
  await waitFor(() => expect(useHistory.getState().projectId).toBe(8));
  runFrames();
  await waitFor(() => expect(useHistory.getState().index).not.toBeNull());
  expect(ipc.tilesFor).not.toHaveBeenCalled();
});

test('in List, Up and Down move the selection by one row and Left and Right do nothing', async () => {
  useView.setState({ layout: 'list' });
  try {
    render(<ProjectPage info={info} projectId={7} />);
    await waitFor(() => expect(useHistory.getState().selectedId).toBe(4)); // the first finished video
    fireEvent.keyDown(window, { key: 'ArrowDown' });
    expect(useHistory.getState().selectedId).toBe(3);
    fireEvent.keyDown(window, { key: 'ArrowDown' });
    expect(useHistory.getState().selectedId).toBe(3); // the last row stays
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    fireEvent.keyDown(window, { key: 'ArrowLeft' });
    expect(useHistory.getState().selectedId).toBe(3);
    fireEvent.keyDown(window, { key: 'ArrowUp' });
    fireEvent.keyDown(window, { key: 'ArrowUp' });
    expect(useHistory.getState().selectedId).toBe(5);
    fireEvent.keyDown(window, { key: 'ArrowUp' });
    expect(useHistory.getState().selectedId).toBe(5);
  } finally {
    useView.setState({ layout: 'masonry' });
  }
});

test('reads the list again on a resync event and patches on a small one', async () => {
  render(<ProjectPage info={info} projectId={7} />);
  await waitFor(() => expect(useHistory.getState().projectId).toBe(7));
  await waitFor(() => expect(events.listener).not.toBeNull());
  // the catch-up read after listening started
  await waitFor(() => expect(ipc.tileIndex).toHaveBeenCalledTimes(2));

  ipc.tileIndex.mockResolvedValue(encodeTiles([
    { id: 6, createdAt: 600, status: 0 },
    { id: 5, createdAt: 500, status: 1, progress: 10 },
    { id: 4, createdAt: 400, status: 2, flags: 16 },
    { id: 3, createdAt: 300, status: 2, flags: 16 },
  ]));
  act(() => events.listener!({ project_id: 7, ids: [], resync: true }));
  await waitFor(() => expect(ipc.tileIndex).toHaveBeenCalledTimes(3));
  await waitFor(() => expect(useHistory.getState().index?.count).toBe(4));
  expect(frames).toHaveLength(0);
  expect(ipc.tilesFor).not.toHaveBeenCalled();

  // a resync for another project reads nothing
  act(() => events.listener!({ project_id: 8, ids: [], resync: true }));
  ipc.tilesFor.mockResolvedValue(encodeTiles([{ id: 5, createdAt: 500, status: 1, progress: 70 }]));
  act(() => events.listener!({ project_id: 7, ids: [5] }));
  runFrames();
  await waitFor(() => expect(ipc.tilesFor).toHaveBeenCalledTimes(1));
  expect(ipc.tilesFor.mock.calls[0][2]).toEqual([5]);
  expect(ipc.tileIndex).toHaveBeenCalledTimes(3);
});
