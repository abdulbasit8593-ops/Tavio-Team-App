import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { PROBE_TIMEOUT_MS, probeMedia } from './probe';

type Listener = () => void;

/** The element the code under test makes: records what was set and lets the test fire events. */
let made: Fake[] = [];
class Fake {
  listeners = new Map<string, Listener[]>();
  crossOrigin: string | null = null;
  src = '';
  muted = false;
  preload = '';
  duration = 0;
  videoWidth = 0;
  videoHeight = 0;
  currentTime = 0;
  isConnected = false;
  addEventListener(name: string, fn: Listener) {
    this.listeners.set(name, [...(this.listeners.get(name) ?? []), fn]);
  }
  removeEventListener(name: string, fn: Listener) {
    this.listeners.set(name, (this.listeners.get(name) ?? []).filter((f) => f !== fn));
  }
  removeAttribute() {}
  load() {}
  fire(name: string) {
    for (const f of this.listeners.get(name) ?? []) f();
  }
}

const realCreate = document.createElement.bind(document);
let canvas: unknown = null;
beforeEach(() => {
  made = [];
  canvas = null;
  vi.spyOn(document, 'createElement').mockImplementation(((tag: string, o?: ElementCreationOptions) => {
    if (tag === 'video' || tag === 'audio') {
      const f = new Fake();
      made.push(f);
      return f as unknown as HTMLElement;
    }
    if (tag === 'canvas' && canvas) return canvas as HTMLElement;
    return realCreate(tag, o);
  }) as typeof document.createElement);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

const ZERO = { width: 0, height: 0, duration_ms: 0, thumb: null };

test('an error gives zeros and no thumbnail', async () => {
  const p = probeMedia('http://x/a.mp4', 'video');
  made[0].fire('error');
  expect(await p).toEqual(ZERO);
});

test('a file that never answers gives zeros after the timeout', async () => {
  vi.useFakeTimers();
  const p = probeMedia('http://x/a.mp4', 'video');
  let done = false;
  void p.then(() => (done = true));
  await vi.advanceTimersByTimeAsync(PROBE_TIMEOUT_MS - 1);
  expect(done).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(await p).toEqual(ZERO);
});

test('the element is anonymous-CORS, muted and never in the document', async () => {
  const p = probeMedia('http://x/a.mp4', 'video');
  const el = made[0];
  expect(el.crossOrigin).toBe('anonymous');
  expect(el.src).toBe('http://x/a.mp4');
  expect(el.muted).toBe(true);
  expect(el.isConnected).toBe(false);
  expect(document.querySelectorAll('video, audio').length).toBe(0);
  el.fire('error');
  await p;
});

test('audio answers with its length at once', async () => {
  const p = probeMedia('http://x/a.mp3', 'audio');
  made[0].duration = 4.2;
  made[0].fire('loadedmetadata');
  expect(await p).toEqual({ width: 0, height: 0, duration_ms: 4200, thumb: null });
});

test('an audio length that is not a number counts as 0', async () => {
  const p = probeMedia('http://x/a.mp3', 'audio');
  made[0].duration = Infinity;
  made[0].fire('loadedmetadata');
  expect(await p).toEqual(ZERO);
});

test('a video gives its size, its length and one frame taken at 0.1 s', async () => {
  const blob = new Blob([new Uint8Array([9, 8, 7])], { type: 'image/webp' });
  const draw = vi.fn();
  const c = {
    width: 0,
    height: 0,
    getContext: () => ({ drawImage: draw }),
    toBlob: (cb: (b: Blob | null) => void, type: string) => {
      expect(type).toBe('image/webp');
      cb(blob);
    },
  };
  canvas = c;
  const p = probeMedia('http://x/a.mp4', 'video');
  const el = made[0];
  Object.assign(el, { duration: 8, videoWidth: 720, videoHeight: 1280 });
  el.fire('loadedmetadata');
  expect(el.currentTime).toBe(0.1);
  el.fire('seeked');
  const r = await p;
  expect(r.width).toBe(720);
  expect(r.height).toBe(1280);
  expect(r.duration_ms).toBe(8000);
  expect(Array.from(r.thumb ?? [])).toEqual([9, 8, 7]);
  expect(c.width).toBe(216); // 720 x 1280 scaled to a long side of 384
  expect(c.height).toBe(384);
  expect(draw).toHaveBeenCalledWith(el, 0, 0, 216, 384);
});

test('a frame that cannot be drawn still gives the size and the length', async () => {
  canvas = { width: 0, height: 0, getContext: () => null };
  const p = probeMedia('http://x/a.mp4', 'video');
  const el = made[0];
  Object.assign(el, { duration: 3, videoWidth: 640, videoHeight: 360 });
  el.fire('loadedmetadata');
  el.fire('seeked');
  expect(await p).toEqual({ width: 640, height: 360, duration_ms: 3000, thumb: null });
});
