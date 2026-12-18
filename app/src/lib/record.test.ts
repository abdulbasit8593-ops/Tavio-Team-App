import { expect, test } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { RefFile, RefUse, Row } from './ipc';
import type { Manifest } from './manifest';
import { MODE_LABEL, failLong, failReason, failShort, failText, metaTags, moreTags, readSettings, refName } from './record';

const anyFile: RefFile = { id: 1, hash: 'h', kind: 'image', ext: 'png', name: 'a.png', bytes: 1, width: 1, height: 1, duration_ms: 0, thumb: null };

function row(over: Partial<Row>): Row {
  return {
    id: 1, project_id: 1, created_at: 1000, status: 2, progress: 100, mode: 'text', prompt: 'p', params_json: '{}',
    width: 0, height: 0, duration_ms: 0, resolution: 0, has_audio: false, downloaded: false, error_code: null, error_reason: null,
    poster: null, preview: null, proxy: null, model: 'm', download_path: null, refs: [], ...over,
  };
}

test('settings survive old and broken JSON', () => {
  expect(readSettings(row({ params_json: '{"seed":3}', resolution: 1, duration_ms: 8000, mode: 'text' }))).toEqual({ duration: 8, aspect_ratio: null, resolution: '720p', sound: null, mode: 'text' });
  expect(readSettings(row({ params_json: 'not json', resolution: 0, duration_ms: 0, mode: 'refs' })).resolution).toBe('480p');
  expect(metaTags(row({ params_json: '{"duration":"auto","aspect_ratio":"auto","resolution":"480p","sound":false}', mode: 'edit' }), true)).toEqual(['480p', 'Auto', 'Auto', 'No sound', 'Video edit']);
  expect(refName({ role: 'image', ord: 1, file: anyFile })).toBe('@Image2');
  expect(refName({ role: 'start', ord: 0, file: anyFile })).toBe('Start frame');
  expect(failText(row({ error_code: 'content_policy', error_reason: 'real_person' })).short).toBe('Refused');
  expect(failText(row({ error_code: 'weird', error_reason: null })).short).toBe('Failed');
});

test('a field of the wrong type counts as missing', () => {
  const s = readSettings(row({ params_json: '{"duration":"x","aspect_ratio":3,"resolution":"","sound":"yes"}', resolution: 9, duration_ms: 0 }));
  expect(s).toEqual({ duration: null, aspect_ratio: null, resolution: null, sound: null, mode: 'text' });
  expect(readSettings(row({ params_json: '[]' })).duration).toBeNull();
  expect(readSettings(row({ params_json: 'null' })).duration).toBeNull();
  expect(readSettings(row({ params_json: '{"duration":10,"sound":true}' }))).toMatchObject({ duration: 10, sound: true });
});

test('tags: short form, full form and unknown parts left out', () => {
  const r = row({ params_json: '{"duration":10,"aspect_ratio":"9:16","resolution":"480p","sound":true}', mode: 'refs' });
  expect(metaTags(r, false)).toEqual(['480p', '10s', '9:16']);
  expect(metaTags(r, true)).toEqual(['480p', '10s', '9:16', 'Sound on', 'From references']);
  expect(metaTags(row({ params_json: '{}', resolution: 9, mode: 'zzz' }), true)).toEqual([]);
  expect(MODE_LABEL).toEqual({ refs: 'From references', frames: 'From frames', text: 'Text only', edit: 'Video edit' });
});

test('reference names', () => {
  const u = (role: string, ord: number): RefUse => ({ role, ord, file: anyFile });
  expect(refName(u('video', 1))).toBe('@Video2');
  expect(refName(u('audio', 0))).toBe('@Audio1');
  expect(refName(u('end', 0))).toBe('End frame');
  expect(refName(u('source', 0))).toBe('Source video');
});

test('failure sentences: one long sentence per reason byte, the same for a row and a tile', () => {
  const refused = 'The request was refused. Change the prompt or the files and try again.';
  expect(failText(row({ error_code: 'content_policy', error_reason: 'real_person' }))).toEqual({ short: 'Refused', long: failLong(4) });
  expect(failText(row({ error_code: 'content_policy', error_reason: 'other' }))).toEqual({ short: 'Refused', long: refused });
  expect(failText(row({ error_code: 'timeout', error_reason: 'timeout' }))).toEqual({
    short: 'Timed out', long: 'The video took too long and was stopped. Try again.',
  });
  expect(failText(row({ error_code: null }))).toEqual({ short: 'Failed', long: 'This video could not be made. Try again.' });
  // the reason byte of a row is the one Rust writes to the tile index (1 refused, 2 timed out, 3 other)
  expect([failReason(row({ error_code: 'content_policy' })), failReason(row({ error_code: 'timeout' })), failReason(row({ error_code: 'x' }))]).toEqual([1, 2, 3]);
  expect([1, 2, 3].map(failLong)).toEqual([refused, 'The video took too long and was stopped. Try again.', 'This video could not be made. Try again.']);
  expect(failLong(0)).toBe('This video could not be made.');
  expect(failLong(9)).toBe(failLong(0)); // an unknown byte reads as none
});

test('the More settings that were on are tags, named by the manifest', () => {
  const params = (seedance as unknown as Manifest).params;
  expect(moreTags(row({ params_json: '{"return_last_frame":true,"web_search":true}' }), params)).toEqual(['Save the last frame', 'Web search']);
  expect(moreTags(row({ params_json: '{"return_last_frame":false,"web_search":true}' }), params)).toEqual(['Web search']);
  expect(moreTags(row({ params_json: '{"web_search":"yes","sound":true}' }), params)).toEqual([]); // not a true bool; not a More setting
  expect(moreTags(row({ params_json: 'broken' }), params)).toEqual([]);
});

test('real person and cancelled reasons, and the server rule sentence', () => {
  expect(failReason({ status: 3, error_code: 'content_policy', error_reason: 'real_person' })).toBe(4);
  expect(failReason({ status: 3, error_code: 'content_policy', error_reason: 'copyright' })).toBe(1);
  expect(failReason({ status: 4, error_code: null, error_reason: null })).toBe(5);
  expect(failLong(4)).toBe('A reference looks like a real person. Use a different picture and try again.');
  expect(failShort(5)).toBe('Cancelled');
  expect(failText(row({ status: 3, error_code: 'rejected', error_reason: 'Prompts over 2000 characters are not allowed.' })).long).toBe(
    'Prompts over 2000 characters are not allowed.');
  expect(failText(row({ status: 3, error_code: 'rejected', error_reason: null })).long).toBe('This video could not be made. Try again.');
});
