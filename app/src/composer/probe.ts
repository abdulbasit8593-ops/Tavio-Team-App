export interface Probe {
  width: number;
  height: number;
  duration_ms: number;
  thumb: Uint8Array | null;
}

/** How long a file may take to answer before the probe gives up (ms). */
export const PROBE_TIMEOUT_MS = 5000;

/** The frame is taken this far into a video (s), and drawn at most this big on its long side (px). */
const FRAME_AT = 0.1;
const THUMB_SIDE = 384;

const ZERO: Probe = { width: 0, height: 0, duration_ms: 0, thumb: null };

const millis = (seconds: number) => (Number.isFinite(seconds) && seconds > 0 ? Math.round(seconds * 1000) : 0);

/** One frame of the video as WebP bytes, or null when it cannot be drawn or read back (a tainted canvas, no canvas). */
async function frameOf(video: HTMLVideoElement): Promise<Uint8Array | null> {
  const w = video.videoWidth;
  const h = video.videoHeight;
  if (w <= 0 || h <= 0) return null;
  try {
    const scale = Math.min(1, THUMB_SIDE / Math.max(w, h));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(w * scale));
    canvas.height = Math.max(1, Math.round(h * scale));
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp'));
    return blob ? new Uint8Array(await blob.arrayBuffer()) : null;
  } catch {
    return null;
  }
}

/**
 * Loads the file in a media element that is never attached to the document (crossOrigin 'anonymous'). Video: size, length and one frame
 * (at 0.1 s, drawn to a canvas at most 384 px on the long side, exported as WebP). Audio: the length. Any error or the timeout gives
 * zeros and no thumbnail.
 */
export function probeMedia(url: string, kind: 'video' | 'audio'): Promise<Probe> {
  return new Promise<Probe>((resolve) => {
    const el = document.createElement(kind);
    let settled = false;

    const finish = (answer: Probe) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      el.removeEventListener('error', onError);
      el.removeEventListener('loadedmetadata', onMeta);
      el.removeEventListener('seeked', onSeeked);
      el.removeAttribute('src');
      el.load(); // lets go of the file
      resolve(answer);
    };
    const onError = () => finish(ZERO);
    const onMeta = () => {
      if (kind === 'audio') finish({ ...ZERO, duration_ms: millis(el.duration) });
      else el.currentTime = FRAME_AT;
    };
    const onSeeked = () => {
      const video = el as HTMLVideoElement;
      void frameOf(video).then((thumb) => {
        if (settled) return;
        finish({ width: video.videoWidth, height: video.videoHeight, duration_ms: millis(video.duration), thumb });
      });
    };
    const timer = setTimeout(() => finish(ZERO), PROBE_TIMEOUT_MS);

    el.crossOrigin = 'anonymous';
    el.preload = 'auto';
    el.muted = true;
    el.addEventListener('error', onError);
    el.addEventListener('loadedmetadata', onMeta);
    el.addEventListener('seeked', onSeeked);
    el.src = url;
  });
}
