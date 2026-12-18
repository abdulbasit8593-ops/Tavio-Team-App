import { bustKey, mediaUrl, refStill, refThumbUrl, refUrl } from './mediaUrl';
import type { AppInfo } from './ipc';

const info = { scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:5000/tok', default_transport: 'scheme', mode: 'local' } as AppInfo;
const hex = 'ab'.repeat(16);

test('urls', () => {
  expect(mediaUrl(info, 'poster', hex)).toBe(`http://media.localhost/poster/${hex}.webp`);
  expect(mediaUrl(info, 'proxy', hex, 'loopback', 7)).toBe(`http://127.0.0.1:5000/tok/proxy/${hex}.mp4?o=7`);
});

test('bust keys: a boolean busts per video, a number per run and video', () => {
  expect(bustKey(undefined, 9)).toBeUndefined();
  expect(bustKey(false, 9)).toBeUndefined();
  expect(bustKey(true, 9)).toBe(9);
  expect(bustKey(1700000000000, 9)).toBe('1700000000000-9');
  expect(mediaUrl(info, 'poster', hex, 'scheme', bustKey(5, 9))).toBe(`http://media.localhost/poster/${hex}.webp?o=5-9`);
});

test('reference urls', () => {
  expect(refUrl(info, { hash: hex, ext: 'png' })).toBe(`http://media.localhost/ref/${hex}.png`);
  expect(refUrl(info, { hash: hex, ext: 'mp4' }, 'loopback')).toBe(`http://127.0.0.1:5000/tok/ref/${hex}.mp4`);
  expect(refThumbUrl(info, { thumb: hex })).toBe(`http://media.localhost/poster/${hex}.webp`);
  expect(refThumbUrl(info, { thumb: null })).toBeNull();
});

test('a reference still: the thumbnail, else the image itself, else nothing', () => {
  const f = { kind: 'image', hash: hex, ext: 'png', thumb: null as string | null };
  expect(refStill(info, { ...f, thumb: 'cd'.repeat(16) })).toBe(`http://media.localhost/poster/${'cd'.repeat(16)}.webp`);
  expect(refStill(info, f)).toBe(`http://media.localhost/ref/${hex}.png`);
  expect(refStill(info, { ...f, kind: 'video', ext: 'mp4' })).toBeNull();
  expect(refStill(info, { ...f, kind: 'audio', ext: 'mp3' })).toBeNull();
});
