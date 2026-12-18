// Where a picture or a video is loaded from. The app core serves every one by its stored name (lib/mediaUrl.ts);
// the sample data of a plain browser has whole addresses of its own (lib/sampleMedia.ts), which win when there are any.
import type { AppInfo, RefFile, Row } from '../../lib/ipc';
import { mediaUrl, refStill, refUrl } from '../../lib/mediaUrl';
import { sampleMedia } from '../../lib/sampleMedia';

/** The address of a poster, a video's hover preview or playable copy, or a picture item's own picture, by its stored name. */
export function mediaSrc(info: AppInfo, kind: 'poster' | 'preview' | 'proxy' | 'picture', name: string): string {
  return sampleMedia(name) ?? mediaUrl(info, kind, name);
}

/**
 * The item's own file on this laptop (the video or the picture itself, in the project's folder), served by the app
 * core with ranges; null when this laptop has no file of it, or the file was moved or deleted.
 */
export function ownSrc(info: AppInfo, row: Pick<Row, 'own_file' | 'file_gone'>): string | null {
  return row.own_file && !row.file_gone ? `${info.scheme_base}/${row.own_file}` : null;
}

/** Whose laptop the full file of an item is on, when it is on one and not on this one; null otherwise. */
export function onLaptop(row: Pick<Row, 'file_where' | 'own_file' | 'file_gone' | 'mine' | 'made_by_name'>): string | null {
  // `file_gone` without a file: the team server says it is on this very laptop, and it is not where it was saved
  if (row.file_where !== 'laptop' || row.own_file || row.file_gone) return null;
  if (row.mine !== false) return 'On another laptop of yours';
  return row.made_by_name ? `On ${row.made_by_name}'s laptop` : "On its maker's laptop";
}

/** What the app says of a full file that was sent to the team's one Google Drive. */
export const IN_TEAM_DRIVE = "In your team's Google Drive";

/**
 * Where the full file of a finished item is, in a few words: "On this laptop", "On this laptop · In your team's
 * Google Drive", "In your team's Google Drive" (another person's item that its maker sent there), "On <name>'s
 * laptop", "Moved or deleted". Null for an older item whose files the team server still has and that is not in Drive.
 */
export function fileWhere(row: Pick<Row, 'file_where' | 'own_file' | 'file_gone' | 'mine' | 'made_by_name' | 'drive_link'>): string | null {
  const inDrive = Boolean(row.drive_link);
  const elsewhere = onLaptop(row);
  // another person's item: what matters is where a copy can be had
  if (elsewhere !== null && inDrive && row.mine === false) return IN_TEAM_DRIVE;
  const here = row.file_gone ? 'Moved or deleted' : (elsewhere ?? (row.own_file ? 'On this laptop' : null));
  if (here === null) return inDrive ? IN_TEAM_DRIVE : null;
  return inDrive ? `${here} · ${IN_TEAM_DRIVE}` : here;
}

/**
 * What the small mark on a tile says under the pointer, for a finished item whose full file is not on this laptop:
 * "In your team's Google Drive" once its maker sent it there, else "On Olivia Owner's laptop".
 */
export function tileWhere(row: Pick<Row, 'file_gone' | 'mine' | 'made_by_name' | 'drive_link'>): string {
  const mine = row.mine !== false;
  if (row.drive_link) return IN_TEAM_DRIVE;
  if (row.file_gone) return 'Moved or deleted';
  return mine ? 'On another laptop of yours' : row.made_by_name ? `On ${row.made_by_name}'s laptop` : "On its maker's laptop";
}

/** The same as a whole sentence, for a toast: "The file is on <name>'s laptop." */
export function fileIsOn(row: Pick<Row, 'file_where' | 'own_file' | 'file_gone' | 'mine' | 'made_by_name'>): string | null {
  const where = onLaptop(row);
  return where === null ? null : `The file is ${where.charAt(0).toLowerCase()}${where.slice(1)}.`;
}

/** What an own item says when its file is no longer in the project's folder. */
export const FILE_GONE = "This file was moved or deleted. It is no longer in the project's folder on this computer.";

type Shown = Pick<RefFile, 'kind' | 'hash' | 'ext' | 'thumb'>;

/** What a reference looks like small: its thumbnail, else (a picture) the file itself; null for audio and a video with no frame yet. */
export function refPicture(info: AppInfo, file: Shown): string | null {
  const sample = (file.thumb !== null ? sampleMedia(file.thumb) : undefined) ?? (file.kind === 'image' ? sampleMedia(file.hash) : undefined);
  return sample ?? refStill(info, file);
}

/** The reference file itself: the whole picture, the video or the audio. */
export function refOriginal(info: AppInfo, file: Shown): string {
  return sampleMedia(file.hash) ?? refUrl(info, file);
}
