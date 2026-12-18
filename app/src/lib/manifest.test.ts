import { expect, test } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import cases from '../../../fixtures/composer_cases_v1.json';
import type { RefFile } from './ipc';
import type { Manifest, ModelView } from './manifest';
import { cellViews, effectiveMode, emptyDraft, normalize, picks, tagged, toRequest } from './manifest';

const manifest = seedance as unknown as Manifest;
const model: ModelView = { manifest, caps: ['return_last_frame', 'web_search'] };

function file(id: number, kind: string, duration_ms = 0): RefFile {
  return { id, hash: 'h' + id, kind, ext: 'x', name: `f${id}`, bytes: 1, width: 1, height: 1, duration_ms, thumb: null };
}
const img = (id: number) => file(id, 'image');
const vid = (id: number, ms = 0) => file(id, 'video', ms);
const aud = (id: number) => file(id, 'audio', 0);

type Case = {
  name: string;
  caps: string[];
  req: Parameters<typeof normalize>[2];
  ok?: { mode: string; params: Record<string, string | number | boolean> };
  problem?: string;
  message?: string;
};

test('every shared case holds, with the same code and the same sentence', () => {
  const list = cases as unknown as Case[];
  expect(list.length).toBe(36);
  for (const c of list) {
    const r = normalize(manifest, c.caps, c.req);
    if (c.ok) {
      expect(r, c.name).toEqual({ ok: c.ok });
    } else {
      expect(r, c.name).toEqual({ problem: { code: c.problem, message: c.message } });
    }
  }
});

test('the mode follows what is filled in', () => {
  const d = emptyDraft(manifest);
  expect(d.tab).toBe('create');
  expect(d.mode).toBe('refs');
  expect(effectiveMode(d)).toBe('text');
  expect(effectiveMode({ ...d, refs: [img(1)] })).toBe('refs');
  expect(effectiveMode({ ...d, mode: 'frames', refs: [img(1)] })).toBe('text'); // frames mode without a start frame
  expect(effectiveMode({ ...d, mode: 'frames', start: img(2) })).toBe('frames');
  expect(effectiveMode({ ...d, mode: 'frames', end: img(3) })).toBe('frames'); // an end frame is never dropped
  expect(effectiveMode({ ...d, tab: 'edit' })).toBe('edit');
});

test('Frames with only an end frame stops with start_missing; the ratio locks once either frame is set', () => {
  const d = { ...emptyDraft(manifest), mode: 'frames' as const, prompt: 'A dog runs.' };
  // neither frame: a text video, the ratio stays editable
  expect(cellViews(model, d).cells[1].locked).toBe(false);
  expect('req' in toRequest(model, d, 1) && (toRequest(model, d, 1) as { req: { mode: string } }).req.mode).toBe('text');
  // only the end frame: Generate says what is missing (Rust's own sentence), nothing is sent as text
  const endOnly = { ...d, end: img(8) };
  expect(picks(endOnly).map((p) => p.role)).toEqual(['end']);
  expect(normalize(manifest, model.caps, { mode: 'frames', prompt: 'x', params: {}, refs: [{ role: 'end', kind: 'image', duration_ms: 0 }] }))
    .toEqual({ problem: { code: 'start_missing', message: 'Add a start frame.' } });
  expect(toRequest(model, endOnly, 1)).toEqual({ problem: 'Add a start frame.' });
  expect(cellViews(model, endOnly).cells[1].locked).toBe(true);
  // the start frame alone locks too and sends
  expect(cellViews(model, { ...d, start: img(7) }).cells[1].locked).toBe(true);
  expect('req' in toRequest(model, { ...d, start: img(7) }, 1)).toBe(true);
});

test('an empty draft holds every parameter at its default', () => {
  expect(emptyDraft(manifest).params).toEqual({ duration: 10, aspect_ratio: '9:16', resolution: '480p', sound: true, return_last_frame: false, web_search: false });
});

test('cells come from the manifest and lock in frames and edit', () => {
  const d = emptyDraft(manifest);
  expect(cellViews(model, d).cells.map((c) => [c.param.label, c.text])).toEqual([['Duration', '10s'], ['Aspect ratio', '9:16'], ['Quality', '480p']]);
  const f = cellViews(model, { ...d, mode: 'frames', start: img(1) }).cells[1];
  expect([f.text, f.locked, f.lockHint]).toEqual(['Auto', true, 'Follows the frame or the source video']);
  const e = cellViews(model, { ...d, tab: 'edit' }).cells[1];
  expect([e.text, e.locked]).toEqual(['Auto', true]);
  expect(cellViews(model, d).cells[1].locked).toBe(false);
  expect(cellViews(model, { ...d, params: { ...d.params, duration: 'auto' } }).cells[0].text).toBe('Auto');
  expect(cellViews({ ...model, caps: [] }, d).more).toEqual([]);
  expect(cellViews(model, d).more.map((c) => c.param.id)).toEqual(['return_last_frame', 'web_search']);
  expect(cellViews(model, d).moreText).toBe('Default');
  expect(cellViews(model, { ...d, params: { ...d.params, web_search: true } }).moreText).toBe('1 on');
  expect(cellViews(model, d).prompt.map((c) => c.param.id)).toEqual(['sound']);
  const extra: ModelView = { ...model, manifest: { ...manifest, params: [...manifest.params, { id: 'style', label: 'Style', kind: 'enum', options: ['film', 'phone'], default: 'film', place: 'cell', presets: [] }] } };
  expect(cellViews(extra, emptyDraft(extra.manifest)).cells.slice(-1)[0].text).toBe('film'); // a new parameter needs no new screen code
});

test('tags and picks', () => {
  const d = { ...emptyDraft(manifest), refs: [img(1), vid(2), img(3), aud(4)] };
  expect(tagged(d).map((t) => t.tag)).toEqual(['Image1', 'Video1', 'Image2', 'Audio1']);
  expect(tagged(d).map((t) => t.role)).toEqual(['image', 'video', 'image', 'audio']);
  expect(picks({ ...d, tab: 'edit', source: vid(9) }).map((p) => p.role)).toEqual(['source', 'image', 'image']);
  expect(tagged({ ...d, tab: 'edit' }).map((t) => t.tag)).toEqual(['Image1', 'Image2']);
  expect(picks(d).map((p) => p.role)).toEqual(['image', 'video', 'image', 'audio']);
  expect(picks({ ...d, mode: 'frames', start: img(7), end: img(8) }).map((p) => [p.role, p.file.id])).toEqual([['start', 7], ['end', 8]]);
  expect(picks(emptyDraft(manifest))).toEqual([]);
  expect(toRequest(model, { ...d, prompt: '' }, 1)).toEqual({ problem: 'Write a prompt first.' });
});

test('toRequest sends what normalize accepts', () => {
  const d = { ...emptyDraft(manifest), refs: [img(1), img(3)], prompt: 'Hello @Image2' };
  expect(toRequest(model, d, 4)).toEqual({
    req: {
      project_id: 4, model: 'seedance-2.5', mode: 'refs', prompt: 'Hello @Image2',
      params: { duration: 10, aspect_ratio: '9:16', resolution: '480p', sound: true, return_last_frame: false, web_search: false },
      refs: [{ role: 'image', ref_id: 1 }, { role: 'image', ref_id: 3 }],
    },
  });
  const f = toRequest(model, { ...emptyDraft(manifest), mode: 'frames', start: img(5), prompt: 'x' }, 4);
  expect('req' in f && f.req.params.aspect_ratio).toBe('auto');
  expect(toRequest(model, { ...d, prompt: '@Image3' }, 4)).toEqual({ problem: 'The prompt mentions @Image3, but there is no such reference.' });
});
