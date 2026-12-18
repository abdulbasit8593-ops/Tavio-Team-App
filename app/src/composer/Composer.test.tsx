import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, Generated, RefFile } from '../lib/ipc';
import type { Manifest, ModelView } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;
const full: ModelView = { manifest, caps: ['return_last_frame', 'web_search'] };

const ipc = vi.hoisted(() => ({
  models: vi.fn(),
  refFiles: vi.fn(),
  generate: vi.fn(),
  runningCount: vi.fn(),
  tileIndex: vi.fn(),
  tilesFor: vi.fn(),
  rows: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { Composer } from './Composer';
import { ListView } from '../history/ListView';
import { clearRows } from '../lib/rowCache';
import { parseTileIndex } from '../lib/tileIndex';
import { WaitingStage } from '../preview/Stage';
import { encodeTiles } from '../test/fakeIndex';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';

const showNew = vi.fn();

// The listener lives in the Composer, so the test loads the model first (init) and renders the Composer alone.
async function start(model: ModelView = full) {
  ipc.models.mockResolvedValue([model]);
  await useComposer.getState().init();
  render(<Composer info={info} projectId={1} />);
}

function startFrame(): RefFile {
  return { id: 9, hash: 'h9', kind: 'image', ext: 'png', name: 'f9', bytes: 1, width: 1, height: 1, duration_ms: 0, thumb: null };
}

const cells = () => screen.getAllByRole('button').filter((b) => b.classList.contains('cell'));
const cell = (label: string) => cells().find((b) => b.textContent?.startsWith(label)) as HTMLButtonElement;
const type = (text: string) => fireEvent.change(document.getElementById('prompt')!, { target: { value: text } });

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  showNew.mockReset();
  showNew.mockResolvedValue(undefined);
  ipc.runningCount.mockResolvedValue(0);
  localStorage.clear();
  useUi.setState({ toast: null, running: 0 });
  useHistory.setState({ showNew });
  useComposer.setState({ model: null, loadError: false, draft: emptyDraft(manifest), flash: 0 });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test('the controls come from the manifest', async () => {
  await start();
  expect(await screen.findByText('Seedance 2.5')).toBeTruthy();
  expect(cells().map((b) => b.textContent)).toEqual(['Duration10s', 'Aspect ratio9:16', 'Quality480p', 'MoreDefault']);
  expect(screen.getByRole('button', { name: 'Sound on' }).getAttribute('aria-pressed')).toBe('true');
  expect(document.getElementById('prompt')!.getAttribute('placeholder')).toBe('Describe the shot. Type @ to use a reference.');
  expect(document.getElementById('genBtn')!.getAttribute('title')).toBe('Ctrl + Enter');
  expect(document.getElementById('mentionBtn')!.textContent).toBe('Reference');
});

test('with no capabilities there is no More cell', async () => {
  await start({ manifest, caps: [] });
  await screen.findByText('Seedance 2.5');
  expect(cells().map((b) => b.textContent)).toEqual(['Duration10s', 'Aspect ratio9:16', 'Quality480p']);
});

test('frames and edit lock the ratio', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  await userEvent.click(screen.getByRole('button', { name: /^Frames/ }));
  expect(cell('Aspect ratio').disabled).toBe(false); // neither frame yet: a text video
  // The lock follows the mode being made: a start (or an end) frame turns "Frames" into a frames video.
  act(() => { useComposer.getState().addFiles([startFrame()], 'start'); });
  let ratio = cell('Aspect ratio');
  expect(ratio.disabled).toBe(true);
  expect(ratio.textContent).toBe('Aspect ratioAuto');
  expect(ratio.getAttribute('title')).toBe('Follows the frame or the source video');

  await userEvent.click(screen.getByRole('button', { name: 'Edit video' }));
  ratio = cell('Aspect ratio');
  expect(ratio.disabled).toBe(true);
  expect(ratio.textContent).toBe('Aspect ratioAuto');
  expect(screen.queryByRole('button', { name: /^Frames/ })).toBeNull();

  await userEvent.click(screen.getByRole('button', { name: 'Create video' }));
  await userEvent.click(screen.getByRole('button', { name: /^References/ }));
  expect(cell('Aspect ratio').disabled).toBe(false);
});

test('an end frame alone locks the ratio and Generate asks for the start frame', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  await userEvent.click(screen.getByRole('button', { name: /^Frames/ }));
  act(() => { useComposer.getState().addFiles([startFrame()], 'end'); });
  expect(useComposer.getState().draft.end?.id).toBe(9);
  expect(cell('Aspect ratio').disabled).toBe(true);
  type('A dog runs.');
  await userEvent.click(screen.getByRole('button', { name: 'Generate' }));
  expect(useUi.getState().toast).toBe('Add a start frame.');
  expect(ipc.generate).not.toHaveBeenCalled();
});

test('choosing values', async () => {
  await start();
  await screen.findByText('Seedance 2.5');

  await userEvent.click(cell('Quality'));
  await userEvent.click(screen.getByRole('button', { name: '720p' }));
  expect(screen.queryByLabelText('Quality')).toBeNull();
  expect(cell('Quality').textContent).toBe('Quality720p');

  await userEvent.click(cell('Duration'));
  const pop = screen.getByLabelText('Duration');
  expect(within(pop).getByText('4 to 30 seconds. Auto lets the model choose.')).toBeTruthy();
  expect(within(pop).getAllByRole('button').map((b) => b.textContent)).toEqual(['Auto', '5s', '8s', '10s', '15s', '20s', '30s']);
  await userEvent.click(within(pop).getByRole('button', { name: 'Auto' }));
  expect(cell('Duration').textContent).toBe('DurationAuto');
  await userEvent.click(within(pop).getByRole('button', { name: '15s' }));
  expect(cell('Duration').textContent).toBe('Duration15s');
  await userEvent.keyboard('{Escape}');

  await userEvent.click(cell('More'));
  await userEvent.click(screen.getByRole('switch', { name: 'Web search' }));
  expect(cell('More').textContent).toBe('More1 on');
  await userEvent.keyboard('{Escape}');

  await userEvent.click(cell('Aspect ratio'));
  await userEvent.click(screen.getByRole('button', { name: 'Auto' }));
  expect(cell('Aspect ratio').textContent).toBe('Aspect ratioAuto');

  await userEvent.click(screen.getByRole('button', { name: 'Sound on' }));
  expect(screen.getByRole('button', { name: 'Sound off' }).getAttribute('aria-pressed')).toBe('false');
});

test('a mention that names no reference is marked bad', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  type('Show @Image1 now');
  const mark = document.querySelector('.mirror mark')!;
  expect(mark.textContent).toBe('@Image1');
  expect(mark.classList.contains('bad')).toBe(true);
});

test('Generate says what is missing and never locks', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  const gen = screen.getByRole('button', { name: 'Generate' }) as HTMLButtonElement;

  await userEvent.click(gen);
  expect(useUi.getState().toast).toBe('Write a prompt first.');
  expect(ipc.generate).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(document.getElementById('prompt'));

  type('A dog runs.');
  const waiting: ((g: Generated) => void)[] = [];
  ipc.generate.mockImplementation(() => new Promise<Generated>((res) => waiting.push(res)));
  await userEvent.click(gen);
  await userEvent.click(gen);
  fireEvent.keyDown(window, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(ipc.generate).toHaveBeenCalledTimes(3));
  expect(gen.disabled).toBe(false);
  expect(ipc.generate.mock.calls[0][0]).toMatchObject({ project_id: 1, model: 'seedance-2.5', mode: 'text', prompt: 'A dog runs.' });
  // The prompt stays.
  expect((document.getElementById('prompt') as HTMLTextAreaElement).value).toBe('A dog runs.');

  await act(async () => {
    waiting[0]({ id: 11, problem: null });
    waiting[1]({ id: 12, problem: null });
    waiting[2]({ id: null, problem: { code: 'bad_value', message: 'Quality has a value this model does not accept.' } });
  });
  expect(showNew.mock.calls.map((c) => c[0])).toEqual([11, 12]);
  expect(ipc.runningCount).toHaveBeenCalled();
  expect(useUi.getState().toast).toBe('Quality has a value this model does not accept.');
});

test('a call that fails tells the editor', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  type('A dog runs.');
  ipc.generate.mockRejectedValue(new Error('boom'));
  await userEvent.click(screen.getByRole('button', { name: 'Generate' }));
  await waitFor(() => expect(useUi.getState().toast).toBe('That could not be saved. Try again.'));
  expect(showNew).not.toHaveBeenCalled();
});

test('Reuse flashes the composer for 200 ms', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  const aside = document.getElementById('composer')!;
  expect(aside.classList.contains('flash')).toBe(false);
  vi.useFakeTimers();
  act(() => { useComposer.setState({ flash: 1 }); });
  expect(aside.classList.contains('flash')).toBe(true);
  act(() => { vi.advanceTimersByTime(200); });
  expect(aside.classList.contains('flash')).toBe(false);
});

test('Ctrl+Enter is ignored in other fields and open menus', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  type('A dog runs.');
  ipc.generate.mockResolvedValue({ id: 1, problem: null });
  const search = document.createElement('input'); // the history search field
  search.type = 'search';
  document.body.appendChild(search);
  search.focus();
  fireEvent.keyDown(search, { key: 'Enter', ctrlKey: true });
  expect(ipc.generate).not.toHaveBeenCalled();
  search.remove();

  await userEvent.click(cell('Quality'));
  fireEvent.keyDown(screen.getByLabelText('Quality'), { key: 'Enter', ctrlKey: true });
  expect(ipc.generate).not.toHaveBeenCalled();
  await userEvent.keyboard('{Escape}');

  fireEvent.keyDown(document.getElementById('prompt')!, { key: 'Enter', ctrlKey: true, isComposing: true });
  expect(ipc.generate).not.toHaveBeenCalled();
  fireEvent.keyDown(document.getElementById('prompt')!, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(ipc.generate).toHaveBeenCalledTimes(1));
});

test('Ctrl+Enter still generates after Reuse was clicked', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  type('A dog runs.');
  ipc.generate.mockResolvedValue({ id: 1, problem: null });
  const reuse = vi.fn();
  render(<WaitingStage queued progress={0} onReuse={reuse} />);
  await userEvent.click(document.getElementById('reuseBtn')!);
  expect(reuse).toHaveBeenCalledTimes(1);
  expect(document.activeElement).toBe(document.getElementById('reuseBtn'));
  fireEvent.keyDown(document.activeElement!, { key: 'Enter', ctrlKey: true });
  await waitFor(() => expect(ipc.generate).toHaveBeenCalledTimes(1));
});

test('Ctrl+Enter on a focused history row generates once and does not select the row', async () => {
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 800 });
  try {
    clearRows();
    ipc.rows.mockImplementation(async (ids: number[]) => ids.map((id) => ({
      id, project_id: 1, created_at: 1000, status: 2, progress: 100, mode: 'text', prompt: `p${id}`, params_json: '{}', width: 0, height: 0,
      duration_ms: 0, resolution: 0, has_audio: false, downloaded: false, error_code: null, error_reason: null, poster: null, preview: null,
      proxy: null, model: 'm', download_path: null, refs: [],
    })));
    await start();
    await screen.findByText('Seedance 2.5');
    type('A dog runs.');
    ipc.generate.mockResolvedValue({ id: 1, problem: null });
    const onSelect = vi.fn();
    const index = parseTileIndex(encodeTiles([{ id: 2, createdAt: 1000, status: 2 }, { id: 1, createdAt: 900, status: 2 }]));
    render(<ListView info={info} index={index} rev={0} listKey="k" cols={4} selectedId={null} onSelect={onSelect} />);
    const row = document.querySelector('.row[data-id="2"]') as HTMLElement;
    row.focus();
    expect(document.activeElement).toBe(row);
    fireEvent.keyDown(row, { key: 'Enter', ctrlKey: true });
    await waitFor(() => expect(ipc.generate).toHaveBeenCalledTimes(1));
    expect(onSelect).not.toHaveBeenCalled();
    fireEvent.keyDown(row, { key: 'Enter' }); // plain Enter still selects
    expect(onSelect).toHaveBeenCalledWith(2);
    expect(ipc.generate).toHaveBeenCalledTimes(1);
  } finally {
    delete (HTMLElement.prototype as { clientHeight?: number }).clientHeight;
  }
});

test('an answer with neither an id nor a problem is said', async () => {
  await start();
  await screen.findByText('Seedance 2.5');
  type('A dog runs.');
  ipc.generate.mockResolvedValue({ id: null, problem: null });
  await userEvent.click(screen.getByRole('button', { name: 'Generate' }));
  await waitFor(() => expect(useUi.getState().toast).toBe('That could not be saved. Try again.'));
});

test('a model that fails to load shows an error with Try again', async () => {
  ipc.models.mockRejectedValueOnce(new Error('boom'));
  await useComposer.getState().init();
  render(<Composer info={info} projectId={1} />);
  expect(screen.getByText('The model could not be loaded.')).toBeTruthy();
  ipc.models.mockResolvedValue([full]);
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByText('Seedance 2.5')).toBeTruthy();
  expect(screen.queryByText('The model could not be loaded.')).toBeNull();
});
