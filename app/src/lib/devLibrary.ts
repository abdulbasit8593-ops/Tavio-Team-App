// Sample answers for the team's library, for the browser preview only (see dev.ts): a few dozen clips and pictures
// of four sample people, so the wall, the search, the filters, the viewer and the save dialog can be looked at
// without the desktop app or a server. Nothing here is ever loaded inside the desktop app.
import { clipOf, pictureOf, thumbOf } from './devProject';
import type { Row } from './ipc';
import type { LibraryClip, LibraryList, LibraryQuery } from './library';
import { setSampleMedia } from './sampleMedia';

const HOUR = 3_600_000;
const now = Date.now();

const ME = { id: 'u-demo', name: 'Demo Manager' };
const PEOPLE = [ME, { id: 'u2', name: 'Sana Malik' }, { id: 'u3', name: 'Bilal Ahmed' }, { id: 'u4', name: 'Hira Qureshi' }];

const MODELS = [
  { id: 'seedance-2.5', name: 'Seedance 2.5', kind: 'video' },
  { id: 'kling-4.0', name: 'Kling 4.0', kind: 'video' },
  { id: 'nano-banana-2.1', name: 'Nano Banana 2.1', kind: 'image' },
  { id: 'seedream-5.5', name: 'Seedream 5.5', kind: 'image' },
];

/** [name, prompt]: what the sample clips show. */
const WHAT: ReadonlyArray<readonly [string, string]> = [
  ['Dog scratching ear, close-up', 'A golden Labrador scratches behind its ear on a living room rug, close-up, soft daylight from a window.'],
  ['Amber dropper bottle on a counter', 'An amber glass dropper bottle stands on a white kitchen counter, a hand reaches in and picks it up.'],
  ['Woman rubs her knee on the stairs', 'A woman in her fifties stops halfway up the stairs and rubs her knee, plain hallway, natural light.'],
  ['Castor oil pack, top view', 'A folded castor oil pack lies on a wooden table next to a brown bottle, seen from above.'],
  ['Vet looks at an x-ray', 'A vet in a plain clinic holds an x-ray of a dog hip up to the light and points at the joint.'],
  ['', 'Hair on a bathroom sink, a man looks down at it, close-up of the sink, cool morning light.'],
  ['Kidneys, 3D, healthy to tired', 'A 3D view of two kidneys that slowly lose their colour, on a dark background.'],
  ['Senior dog on the porch steps', 'An old Labrador walks slowly down two porch steps, its back legs stiff, seen from the side.'],
  ['Man checks his hairline', 'A man in his forties leans to the bathroom mirror and looks at his hairline, close on his face.'],
  ['', 'A glass of water on a bedside table at night, a hand puts two tablets beside it.'],
  ['Stamp tool on the scalp', 'A small stamp tool is pressed on a scalp between parted hair, close-up, clinic light.'],
  ['Morning stretch, stiff back', 'A woman sits up in bed and holds her lower back with one hand, plain bedroom, grey morning.'],
  ['Dog bowl with drops', 'A hand lets three drops fall from a dropper into a dog bowl of dry food, close-up.'],
  ['Scale in a bathroom', 'Bare feet step on a white bathroom scale on a tiled floor, the number is not shown.'],
  ['', 'A liver in 3D, front view, a slow turn, healthy colour, soft studio light.'],
  ['Hands open a parcel', 'Two hands open a small brown parcel on a table and take out a white box, seen from above.'],
];

interface Sample extends LibraryClip {
  hue: number;
  aspect: number;
}

let nextN = 1;

function sample(i: number): Sample {
  const [name, prompt] = WHAT[i % WHAT.length];
  const picture = i % 4 === 3;
  const model = picture ? MODELS[2 + ((i >> 2) % 2)] : MODELS[(i >> 1) % 2];
  const aspect = picture ? [1, 3 / 4, 4 / 5][i % 3] : i % 5 === 0 ? 16 / 9 : 9 / 16;
  const maker = PEOPLE[(i * 7 + (i >> 2)) % PEOPLE.length];
  // a manager saved some of the others' takes
  const saver = i % 6 === 1 ? ME : maker;
  const seconds = [4, 6, 8, 10][i % 4];
  const hue = (i * 47 + 20) % 360;
  const n = nextN++;
  // a teammate's video that was made on their laptop: this laptop has its small picture only
  const onTheirLaptop = !picture && maker.id !== ME.id && i % 2 === 1;
  const width = picture ? 2048 : aspect > 1 ? 854 : 480;
  const height = Math.round(width / aspect);
  const id = `lib-${String(n).padStart(4, '0')}`;
  const variant = i >= WHAT.length ? `, take ${Math.floor(i / WHAT.length) + 1}` : '';
  return {
    id,
    n,
    short: `g${(1296 + n).toString(36)}`,
    name: name === '' ? '' : `${name}${variant}`,
    prompt,
    kind: picture ? 'picture' : 'video',
    model: model.id,
    model_name: model.name,
    mode: i % 3 === 0 ? 'refs' : 'text',
    params: picture
      ? { resolution: '2K', aspect_ratio: aspect === 1 ? '1:1' : aspect === 3 / 4 ? '3:4' : '4:5' }
      : { resolution: i % 2 === 0 ? '480p' : '720p', duration: seconds, aspect_ratio: aspect > 1 ? '16:9' : '9:16', sound: i % 3 === 0 },
    width,
    height,
    duration_ms: picture ? 0 : seconds * 1000,
    resolution: picture ? 12 : i % 2 === 0 ? 0 : 1,
    has_audio: !picture && i % 3 === 0,
    made_by: maker,
    made_at: now - (i + 2) * 5 * HOUR,
    saved_by: saver,
    saved_at: now - (i + 1) * 3 * HOUR,
    poster: `${id}-a`,
    // a teammate's video made on their laptop: only its small picture is here; some are in the team's Drive too
    preview: onTheirLaptop ? null : `${id}-b`,
    proxy: picture || onTheirLaptop ? null : `${id}-c`,
    file: onTheirLaptop ? { where: 'laptop', device: 'sample', ext: 'mp4', bytes: 18_200_000, drive: i % 4 === 1 ? `https://drive.google.com/file/d/1sample${n.toString(36)}Zq8/view?usp=drivesdk` : null, drive_open: i % 8 === 1 } : null,
    thumbhash: null,
    mine: maker.id === ME.id,
    can_remove: false,
    hue,
    aspect,
  };
}

/** The sample library, the newest save first. */
let clips: Sample[] = Array.from({ length: 56 }, (_, i) => sample(55 - i)).reverse();
clips.sort((a, b) => b.saved_at - a.saved_at);
// the number follows the time it was saved, as on the server
clips.forEach((c, i) => {
  c.n = clips.length - i;
});
nextN = clips.length + 1;

/** The names the sample items of the project page are in the library under, by the item's id there. */
const marks = new Map<number, string>();
/** The library clip each of those items became. */
const clipOfItem = new Map<number, string>();

function base64(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s);
}

/** Gives a clip its sample picture, its blurred placeholder and (a video) something that plays. */
async function dress(c: Sample): Promise<void> {
  if (c.thumbhash === null && c.poster && c.poster.startsWith('lib-')) {
    c.thumbhash = base64(thumbOf(c.hue, c.aspect));
    const picture = pictureOf(c.hue, c.aspect);
    setSampleMedia(c.poster, picture);
    if (c.kind === 'picture' && c.preview) setSampleMedia(c.preview, picture);
  }
  if (c.kind === 'video' && c.preview && c.preview.startsWith('lib-')) {
    const clip = await clipOf(c.aspect);
    if (clip) {
      setSampleMedia(c.preview, clip);
      if (c.proxy) setSampleMedia(c.proxy, clip);
    }
  }
}

function changed(): void {
  window.dispatchEvent(new CustomEvent('dev:library-changed'));
}

function matches(c: Sample, q: LibraryQuery): boolean {
  const words = (q.q ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  const hay = `${c.name}\n${c.prompt}\n${c.made_by.name}`.toLowerCase();
  if (!words.every((w) => hay.includes(w))) return false;
  if (q.kind && c.kind !== q.kind) return false;
  if (q.model && c.model !== q.model && c.model_name.toLowerCase() !== q.model.toLowerCase()) return false;
  return true;
}

async function list(q: LibraryQuery, manager: boolean): Promise<LibraryList> {
  const all = clips.filter((c) => matches(c, q));
  const before = q.before ? Number(q.before) : Infinity;
  const limit = Math.max(1, Math.min(q.limit ?? 120, 500));
  const from = all.filter((c) => c.n < before);
  const rows = from.slice(0, limit);
  await Promise.all(rows.map(dress));
  const used = new Set(clips.map((c) => c.model));
  return {
    total: all.length,
    rows: rows.map(({ hue: _hue, aspect: _aspect, ...c }) => ({ ...c, can_remove: c.mine || manager })),
    next: from.length > limit ? String(rows[rows.length - 1].n) : null,
    models: MODELS.filter((m) => used.has(m.id)),
  };
}

/** Answers one command of the library. `rows` reads an item of the sample project page (dev.ts hands it in). */
export async function devLibrary(cmd: string, a: Record<string, unknown>, manager: boolean, rows: (ids: number[]) => Promise<Row[]>): Promise<unknown> {
  switch (cmd) {
    case 'library_list':
      if (typeof location !== 'undefined' && location.search.includes('broken')) throw 'Could not reach the server. Try again.';
      if (typeof location !== 'undefined' && location.search.includes('empty')) return { total: 0, rows: [], next: null, models: [] };
      return list((a.query ?? {}) as LibraryQuery, manager);
    case 'library_marks':
      return { marks: [...marks].map(([id, name]) => ({ id, name })) };
    case 'library_save': {
      const name = String(a.name ?? '').trim();
      if (typeof a.generation === 'string') {
        const c = clips.find((x) => x.id === a.generation);
        if (!c) throw 'That item does not exist.';
        c.name = name;
        for (const [item, clip] of clipOfItem) if (clip === c.id) marks.set(item, name);
        changed();
        return { clip: c };
      }
      const item = Number(a.id);
      const known = clipOfItem.get(item);
      const there = known ? clips.find((x) => x.id === known) : undefined;
      if (there) {
        there.name = name;
      } else {
        const row = (await rows([item]))[0];
        if (!row) throw 'That item does not exist.';
        if (row.status !== 2) throw 'Only a finished take can be saved to the library.';
        const n = nextN++;
        const picture = row.resolution >= 10 && row.resolution <= 13;
        let params: Record<string, unknown> = {};
        try {
          params = JSON.parse(row.params_json) as Record<string, unknown>;
        } catch {
          params = {};
        }
        const made = MODELS.find((m) => m.id === row.model);
        const maker = row.mine === false ? { id: 'u2', name: row.made_by_name ?? 'Sana Malik' } : ME;
        clips.unshift({
          id: `item-${item}`, n, short: `g${(1296 + n).toString(36)}`, name, prompt: row.prompt,
          kind: picture ? 'picture' : 'video', model: row.model, model_name: made?.name ?? row.model, mode: row.mode, params,
          width: row.width, height: row.height, duration_ms: row.duration_ms, resolution: row.resolution, has_audio: row.has_audio,
          made_by: maker, made_at: row.created_at * 1000, saved_by: ME, saved_at: Date.now(),
          poster: row.poster, preview: row.preview, proxy: row.proxy, thumbhash: null, mine: maker.id === ME.id, can_remove: true,
          hue: 0, aspect: row.width > 0 && row.height > 0 ? row.width / row.height : 9 / 16,
        });
        clipOfItem.set(item, `item-${item}`);
      }
      marks.set(item, name);
      changed();
      return { clip: clips.find((x) => x.id === clipOfItem.get(item)) ?? null };
    }
    case 'library_remove': {
      const id = typeof a.generation === 'string' ? a.generation : clipOfItem.get(Number(a.id));
      clips = clips.filter((c) => c.id !== id);
      for (const [item, clip] of clipOfItem) {
        if (clip === id) {
          marks.delete(item);
          clipOfItem.delete(item);
        }
      }
      changed();
      return { id, in_library: false };
    }
    case 'library_download': {
      const stem = String(a.name ?? '').trim() || 'clip';
      return `C:\\Temp\\Downloads\\Tavio Generator\\Library\\${stem.replace(/[<>:"/\\|?*]/g, '_')}_${String(a.short)}.${a.picture ? 'jpg' : 'mp4'}`;
    }
    case 'library_show_in_folder':
      throw 'This is sample data: there is no folder to open.';
    default:
      throw `The sample data has no answer for "${cmd}" yet.`;
  }
}
