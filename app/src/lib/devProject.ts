// Sample answers for the project page's commands: the models, the gallery, generating and the reference files. Used
// only when the UI runs in a plain browser (the Vite page); dev.ts hands every command it does not know to
// `devProject`. The answers have the formats of the real app core: the binary tile index of crates/core/src/tile.rs,
// the rows of `rows`, the sentences of its refusals.
//
// To look at more of the Make form:
//   - add ?models to the address: a second video model and a picture model appear, and with them the Picture side
//     and the model picker (without it there is one video model, limited to 480p, as a manager would set it, and
//     the Picture side is shown off);
//   - write the word "refuse" in a prompt to see the server refuse a request;
//   - to see a manager's change reach an open Make form, run `devModels(...)` in the browser's console: it changes the
//     sample list and tells the page, as the app core does. `devModels()` alone lets Quality be 480p and 720p and puts
//     the form on 720p; `devModels('limit')` takes 720p away again; `devModels('off')` switches the form's model off.
import { rgbaToThumbHash } from 'thumbhash';
import type { Filter, GenerateRequest, Generated, ProjectCard, RefFile, RefUse, Row } from './ipc';
import type { ModelView, ParamValue } from './manifest';
import { sampleDriveLink, sampleDriveOpen } from './devDrive';
import { setSampleMedia } from './sampleMedia';

// ---------------------------------------------------------------- the models

/** The built-in video model as a manager limited it: 480p only. `only` lists what the manager allows. */
const seedance: ModelView = {
  caps: ['return_last_frame'],
  manifest: {
    id: 'seedance-2.5',
    name: 'Seedance 2.5',
    kind: 'video',
    prompt_max_chars: 20480,
    modes: [
      { id: 'text', tab: 'create', inputs: [], required: [] },
      { id: 'refs', tab: 'create', inputs: ['image', 'video', 'audio'], required: [] },
      { id: 'frames', tab: 'create', inputs: ['start', 'end'], required: ['start'] },
      { id: 'edit', tab: 'edit', inputs: ['source', 'image'], required: ['source'] },
    ],
    inputs: [
      { role: 'image', kind: 'image', max: 30, mention: 'Image', label: 'Image', plural: 'images' },
      { role: 'video', kind: 'video', max: 10, max_total_ms: 30000, mention: 'Video', label: 'Video', plural: 'videos', total_label: 'Reference videos' },
      { role: 'audio', kind: 'audio', max: 10, max_total_ms: 30000, mention: 'Audio', label: 'Audio', plural: 'audio clips', total_label: 'Reference audio' },
      { role: 'start', kind: 'image', max: 1, label: 'Start frame', plural: 'start frame', hint: 'First image of the video' },
      { role: 'end', kind: 'image', max: 1, label: 'End frame', plural: 'end frame', hint: 'Optional', requires: 'start' },
      { role: 'source', kind: 'video', max: 1, min_ms: 4000, max_ms: 30000, label: 'Source video', plural: 'source video', hint: 'The video you want to change' },
    ],
    params: [
      { id: 'duration', label: 'Duration', kind: 'int_or_auto', min: 4, max: 30, default: 10, options: [], presets: ['auto', 5, 8, 10, 15, 20, 30], unit: 's', place: 'cell', hint: '4 to 30 seconds. Auto lets the model choose.' },
      {
        id: 'aspect_ratio', label: 'Aspect ratio', kind: 'enum', options: ['auto', '9:16', '16:9', '1:1', '3:4', '4:3', '21:9'], presets: [], default: '9:16', place: 'cell',
        lock: { modes: ['frames', 'edit'], value: 'auto', hint: 'Follows the frame or the source video' },
      },
      { id: 'resolution', label: 'Quality', kind: 'enum', options: ['480p'], only: ['480p'], presets: [], default: '480p', place: 'cell' },
      { id: 'sound', label: 'Sound', kind: 'bool', options: [], presets: [], default: true, place: 'prompt' },
      { id: 'return_last_frame', label: 'Save the last frame', kind: 'bool', options: [], presets: [], default: false, place: 'more', needs: 'return_last_frame', hint: 'Keeps the final frame as an image, ready to start the next clip.' },
      { id: 'web_search', label: 'Web search', kind: 'bool', options: [], presets: [], default: false, place: 'more', needs: 'web_search', hint: 'Lets the model look up real places and objects named in the prompt.' },
    ],
  },
};

/** With ?models: a second video model (two lengths only, no editing) and a picture model. */
const more: ModelView[] = [
  {
    caps: [],
    manifest: {
      id: 'kling-4.0',
      name: 'Kling 4.0',
      kind: 'video',
      prompt_max_chars: 2500,
      modes: [
        { id: 'text', tab: 'create', inputs: [], required: [] },
        { id: 'frames', tab: 'create', inputs: ['start', 'end'], required: ['start'] },
      ],
      inputs: [
        { role: 'start', kind: 'image', max: 1, label: 'Start frame', plural: 'start frame', hint: 'First image of the video' },
        { role: 'end', kind: 'image', max: 1, label: 'End frame', plural: 'end frame', hint: 'Optional', requires: 'start' },
      ],
      params: [
        { id: 'duration', label: 'Duration', kind: 'int', min: 5, max: 10, default: 5, options: [], presets: [5, 10], only: [5, 10], unit: 's', place: 'cell' },
        { id: 'aspect_ratio', label: 'Aspect ratio', kind: 'enum', options: ['9:16', '16:9', '1:1'], presets: [], default: '9:16', place: 'cell', lock: { modes: ['frames'], value: '9:16', hint: 'Follows the start frame' } },
        { id: 'resolution', label: 'Quality', kind: 'enum', options: ['720p', '1080p'], presets: [], default: '720p', place: 'cell' },
      ],
    },
  },
  {
    caps: [],
    manifest: {
      id: 'nano-banana-pro',
      name: 'Nano Banana Pro',
      kind: 'image',
      prompt_max_chars: 4000,
      modes: [
        { id: 'text', tab: 'create', inputs: [], required: [] },
        { id: 'refs', tab: 'create', inputs: ['image'], required: [] },
      ],
      inputs: [{ role: 'image', kind: 'image', max: 8, mention: 'Image', label: 'Image', plural: 'images' }],
      params: [
        { id: 'aspect_ratio', label: 'Aspect ratio', kind: 'enum', options: ['9:16', '16:9', '1:1', '3:4', '4:3'], presets: [], default: '9:16', place: 'cell' },
        { id: 'resolution', label: 'Size', kind: 'enum', options: ['1K', '2K'], presets: [], default: '2K', place: 'cell' },
      ],
    },
  },
];

let allModels = typeof location !== 'undefined' && location.search.includes('models') ? [seedance, ...more] : [seedance];

/** Quality of the first sample model, as a manager allows it. */
function quality(only: string[]): void {
  allModels = allModels.map((m, i) =>
    i !== 0 ? m : { ...m, manifest: { ...m.manifest, params: m.manifest.params.map((p) => (p.id === 'resolution' ? { ...p, options: only, only, default: only[0] } : p)) } },
  );
}

// A manager's change, played in the browser (see the top of this file).
if (typeof window !== 'undefined') {
  (window as unknown as { devModels(what?: string): void }).devModels = (what) => {
    if (what === 'off') allModels = allModels.slice(1);
    else quality(what === 'limit' ? ['480p'] : ['480p', '720p']);
    window.dispatchEvent(new CustomEvent('dev:models-changed'));
  };
}

// ---------------------------------------------------------------- pictures and the clip

/** A 32-character media name, as the app core's hashes are: one letter for the kind of file, then the number. */
const nameOf = (letter: string, n: number) => letter + n.toString(16).padStart(31, '0');

function rgbOf(hue: number, sat: number, light: number): [number, number, number] {
  const a = sat * Math.min(light, 1 - light);
  const f = (n: number) => {
    const k = (n + hue / 30) % 12;
    return Math.round(255 * (light - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))));
  };
  return [f(0), f(8), f(4)];
}

/** The two colours of a sample picture: corner to corner, light to dark. */
function coloursOf(hue: number): [[number, number, number], [number, number, number]] {
  return [rgbOf(hue, 0.4, 0.36), rgbOf((hue + 40) % 360, 0.45, 0.12)];
}

/** A flat picture in one colour family, standing in for a poster or a reference picture. */
export function pictureOf(hue: number, aspect: number): string {
  const [a, b] = coloursOf(hue).map((c) => `rgb(${c.join(',')})`);
  const w = 360;
  const h = Math.round(w / aspect);
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}">` +
    `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>` +
    `<radialGradient id="s" cx="0.3" cy="0.3" r="0.6"><stop offset="0" stop-color="#fff" stop-opacity="0.16"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient></defs>` +
    `<rect width="${w}" height="${h}" fill="url(#g)"/><rect width="${w}" height="${h}" fill="url(#s)"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** The blurred placeholder of the same picture, as the tile index carries it (a ThumbHash, at most 28 bytes). */
export function thumbOf(hue: number, aspect: number): Uint8Array {
  const [a, b] = coloursOf(hue);
  const w = aspect >= 1 ? 16 : Math.max(4, Math.round(16 * aspect));
  const h = aspect >= 1 ? Math.max(4, Math.round(16 / aspect)) : 16;
  const rgba = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const t = (x / (w - 1) + y / (h - 1)) / 2;
      const o = (y * w + x) * 4;
      for (let c = 0; c < 3; c++) rgba[o + c] = Math.round(a[c] + (b[c] - a[c]) * t);
      rgba[o + 3] = 255;
    }
  }
  const hash = rgbaToThumbHash(w, h, rgba);
  return hash.length <= 28 ? hash : new Uint8Array(0);
}

const clips = new Map<string, Promise<string | null>>();

/**
 * One short moving clip per shape, drawn and recorded in the browser the first time it is needed: there is no video
 * file to load, and the hover preview and the player need something that plays. Null where the browser cannot record.
 */
export function clipOf(aspect: number): Promise<string | null> {
  const key = aspect.toFixed(2);
  let made = clips.get(key);
  if (!made) {
    made = new Promise<string | null>((resolve) => {
      try {
        const canvas = document.createElement('canvas');
        canvas.width = aspect >= 1 ? 320 : Math.round(320 * aspect);
        canvas.height = aspect >= 1 ? Math.round(320 / aspect) : 320;
        const ctx = canvas.getContext('2d');
        if (!ctx) throw new Error('no canvas');
        const { width: w, height: h } = canvas;
        const recorder = new MediaRecorder(canvas.captureStream(25), { mimeType: 'video/webm' });
        const parts: Blob[] = [];
        recorder.ondataavailable = (e) => parts.push(e.data);
        recorder.onstop = () => resolve(parts.length > 0 ? URL.createObjectURL(new Blob(parts, { type: 'video/webm' })) : null);
        recorder.onerror = () => resolve(null);
        const start = performance.now();
        const draw = () => {
          const t = Math.min(1, (performance.now() - start) / 1600);
          const back = ctx.createLinearGradient(0, 0, w, h);
          back.addColorStop(0, '#2b3442');
          back.addColorStop(1, '#0d1117');
          ctx.fillStyle = back;
          ctx.fillRect(0, 0, w, h);
          // a soft light that crosses the picture once
          const x = (t * 1.6 - 0.3) * w;
          const light = ctx.createRadialGradient(x, h * 0.45, 0, x, h * 0.45, Math.max(w, h) * 0.45);
          light.addColorStop(0, 'rgba(255,255,255,0.5)');
          light.addColorStop(1, 'rgba(255,255,255,0)');
          ctx.fillStyle = light;
          ctx.fillRect(0, 0, w, h);
          ctx.fillStyle = 'rgba(255,255,255,0.85)';
          ctx.font = '600 16px sans-serif';
          ctx.textAlign = 'center';
          ctx.fillText('Sample clip', w / 2, h / 2);
          if (t < 1) setTimeout(draw, 40);
          else recorder.stop();
        };
        recorder.start();
        draw();
      } catch (e) {
        console.warn('the sample clip could not be made', e);
        resolve(null);
      }
    });
    clips.set(key, made);
  }
  return made;
}

// ---------------------------------------------------------------- the reference library

const files = new Map<number, RefFile>();
let nextFile = 1;

const KIND_OF: Record<string, 'image' | 'video' | 'audio'> = {
  png: 'image', jpg: 'image', jpeg: 'image', webp: 'image', mp4: 'video', mov: 'video', webm: 'video', mp3: 'audio', wav: 'audio', m4a: 'audio',
};
const NOT_SUPPORTED = 'That file type is not supported. Use PNG, JPG or WebP images, MP4, MOV or WebM videos, MP3, WAV or M4A audio.';

/** A file of the sample library. A picture and a video get a still to show; audio has none. */
function sampleFile(kind: 'image' | 'video' | 'audio', name: string, hue: number): RefFile {
  const id = nextFile++;
  const file: RefFile = {
    id,
    hash: nameOf('d', id),
    kind,
    ext: name.slice(name.lastIndexOf('.') + 1).toLowerCase(),
    name,
    bytes: 180_000 + id * 7_300,
    width: kind === 'audio' ? 0 : 1080,
    height: kind === 'audio' ? 0 : 1440,
    duration_ms: kind === 'image' ? 0 : 6000,
    thumb: kind === 'audio' ? null : nameOf('e', id),
  };
  if (file.thumb) setSampleMedia(file.thumb, pictureOf(hue, 3 / 4));
  if (kind === 'image') setSampleMedia(file.hash, pictureOf(hue, 3 / 4));
  files.set(id, file);
  return file;
}

/** What a pasted file is, from its first bytes. */
function sniff(bytes: Uint8Array): { kind: 'image' | 'video'; ext: string; type: string } {
  const at = (i: number, text: string) => [...text].every((c, k) => bytes[i + k] === c.charCodeAt(0));
  if (at(4, 'ftyp')) return { kind: 'video', ext: 'mp4', type: 'video/mp4' };
  if (bytes[0] === 0x1a && bytes[1] === 0x45) return { kind: 'video', ext: 'webm', type: 'video/webm' };
  if (at(0, 'RIFF') && at(8, 'WEBP')) return { kind: 'image', ext: 'webp', type: 'image/webp' };
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return { kind: 'image', ext: 'jpg', type: 'image/jpeg' };
  return { kind: 'image', ext: 'png', type: 'image/png' };
}

// ---------------------------------------------------------------- the items of a project

const STATUS = { queued: 0, running: 1, done: 2, failed: 3, cancelled: 4 } as const;
const SHAPES: [string, number][] = [['9:16', 9 / 16], ['9:16', 9 / 16], ['16:9', 16 / 9], ['9:16', 9 / 16], ['1:1', 1], ['9:16', 9 / 16], ['3:4', 3 / 4]];
const FAILS: { status: number; reason: number; code: string | null; why: string | null }[] = [
  { status: STATUS.failed, reason: 1, code: 'content_policy', why: null },
  { status: STATUS.failed, reason: 2, code: 'timeout', why: null },
  { status: STATUS.failed, reason: 4, code: 'content_policy', why: 'real_person' },
  { status: STATUS.cancelled, reason: 5, code: null, why: null },
  { status: STATUS.failed, reason: 3, code: 'rejected', why: 'This setting is not available.' },
];
const PROMPTS = [
  'Close-up of an older Labrador getting up slowly from its bed in a plain living room.',
  'A hand puts three drops from the amber dropper bottle onto a bowl of dog food.',
  'The dog walks beside its owner on a quiet street, steady and relaxed.',
  'A vet in a plain clinic gently bends the back leg of a calm Labrador.',
  'The bottle stands on a kitchen counter, the label facing the camera.',
  'The owner sits on the floor and strokes the dog behind the ears.',
  'A woman reads the back of the bottle at a kitchen table.',
  'The Labrador climbs three steps to the front door without stopping.',
  'Slow push in on the dog asleep on a sofa, one paw twitching.',
  'The dog trots across a lawn towards the camera, ears up.',
];

interface Item {
  id: number;
  project: number;
  createdAt: number;
  status: number;
  progress: number;
  reason: number;
  errorCode: string | null;
  errorReason: string | null;
  mode: string;
  prompt: string;
  params: Record<string, ParamValue>;
  model: string;
  shape: string;
  aspect: number;
  /** Seconds; 0 for a picture. */
  seconds: number;
  hue: number;
  downloaded: boolean;
  downloadPath: string | null;
  refs: RefUse[];
  /** Percent gained on each tick while it is being made. */
  speed: number;
  /** The blurred placeholder, made the first time the finished item is listed. */
  thumb?: Uint8Array;
  /** Removed from the gallery ("Remove from my gallery"): listed under "Removed by me" until it is put back. */
  removed?: boolean;
}

const byProject = new Map<number, Item[]>();
let cards: ProjectCard[] = [];
let nextItem = 900_000;

const isPicture = (it: Item) => it.seconds === 0;
const active = (it: Item) => it.status === STATUS.queued || it.status === STATUS.running;

function downloadPathOf(it: Item): string {
  return `C:\\Temp\\Downloads\\Tavio Generator\\take-${it.id}.${isPicture(it) ? 'png' : 'mp4'}`;
}

/** The sample items of a project: as many as its card says, the newest first, with as many being made as it says. */
function itemsOf(project: number): Item[] {
  let list = byProject.get(project);
  if (list) return list;
  const card = cards.find((c) => c.id === project);
  const count = card?.count ?? 0;
  const running = Math.min(card?.running ?? 0, count);
  const now = Math.floor(Date.now() / 1000);
  list = [];
  for (let k = 0; k < count; k++) {
    const [shape, aspect] = SHAPES[(k * 3 + project) % SHAPES.length];
    const hue = (project * 47 + k * 29) % 360;
    const fail = k >= running && k % 7 === 5 ? FAILS[Math.floor(k / 7) % FAILS.length] : null;
    const picture = !fail && k >= running && k % 5 === 3;
    const seconds = picture ? 0 : [5, 10, 8, 10, 15][k % 5];
    const mode = k % 4 === 1 ? 'refs' : k % 9 === 4 ? 'frames' : 'text';
    const refs: RefUse[] =
      mode === 'refs'
        ? [{ role: 'image', ord: 0, file: sampleFile('image', 'dog-on-bed.jpg', hue + 20) }, { role: 'image', ord: 1, file: sampleFile('image', 'bottle.png', hue + 200) }]
        : mode === 'frames'
          ? [{ role: 'start', ord: 0, file: sampleFile('image', 'first-frame.png', hue) }, { role: 'end', ord: 0, file: sampleFile('image', 'last-frame.png', hue + 30) }]
          : [];
    const it: Item = {
      id: project * 1000 + (count - k),
      project,
      // the ones being made were sent in the last minutes; older ones are spread over hours and days
      createdAt: now - (k < running ? 40 + k * 55 : 180 * k * k + 600),
      status: k < running ? (k === 0 && running > 1 ? STATUS.queued : STATUS.running) : fail ? fail.status : STATUS.done,
      progress: k < running ? (k === 0 && running > 1 ? 0 : (k * 37 + 12) % 90) : fail ? 0 : 100,
      reason: fail?.reason ?? 0,
      errorCode: fail?.code ?? null,
      errorReason: fail?.why ?? null,
      mode,
      prompt: PROMPTS[(k + project) % PROMPTS.length] + (mode === 'refs' ? ' The dog is @Image1, the bottle is @Image2.' : ''),
      params: picture
        ? { aspect_ratio: shape, resolution: '2K' }
        : { duration: seconds, aspect_ratio: mode === 'frames' ? 'auto' : shape, resolution: '480p', sound: k % 3 !== 0 },
      model: picture ? 'nano-banana-pro' : 'seedance-2.5',
      shape,
      aspect,
      seconds,
      hue,
      downloaded: false,
      downloadPath: null,
      refs,
      speed: 1,
    };
    if (it.status === STATUS.done && k % 4 === 2) {
      it.downloaded = true;
      it.downloadPath = downloadPathOf(it);
    }
    list.push(it);
  }
  byProject.set(project, list);
  startClock();
  return list;
}

function find(id: number): Item | undefined {
  for (const list of byProject.values()) {
    const hit = list.find((it) => it.id === id);
    if (hit) return hit;
  }
  return undefined;
}

function matches(it: Item, f: Filter): boolean {
  // the gallery holds what is not removed; "Removed by me" holds the removed ones
  if ((it.removed === true) !== (f.removed_only === true)) return false;
  if (f.query.trim() !== '' && !it.prompt.toLowerCase().includes(f.query.trim().toLowerCase())) return false;
  if (f.since !== null && it.createdAt < f.since) return false;
  if (f.hide_failed && (it.status === STATUS.failed || it.status === STATUS.cancelled)) return false;
  return !f.downloaded_only || it.downloaded;
}

/** The tile index of these items: a 16-byte header, then one 64-byte record each (crates/core/src/tile.rs). */
function encode(items: Item[]): ArrayBuffer {
  const sorted = [...items].sort((a, b) => b.createdAt - a.createdAt || b.id - a.id);
  const out = new Uint8Array(16 + sorted.length * 64);
  const view = new DataView(out.buffer);
  out.set([0x54, 0x4b, 0x49, 0x58]); // "TKIX"
  view.setUint32(4, 1, true);
  view.setUint32(8, sorted.length, true);
  view.setUint32(12, 64, true);
  sorted.forEach((it, i) => {
    const o = 16 + i * 64;
    const done = it.status === STATUS.done;
    const video = done && !isPicture(it);
    view.setUint32(o, it.id, true);
    view.setUint32(o + 4, it.createdAt, true);
    view.setFloat32(o + 8, it.aspect, true);
    view.setUint16(o + 12, done ? it.seconds * 10 : 0, true);
    out[o + 14] = it.status;
    // another person's video has no clip here (its file is on their laptop): no play mark for the pointer
    const here = video && madeBy(it).mine;
    out[o + 15] = (it.downloaded ? 1 : 0) | (video && it.params.sound === true ? 2 : 0) | (done ? 4 : 0) | (here ? 8 | 16 : 0);
    out[o + 16] = it.params.resolution === '720p' ? 1 : it.params.resolution === '1080p' ? 2 : it.params.resolution === '480p' ? 0 : 255;
    out[o + 17] = it.progress;
    out[o + 19] = it.reason;
    if (done) {
      const poster = nameOf('a', it.id);
      if (!it.thumb) {
        it.thumb = thumbOf(it.hue, it.aspect);
        setSampleMedia(poster, pictureOf(it.hue, it.aspect));
      }
      for (let k = 0; k < 16; k++) out[o + 20 + k] = parseInt(poster.slice(k * 2, k * 2 + 2), 16);
      out[o + 18] = it.thumb.length;
      out.set(it.thumb, o + 36);
    }
  });
  return out.buffer;
}

/** The whole record of an item, as `rows` gives it. A finished video's clip is ready before the row is handed out. */
async function rowOf(it: Item): Promise<Row> {
  const done = it.status === STATUS.done;
  const video = done && !isPicture(it);
  // another person's item: only its small picture is here; the full file is on the laptop that made it
  const theirs = !madeBy(it).mine;
  const clip = video && !theirs ? await clipOf(it.aspect) : null;
  if (clip) {
    setSampleMedia(nameOf('b', it.id), clip);
    setSampleMedia(nameOf('c', it.id), clip);
  }
  const height = it.params.resolution === '480p' ? 480 : 1080;
  return {
    id: it.id,
    project_id: it.project,
    created_at: it.createdAt,
    status: it.status,
    progress: it.progress,
    mode: it.mode,
    prompt: it.prompt,
    params_json: JSON.stringify(it.params),
    width: it.aspect >= 1 ? Math.round(height * it.aspect) : height,
    height: it.aspect >= 1 ? height : Math.round(height / it.aspect),
    duration_ms: done ? it.seconds * 1000 : 0,
    resolution: it.params.resolution === '720p' ? 1 : it.params.resolution === '1080p' ? 2 : it.params.resolution === '480p' ? 0 : 255,
    has_audio: video && it.params.sound === true,
    downloaded: it.downloaded,
    error_code: it.errorCode,
    error_reason: it.errorReason,
    poster: done ? nameOf('a', it.id) : null,
    preview: clip ? nameOf('b', it.id) : null,
    proxy: clip ? nameOf('c', it.id) : null,
    model: it.model,
    download_path: it.downloadPath,
    archived: done && it.id % 3 === 0,
    // in a project someone else shared, most items are its maker's and a few are this person's own
    ...madeBy(it),
    removed: it.removed === true,
    // The full file is on the laptop that made it: an own item on this one, a teammate's on theirs. Some are in
    // the team's Google Drive as well (devDrive.ts); "Open in Drive" is there when the link opens for the person.
    file_where: done ? 'laptop' : null,
    own_file: done && !theirs ? `own/${it.id}.${isPicture(it) ? 'jpg' : 'mp4'}` : null,
    drive_link: done ? sampleDriveLink(it.project, it.id, !theirs) : null,
    drive_open: sampleDriveOpen(it.project),
    refs: it.refs,
  };
}

/** Who made a sample item: in a shared project its maker made three of every four (never the ones made just now). */
function madeBy(it: Item): { mine: boolean; made_by_name: string | null } {
  const card = cards.find((c) => c.id === it.project);
  const theirs = card !== undefined && card.mine === false && it.id < 900_000 && it.id % 4 !== 0;
  return { mine: !theirs, made_by_name: theirs ? (card.owner_name ?? null) : 'Demo Manager' };
}

// ---------------------------------------------------------------- time passing

let clock: ReturnType<typeof setInterval> | undefined;

/** Tells the page that items changed, as the app core does (`gens-changed`). */
function changed(project: number, ids: number[]): void {
  window.dispatchEvent(new CustomEvent('dev:gens-changed', { detail: { project_id: project, ids } }));
}

/** While something is being made: every tick each one moves on a little, and a waiting one starts when fewer than two run. */
function startClock(): void {
  if (clock !== undefined) return;
  clock = setInterval(() => {
    let busy = false;
    for (const [project, list] of byProject) {
      const ids: number[] = [];
      const card = cards.find((c) => c.id === project);
      let running = list.filter((it) => it.status === STATUS.running).length;
      // the oldest first, so the one that waited longest starts first
      for (const it of [...list].reverse()) {
        if (it.status === STATUS.running) {
          it.progress = Math.min(100, it.progress + it.speed);
          if (it.progress >= 100) {
            it.status = STATUS.done;
            running -= 1;
            if (card) card.running = Math.max(0, card.running - 1);
          }
          ids.push(it.id);
        } else if (it.status === STATUS.queued && running < 2 && Date.now() / 1000 - it.createdAt > 6) {
          it.status = STATUS.running;
          running += 1;
          ids.push(it.id);
        }
      }
      if (list.some(active)) busy = true;
      if (ids.length > 0) changed(project, ids);
    }
    if (!busy) {
      clearInterval(clock);
      clock = undefined;
    }
  }, 1200);
}

// ---------------------------------------------------------------- the commands

function generate(req: GenerateRequest): Generated {
  const shared = cards.find((c) => c.id === req.project_id);
  if (shared && shared.mine === false && shared.access === 'view') {
    const message = `You can look at this project, but not make things in it. Ask ${shared.owner_name ?? 'its maker'} to let you edit it.`;
    return { id: null, problem: { code: 'view_only', message } };
  }
  if (/\brefuse/i.test(req.prompt)) return { id: null, problem: { code: 'setting_not_allowed', message: 'This setting is not available.' } };
  const model = allModels.find((m) => m.manifest.id === req.model);
  if (!model) return { id: null, problem: { code: 'no_route', message: 'This model is not available.' } };
  const list = itemsOf(req.project_id);
  const ratio = typeof req.params.aspect_ratio === 'string' ? req.params.aspect_ratio : '9:16';
  const [w, h] = ratio.split(':').map(Number);
  const picture = model.manifest.kind === 'image';
  const counts: Record<string, number> = {};
  const it: Item = {
    id: nextItem++,
    project: req.project_id,
    createdAt: Math.floor(Date.now() / 1000),
    status: STATUS.queued,
    progress: 0,
    reason: 0,
    errorCode: null,
    errorReason: null,
    mode: req.mode,
    prompt: req.prompt,
    params: req.params,
    model: req.model,
    shape: w > 0 && h > 0 ? ratio : '9:16',
    aspect: w > 0 && h > 0 ? w / h : 9 / 16,
    seconds: picture ? 0 : typeof req.params.duration === 'number' ? req.params.duration : 8,
    hue: (nextItem * 53) % 360,
    downloaded: false,
    downloadPath: null,
    refs: req.refs.flatMap((r) => {
      const file = files.get(r.ref_id);
      if (!file) return [];
      counts[r.role] = (counts[r.role] ?? 0) + 1;
      return [{ role: r.role, ord: counts[r.role] - 1, file }];
    }),
    speed: 4,
  };
  list.unshift(it);
  const card = cards.find((c) => c.id === req.project_id);
  if (card) {
    card.count += 1;
    card.running += 1;
    card.last_created_at = Date.now();
  }
  startClock();
  return { id: it.id, problem: null };
}

function cancel(id: number): void {
  const it = find(id);
  if (!it) throw 'That video does not exist.';
  if (it.status !== STATUS.queued) throw 'This video is already being made.';
  it.status = STATUS.cancelled;
  it.reason = 5;
  const card = cards.find((c) => c.id === it.project);
  if (card) card.running = Math.max(0, card.running - 1);
  changed(it.project, [id]);
}

/** "Remove from my gallery" and "Put back in my gallery": the item changes lists, and the page is told to read again. */
function setRemoved(id: number, removed: boolean): void {
  const it = find(id);
  if (!it) throw 'That video does not exist.';
  it.removed = removed;
  window.dispatchEvent(new CustomEvent('dev:gens-changed', { detail: { project_id: it.project, ids: [], resync: true } }));
}

function download(id: number): string {
  const it = find(id);
  if (!it) throw 'That video does not exist.';
  if (it.status !== STATUS.done) throw 'Only finished videos can be downloaded.';
  const maker = madeBy(it);
  if (!maker.mine) throw `The file is on ${maker.made_by_name ?? 'its maker'}'s laptop.`;
  it.downloaded = true;
  it.downloadPath = downloadPathOf(it);
  return it.downloadPath;
}

/** One chosen file of the sample library; it arrives after a moment, as a real file does. */
async function addPath(path: string): Promise<RefFile> {
  const name = path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1);
  const kind = KIND_OF[name.slice(name.lastIndexOf('.') + 1).toLowerCase()];
  await new Promise((resolve) => setTimeout(resolve, 600));
  if (!kind) throw NOT_SUPPORTED;
  return sampleFile(kind, name, (nextFile * 67) % 360);
}

function addBytes(bytes: Uint8Array): RefFile {
  const what = sniff(bytes);
  const id = nextFile++;
  const file: RefFile = {
    id, hash: nameOf('d', id), kind: what.kind, ext: what.ext, name: `pasted-${id}.${what.ext}`, bytes: bytes.length, width: 0, height: 0, duration_ms: 0, thumb: null,
  };
  setSampleMedia(file.hash, URL.createObjectURL(new Blob([bytes.slice()], { type: what.type })));
  files.set(id, file);
  return file;
}

function setProbe(a: Record<string, unknown>): RefFile {
  const file = files.get(Number(a.id));
  if (!file) throw 'That file is not in the library.';
  const next: RefFile = { ...file, width: Number(a.width), height: Number(a.height), duration_ms: Number(a.durationMs) };
  if (Array.isArray(a.thumb)) {
    next.thumb = nameOf('e', file.id);
    setSampleMedia(next.thumb, URL.createObjectURL(new Blob([new Uint8Array(a.thumb as number[])], { type: 'image/webp' })));
  }
  files.set(file.id, next);
  return next;
}

/** Answers one command of the project page. `projects` is dev.ts's list of cards: its counts follow what is made here. */
export async function devProject(cmd: string, a: Record<string, unknown>, raw: unknown, projects: ProjectCard[]): Promise<unknown> {
  cards = projects;
  switch (cmd) {
    case 'models':
      return allModels;
    case 'tile_index':
      return encode(itemsOf(Number(a.projectId)).filter((it) => matches(it, a.filter as Filter)));
    case 'tiles_for': {
      const ids = new Set(a.ids as number[]);
      return encode(itemsOf(Number(a.projectId)).filter((it) => ids.has(it.id) && matches(it, a.filter as Filter)));
    }
    case 'rows':
      return Promise.all((a.ids as number[]).flatMap((id) => { const it = find(id); return it ? [rowOf(it)] : []; }));
    case 'generate':
      return generate(a.req as GenerateRequest);
    case 'cancel_generation':
      return cancel(Number(a.id));
    case 'generation_remove':
      return setRemoved(Number(a.id), true);
    case 'generation_restore':
      return setRemoved(Number(a.id), false);
    case 'download':
      return download(Number(a.id));
    case 'show_in_folder':
      throw 'This is sample data: there is no folder to open.';
    // making on the laptop: the sample data has no video to draw a small picture of
    case 'posters_wanted':
      return [];
    case 'poster_made':
    case 'poster_failed':
      return null;
    case 'ref_add_path':
      return addPath(String(a.path));
    // the sample library's pictures have their small picture from the start
    case 'ref_thumb': {
      const file = files.get(Number(a.id));
      if (!file) throw 'That file is not in the library.';
      return file;
    }
    case 'ref_add_bytes':
      return addBytes(raw as Uint8Array);
    case 'ref_set_probe':
      return setProbe(a);
    case 'ref_files':
      return (a.ids as number[]).flatMap((id) => { const f = files.get(id); return f ? [f] : []; });
    default:
      throw `The sample data has no answer for "${cmd}" yet.`;
  }
}
