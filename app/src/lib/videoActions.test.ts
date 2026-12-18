import { act } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { Row } from './ipc';
import type { Manifest } from './manifest';
import { emptyDraft } from './manifest';

const ipc = vi.hoisted(() => ({ rows: vi.fn(), download: vi.fn(), showInFolder: vi.fn() }));
vi.mock('./ipc', () => ipc);

import { clearRows } from './rowCache';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import { downloadVideo, reuseVideo } from './videoActions';

const manifest = seedance as unknown as Manifest;
const SAVED = 'C:\\Temp\\Downloads\\Tavio Generator\\Clinic story\\2026-11-12_1432_g1a.mp4';

function row(over: Partial<Row>): Row {
  return {
    id: 9, project_id: 1, created_at: 1_700_000_000, status: 2, progress: 100, mode: 'refs', prompt: 'A cat', params_json: '{}',
    width: 720, height: 1280, duration_ms: 10_000, resolution: 1, has_audio: true, downloaded: false, error_code: null, error_reason: null,
    poster: null, preview: null, proxy: null, model: 'seedance-2.5', download_path: null, refs: [],
    ...over,
  };
}

const refresh = vi.fn().mockResolvedValue(undefined);

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  clearRows();
  refresh.mockClear();
  useHistory.setState({ refresh });
  useUi.setState({ toast: null, toastAction: null });
  useComposer.setState({ model: { manifest, caps: [] }, draft: { ...emptyDraft(manifest), prompt: 'what I was typing' }, flash: 0 });
});
afterEach(() => {
  vi.restoreAllMocks();
});

test('a download says where it went and offers Show in folder for that video', async () => {
  ipc.download.mockResolvedValue(SAVED);
  ipc.showInFolder.mockResolvedValue(undefined);
  await downloadVideo(9);
  expect(ipc.download).toHaveBeenCalledWith(9);
  expect(useUi.getState().toast).toBe('Saved to C:\\Temp\\Downloads\\Tavio Generator\\Clinic story');
  expect(refresh).toHaveBeenCalledWith([9]);
  const action = useUi.getState().toastAction;
  expect(action?.label).toBe('Show in folder');
  await act(async () => { action!.run(); });
  expect(ipc.showInFolder).toHaveBeenCalledTimes(1);
  expect(ipc.showInFolder).toHaveBeenCalledWith(9);
});

test('Show in folder that cannot open the folder says why', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.download.mockResolvedValue(SAVED);
  ipc.showInFolder.mockRejectedValue('The downloaded file is not there any more. Download it again.');
  await downloadVideo(9);
  await act(async () => { useUi.getState().toastAction!.run(); });
  expect(useUi.getState().toast).toBe('The downloaded file is not there any more. Download it again.');
  expect(useUi.getState().toastAction).toBeNull();
});

test('a second download of the same video while the first runs is ignored; another video goes at once', async () => {
  let finish!: (p: string) => void;
  ipc.download.mockReturnValueOnce(new Promise<string>((r) => { finish = r; }));
  const first = downloadVideo(9);
  await downloadVideo(9);
  expect(ipc.download).toHaveBeenCalledTimes(1);
  ipc.download.mockResolvedValueOnce('D:\\dl\\Tavio Generator\\P\\2026-11-12_1432_g2.mp4');
  await downloadVideo(10);
  expect(ipc.download).toHaveBeenCalledTimes(2);
  expect(ipc.download).toHaveBeenLastCalledWith(10);
  finish(SAVED);
  await first;
  // once it is done the same video can be downloaded again
  ipc.download.mockResolvedValueOnce(SAVED);
  await downloadVideo(9);
  expect(ipc.download).toHaveBeenCalledTimes(3);
});

test('a refused download shows the sentence and offers nothing', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.download.mockRejectedValue('Only finished videos can be downloaded.');
  await downloadVideo(9);
  expect(useUi.getState().toast).toBe('Only finished videos can be downloaded.');
  expect(useUi.getState().toastAction).toBeNull();
  ipc.download.mockRejectedValue(new Error('no string'));
  await downloadVideo(9);
  expect(useUi.getState().toast).toBe('Could not save this video.');
});

test('reuse reads a row it does not have yet and puts it into the composer', async () => {
  ipc.rows.mockResolvedValue([row({ id: 4, prompt: 'Make a dog run' })]);
  await reuseVideo(4);
  expect(ipc.rows).toHaveBeenCalledWith([4]);
  expect(useComposer.getState().draft.prompt).toBe('Make a dog run');
  expect(useUi.getState().toast).toBe('Prompt and settings are back in the composer.');
});

test('a row that cannot be read is said, and the composer keeps what was there', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.rows.mockRejectedValue('boom');
  await reuseVideo(4);
  expect(useUi.getState().toast).toBe('Could not put this video back in the composer.');
  expect(useComposer.getState().draft.prompt).toBe('what I was typing');
});
