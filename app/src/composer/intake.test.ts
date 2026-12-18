import { beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, RefFile } from '../lib/ipc';
import type { Manifest } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;

const ipc = vi.hoisted(() => ({ refAddPaths: vi.fn(), refAddBytes: vi.fn(), refSetProbe: vi.fn() }));
vi.mock('../lib/ipc', () => ipc);
const probe = vi.hoisted(() => ({ probeMedia: vi.fn() }));
vi.mock('./probe', () => probe);
const dialog = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => dialog);

import { useComposer } from '../state/composer';
import { useUi } from '../state/ui';
import { EXTENSIONS, pickFiles, takePaths, takePasted, targetAt } from './intake';

function file(id: number, kind: 'image' | 'video' | 'audio' = 'image', extra: Partial<RefFile> = {}): RefFile {
  const ext = { image: 'png', video: 'mp4', audio: 'mp3' }[kind];
  return { id, hash: `h${id}`, kind, ext, name: `f${id}.${ext}`, bytes: 1, width: 0, height: 0, duration_ms: 0, thumb: null, ...extra };
}
const NOT_SUPPORTED = 'That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio.';

beforeEach(() => {
  for (const f of [...Object.values(ipc), ...Object.values(probe), ...Object.values(dialog)]) f.mockReset();
  useUi.setState({ toast: null });
  useComposer.setState({ draft: emptyDraft(manifest) });
});

test('a bad file does not sink the good ones', async () => {
  ipc.refAddPaths.mockResolvedValue([
    { name: 'a.png', file: file(1), error: null },
    { name: 'notes.txt', file: null, error: NOT_SUPPORTED },
    { name: 'b.jpg', file: file(2), error: null },
  ]);
  await takePaths(info, ['a.png', 'notes.txt', 'b.jpg'], 'auto');
  expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([1, 2]);
  expect(useUi.getState().toast).toMatch(/not supported/);
});

test("a file's own error is said before the composer's refusal", async () => {
  ipc.refAddPaths.mockResolvedValue([
    { name: 'a.mp4', file: file(1, 'video', { duration_ms: 5 }), error: null },
    { name: 'big.png', file: null, error: 'That file is too large. The limit is 200 MB.' },
  ]);
  useComposer.setState({ draft: { ...emptyDraft(manifest), mode: 'frames' } });
  await takePaths(info, ['a.mp4', 'big.png'], 'auto'); // frames take images only: a second refusal
  expect(useUi.getState().toast).toBe('That file is too large. The limit is 200 MB.');
});

test("the composer's refusal is said when every file was read", async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.mp4', file: file(1, 'video', { duration_ms: 5 }), error: null }]);
  useComposer.setState({ draft: { ...emptyDraft(manifest), mode: 'frames' } });
  await takePaths(info, ['a.mp4'], 'auto');
  expect(useUi.getState().toast).toBe('Frames take images only.');
});

test('nothing is said when every file is taken', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.png', file: file(1), error: null }]);
  await takePaths(info, ['a.png'], 'refs');
  expect(useUi.getState().toast).toBeNull();
});

test('a failed intake call is told in one sentence', async () => {
  ipc.refAddPaths.mockRejectedValue('boom');
  await takePaths(info, ['a.png'], 'auto');
  expect(useUi.getState().toast).toBe('Could not add the files.');
  expect(useComposer.getState().draft.refs).toEqual([]);
});

test('a dropped file goes to the slot under the pointer', () => {
  document.body.innerHTML = '<div id="composer"><div data-drop="end"><span id="x"></span></div><p id="y"></p></div>';
  expect(targetAt(document.getElementById('x'))).toBe('end');
  expect(targetAt(document.getElementById('y'))).toBe('auto');
  expect(targetAt(null)).toBe('auto');
});

test('a video is probed and its length is stored', async () => {
  const added = file(7, 'video');
  ipc.refAddPaths.mockResolvedValue([{ name: 'v.mp4', file: added, error: null }]);
  probe.probeMedia.mockResolvedValue({ width: 720, height: 1280, duration_ms: 8000, thumb: new Uint8Array([1, 2, 3]) });
  const stored = { ...added, width: 720, height: 1280, duration_ms: 8000, thumb: 'abc' };
  ipc.refSetProbe.mockResolvedValue(stored);
  await takePaths(info, ['v.mp4'], 'auto');
  expect(probe.probeMedia).toHaveBeenCalledWith('http://media.localhost/ref/h7.mp4', 'video');
  expect(ipc.refSetProbe).toHaveBeenCalledWith(7, 720, 1280, 8000, [1, 2, 3]);
  expect(useComposer.getState().draft.refs[0]).toEqual(stored);
});

test('an audio clip sends its length and no picture', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.mp3', file: file(3, 'audio'), error: null }]);
  probe.probeMedia.mockResolvedValue({ width: 0, height: 0, duration_ms: 4200, thumb: null });
  ipc.refSetProbe.mockResolvedValue(file(3, 'audio', { duration_ms: 4200 }));
  await takePaths(info, ['a.mp3'], 'auto');
  expect(ipc.refSetProbe).toHaveBeenCalledWith(3, 0, 0, 4200, null);
});

test('a probe with zeros is not sent; an image is not probed', async () => {
  ipc.refAddPaths.mockResolvedValue([
    { name: 'v.mp4', file: file(1, 'video'), error: null },
    { name: 'i.png', file: file(2), error: null },
  ]);
  probe.probeMedia.mockResolvedValue({ width: 0, height: 0, duration_ms: 0, thumb: null });
  await takePaths(info, ['v.mp4', 'i.png'], 'auto');
  expect(probe.probeMedia).toHaveBeenCalledTimes(1);
  expect(ipc.refSetProbe).not.toHaveBeenCalled();
  expect(useUi.getState().toast).toBeNull();
});

test('a file that already has its length is not probed again', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'v.mp4', file: file(1, 'video', { duration_ms: 5000, width: 1, height: 1 }), error: null }]);
  await takePaths(info, ['v.mp4'], 'auto');
  expect(probe.probeMedia).not.toHaveBeenCalled();
});

test('a failing probe store is told, and the file stays', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'v.mp4', file: file(1, 'video'), error: null }]);
  probe.probeMedia.mockResolvedValue({ width: 1, height: 1, duration_ms: 1000, thumb: null });
  ipc.refSetProbe.mockRejectedValue('no');
  await takePaths(info, ['v.mp4'], 'auto');
  expect(useUi.getState().toast).toBe('Could not read the length of that file.');
  expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([1]);
});

test('pasted files are sent as bytes, one by one, then taken in', async () => {
  ipc.refAddBytes.mockImplementation(async (name: string) => file(name === 'image.png' ? 4 : 5));
  const a = new File([new Uint8Array([1])], 'image.png', { type: 'image/png' });
  const b = new File([new Uint8Array([2])], 'shot.png', { type: 'image/png' });
  await takePasted(info, [a, b], 'auto');
  expect(ipc.refAddBytes.mock.calls.map((c) => c[0])).toEqual(['image.png', 'shot.png']);
  expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([4, 5]);
});

test('a too-large or wrong-type paste is refused before it is read', async () => {
  const big = new File([new Uint8Array([1])], 'big.png', { type: 'image/png' });
  Object.defineProperty(big, 'size', { value: 200 * 1024 * 1024 + 1 });
  const text = new File([new Uint8Array([1])], 'notes.txt', { type: 'text/plain' });
  const empty = new File([], 'e.png', { type: 'image/png' });
  const reads = [big, text, empty].map((f) => vi.spyOn(f, 'arrayBuffer'));
  await takePasted(info, [big], 'auto');
  expect(useUi.getState().toast).toBe('That file is too large. The limit is 200 MB.');
  await takePasted(info, [text], 'auto');
  expect(useUi.getState().toast).toBe(NOT_SUPPORTED);
  await takePasted(info, [empty], 'auto');
  expect(useUi.getState().toast).toBe('That file is empty.');
  reads.forEach((r) => expect(r).not.toHaveBeenCalled());
  expect(ipc.refAddBytes).not.toHaveBeenCalled();
});

test('a nameless pasted image is accepted by its type', async () => {
  ipc.refAddBytes.mockResolvedValue(file(6));
  await takePasted(info, [new File([new Uint8Array([1])], 'clip', { type: 'image/png' })], 'auto');
  expect(ipc.refAddBytes).toHaveBeenCalledTimes(1);
});

test('a refused paste says the refusal', async () => {
  ipc.refAddBytes.mockRejectedValue(NOT_SUPPORTED);
  await takePasted(info, [new File([new Uint8Array([1])], 'x.bin')], 'auto');
  expect(useUi.getState().toast).toBe(NOT_SUPPORTED);
});

test("the picker asks the dialog for the kind's extensions and returns [] when cancelled", async () => {
  dialog.open.mockResolvedValueOnce(null);
  expect(await pickFiles('image', true)).toEqual([]);
  expect(dialog.open).toHaveBeenCalledWith({ multiple: true, directory: false, filters: [{ name: 'Images', extensions: EXTENSIONS.image }] });
  dialog.open.mockResolvedValueOnce('C:\\a.mp4');
  expect(await pickFiles('video', false)).toEqual(['C:\\a.mp4']);
  dialog.open.mockResolvedValueOnce(['a', 'b']);
  expect(await pickFiles('audio', true)).toEqual(['a', 'b']);
  expect(EXTENSIONS).toEqual({ image: ['png', 'jpg', 'jpeg', 'webp'], video: ['mp4', 'mov', 'webm'], audio: ['mp3', 'wav', 'm4a'] });
});
