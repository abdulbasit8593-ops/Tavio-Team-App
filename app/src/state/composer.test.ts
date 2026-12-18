import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { RefFile, Row } from '../lib/ipc';
import type { Manifest, ModelView } from '../lib/manifest';
import { cellViews, emptyDraft, toRequest } from '../lib/manifest';

const manifest = seedance as unknown as Manifest;
const model: ModelView = { manifest, caps: ['return_last_frame', 'web_search'] };

const ipc = vi.hoisted(() => ({ models: vi.fn(), refFiles: vi.fn() }));
vi.mock('../lib/ipc', () => ipc);

import { useComposer } from './composer';
import { useUi } from './ui';

function file(id: number, kind: string, duration_ms = 0): RefFile {
  return { id, hash: 'h' + id, kind, ext: 'x', name: `f${id}`, bytes: 1, width: 1, height: 1, duration_ms, thumb: null };
}
const img = (id: number) => file(id, 'image');
const vid = (id: number) => file(id, 'video', 5000);
const aud = (id: number) => file(id, 'audio', 3000);

function reset() {
  useComposer.setState({ model, draft: emptyDraft(manifest), flash: 0 });
}
const draft = () => useComposer.getState().draft;
const act = () => useComposer.getState();

beforeEach(() => {
  ipc.models.mockReset();
  ipc.refFiles.mockReset();
  localStorage.clear();
  useUi.setState({ toast: null });
  reset();
});
afterEach(() => {
  vi.useRealTimers();
});

test('removing a reference keeps the other mentions on their files', () => {
  act().addFiles([img(1), img(2)], 'refs');
  act().setPrompt('@Image1 hugs @Image2');
  act().removeRef(0);
  expect(draft().refs.map((f) => f.id)).toEqual([2]);
  expect(draft().prompt).toBe('@Image0 hugs @Image1');
  // the removed file's mention is bad, so Generate stops with the existing sentence
  expect(toRequest(model, draft(), 1)).toEqual({ problem: 'The prompt mentions @Image0, but there is no such reference.' });
  act().setPrompt('@Image1 hugs @Image1');
  expect('req' in toRequest(model, draft(), 1)).toBe(true);

  reset();
  act().addFiles([img(1)], 'refs');
  act().setPrompt('@Image1 waves');
  act().removeRef(0);
  expect(draft().prompt).toBe('@Image0 waves');
  expect(toRequest(model, draft(), 1)).toEqual({ problem: 'The prompt mentions @Image0, but there is no such reference.' });
});

test('removing a reference renumbers only its own kind', () => {
  act().addFiles([img(1), vid(2), img(3), vid(4)], 'refs');
  act().setPrompt('@Image2 @Video1 @Video2');
  act().removeRef(1); // the first video
  expect(draft().prompt).toBe('@Image2 @Video0 @Video1');
  expect(draft().refs.map((f) => f.id)).toEqual([1, 3, 4]);
});

test('files go where the mode expects them', () => {
  // References: 30 images then one more
  expect(act().addFiles(Array.from({ length: 30 }, (_, i) => img(i + 1)), 'refs')).toBeNull();
  expect(act().addFiles([img(99)], 'auto')).toBe('That is the limit: 30 images for one video.');
  expect(draft().refs.length).toBe(30);
  // files after a refusal are still tried
  expect(act().addFiles([img(98), vid(100)], 'auto')).toBe('That is the limit: 30 images for one video.');
  expect(draft().refs[draft().refs.length - 1].id).toBe(100);

  // Frames + auto
  reset();
  act().setMode('frames');
  expect(act().addFiles([img(1), img(2)], 'auto')).toBeNull();
  expect([draft().start?.id, draft().end?.id]).toEqual([1, 2]);
  expect(act().addFiles([img(3)], 'auto')).toBe('Both frames are set. Remove one first.');
  expect(act().addFiles([vid(4)], 'auto')).toBe('Frames take images only.');
  act().clearSlot('start');
  expect(act().addFiles([img(5)], 'auto')).toBeNull();
  expect(draft().start?.id).toBe(5);

  // Edit + auto
  reset();
  act().setTab('edit');
  expect(act().addFiles([vid(1), img(2), aud(3)], 'auto')).toBe('Edit video takes one source video and reference images.');
  expect(draft().source?.id).toBe(1);
  expect(draft().refs.map((f) => f.id)).toEqual([2]);
  expect(act().addFiles([vid(7)], 'auto')).toBe('Edit video takes one source video and reference images.');
  expect(draft().source?.id).toBe(1);

  // explicit slots
  reset();
  expect(act().addFiles([vid(1)], 'start')).toBe('A frame must be an image.');
  expect(act().addFiles([img(1)], 'source')).toBe('The source must be a video.');
  expect(act().addFiles([vid(1), img(2)], 'end')).toBe('Only one file fits here, so the first was used.'); // the first image fills it
  expect(act().addFiles([img(8)], 'end')).toBeNull();
  expect(act().addFiles([img(2)], 'end')).toBeNull();
  expect(draft().end?.id).toBe(2);
  expect(act().addFiles([vid(3)], 'source')).toBeNull();
  expect(act().addFiles([vid(4)], 'source')).toBeNull(); // replaces
  expect(draft().source?.id).toBe(4);
  act().clearSlot('source');
  expect(draft().source).toBeNull();
});

test('updateFile replaces the file wherever it sits', () => {
  act().addFiles([img(1)], 'refs');
  act().addFiles([img(2)], 'start');
  act().addFiles([vid(3)], 'source');
  act().updateFile({ ...img(1), width: 640 });
  act().updateFile({ ...img(2), width: 641 });
  act().updateFile({ ...vid(3), duration_ms: 9000 });
  expect([draft().refs[0].width, draft().start!.width, draft().source!.duration_ms]).toEqual([640, 641, 9000]);
});

test('reuse brings back what the row holds and keeps the rest', () => {
  act().setParam('aspect_ratio', '16:9');
  act().setPrompt('old');
  const row = {
    id: 1, mode: 'frames', prompt: 'new prompt', duration_ms: 0, resolution: 1,
    params_json: '{"duration":"auto","aspect_ratio":"auto","resolution":"720p","sound":false}',
    refs: [{ role: 'start', ord: 0, file: img(10) }, { role: 'end', ord: 0, file: img(11) }],
  } as unknown as Row;
  act().loadFrom(row);
  expect(draft().tab).toBe('create');
  expect(draft().mode).toBe('frames');
  expect([draft().start?.id, draft().end?.id, draft().source]).toEqual([10, 11, null]);
  expect(draft().prompt).toBe('new prompt');
  expect(draft().params).toMatchObject({ duration: 'auto', aspect_ratio: '16:9', resolution: '720p', sound: false });
  expect(act().flash).toBe(1);

  // a phase 1 row
  const old = { id: 2, mode: 'refs', prompt: 'p1', duration_ms: 8000, resolution: 0, params_json: '{"seed":1}', refs: [] } as unknown as Row;
  act().loadFrom(old);
  expect(draft().mode).toBe('refs');
  expect(draft().prompt).toBe('p1');
  expect(draft().start).toBeNull();
  expect(draft().params).toMatchObject({ duration: 8, aspect_ratio: '16:9', resolution: '480p', sound: false });
  expect(draft().params).not.toHaveProperty('seed');
  expect(act().flash).toBe(2);

  const edit = {
    id: 3, mode: 'edit', prompt: 'e', duration_ms: 0, resolution: 1, params_json: '{}',
    refs: [{ role: 'source', ord: 0, file: vid(20) }, { role: 'image', ord: 0, file: img(21) }, { role: 'image', ord: 1, file: img(22) }],
  } as unknown as Row;
  act().loadFrom(edit);
  expect(draft().tab).toBe('edit');
  expect([draft().source?.id, draft().refs.map((f) => f.id)]).toEqual([20, [21, 22]]);
  const text = { id: 4, mode: 'text', prompt: 't', duration_ms: 0, resolution: 1, params_json: '{}', refs: [] } as unknown as Row;
  act().loadFrom(text);
  expect([draft().tab, draft().mode]).toEqual(['create', 'refs']);
});

test('reuse restores an Auto ratio unless the row was made in a mode that locks the ratio', () => {
  const row = (mode: string) =>
    ({ id: 7, mode, prompt: 'p', duration_ms: 0, resolution: 1, params_json: '{"aspect_ratio":"auto"}', refs: [] }) as unknown as Row;
  act().setParam('aspect_ratio', '16:9');
  act().loadFrom(row('text'));
  expect(draft().params.aspect_ratio).toBe('auto');
  act().setParam('aspect_ratio', '16:9');
  act().loadFrom(row('refs'));
  expect(draft().params.aspect_ratio).toBe('auto');
  // frames and edit lock the ratio to Auto: the stored value says nothing the editor chose, so the composer keeps its own
  act().setParam('aspect_ratio', '1:1');
  act().loadFrom(row('frames'));
  expect(draft().params.aspect_ratio).toBe('1:1');
  act().loadFrom(row('edit'));
  expect(draft().params.aspect_ratio).toBe('1:1');
  expect(useUi.getState().toast).toBeNull();
});

test('the draft is saved after 300 ms with ids only', () => {
  vi.useFakeTimers();
  act().setPrompt('hello');
  act().addFiles([img(1)], 'refs');
  expect(localStorage.getItem('takes.draft')).toBeNull();
  vi.advanceTimersByTime(299);
  expect(localStorage.getItem('takes.draft')).toBeNull();
  vi.advanceTimersByTime(2);
  const saved = JSON.parse(localStorage.getItem('takes.draft')!);
  expect(saved.prompt).toBe('hello');
  expect(saved.refs).toEqual([1]);
});

test('the draft survives a restart and drops files that are gone', async () => {
  localStorage.setItem('takes.draft', JSON.stringify({
    tab: 'create', mode: 'frames', refs: [1, 2], start: 3, end: 4, source: null, prompt: 'kept',
    params: { duration: 'auto', resolution: '720p', nonsense: 1 },
  }));
  ipc.models.mockResolvedValue([model]);
  ipc.refFiles.mockResolvedValue([img(2), img(3)]);
  useComposer.setState({ model: null, draft: emptyDraft(manifest) });
  await act().init();
  expect(ipc.refFiles).toHaveBeenCalledWith([1, 2, 3, 4]);
  expect(act().model).toEqual(model);
  expect(draft().mode).toBe('frames');
  expect(draft().refs.map((f) => f.id)).toEqual([2]);
  expect([draft().start?.id, draft().end]).toEqual([3, null]);
  expect(draft().prompt).toBe('kept');
  expect(draft().params).toMatchObject({ duration: 'auto', resolution: '720p', aspect_ratio: '9:16' });
  expect(draft().params).not.toHaveProperty('nonsense');
});

test('a damaged saved draft or a failing call leaves an empty draft and a message', async () => {
  localStorage.setItem('takes.draft', '"junk"');
  ipc.models.mockResolvedValue([model]);
  useComposer.setState({ model: null, draft: emptyDraft(manifest) });
  await act().init();
  expect(draft()).toEqual(emptyDraft(manifest));

  ipc.models.mockRejectedValue(new Error('boom'));
  useComposer.setState({ model: null });
  await act().init();
  expect(act().model).toBeNull();
  expect(useUi.getState().toast).toBe('Could not load the model.');

  ipc.models.mockResolvedValue([model]);
  ipc.refFiles.mockRejectedValue(new Error('boom'));
  localStorage.setItem('takes.draft', JSON.stringify({ tab: 'create', mode: 'refs', refs: [1], prompt: 'p', params: {} }));
  await act().init();
  expect(draft().refs).toEqual([]);
  expect(draft().prompt).toBe('p');
  expect(useUi.getState().toast).toBe('Could not bring back the saved files.');
});

test('removing a reference hidden by frames mode still renumbers its mentions', () => {
  act().addFiles([img(1), img(2)], 'refs');
  act().setPrompt('@Image1 @Image2');
  act().setMode('frames');
  act().removeRef(0);
  expect(draft().prompt).toBe('@Image0 @Image1');
});

test('reuse restores every setting the row holds and says when one cannot be', () => {
  const row = (params: string, extra: Partial<Row> = {}) =>
    ({ id: 5, mode: 'text', prompt: 'p', duration_ms: 0, resolution: 1, params_json: params, refs: [], ...extra }) as unknown as Row;
  act().loadFrom(row('{"web_search":true,"return_last_frame":true,"seed":4}'));
  expect(draft().params).toMatchObject({ web_search: true, return_last_frame: true });
  expect(useUi.getState().toast).toBeNull();

  act().loadFrom(row('{"resolution":"1080p","duration":99,"web_search":true}'));
  expect(draft().params).toMatchObject({ resolution: '720p', web_search: true }) // the composer's own value stays;
  expect(useUi.getState().toast).toBe('Some settings of that video are not available now, so the composer kept its own.');

  useUi.setState({ toast: null });
  useComposer.setState({ model: { ...model, caps: [] } });
  act().setParam('web_search', false);
  act().loadFrom(row('{"web_search":true}'));
  expect(draft().params.web_search).toBe(false);
  expect(useUi.getState().toast).toContain('not available now');
});

test('a model as the app sends it (Rust None as null) works like one without those fields', async () => {
  // The Rust side writes every unset Option as null; the rules and the controls test for "absent".
  const wire = JSON.parse(JSON.stringify(model), (_k, v) => v);
  for (const p of wire.manifest.params) {
    for (const k of ['min', 'max', 'unit', 'hint', 'needs', 'lock']) if (!(k in p)) p[k] = null;
  }
  for (const i of wire.manifest.inputs) {
    for (const k of ['mention', 'hint', 'requires', 'max_total_ms', 'total_label', 'min_ms', 'max_ms']) if (!(k in i)) i[k] = null;
  }
  ipc.models.mockResolvedValue([wire]);
  useComposer.setState({ model: null, draft: emptyDraft(manifest) });
  await act().init();
  expect(act().model).toEqual(model);
  const v = cellViews(act().model!, draft());
  expect(v.cells.map((c) => c.param.id)).toEqual(['duration', 'aspect_ratio', 'resolution']);
  expect(v.prompt.map((c) => c.param.id)).toEqual(['sound']);
});

test('on the Edit tab a refs drop takes images only', () => {
  useComposer.setState({ draft: { ...useComposer.getState().draft, tab: 'edit' } });
  const refusal = act().addFiles([img(1), vid(2)], 'refs');
  expect(refusal).toBe('Edit video takes one source video and reference images.');
  expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([1]);
});
