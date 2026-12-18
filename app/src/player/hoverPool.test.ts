import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { HoverPool } from './hoverPool';
import type { HoverTarget } from './hoverPool';

const t = (key: number, url: string | null = `http://x/${key}.mp4`): HoverTarget => ({ key, rect: { x: 0, y: 0, w: 100, h: 178 }, url: async () => url });

let layer: HTMLElement;
let pool: HoverPool;

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(() => Promise.resolve());
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, 'load').mockImplementation(() => {});
  layer = document.createElement('div');
  document.body.appendChild(layer);
  pool = new HoverPool(layer);
});

afterEach(() => {
  pool.dispose();
  layer.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test('leaving before 100 ms touches no video', async () => {
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(99);
  pool.leave(1);
  await vi.advanceTimersByTimeAsync(500);
  expect(layer.querySelectorAll('video').length).toBe(0);
});

test('never more than two videos', async () => {
  for (const k of [1, 2, 3, 4]) { pool.enter(t(k)); await vi.advanceTimersByTimeAsync(100); }
  expect(layer.querySelectorAll('video').length).toBe(2);
});

test('hidden until the first frame, then reported', async () => {
  const seen: number[] = [];
  pool.onFirstFrame = (key) => seen.push(key);
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(100);
  const v = layer.querySelector('video')!;
  expect(v.style.opacity).toBe('0');
  v.dispatchEvent(new Event('playing'));
  expect(v.style.opacity).toBe('1');
  expect(seen).toEqual([1]);
});

test('leave releases the file', async () => {
  pool.enter(t(1));
  await vi.advanceTimersByTimeAsync(100);
  const v = layer.querySelector('video')!;
  pool.leave(1);
  expect(v.getAttribute('src')).toBeNull();
  expect(v.style.opacity).toBe('0');
});

test('a tile without a preview is skipped', async () => {
  pool.enter(t(1, null));
  await vi.advanceTimersByTimeAsync(100);
  expect(layer.querySelectorAll('video').length).toBe(0);
});

test('leaving while the url resolves cancels the hover', async () => {
  let resolve!: (u: string) => void;
  pool.enter({ key: 1, rect: { x: 0, y: 0, w: 100, h: 178 }, url: () => new Promise<string>((r) => { resolve = r; }) });
  await vi.advanceTimersByTimeAsync(100);
  pool.leave(1);
  resolve('http://x/1.mp4');
  await vi.advanceTimersByTimeAsync(10);
  expect(layer.querySelectorAll('video').length).toBe(0);
});

test('the video sits over the tile rect without catching the pointer', async () => {
  pool.enter({ key: 1, rect: { x: 10, y: 20, w: 100, h: 178 }, url: async () => 'http://x/1.mp4' });
  await vi.advanceTimersByTimeAsync(100);
  const v = layer.querySelector('video')!;
  expect(v.style.pointerEvents).toBe('none');
  expect(v.style.width).toBe('100px');
  expect(v.style.height).toBe('178px');
  expect(v.style.transform).toBe('translate(10px, 20px)');
  expect(v.muted).toBe(true);
  expect(v.loop).toBe(true);
});
