import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Prefetcher } from './prefetch';

let host: HTMLElement;
let p: Prefetcher;

beforeEach(() => {
  vi.spyOn(HTMLMediaElement.prototype, 'load').mockImplementation(() => {});
  host = document.createElement('div');
  document.body.appendChild(host);
  p = new Prefetcher(host);
});

afterEach(() => {
  p.dispose();
  host.remove();
  vi.restoreAllMocks();
});

test('prefetch keeps one element', () => {
  p.warm('a'); p.warm('b');
  expect(host.querySelectorAll('video').length).toBe(1);
  expect(host.querySelector('video')!.getAttribute('src')).toBe('b');
  p.warm(null);
  expect(host.querySelector('video')!.getAttribute('src')).toBeNull();
});

test('the element is muted and preloads', () => {
  p.warm('a');
  const v = host.querySelector('video')!;
  expect(v.muted).toBe(true);
  expect(v.getAttribute('preload')).toBe('auto');
});

test('dispose removes the element', () => {
  p.warm('a');
  p.dispose();
  expect(host.querySelectorAll('video').length).toBe(0);
});
