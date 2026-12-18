// Fake answers for the manager commands of version 2: Models and APIs, Production, History and Costs. Used only when
// the UI runs in a plain browser (the Vite page): `dev.ts` hands every command it does not know to `devManage`. One
// set of made-up generations feeds the projects, the history and the costs, so the pages agree with each other.
// Nothing here is ever loaded inside the desktop app.
import type { Keys } from './manage';
import type { ManagedManifest, ManagedModel, ModelPatch, ModelRoute, ModelSetting, RouteEntry, SettingValue } from './manageModels';
import type { HistoryPage, HistoryQuery, HistoryRef, HistoryRow, HistoryState, ProjectsQuery, TeamProject, TeamProjects } from './oversight';
import type { SpendBy, SpendReport, SpendRow } from './spend';

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const now = Date.now();

/** 32 hex characters that depend only on `n`: a stand-in for a file's hash. */
function fakeHash(n: number): string {
  let x = (n * 2654435761 + 12345) >>> 0;
  let out = '';
  while (out.length < 32) {
    x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
    out += x.toString(16).padStart(8, '0');
  }
  return out.slice(0, 32);
}

// ---------------------------------------------------------------- the people (the same as on the People page)

const PEOPLE = [
  { id: 'u-demo', name: 'Demo Manager', email: 'manager@example.com' },
  { id: 'u2', name: 'Sana Malik', email: 'sana@example.com' },
  { id: 'u3', name: 'Bilal Ahmed', email: 'bilal@example.com' },
  { id: 'u4', name: 'Hira Qureshi', email: 'hira@example.com' },
];

// ---------------------------------------------------------------- models

function setting(id: string, label: string, kind: string, def: SettingValue, more: Partial<ModelSetting> = {}): ModelSetting {
  return { id, label, kind, default: def, options: [], presets: [], ...more };
}

function manifest(id: string, name: string, kind: string, params: ModelSetting[]): ManagedManifest {
  return { id, name, kind, prompt_max_chars: 20480, modes: [], inputs: [], params };
}

const sound = setting('sound', 'Sound', 'bool', true);

const MANIFESTS: ManagedManifest[] = [
  manifest('seedance-2.5', 'Seedance 2.5', 'video', [
    setting('duration', 'Duration', 'int_or_auto', 10, { min: 4, max: 30, presets: ['auto', 5, 8, 10, 15, 20, 30], unit: 's' }),
    setting('aspect_ratio', 'Aspect ratio', 'enum', '9:16', { options: ['auto', '9:16', '16:9', '1:1', '3:4', '4:3', '21:9'] }),
    setting('resolution', 'Quality', 'enum', '480p', { options: ['480p', '720p'] }),
    sound,
    setting('return_last_frame', 'Save the last frame', 'bool', false),
    setting('web_search', 'Web search', 'bool', false),
  ]),
  manifest('kling-4.0', 'Kling 4.0', 'video', [
    setting('duration', 'Duration', 'int', 5, { min: 5, max: 10, presets: [5, 10], unit: 's' }),
    setting('aspect_ratio', 'Aspect ratio', 'enum', '9:16', { options: ['9:16', '16:9', '1:1'] }),
    setting('resolution', 'Quality', 'enum', '720p', { options: ['720p', '1080p'] }),
    sound,
  ]),
  manifest('veo-3.1-lite', 'Veo 3.1 Lite', 'video', [
    setting('duration', 'Duration', 'int', 8, { min: 4, max: 8, presets: [4, 6, 8], unit: 's' }),
    setting('aspect_ratio', 'Aspect ratio', 'enum', '9:16', { options: ['9:16', '16:9'] }),
    setting('resolution', 'Quality', 'enum', '720p', { options: ['720p', '1080p'] }),
    sound,
  ]),
  manifest('nano-banana-pro', 'Nano Banana Pro', 'image', [
    setting('aspect_ratio', 'Aspect ratio', 'enum', '9:16', { options: ['1:1', '9:16', '16:9', '4:5', '3:4'] }),
    setting('resolution', 'Size', 'enum', '2K', { options: ['1K', '2K', '4K'] }),
  ]),
  manifest('seedream-4', 'Seedream 4', 'image', [
    setting('aspect_ratio', 'Aspect ratio', 'enum', '9:16', { options: ['1:1', '9:16', '16:9'] }),
    setting('resolution', 'Size', 'enum', '2K', { options: ['2K', '4K'] }),
  ]),
];

/** What the managers set for each model: its switch, its limits and its keys in order. */
const settings: Record<string, { enabled: boolean; allowed: ManagedModel['allowed']; routes: RouteEntry[] }> = {
  'seedance-2.5': {
    enabled: true,
    allowed: { resolution: ['480p'] },
    routes: [
      { account_id: 'k1', enabled: true },
      { account_id: 'k2', enabled: true },
      { account_id: 'k3', enabled: true },
      { account_id: 'k4', enabled: false },
    ],
  },
  'kling-4.0': { enabled: true, allowed: {}, routes: [{ account_id: 'k1', enabled: true }] },
  'veo-3.1-lite': { enabled: false, allowed: {}, routes: [] },
  'nano-banana-pro': {
    enabled: true,
    allowed: { resolution: ['1K', '2K'] },
    routes: [
      { account_id: 'k1', enabled: true },
      { account_id: 'k2', enabled: true },
    ],
  },
  'seedream-4': { enabled: false, allowed: {}, routes: [{ account_id: 'k4', enabled: true }] },
};

/** The APIs that have a price for each model: a key of any other API is refused, as the team server does. */
const PRICED: Record<string, string[]> = {
  'seedance-2.5': ['kie', 'revana'],
  'kling-4.0': ['kie'],
  'veo-3.1-lite': ['kie'],
  'nano-banana-pro': ['kie'],
  'seedream-4': ['kie', 'revana'],
};

/** The keys of the Keys page's sample data, so both pages show the same ones. */
async function sampleKeys(): Promise<Keys['keys']> {
  const { devInvoke } = await import('./dev');
  return ((await devInvoke('manage_keys')) as Keys).keys;
}

function modelView(m: ManagedManifest, keys: Keys['keys']): ManagedModel {
  const s = settings[m.id];
  const routes: ModelRoute[] = [];
  for (const r of s.routes) {
    const key = keys.find((k) => k.id === r.account_id);
    if (!key) continue;
    routes.push({
      account_id: key.id,
      provider: key.provider,
      label: key.label,
      enabled: r.enabled,
      account_enabled: key.enabled,
      priority: routes.length,
      in_flight: key.in_flight,
    });
  }
  return { id: m.id, label: m.name, kind: m.kind, enabled: s.enabled, allowed: s.allowed, manifest: m, routes, maker: '', source: 'builtin', unusable: null, left_out: [], offered: true, arrived_at: 0, prices: [], made_with: 'api', on_flow: false, flow: null };
}

function findManifest(id: unknown): ManagedManifest {
  const m = MANIFESTS.find((x) => x.id === id);
  if (!m) throw 'There is no such model.';
  return m;
}

function patchModel(id: unknown, patch: ModelPatch, keys: Keys['keys']): ManagedModel {
  const m = findManifest(id);
  const s = settings[m.id];
  if (patch.allowed !== undefined) {
    for (const [settingId, values] of Object.entries(patch.allowed)) {
      const p = m.params.find((x) => x.id === settingId);
      if (!p) throw `${settingId} is not a setting of this model.`;
      if (values.length === 0) throw `Allow at least one value for ${p.label}, or leave it out to allow everything.`;
    }
    s.allowed = patch.allowed;
  }
  if (patch.enabled !== undefined) s.enabled = patch.enabled;
  if (patch.label !== undefined) m.name = patch.label;
  return modelView(m, keys);
}

function setRoutes(id: unknown, wanted: RouteEntry[], keys: Keys['keys']): ManagedModel {
  const m = findManifest(id);
  for (const w of wanted) {
    const key = keys.find((k) => k.id === w.account_id);
    if (!key) throw 'There is no such key.';
    if (!PRICED[m.id].includes(key.provider)) {
      throw `${key.label} cannot be used for ${m.name} yet: there is no price for this model on ${key.provider}. A price has to be set on the server first.`;
    }
  }
  const s = settings[m.id];
  // a key the list no longer names stays in the list, switched off, after the others
  const left = s.routes.filter((r) => !wanted.some((w) => w.account_id === r.account_id)).map((r) => ({ ...r, enabled: false }));
  s.routes = [...wanted.map((w) => ({ account_id: w.account_id, enabled: w.enabled })), ...left];
  return modelView(m, keys);
}

// ---------------------------------------------------------------- projects and generations

interface SampleProject {
  id: string;
  short: string;
  name: string;
  owner: number;
  /** Another member, who also makes things in it. */
  guest?: number;
  created_at: number;
  empty?: boolean;
}

const PROJECTS: SampleProject[] = [
  { id: 'pr-49', short: 'p49', name: 'WK 46 Pet wellness hooks', owner: 1, created_at: now - 3 * HOUR },
  { id: 'pr-48', short: 'p48', name: 'CAM 345 Morning routine', owner: 2, created_at: now - 5 * HOUR },
  { id: 'pr-47', short: 'p47', name: 'Studio Hair Serum launch', owner: 1, guest: 3, created_at: now - 7 * HOUR },
  { id: 'pr-46', short: 'p46', name: 'Botanical oil testimonial hooks', owner: 3, created_at: now - DAY - 2 * HOUR },
  { id: 'pr-45', short: 'p45', name: 'Vitality 107 Daily energy', owner: 3, created_at: now - DAY - 6 * HOUR, empty: true },
  { id: 'pr-44', short: 'p44', name: 'CAM 340 Scalp care demo', owner: 2, guest: 0, created_at: now - 2 * DAY - HOUR },
  { id: 'pr-43', short: 'p43', name: 'SPOT 1640 Cinematic story', owner: 0, created_at: now - 3 * DAY - 4 * HOUR },
  { id: 'pr-42', short: 'p42', name: 'WK 44 Outdoor walk cuts', owner: 0, guest: 1, created_at: now - 9 * DAY },
  { id: 'pr-41', short: 'p41', name: 'SPOT 1536 Animated loop', owner: 1, created_at: now - 19 * DAY },
];

const PROMPTS = [
  'Close-up of a senior Labrador slowly standing up from a dog bed in a plain living room. Its back legs shake a little. Soft daylight from a window on the left. The camera stays still.',
  'A woman in her forties sits at a kitchen table and talks to the camera, holding an amber dropper bottle at chest height. Natural light, plain white wall behind her. She smiles at the end.',
  'Photorealistic image. A golden retriever lying on a vet clinic table while a vet in a white coat gently bends its back leg.',
  'Slow push-in on a bathroom mirror: a man in his fifties looks at his thinning hairline and touches it with two fingers. Neutral bathroom light, no text anywhere.',
  'The dog from @Image1 walks across the wooden floor towards the camera, tail wagging, then sits down. Keep the same dog and the same room as the picture.',
  'Top-down shot of a hand pressing a small stamp device onto a scalp model, then lifting it. Clean studio table, soft shadows.',
  'A glass of water on a wooden table with a tablet dissolving in it, small bubbles rising. Macro shot, shallow depth of field, morning light.',
  'Photorealistic image. A plain doctor office. A kidney model stands on the desk next to a closed notebook.',
  'An older man in a dark suit stands in a dim funeral home hallway and speaks slowly to the camera. He pauses. Then he looks down at his hands. Cinematic, low light, slight film grain.',
  'Start on the frame, the woman lifts the castor oil pack from the table and holds it against her side, then looks at the camera and nods once.',
  'Animate this scene. The girl with freckles turns her head from the window to the camera and her eyes fill with tears. Nothing else moves.',
  'A long take that follows a Labrador puppy running through a hallway, past a pair of shoes, into the kitchen where a bowl is waiting. The camera stays low, at the height of the dog, and keeps the dog in the middle of the frame the whole time. The floor is light wood and the walls are white. At the end the puppy starts eating and the camera slowly stops.',
];

const FAULTS = [
  { reason: 'The API refused the prompt.', detail: 'content_policy_violation: the request was flagged by the safety system (request 8f2c41d0).' },
  { reason: 'The API took too long and gave up.', detail: 'task timeout after 900 s (task 51be07aa), credits returned.' },
  { reason: 'A reference picture could not be read.', detail: 'invalid_image: image_url[0] could not be downloaded or decoded.' },
];

const KIE_KEYS = ['Kie main', 'Kie second', 'Kie third'];

function ref(seed: number, role: string, name: string): HistoryRef {
  return { role, name, ref_id: `ref-${seed}`, hash: fakeHash(90_000 + seed), kind: 'image' };
}

function makeRows(): HistoryRow[] {
  const rows: HistoryRow[] = [];
  const total = 236;
  for (let i = 0; i < total; i++) {
    const created_at = Math.round(now - Math.pow(i, 1.55) * 5.5 * MIN - 2 * MIN);
    const open = PROJECTS.filter((p) => !p.empty && p.created_at <= created_at);
    if (open.length === 0) break;
    // mostly the newest projects of that moment
    const project = open[(i * 7 + 3) % Math.min(open.length, 4)];
    const person = PEOPLE[project.guest !== undefined && i % 5 === 3 ? project.guest : project.owner];
    const model = i % 11 === 4 ? 'kling-4.0' : i % 8 === 6 ? 'nano-banana-pro' : 'seedance-2.5';
    const picture = model === 'nano-banana-pro';
    const wide = i % 5 === 0;

    let state: HistoryState = 'done';
    if (i < 3) state = 'running';
    else if (i === 3) state = 'queued';
    else if (i === 4) state = 'processing';
    else if (i % 13 === 7) state = 'failed';
    else if (i % 29 === 11) state = 'cancelled';
    const done = state === 'done';

    let mode = 'text';
    let refs: HistoryRef[] = [];
    let params: Record<string, unknown>;
    let cost = 0;
    let size: [number, number];
    let seconds = 0;
    if (picture) {
      params = { aspect_ratio: wide ? '16:9' : '9:16', resolution: '2K' };
      if (i % 2 === 0) {
        mode = 'refs';
        refs = [ref(i, 'image', 'product-bottle.png')];
      }
      cost = 0.045;
      size = wide ? [2048, 1152] : [1152, 2048];
    } else if (model === 'kling-4.0') {
      seconds = i % 2 === 0 ? 5 : 10;
      params = { duration: seconds, aspect_ratio: wide ? '16:9' : '9:16', resolution: '720p', sound: true };
      cost = seconds * 0.09;
      size = wide ? [1280, 720] : [720, 1280];
    } else {
      seconds = [5, 8, 10][i % 3];
      params = { duration: seconds, aspect_ratio: wide ? '16:9' : '9:16', resolution: '480p', sound: i % 4 !== 0 };
      if (i % 3 === 0) {
        mode = 'frames';
        refs = [ref(i, 'start', 'start-frame.png'), ...(i % 6 === 0 ? [ref(i + 500, 'end', 'end-frame.png')] : [])];
      } else if (i % 3 === 1) {
        mode = 'refs';
        refs = [ref(i, 'image', 'dog-sheet.png'), ref(i + 1000, 'image', 'living-room.png'), ...(i % 9 === 1 ? [ref(i + 2000, 'image', 'product-bottle.png'), ref(i + 3000, 'image', 'owner.png')] : [])];
      }
      cost = seconds * 0.042;
      size = wide ? [854, 480] : [480, 854];
    }

    // only a request with a reference can fail over one
    const fault = state === 'failed' ? FAULTS[i % (refs.length > 0 ? 3 : 2)] : null;
    // Bilal's work runs on his own key where that API has a price for the model
    const revana = person.id === 'u3' && model === 'seedance-2.5';
    const sent = state !== 'queued';
    rows.push({
      id: `gen-${String(total - i).padStart(4, '0')}`,
      short: `g${(1296 + total - i).toString(36)}`,
      user: { id: person.id, name: person.name },
      actor: i % 6 === 2 ? 'agent' : 'human',
      project: { id: project.id, short: project.short, name: project.name },
      model,
      mode,
      provider: sent ? (revana ? 'revana' : 'kie') : null,
      account: sent ? (revana ? 'Revana main' : model === 'kling-4.0' ? 'Kie main' : KIE_KEYS[i % 3]) : null,
      prompt: PROMPTS[(i * 5 + 1) % PROMPTS.length],
      params,
      refs,
      state,
      progress: done ? 100 : state === 'running' ? 20 + i * 25 : state === 'processing' ? 95 : 0,
      error_code: fault ? 'provider_failed' : null,
      error_reason: fault ? fault.reason : null,
      error_detail: fault ? fault.detail : null,
      cost_usd: done ? Math.round(cost * 1e4) / 1e4 : null,
      created_at,
      finished_at: done || fault ? created_at + (2 + (i % 3)) * MIN : null,
      removed_at: (done || fault) && i % 17 === 9 ? created_at + 25 * MIN : null,
      width: size[0],
      height: size[1],
      duration_ms: seconds * 1000,
      poster: done ? fakeHash(i * 3 + 1) : null,
      // every fifth finished take was made on a laptop: the server has its small picture only, and says where the
      // full file is; half of those are in the team's Google Drive too, and every other of them opens for anyone
      preview: done && !picture && i % 5 !== 2 ? fakeHash(i * 3 + 2) : null,
      proxy: done && !picture && i % 5 !== 2 ? fakeHash(i * 3 + 3) : null,
      file:
        done && !picture && i % 5 === 2
          ? { where: 'laptop', device: 'sample', ext: 'mp4', bytes: 21_400_000, drive: i % 2 === 0 ? `https://drive.google.com/file/d/1sample${i.toString(36)}Zq8/view?usp=drivesdk` : null, drive_open: i % 4 === 0 }
          : null,
    });
  }
  return rows;
}

const rows = makeRows();
// One take is still "being made" on a laptop that has not answered for 13 hours: the Needs you page and History's
// details offer "Give up on it" (`manage_give_up`).
{
  const stuck = rows.find((r) => r.state === 'running');
  if (stuck) Object.assign(stuck, { created_at: now - 14 * HOUR, progress: 40, waiting: true, stuck: true, silent_since: now - 13 * HOUR });
}

const ACTIVE: HistoryState[] = ['queued', 'submitting', 'running', 'downloading', 'processing'];

/** The states a filter names: queued, running (sent and not finished), active (both), done, failed, cancelled. */
function statesOf(text: string): HistoryState[] {
  const out: HistoryState[] = [];
  for (const word of text.split(',').map((w) => w.trim().toLowerCase())) {
    if (word === '') continue;
    else if (word === 'queued') out.push('queued');
    else if (word === 'running') out.push(...ACTIVE.filter((s) => s !== 'queued'));
    else if (word === 'active') out.push(...ACTIVE);
    else if (word === 'done' || word === 'failed' || word === 'cancelled') out.push(word);
    else throw 'The state must be queued, running, active, done, failed or cancelled.';
  }
  return out;
}

function history(q: HistoryQuery): HistoryPage {
  const states = q.state ? statesOf(q.state) : null;
  const words = (q.q ?? '').trim().toLowerCase();
  const who = (q.user ?? '').trim().toLowerCase();
  const match = rows.filter(
    (r) =>
      (!q.project || r.project.id === q.project || r.project.short === q.project) &&
      (who === '' || r.user.id === who || PEOPLE.find((p) => p.id === r.user.id)?.email === who) &&
      (!q.model || r.model === q.model) &&
      (states === null || states.includes(r.state)) &&
      (q.removed == null || (r.removed_at !== null) === q.removed) &&
      (q.stuck == null || (r.stuck === true) === q.stuck) &&
      (words === '' || r.prompt.toLowerCase().includes(words)),
  );
  const start = q.before ? match.findIndex((r) => r.id === q.before) + 1 : 0;
  const limit = Math.min(Math.max(q.limit ?? 100, 1), 200);
  const page = match.slice(start, start + limit);
  return { total: match.length, rows: page, next: start + limit < match.length ? page[page.length - 1].id : null };
}

function projects(q: ProjectsQuery): TeamProjects {
  const owner = (q.owner ?? '').trim().toLowerCase();
  const words = (q.q ?? '').trim().toLowerCase();
  const list: TeamProject[] = PROJECTS.filter(
    (p) => (owner === '' || PEOPLE[p.owner].id === owner || PEOPLE[p.owner].email === owner) && (words === '' || p.name.toLowerCase().includes(words)),
  ).map((p) => {
    const mine = rows.filter((r) => r.project.id === p.id);
    const count = (states: HistoryState[]) => mine.filter((r) => states.includes(r.state)).length;
    const person = (i: number) => ({ id: PEOPLE[i].id, name: PEOPLE[i].name });
    return {
      id: p.id,
      short: p.short,
      name: p.name,
      owner: person(p.owner),
      members: [person(p.owner), ...(p.guest !== undefined ? [person(p.guest)] : [])],
      created_at: p.created_at,
      counts: {
        queued: count(['queued']),
        running: count(ACTIVE.filter((s) => s !== 'queued')),
        done: count(['done']),
        failed: count(['failed']),
        cancelled: count(['cancelled']),
        removed: mine.filter((r) => r.removed_at !== null).length,
        total: mine.length,
      },
      last_at: mine.length > 0 ? Math.max(...mine.map((r) => r.finished_at ?? r.created_at)) : null,
      covers: mine.filter((r) => r.poster !== null).slice(0, 4).map((r) => r.poster as string),
      // the first projects have a folder in the team's Google Drive; one of them is open to anyone with the link
      drive:
        p.owner < 2 && mine.length > 0
          ? [{ by: '', by_name: '', link: `https://drive.google.com/drive/folders/1sample${p.short}Xk2`, anyone: p.owner === 1 }]
          : [],
    };
  });
  return { total: list.length, projects: list };
}

/** The moment a period starts: `today`, `month`, a number of hours, days or weeks (`7d`), or a date. */
function sinceOf(text: string): number {
  const t = text.trim().toLowerCase();
  const day = new Date(now);
  day.setHours(0, 0, 0, 0);
  if (t === 'today' || t === 'day') return day.getTime();
  if (t === 'month') {
    day.setDate(1);
    return day.getTime();
  }
  const span = /^(\d+)([hdw])$/.exec(t);
  if (span) return now - Number(span[1]) * (span[2] === 'h' ? HOUR : span[2] === 'd' ? DAY : 7 * DAY);
  const date = Date.parse(`${t}T00:00:00`);
  if (/^\d{4}-\d{2}-\d{2}$/.test(t) && Number.isFinite(date)) return date;
  throw 'Use --since 7d, 24h, 4w, today, month or a date such as 2026-11-01.';
}

function spend(by: SpendBy, since: string): SpendReport {
  const since_at = sinceOf(since);
  const groups = new Map<string, SpendRow>();
  for (const r of rows) {
    if (r.cost_usd === null || r.created_at < since_at) continue;
    let key: string;
    let name = '';
    if (by === 'user') {
      key = PEOPLE.find((p) => p.id === r.user.id)?.email ?? '?';
      name = r.user.name;
    } else if (by === 'project') {
      key = r.project.short;
      name = r.project.name;
    } else if (by === 'model') key = r.model;
    else if (by === 'provider') key = r.provider ?? '?';
    else if (by === 'actor') key = r.actor;
    else throw 'Use --by user, project, model, provider or actor.';
    const g = groups.get(key) ?? { key, name, videos: 0, spent_usd: 0 };
    g.videos += 1;
    g.spent_usd += r.cost_usd;
    groups.set(key, g);
  }
  const list = [...groups.values()].sort((a, b) => b.spent_usd - a.spent_usd || a.key.localeCompare(b.key));
  return {
    by,
    since_at,
    rows: list,
    total_usd: list.reduce((sum, g) => sum + g.spent_usd, 0),
    videos: list.reduce((sum, g) => sum + g.videos, 0),
    held_usd: rows.filter((r) => ACTIVE.includes(r.state)).length * 0.42,
  };
}

// ---------------------------------------------------------------- the door

// Add ?empty to the address to look at these pages with nothing in them, and ?broken to see what they show when the
// team server cannot answer.
const search = typeof location !== 'undefined' ? location.search : '';
const empty = search.includes('empty');
const broken = search.includes('broken');

const COMMANDS = [
  'manage_models',
  'manage_patch_model',
  'manage_set_routes',
  'manage_refresh_models',
  'manage_switch_models',
  'manage_models_seen',
  'manage_projects',
  'manage_history',
  'manage_spend',
  'manage_give_up',
];

export async function devManage(cmd: string, a: Record<string, unknown>): Promise<unknown> {
  if (!COMMANDS.includes(cmd)) throw `The sample data has no answer for "${cmd}" yet.`;
  if (broken) throw 'The server has a problem. Try again in a moment.';
  switch (cmd) {
    case 'manage_models': {
      const keys = await sampleKeys();
      return { models: empty ? [] : MANIFESTS.map((m) => modelView(m, keys)) };
    }
    case 'manage_patch_model':
      return patchModel(a.id, (a.patch ?? {}) as ModelPatch, await sampleKeys());
    case 'manage_set_routes':
      return setRoutes(a.id, (a.routes ?? []) as RouteEntry[], await sampleKeys());
    // the sample data has four models and no list to read: the three commands of the long list answer plainly
    case 'manage_refresh_models':
      return { refresh: { at: Math.floor(Date.now() / 1000), ok: true, summary: { keys: 1, read: 1, total: MANIFESTS.length, added: 0, gone: 0, back: 0, changed: 0, prices: 0 } } };
    case 'manage_switch_models': {
      const keys = await sampleKeys();
      const ids = (a.ids ?? []) as string[];
      for (const id of ids) patchModel(id, { enabled: a.enabled === true }, keys);
      return { changed: ids, skipped: [] };
    }
    case 'manage_models_seen':
      return { seen_at: Math.floor(Date.now() / 1000) };
    case 'manage_projects':
      return empty ? { total: 0, projects: [] } : projects((a.query ?? {}) as ProjectsQuery);
    case 'manage_history':
      return empty ? { total: 0, rows: [], next: null } : history((a.query ?? {}) as HistoryQuery);
    case 'manage_give_up': {
      const take = rows.find((r) => r.id === a.id);
      if (!take?.stuck) throw 'This take is not waiting for a laptop that went silent any more. Read the list again.';
      Object.assign(take, { state: 'failed', stuck: false, waiting: false, silent_since: null, error_code: 'laptop_gone', error_reason: 'laptop_gone', finished_at: Date.now() });
      return { id: take.id, short: take.short, state: 'failed', released: take.cost_usd === null };
    }
    default: {
      const q = (a.query ?? {}) as { by?: SpendBy; since?: string };
      const report = spend(q.by ?? 'user', q.since ?? '7d');
      return empty ? { ...report, rows: [], total_usd: 0, videos: 0, held_usd: 0 } : report;
    }
  }
}
