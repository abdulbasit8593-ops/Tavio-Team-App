// The small picture of a take this laptop made (docs/v2/LAPTOP.md, "Files on the laptop"). The app core fetches the
// result straight into the project's folder. It cannot draw a video (there is no ffmpeg on a laptop), and of a
// picture it can only make a small copy without loss, which is larger than a photograph itself; the web view can do
// both well. So the app core asks (`poster-wanted`, and the list `posters_wanted`), and this module draws the local
// file on a canvas (a video: one frame at one tenth of its length; a picture: the picture, small) and hands the WebP
// and what it measured (width, height, length) back (`poster_made`). The app core keeps the picture, sends it to the
// team server and finishes the item. A picture nobody draws in a few seconds is made by the app core itself.
//
// It runs by itself: importing the file starts it (one line in AppRoot.tsx). It shows nothing.
import { inTauri, listen } from '../../lib/invoke';
import { appInfo, posterFailed, posterMade, postersWanted } from '../../lib/ipc';
import type { PosterWanted } from '../../lib/ipc';

/** The long side of the small picture (px), and the most bytes the team server takes. */
const SIDE = 512;
const MAX_BYTES = 200 * 1000;
/** A video that has not answered after this long is tried again later (ms). */
const DRAW_TIMEOUT_MS = 20_000;
/** After this many tries the app core is told the video cannot be read. */
const MAX_TRIES = 3;
/** The list is read again this often, so nothing waits for a missed event (ms). */
const ASK_EVERY_MS = 15_000;

interface Frame {
  width: number;
  height: number;
  durationMs: number;
  webp: Uint8Array;
}

/** The canvas as WebP bytes, at a quality low enough to fit the server's limit. */
async function webpOf(canvas: HTMLCanvasElement): Promise<Uint8Array | null> {
  for (const quality of [0.82, 0.7, 0.55, 0.4, 0.25]) {
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp', quality));
    if (!blob || blob.type !== 'image/webp') return null;
    if (blob.size <= MAX_BYTES) return new Uint8Array(await blob.arrayBuffer());
  }
  return null;
}

/** One frame of the video at `url`, at a tenth of its length, with its size and length. Rejects with the reason. */
function frameOf(url: string): Promise<Frame> {
  return new Promise<Frame>((resolve, reject) => {
    const video = document.createElement('video');
    let settled = false;
    const done = (run: () => void) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      video.removeAttribute('src');
      video.load(); // lets go of the file
      run();
    };
    const timer = setTimeout(() => done(() => reject(new Error('the video did not answer in time'))), DRAW_TIMEOUT_MS);
    video.crossOrigin = 'anonymous';
    video.preload = 'auto';
    video.muted = true;
    video.playsInline = true;
    video.addEventListener('error', () => done(() => reject(new Error(`the video could not be read (${video.error?.code ?? 0})`))));
    video.addEventListener('loadedmetadata', () => {
      const length = Number.isFinite(video.duration) && video.duration > 0 ? video.duration : 0;
      video.currentTime = length / 10;
    });
    video.addEventListener('seeked', () => {
      const [w, h] = [video.videoWidth, video.videoHeight];
      if (w <= 0 || h <= 0) return done(() => reject(new Error('the video has no picture')));
      const scale = Math.min(1, SIDE / Math.max(w, h));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(w * scale));
      canvas.height = Math.max(1, Math.round(h * scale));
      const ctx = canvas.getContext('2d');
      if (!ctx) return done(() => reject(new Error('no canvas')));
      try {
        ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      } catch (e) {
        return done(() => reject(e instanceof Error ? e : new Error('the frame could not be drawn')));
      }
      const durationMs = Number.isFinite(video.duration) && video.duration > 0 ? Math.round(video.duration * 1000) : 0;
      void webpOf(canvas).then(
        (webp) => done(() => (webp ? resolve({ width: w, height: h, durationMs, webp }) : reject(new Error('the frame could not be written as a picture')))),
        (e) => done(() => reject(e instanceof Error ? e : new Error('the frame could not be written as a picture'))),
      );
    });
    video.src = url;
  });
}

/** The picture at `url`, small, with its own size. Rejects with the reason. */
function pictureOf(url: string): Promise<Frame> {
  return new Promise<Frame>((resolve, reject) => {
    const img = new Image();
    const timer = setTimeout(() => reject(new Error('the picture did not answer in time')), 6000);
    img.crossOrigin = 'anonymous';
    img.onerror = () => {
      clearTimeout(timer);
      reject(new Error('the picture could not be read'));
    };
    img.onload = () => {
      clearTimeout(timer);
      const [w, h] = [img.naturalWidth, img.naturalHeight];
      if (w <= 0 || h <= 0) return reject(new Error('the picture has no size'));
      const scale = Math.min(1, SIDE / Math.max(w, h));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(w * scale));
      canvas.height = Math.max(1, Math.round(h * scale));
      const ctx = canvas.getContext('2d');
      if (!ctx) return reject(new Error('no canvas'));
      try {
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
      } catch (e) {
        return reject(e instanceof Error ? e : new Error('the picture could not be drawn'));
      }
      void webpOf(canvas).then(
        (webp) => (webp ? resolve({ width: w, height: h, durationMs: 0, webp }) : reject(new Error('the picture could not be written small'))),
        (e) => reject(e instanceof Error ? e : new Error('the picture could not be written small')),
      );
    };
    img.src = url;
  });
}

// Takes being drawn now, and how often each was tried.
const busy = new Set<number>();
const tries = new Map<number, number>();
let base: string | null = null;

async function draw(wanted: PosterWanted): Promise<void> {
  if (busy.has(wanted.id)) return;
  busy.add(wanted.id);
  try {
    base ??= (await appInfo()).scheme_base;
    const video = wanted.file.endsWith('.mp4');
    const frame = await (video ? frameOf(`${base}/${wanted.file}`) : pictureOf(`${base}/${wanted.file}`));
    await posterMade(wanted.id, frame.width, frame.height, frame.durationMs, frame.webp);
    tries.delete(wanted.id);
  } catch (e) {
    const video = wanted.file.endsWith('.mp4');
    const n = (tries.get(wanted.id) ?? 0) + 1;
    tries.set(wanted.id, n);
    console.error('the small picture of a take could not be made', e);
    // a picture is not tried again: the app core makes its small picture itself at once
    if (!video || n >= MAX_TRIES) {
      tries.delete(wanted.id);
      // a video: the app core tells the team server, which says in a plain sentence why the item failed
      await posterFailed(wanted.id, e instanceof Error ? e.message : String(e)).catch(() => {});
    }
  } finally {
    busy.delete(wanted.id);
  }
}

async function ask(): Promise<void> {
  try {
    for (const wanted of await postersWanted()) void draw(wanted);
  } catch {
    // nobody is signed in, or the app core is busy: the next round asks again
  }
}

/** Starts the module once: the event, a first look, and a look every few seconds. Only inside the desktop app. */
let started = false;
export function startPosters(): void {
  if (started || !inTauri) return;
  started = true;
  void listen<PosterWanted>('poster-wanted', (e) => void draw(e.payload));
  void ask();
  setInterval(() => void ask(), ASK_EVERY_MS);
}

startPosters();
