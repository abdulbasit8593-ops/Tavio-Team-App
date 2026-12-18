// The team's library: finished takes that someone saved for everyone on the team to find and use again. The shapes
// are the team server's own (the app core passes its answers on). Nothing here carries a cost, a price, an API, a key
// or the project a clip came from: a clip is its name, its prompt, its model and settings, who made it and who saved it.
import { create } from 'zustand';
import { invoke, listen } from './invoke';
import type { TileIndex } from './tileIndex';

export interface LibraryPerson {
  id: string;
  name: string;
}

export interface LibraryClip {
  /** The server's id of the take the clip is. */
  id: string;
  /** The clip's number in the library: the newest save has the highest. */
  n: number;
  short: string;
  /** The short name it was saved under; may be empty. */
  name: string;
  prompt: string;
  kind: 'video' | 'picture';
  model: string;
  /** The managers' name for the model. */
  model_name: string;
  mode: string;
  params: Record<string, unknown>;
  width: number;
  height: number;
  duration_ms: number;
  /** The size byte, as in the gallery (0 to 2 a video's quality, 10 to 13 a picture's size). */
  resolution: number;
  has_audio: boolean;
  made_by: LibraryPerson;
  /** When the take was made (Unix milliseconds). */
  made_at: number;
  saved_by: LibraryPerson;
  /** When it was saved to the library (Unix milliseconds). */
  saved_at: number;
  /** Stored names of its files: the small picture, the hover clip (a picture: the picture itself), the playable copy. */
  poster: string | null;
  preview: string | null;
  proxy: string | null;
  /** The blurred placeholder of the small picture (base64), shown until the picture has loaded. */
  thumbhash: string | null;
  /** The signed-in person made this take. */
  mine: boolean;
  /** The signed-in person may take it out of the library (its maker, a manager or the owner). */
  can_remove: boolean;
  /**
   * The clip's own file on this laptop, as the `media` scheme names it (`own/<id>.<ext>`): there when this laptop
   * made the take. Every other clip's full file is on the laptop of the person who made it.
   */
  own_file?: string | null;
  /** The app's own id of the take, when this laptop made it (for Show in folder). */
  local_id?: number | null;
  /** Where the full file is, as the team server says it: "laptop" (its maker's), "server" (an older clip) or "drive". */
  file?: { where: string; device?: string; ext?: string; bytes?: number; drive?: string | null; drive_open?: boolean } | null;
}

/** The link of a clip's copy in the team's Google Drive, once its maker sent it there; null otherwise. */
export function clipInDrive(clip: LibraryClip): string | null {
  return clip.file?.drive ? clip.file.drive : null;
}

/**
 * Whose laptop the full file of a clip is on, when this laptop does not have it: a clip made since making moved to
 * the laptops has no playable copy on the team server, only its small picture. Null for a clip that can be played or
 * shown whole here (this laptop made it, or it is an older clip whose files the server still has).
 */
export function clipOnLaptop(clip: LibraryClip): string | null {
  if (clip.own_file) return null;
  const where = clip.file?.where ?? (clip.proxy || clip.preview ? 'server' : 'laptop');
  if (where !== 'laptop') return null;
  return clip.mine ? 'On another laptop of yours' : `On ${clip.made_by.name}'s laptop`;
}

/**
 * What the small mark on a clip's tile says under the pointer, when its full file is not on this laptop: "In your
 * team's Google Drive" once its maker sent it there, else "On Olivia Owner's laptop". Null for a clip that can be
 * played or shown whole here.
 */
export function clipWhere(clip: LibraryClip): string | null {
  const laptop = clipOnLaptop(clip);
  if (laptop === null) return null;
  return clipInDrive(clip) ? "In your team's Google Drive" : laptop;
}

export interface LibraryModel {
  id: string;
  name: string;
  kind: string | null;
}

export interface LibraryList {
  /** Every clip that matches the filters, on all pages together. */
  total: number;
  rows: LibraryClip[];
  /** Goes back as `before` for the page after; null on the last page. */
  next: string | null;
  /** The models that have a clip in the library, for the Model filter. */
  models: LibraryModel[];
}

export interface LibraryQuery {
  /** Words: each is looked for in a clip's name, its prompt and its maker's name. */
  q?: string;
  kind?: 'video' | 'picture';
  /** A model's id or name. */
  model?: string;
  before?: string;
  limit?: number;
}

/** Which take a save or a take-out is about: the app's own item (`id`) or a library clip (`generation`, its `id`). */
export type LibraryTarget = { id: number } | { generation: string };

/** One page of the library, the newest save first. Rejects with the sentence to show. */
export function libraryList(query: LibraryQuery = {}): Promise<LibraryList> {
  return invoke<LibraryList>('library_list', { query });
}

/** Saves a finished take to the library under `name` (may be empty), or gives its clip a new name. */
export function librarySave(target: LibraryTarget, name: string): Promise<{ clip: LibraryClip | null }> {
  return invoke<{ clip: LibraryClip | null }>('library_save', { ...target, name });
}

/** Takes a clip out of the library: it leaves everyone's Library. Nothing is erased. */
export function libraryRemove(target: LibraryTarget): Promise<unknown> {
  return invoke('library_remove', { ...target });
}

/** Saves the clip's own file to this computer; resolves to where it went. Rejects with the sentence to show. */
export function libraryDownload(clip: LibraryClip): Promise<string> {
  return invoke<string>('library_download', { generation: clip.id, short: clip.short, name: clip.name, picture: clip.kind === 'picture' });
}

/** Opens the folder of the clip's downloaded file, with the file selected. */
export function libraryShowInFolder(generation: string): Promise<void> {
  return invoke<void>('library_show_in_folder', { generation });
}

/** Calls `cb` each time the team's library changed (a save, a new name or a take-out, by anyone). */
export function onLibraryChanged(cb: () => void): Promise<() => void> {
  return listen('library-changed', () => cb());
}

// ---------------------------------------------------------------- which of this computer's items are in the library

interface MarksState {
  /** The name each item is in the library under, by the item's id here; an item that is not in it is absent. */
  marks: Map<number, string>;
  /** Reads the marks again. A failure keeps what is known. */
  load(): Promise<void>;
}

/** The items of this computer that are in the library now. The project page keeps it current (`followLibraryMarks`). */
export const useLibraryMarks = create<MarksState>((set) => ({
  marks: new Map(),
  async load() {
    try {
      const answer = await invoke<{ marks: { id: number; name: string }[] }>('library_marks');
      set({ marks: new Map(answer.marks.map((m) => [m.id, m.name])) });
    } catch (e) {
      console.error('library_marks failed', e);
    }
  },
}));

/** Reads the marks now and again whenever the library changes; resolves to the function that stops. */
export function followLibraryMarks(): Promise<() => void> {
  void useLibraryMarks.getState().load();
  return onLibraryChanged(() => void useLibraryMarks.getState().load());
}

// ---------------------------------------------------------------- the clips as the gallery's wall wants them

const FLAG_POSTER = 4;
const FLAG_PREVIEW = 8;
const FLAG_PROXY = 16;
/** The clip's full file is not on this laptop (the tile's small mark); with the second, it is in its maker's Drive. */
const FLAG_ELSEWHERE = 64;
const FLAG_IN_DRIVE = 128;
const NO_BYTES = new Uint8Array(0);

function fromBase64(text: string): Uint8Array {
  try {
    const raw = atob(text);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out;
  } catch {
    return NO_BYTES;
  }
}

/**
 * The clips as a tile index, the shape the gallery's wall lays out and draws (lib/tileIndex.ts). A tile's id is the
 * clip's number in the library, its time the moment it was saved, and every clip is a finished item.
 */
export function clipsIndex(clips: readonly LibraryClip[]): TileIndex {
  const count = clips.length;
  const id = new Uint32Array(count);
  const createdAt = new Uint32Array(count);
  const aspect = new Float32Array(count);
  const durationDs = new Uint16Array(count);
  const status = new Uint8Array(count).fill(2);
  const flags = new Uint8Array(count);
  const resolution = new Uint8Array(count);
  const progress = new Uint8Array(count).fill(100);
  const reason = new Uint8Array(count);
  const thumbs: Uint8Array[] = [];
  clips.forEach((c, i) => {
    id[i] = c.n;
    createdAt[i] = Math.floor(c.saved_at / 1000);
    aspect[i] = c.width > 0 && c.height > 0 ? c.width / c.height : 9 / 16;
    durationDs[i] = Math.min(65535, Math.round(c.duration_ms / 100));
    // a clip this laptop made plays from its own file, under the pointer too
    const playable = c.preview || c.own_file;
    const elsewhere = clipOnLaptop(c) !== null;
    flags[i] =
      (c.poster ? FLAG_POSTER : 0) | (playable ? FLAG_PREVIEW : 0) | (c.proxy || c.own_file ? FLAG_PROXY : 0) | (c.has_audio ? 2 : 0) |
      (elsewhere ? FLAG_ELSEWHERE : 0) | (elsewhere && clipInDrive(c) ? FLAG_IN_DRIVE : 0);
    resolution[i] = c.resolution;
    thumbs.push(c.thumbhash ? fromBase64(c.thumbhash) : NO_BYTES);
  });
  return {
    count, id, createdAt, aspect, durationDs, status, flags, resolution, progress, reason,
    bytes: NO_BYTES,
    posterHex: (i) => clips[i]?.poster ?? '',
    thumb: (i) => thumbs[i] ?? NO_BYTES,
  };
}
