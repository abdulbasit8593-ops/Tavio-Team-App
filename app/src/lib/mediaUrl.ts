import type { AppInfo } from './ipc';

export type Transport = 'scheme' | 'loopback';

/**
 * A stored file by its hash. `poster` is the small picture of any item; `preview` and `proxy` are a video's hover clip
 * and its playable copy; `picture` is a picture item's own picture to look at (the hash in its row's `preview`).
 */
export function mediaUrl(
  info: AppInfo,
  kind: 'poster' | 'preview' | 'proxy' | 'picture',
  hex: string,
  transport: Transport = info.default_transport,
  bust?: number | string,
): string {
  const base = transport === 'scheme' ? info.scheme_base : info.loopback_base;
  const ext = kind === 'poster' || kind === 'picture' ? 'webp' : 'mp4';
  return `${base}/${kind}/${hex}.${ext}${bust === undefined ? '' : `?o=${bust}`}`;
}

/** The original reference file: `<base>/ref/<hash>.<ext>`. */
export function refUrl(info: AppInfo, file: { hash: string; ext: string }, transport: Transport = info.default_transport): string {
  const base = transport === 'scheme' ? info.scheme_base : info.loopback_base;
  return `${base}/ref/${file.hash}.${file.ext}`;
}

/** The poster URL of a reference file's thumbnail; null while it has none. */
export function refThumbUrl(info: AppInfo, file: { thumb: string | null }, transport: Transport = info.default_transport): string | null {
  return file.thumb === null ? null : mediaUrl(info, 'poster', file.thumb, transport);
}

/**
 * The `?o=` value of a video's media URL. `true` gives the video id (a URL of its own per video); a number
 * gives `<number>-<id>`, so a new number (one per bench run) also gets past the browser's cache of earlier runs.
 */
export function bustKey(bust: boolean | number | undefined, id: number): number | string | undefined {
  if (bust === undefined || bust === false) return undefined;
  return bust === true ? id : `${bust}-${id}`;
}

/** What a reference looks like in a tile: its thumbnail, else (an image) the original; null for audio and a video without a frame. */
export function refStill(
  info: AppInfo,
  file: { kind: string; hash: string; ext: string; thumb: string | null },
  transport: Transport = info.default_transport,
): string | null {
  const thumb = refThumbUrl(info, file, transport);
  if (thumb !== null || file.kind !== 'image') return thumb;
  return refUrl(info, file, transport);
}
