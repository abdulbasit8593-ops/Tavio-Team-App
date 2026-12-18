// How files get into the Make form: chosen in the file dialog, dropped on the form or pasted.
//
// The moment files are given, each stands in the form as an entry of its own that says it is being added
// (`state/incoming.ts`), in the chosen order. Each file is then asked of the app core on its own, all at the same
// time, and becomes the real reference as soon as its own answer is there. The app core only checks and copies a file
// (nothing is decoded), so that answer is quick; a picture's small picture is made afterwards, while the form already
// shows the picture itself. A file that cannot be taken says why in its own place, with its name. Nothing is left
// out silently.
import { open } from '@tauri-apps/plugin-dialog';
import { refAddBytes, refAddPath, refSetProbe, refThumb } from '../lib/ipc';
import type { AppInfo, RefFile } from '../lib/ipc';
import { refUrl } from '../lib/mediaUrl';
import { useComposer } from '../state/composer';
import { incoming, refusedEntry, refusedLater, settled, updated } from '../state/incoming';
import { useUi } from '../state/ui';
import { inTab, openFormKey } from '../v2/tabs';
import { probeMedia } from './probe';

export type Target = 'auto' | 'refs' | 'start' | 'end' | 'source';
type Kind = 'image' | 'video' | 'audio';

const TARGETS: string[] = ['refs', 'start', 'end', 'source'];

/** The extensions the library takes, per kind (the same list as the Rust side's `ref_ext`). */
export const EXTENSIONS: Record<Kind, string[]> = {
  image: ['png', 'jpg', 'jpeg', 'webp'],
  video: ['mp4', 'mov', 'webm'],
  audio: ['mp3', 'wav', 'm4a'],
};

/** The largest reference file (bytes) and the refusal sentences; the same as crates/app-core/src/intake.rs. */
export const MAX_REF_BYTES = 200 * 1024 * 1024;
const EMPTY = 'That file is empty.';
const TOO_LARGE = 'That file is too large. The limit is 200 MB.';
const NOT_ADDED = 'This file could not be added. Try again.';
const IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/webp'];

// Kinds of file people have and the app does not take: each is told by its name, with what to do.
const OTHER: { exts: string[]; what: string; instead: string }[] = [
  { exts: ['heic', 'heif', 'avif', 'gif', 'bmp', 'tif', 'tiff', 'svg', 'psd', 'jfif', 'ico', 'dng', 'cr2', 'nef', 'arw'], what: 'pictures', instead: 'Save it as JPG or PNG' },
  { exts: ['avi', 'mkv', 'wmv', 'm4v', 'flv', 'mpg', 'mpeg', '3gp'], what: 'videos', instead: 'Save it as MP4' },
  { exts: ['aac', 'ogg', 'flac', 'wma', 'opus', 'aif', 'aiff'], what: 'sound files', instead: 'Save it as MP3 or WAV' },
];

const extOf = (name: string) => (name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '');

/** The kind of a file the app takes, by its name; null for any other file. */
function kindOf(name: string): Kind | null {
  const ext = extOf(name);
  return (Object.keys(EXTENSIONS) as Kind[]).find((k) => EXTENSIONS[k].includes(ext)) ?? null;
}

/** Why a file of a type the app does not take cannot be used, and what to do: "HEIC pictures cannot be used here. ..." */
function wrongType(name: string): { kind: string; why: string } {
  const ext = extOf(name);
  const known = OTHER.find((o) => o.exts.includes(ext));
  if (known) {
    const kind = known.what === 'pictures' ? 'image' : known.what === 'videos' ? 'video' : 'audio';
    return { kind, why: `${ext.toUpperCase()} ${known.what} cannot be used here. ${known.instead}, then add it again.` };
  }
  return { kind: '', why: 'This type of file cannot be used. Use PNG, JPG or WebP pictures, MP4, MOV or WebM videos, MP3, WAV or M4A sound files.' };
}

const FILTER_NAME = { image: 'Pictures', video: 'Videos', audio: 'Audio' } as const;

/**
 * Asks for files with the system dialog; [] when the editor cancels. The dialog lists the types the app takes; with
 * "All files" a person can also pick another file, and the form then says in plain words why it cannot be used
 * (a type that is simply missing from the list tells them nothing).
 */
export async function pickFiles(kind: Kind, multiple: boolean): Promise<string[]> {
  const chosen = await open({
    multiple,
    directory: false,
    filters: [
      { name: FILTER_NAME[kind], extensions: EXTENSIONS[kind] },
      { name: 'All files', extensions: ['*'] },
    ],
  });
  if (chosen === null) return [];
  return Array.isArray(chosen) ? chosen : [chosen];
}

/** The drop target of the element under the pointer: the closest `[data-drop]`, else 'auto'. */
export function targetAt(el: Element | null): Target {
  const value = el?.closest('[data-drop]')?.getAttribute('data-drop') ?? null;
  return value !== null && TARGETS.includes(value) ? (value as Target) : 'auto';
}

// ---------------------------------------------------------------- what is on its way, per tab

// The work that is still going on for each tab's form: files being copied in, small pictures being made, lengths
// being read. Generate waits for the open tab's.
const busy = new Map<string, Set<Promise<unknown>>>();

function track<T>(tab: string, work: Promise<T>): Promise<T> {
  const set = busy.get(tab) ?? new Set<Promise<unknown>>();
  busy.set(tab, set);
  const quiet: Promise<unknown> = work.then(
    () => undefined,
    () => undefined,
  );
  set.add(quiet);
  void quiet.then(() => set.delete(quiet));
  return work;
}

/**
 * Resolves once nothing is on its way into the open tab's form any more: every file that was given is in (or
 * refused), every picture has its small picture and every clip its length. Generate waits for this, so a request
 * never leaves without a file the form shows. It gives up after `limitMs`, and the request is then checked as it is.
 */
export async function whenFilesAreIn(limitMs = 60_000): Promise<void> {
  const tab = openFormKey();
  const until = Date.now() + limitMs;
  for (;;) {
    const set = busy.get(tab);
    const left = until - Date.now();
    if (!set || set.size === 0 || left <= 0) return;
    await Promise.race([Promise.all([...set]), new Promise((resolve) => setTimeout(resolve, left))]);
  }
}

// ---------------------------------------------------------------- one file

const models = () => useComposer.getState().models;
const sentenceOf = (e: unknown, fallback: string) => (typeof e === 'string' && e !== '' ? e : fallback);

/** Reads a video's or audio's length (and a frame) in the web view and stores it with the file. */
async function probeOne(info: AppInfo, tab: string, file: RefFile): Promise<void> {
  const kind = file.kind === 'audio' ? 'audio' : 'video';
  const answer = await probeMedia(refUrl(info, file), kind);
  if (answer.width === 0 && answer.height === 0 && answer.duration_ms === 0) return; // unreadable: counts as 0, accepted
  try {
    const stored = await refSetProbe(file.id, answer.width, answer.height, answer.duration_ms, answer.thumb ? Array.from(answer.thumb) : null);
    inTab(tab, (form) => updated(form, stored));
  } catch (e) {
    console.error('ref_set_probe failed', e);
    useUi.getState().say('Could not read the length of that file.');
  }
}

// The pictures whose small picture is being made right now, by file id.
const picturing = new Set<number>();

/**
 * Whether a picture's small picture is on its way. Its tile then shows the picture's place, in its true shape, for the
 * moment that takes, and does not load the whole file meanwhile: for a large picture that was measured to be slower
 * than waiting, and it slowed the small pictures down too.
 */
export function smallPictureComing(id: number): boolean {
  return picturing.has(id);
}

/**
 * What goes on after a file is in and is a reference: a picture's small picture is made, a clip's length and frame
 * are read. A picture that cannot be read after all is refused in its place.
 */
function follow(info: AppInfo, tab: string, file: RefFile): void {
  if (file.kind === 'image' && file.thumb === null) {
    picturing.add(file.id);
    void track(
      tab,
      refThumb(file.id).then(
        (made) => {
          picturing.delete(file.id);
          inTab(tab, (form) => updated(form, made));
        },
        (e) => {
          picturing.delete(file.id);
          // the app core's own sentence: the picture cannot be read. Anything else leaves the file as it is, and its
          // tile then shows the file itself (the fresh copy makes the tile look again).
          if (typeof e === 'string' && e !== '') inTab(tab, (form) => refusedLater(form, models(), file.id, e));
          else {
            console.error('ref_thumb failed', e);
            inTab(tab, (form) => updated(form, { ...file }));
          }
        },
      ),
    );
  } else if ((file.kind === 'video' || file.kind === 'audio') && file.duration_ms === 0) {
    void track(tab, probeOne(info, tab, file));
  }
}

/** A file that was given to the form: what it is called, what it is, and how the app core gets it. */
interface Source {
  name: string;
  /** Its kind when the app takes its type; else '' or the kind it looks like. */
  kind: string;
  /** Why it cannot be taken, when that is known before the app core is asked. */
  why: string | null;
  fetch(): Promise<RefFile>;
}

function pathSource(path: string): Source {
  const name = path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1);
  const kind = kindOf(name);
  const wrong = kind === null ? wrongType(name) : null;
  return { name, kind: kind ?? wrong!.kind, why: wrong?.why ?? null, fetch: () => refAddPath(path) };
}

function pastedSource(f: File): Source {
  const name = f.name || 'pasted picture';
  // a copied picture may have no name the app knows: its type says what it is, and the app core reads its bytes
  const kind = kindOf(name) ?? (IMAGE_TYPES.includes(f.type) ? 'image' : null);
  const wrong = kind === null ? wrongType(name) : null;
  const why = wrong?.why ?? (f.size === 0 ? EMPTY : f.size > MAX_REF_BYTES ? TOO_LARGE : null);
  return { name, kind: kind ?? wrong!.kind, why, fetch: async () => refAddBytes(f.name, new Uint8Array(await f.arrayBuffer())) };
}

/**
 * Puts the files into the form of the open tab at once, each as an entry that says it is being added, then gets each
 * from the app core on its own. Resolves when every file is in or refused (the small pictures and lengths may still
 * be on their way: `whenFilesAreIn`). The files land in the form of the tab they were given to, also when the person
 * goes to another tab meanwhile.
 */
async function takeAll(info: AppInfo, sources: Source[], target: Target): Promise<void> {
  if (sources.length === 0) return;
  const tab = openFormKey();
  const entries = sources.map((s) => (s.why === null ? incoming(s.name, s.kind as Kind) : refusedEntry(s.name, s.kind, s.why)));
  const placed = new Set(useComposer.getState().takeIn(entries, target));
  const work = sources.map(async (s, i) => {
    const key = entries[i].key;
    if (key === undefined || !placed.has(key)) return;
    let file: RefFile;
    try {
      file = await s.fetch();
    } catch (e) {
      if (typeof e !== 'string') console.error('adding a file failed', e);
      inTab(tab, (form) => settled(form, models(), key, sentenceOf(e, NOT_ADDED)));
      return;
    }
    inTab(tab, (form) => settled(form, models(), key, file));
    follow(info, tab, file);
  });
  await track(tab, Promise.all(work));
}

/** Adds the files at `paths` to the library and the form: each shows at once, the bad ones say why, the good ones stay. */
export function takePaths(info: AppInfo, paths: string[], target: Target): Promise<void> {
  return takeAll(info, paths.map(pathSource), target);
}

/** Adds pasted files (a screenshot, a copied image), as `takePaths` does. */
export function takePasted(info: AppInfo, files: File[], target: Target): Promise<void> {
  return takeAll(info, files.map(pastedSource), target);
}

/** The picker and then `takePaths`: what a click on an add button does. */
export async function pickAndTake(info: AppInfo, kind: Kind, multiple: boolean, target: Target): Promise<void> {
  let paths: string[];
  try {
    paths = await pickFiles(kind, multiple);
  } catch (e) {
    console.error('the file dialog failed', e);
    useUi.getState().say('Could not open the file dialog.');
    return;
  }
  if (paths.length > 0) await takePaths(info, paths, target);
}
