import type { RefUse, Row } from './ipc';
import type { ParamDef } from './manifest';
import { isPictureSize, resolutionLabel } from './tileIndex';

export interface Settings {
  duration: number | 'auto' | null;
  aspect_ratio: string | null;
  resolution: string | null;
  sound: boolean | null;
  mode: string;
}

export const MODE_LABEL: Record<string, string> = {
  refs: 'From references',
  frames: 'From frames',
  text: 'Text only',
  edit: 'Video edit',
};

function parseParams(json: string): Record<string, unknown> {
  try {
    const v: unknown = JSON.parse(json);
    return v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

const text = (v: unknown): string | null => (typeof v === 'string' && v !== '' ? v : null);

/** The settings a video was made with, from its params JSON; the quality and length fall back to the row's own columns. */
export function readSettings(row: Row): Settings {
  const p = parseParams(row.params_json);
  let duration: Settings['duration'] = null;
  if (p.duration === 'auto') duration = 'auto';
  else if (typeof p.duration === 'number' && Number.isFinite(p.duration) && p.duration > 0) duration = p.duration;
  else if (row.duration_ms > 0) duration = Math.round(row.duration_ms / 100) / 10;
  return {
    duration,
    aspect_ratio: text(p.aspect_ratio),
    resolution: text(p.resolution) ?? (resolutionLabel(row.resolution) || null),
    sound: typeof p.sound === 'boolean' ? p.sound : null,
    mode: row.mode,
  };
}

/** The More settings (bool parameters placed under More) that were on, by their manifest label, in manifest order. */
export function moreTags(row: Row, params: ParamDef[]): string[] {
  const p = parseParams(row.params_json);
  return params.filter((d) => d.place === 'more' && d.kind === 'bool' && p[d.id] === true).map((d) => d.label);
}

/** ['480p', '10s', '9:16'] and, when `full`, the sound and the mode; parts that are not known are left out. */
export function metaTags(row: Row, full: boolean): string[] {
  const s = readSettings(row);
  const tags: string[] = [];
  if (s.resolution) tags.push(s.resolution);
  if (s.duration === 'auto') tags.push('Auto');
  else if (s.duration !== null) tags.push(`${s.duration}s`);
  if (s.aspect_ratio) tags.push(s.aspect_ratio.toLowerCase() === 'auto' ? 'Auto' : s.aspect_ratio);
  if (full) {
    if (s.sound !== null) tags.push(s.sound ? 'Sound on' : 'No sound');
    const mode = MODE_LABEL[s.mode];
    if (mode) tags.push(mode);
  }
  return tags;
}

const KIND_NAME: Record<string, string> = { image: 'Image', video: 'Video', audio: 'Audio' };
const FIXED_NAME: Record<string, string> = { start: 'Start frame', end: 'End frame', source: 'Source video' };

/**
 * What the prompt calls a reference: '@Image1' (the order + 1), or the name of its slot. `word` is the model's own word
 * for that kind ('image_' gives '@image_1'); null: the model does not name it in the prompt, so it is 'Image 1'.
 */
export function refName(u: RefUse, word?: string | null): string {
  const kind = KIND_NAME[u.role];
  if (!kind) return FIXED_NAME[u.role] ?? u.role;
  return word === null ? `${kind} ${u.ord + 1}` : `@${word ?? kind}${u.ord + 1}`;
}

/** What a failed video says, by reason byte (0 none, 1 refused, 2 timed out, 3 other, 4 real person, 5 cancelled). */
const FAIL_SHORT: readonly string[] = ['Failed', 'Refused', 'Timed out', 'Failed', 'Refused', 'Cancelled'];
const FAIL_LONG: readonly string[] = [
  'This video could not be made.',
  'The request was refused. Change the prompt or the files and try again.',
  'The video took too long and was stopped. Try again.',
  'This video could not be made. Try again.',
  'A reference looks like a real person. Use a different picture and try again.',
  'This video was cancelled.',
];
/** The same sentences for a picture. */
const FAIL_LONG_PICTURE: readonly string[] = [
  'This picture could not be made.',
  FAIL_LONG[1],
  'The picture took too long and was stopped. Try again.',
  'This picture could not be made. Try again.',
  FAIL_LONG[4],
  'This picture was cancelled.',
];

/** A failed row's reason byte, as Rust writes it to the tile index (crates/client-db `reason_of`): 1 refused, 2 timed out, 3 other, 4 real person, 5 cancelled. */
export function failReason(row: Pick<Row, 'status' | 'error_code' | 'error_reason'>): number {
  if (row.status === 4) return 5;
  if (row.error_code === 'content_policy') return row.error_reason === 'real_person' ? 4 : 1;
  if (row.error_code === 'timeout') return 2;
  return 3;
}

/** The short word for a failed video, by reason byte; an unknown byte reads as none. */
export function failShort(reason: number): string {
  return FAIL_SHORT[reason] ?? FAIL_SHORT[0];
}

/** The one long sentence for a failed video, by reason byte: the tile's tooltip, the list's tag, the stage and the record use it. */
export function failLong(reason: number): string {
  return FAIL_LONG[reason] ?? FAIL_LONG[0];
}

/** The same for a failed picture. */
export function failLongPicture(reason: number): string {
  return FAIL_LONG_PICTURE[reason] ?? FAIL_LONG_PICTURE[0];
}

/** A take whose laptop went silent, and that a manager gave up on (`error_code` `laptop_gone`). */
export const LAPTOP_GONE = 'The laptop that was making it did not come back.';

/** Why a failed row failed: a short word for the tag and the long sentence. */
export function failText(row: Row): { short: string; long: string } {
  const reason = failReason(row);
  // A request the server rejected carries its own rule sentence; a take a manager gave up on has one too.
  // (and a take Google Flow could not make carries the sentence of its helper: what happened and what to do)
  const own =
    (row.error_code === 'rejected' || row.error_code === 'flow') && row.error_reason ? row.error_reason : row.error_code === 'laptop_gone' ? LAPTOP_GONE : null;
  // a picture is told by its size (1K to 4K)
  return { short: failShort(reason), long: own ?? (isPictureSize(row.resolution) ? failLongPicture(reason) : failLong(reason)) };
}
