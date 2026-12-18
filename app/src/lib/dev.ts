// Fake answers for the app core's commands. Used only when the UI runs in a plain browser (the Vite page), so a page
// can be looked at without the desktop app or a server. Nothing here is ever loaded inside the desktop app.
import { devDrive, sampleFolders } from './devDrive';
import type { AppInfo, AuthState, ProjectCard, Row } from './ipc';
import type { Key, Keys, People, Person } from './manage';
import type { Access, Member, Sharing } from './sharing';

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const now = Date.now();

/** A flat picture in one colour, standing in for a video's poster. */
function cover(hue: number): string {
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180">` +
    `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">` +
    `<stop offset="0" stop-color="hsl(${hue} 38% 30%)"/><stop offset="1" stop-color="hsl(${(hue + 40) % 360} 42% 14%)"/>` +
    `</linearGradient></defs><rect width="320" height="180" fill="url(#g)"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function project(
  id: number,
  name: string,
  age: number,
  count: number,
  hues: number[],
  more: Partial<ProjectCard> = {},
): ProjectCard {
  return {
    id,
    name,
    archived: false,
    created_at: now - age,
    mine: true,
    owner_name: null,
    opened_at: now - age / 2,
    count,
    last_created_at: count > 0 ? now - age / 3 : null,
    running: 0,
    covers: hues.map(cover),
    // the project's folder in the team's Google Drive (devDrive.ts)
    drive: sampleFolders(id),
    ...more,
  };
}

const projects: ProjectCard[] = [
  project(1, 'WK 46 Pet wellness hooks', HOUR / 6, 18, [28, 40, 200, 150], { running: 3, shared_with: 2 }),
  project(2, 'CAM 345 Morning routine', HOUR / 2, 6, [210, 230]),
  project(3, 'Botanical oil testimonial hooks', DAY + 3 * HOUR, 42, [35, 20, 48, 12]),
  project(4, 'Vitality 107 Daily energy', DAY + 6 * HOUR, 0, []),
  project(5, 'SPOT 1640 Cinematic story', 3 * DAY, 157, [260, 280, 220, 300]),
  project(6, 'WK 44 Outdoor walk cuts', 9 * DAY, 96, [30, 190, 160, 44]),
  project(7, 'Studio Hair Serum launch', HOUR / 3, 24, [0, 350, 15], { mine: false, owner_name: 'Sana Malik' }),
  // shared to look at only: its page has no Make form
  project(8, 'CAM 340 Scalp care demo', 2 * DAY, 52, [205, 215, 190, 240], { mine: false, owner_name: 'Bilal Ahmed', access: 'view' }),
  project(9, 'SPOT 1536 Animated loop', 12 * DAY, 80, [300, 320, 280, 340], { mine: false, owner_name: 'Sana Malik' }),
];

const info: AppInfo = {
  name: 'Tavio Generator',
  version: '0.2.0',
  bench: false,
  simulate: false,
  scheme_base: '',
  loopback_base: '',
  default_transport: 'scheme',
  mode: 'server',
};

// Add ?signedout to the address to look at the sign-in screen, ?editor to look at the app as an editor, ?owner as the
// owner. ?deadline=soon (in 3 days), ?deadline=hour (in 40 minutes), ?deadline=minute (in 70 seconds) and
// ?deadline=passed set an update deadline for a version above the sample app's own. With ?signedout the sample
// server offers Google sign-in (the buttons show; pressing one waits and then says it is sample data); add &nogoogle
// for a server without it. An invite link with /invite/sample in it is a found invite. A reset link with /reset/sample
// in it is a found reset link, and one with /reset/old is refused. ?nopassword shows Settings as a person who signs in
// with Google and has no password yet. On the People page Hira Qureshi has an open reset link.
const signedOut = typeof location !== 'undefined' && location.search.includes('signedout');
const asEditor = typeof location !== 'undefined' && location.search.includes('editor');
const asOwner = typeof location !== 'undefined' && location.search.includes('owner');
const noGoogle = typeof location !== 'undefined' && location.search.includes('nogoogle');
/** Whether the sample person has a password (Settings, Your account). */
let hasPassword = !(typeof location !== 'undefined' && location.search.includes('nopassword'));
/** Ends the sample Google sign-in that is waiting (the Cancel button). */
let stopGoogle: (() => void) | null = null;
const deadlineIn: Record<string, number> = { soon: 3 * DAY, hour: 40 * 60_000, minute: 70_000, passed: -60_000 };
const deadlineAsked = typeof location !== 'undefined' ? new URLSearchParams(location.search).get('deadline') : null;
let deadline: { newest: string | null; min_version: string | null; deadline: number | null; set_by?: string | null; set_at?: number | null } =
  deadlineAsked && deadlineAsked in deadlineIn
    ? { newest: '0.3.0', min_version: '0.3.0', deadline: now + deadlineIn[deadlineAsked], set_by: 'Demo Owner', set_at: now - HOUR }
    : { newest: '0.3.0', min_version: null, deadline: null };

const auth: AuthState = {
  mode: 'server',
  signed_in: !signedOut,
  server: 'https://team.example',
  user: { id: 'u-demo', email: 'manager@example.com', name: 'Demo Manager', role: asEditor ? 'editor' : asOwner ? 'admin' : 'manager' },
  online: true,
  link: 'online',
  presignin: 0,
};

function key(id: string, provider: string, label: string, last4: string, more: Partial<Key> = {}): Key {
  return {
    id,
    provider,
    label,
    key_last4: last4,
    enabled: true,
    is_default: false,
    people: 0,
    in_flight: 0,
    last_fault: null,
    balance_usd: null,
    balance_at: null,
    spent_today_usd: 0,
    spent_week_usd: 0,
    spent_month_usd: 0,
    spent_total_usd: 0,
    ...more,
  };
}

const keys: Keys = {
  providers: ['kie', 'revana'],
  keys: [
    key('k1', 'kie', 'Kie main', '9f2c', {
      is_default: true, people: 6, in_flight: 4, balance_usd: 412.6, balance_at: now - 12 * 60_000,
      spent_today_usd: 38.4, spent_week_usd: 212.75, spent_month_usd: 804.1, spent_total_usd: 2310.55,
    }),
    key('k2', 'kie', 'Kie second', '71ab', {
      people: 0, in_flight: 3, balance_usd: 388.2, balance_at: now - 12 * 60_000,
      spent_today_usd: 35.9, spent_week_usd: 198.3, spent_month_usd: 760.45, spent_total_usd: 1422.9,
    }),
    key('k3', 'kie', 'Kie third', 'c04e', {
      in_flight: 3, balance_usd: 95.1, balance_at: now - 3 * HOUR,
      spent_today_usd: 36.2, spent_week_usd: 201.0, spent_month_usd: 512.3, spent_total_usd: 512.3,
    }),
    key('k4', 'revana', 'Revana main', '55d0', {
      people: 2, balance_usd: 120.0, balance_at: now - DAY, last_fault: 'The key was refused',
      spent_week_usd: 14.2, spent_month_usd: 96.8, spent_total_usd: 640.25,
    }),
    key('k5', 'revana', 'Revana old', '0a17', { enabled: false, spent_total_usd: 88.0 }),
  ],
};

function person(id: string, name: string, email: string, role: string, more: Partial<Person> = {}): Person {
  return {
    id,
    name,
    email,
    role,
    disabled: false,
    key_id: null,
    key_label: null,
    videos_today: 0,
    videos_total: 0,
    last_active_at: null,
    signs_in_with: 'google',
    spent_today_usd: 0,
    spent_week_usd: 0,
    spent_month_usd: 0,
    spent_total_usd: 0,
    ...more,
  };
}

const people: People = {
  team: { spent_today_usd: 110.5, spent_week_usd: 626.25, spent_month_usd: 2173.65, spent_total_usd: 4974.0 },
  people: [
    person('u-demo', 'Demo Manager', 'manager@example.com', 'manager', {
      signs_in_with: 'google_or_password',
      videos_today: 4, videos_total: 310, last_active_at: now - 60_000, spent_today_usd: 6.4, spent_month_usd: 141.2,
    }),
    person('u2', 'Sana Malik', 'sana@example.com', 'editor', {
      videos_today: 38, videos_total: 2140, last_active_at: now - 4 * 60_000, spent_today_usd: 52.1, spent_month_usd: 904.3,
    }),
    person('u3', 'Bilal Ahmed', 'bilal@example.com', 'editor', {
      key_id: 'k4', key_label: 'Revana main', videos_today: 21, videos_total: 1310,
      last_active_at: now - 35 * 60_000, spent_today_usd: 31.6, spent_month_usd: 688.9,
    }),
    person('u4', 'Hira Qureshi', 'hira@example.com', 'editor', {
      signs_in_with: 'password',
      videos_today: 15, videos_total: 760, last_active_at: now - 2 * HOUR, spent_today_usd: 20.4, spent_month_usd: 402.75,
      // a manager made a reset link two hours ago and Hira has not used it yet
      reset_link: { id: 'r1', created_at: now - 2 * HOUR, expires_at: now + 22 * HOUR },
    }),
    person('u5', 'Omar Sheikh', 'omar@example.com', 'editor', {
      disabled: true, videos_total: 420, last_active_at: now - 20 * DAY, spent_month_usd: 36.5,
    }),
  ],
  invites: [
    { id: 'i1', name: 'Ayesha Noor', email: 'ayesha@example.com', role: 'editor', created_at: now - DAY, expires_at: now + 6 * DAY, wrong_google: 'ayesha.personal@example.net' },
  ],
};

// ---------------------------------------------------------------- sharing a project

const ME = { id: 'u-demo', name: 'Demo Manager' };
const OWNERS: Record<string, string> = { 'Sana Malik': 'u2', 'Bilal Ahmed': 'u3' };
/** Who has each project besides its maker (made the first time a project's Share is opened). */
const shares = new Map<number, Member[]>();

function member(id: string, name: string, access: Access, ago: number, by: string | null): Member {
  return { id, name, access, owner: by === null, added_at: now - ago, added_by: by };
}

function sharedWith(p: ProjectCard): Member[] {
  let list = shares.get(p.id);
  if (!list) {
    if (p.mine === false) {
      // someone else's project: this person is in it, with one more
      const maker = p.owner_name ?? 'Sana Malik';
      list = [member(ME.id, ME.name, p.access ?? 'edit', 2 * DAY, maker), member('u4', 'Hira Qureshi', 'view', DAY, maker)];
    } else if ((p.shared_with ?? 0) > 0) {
      list = [member('u2', 'Sana Malik', 'edit', 3 * HOUR, ME.name), member('u4', 'Hira Qureshi', 'view', HOUR, ME.name)];
    } else {
      list = [];
    }
    shares.set(p.id, list);
  }
  return list;
}

/** The answer of `project_sharing`, `project_share` and `project_unshare` for the sample project `id`. */
function sharingOf(id: number, withPeople: boolean): Sharing {
  const p = projects.find((x) => x.id === id);
  if (!p) throw 'That project does not exist.';
  const mine = p.mine !== false;
  const owner = mine ? ME : { id: OWNERS[p.owner_name ?? ''] ?? 'u2', name: p.owner_name ?? 'Sana Malik' };
  const canShare = mine || auth.user?.role === 'manager';
  const out: Sharing = {
    project: { id: `sample-${id}`, short: `p${id}`, name: p.name },
    owner,
    can_share: canShare,
    access: mine ? 'edit' : (p.access ?? 'edit'),
    members: [member(owner.id, owner.name, 'edit', now - (p.created_at ?? now), null), ...sharedWith(p)],
  };
  if (withPeople) {
    out.people = canShare ? people.people.filter((x) => !x.disabled && x.id !== ME.id).map((x) => ({ id: x.id, name: x.name })) : [];
  }
  return out;
}

const MANAGE_V2 = [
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

let nextId = 100;
/** Whether the sample "Connect Claude" was pressed. */
let claudeSignedIn = false;

export async function devInvoke(cmd: string, args?: unknown): Promise<unknown> {
  const a = (args ?? {}) as Record<string, unknown>;
  await new Promise((done) => setTimeout(done, 350)); // long enough to see the loading state
  switch (cmd) {
    case 'app_info':
      return info;
    case 'auth_state':
      return auth;
    case 'list_projects':
      return projects.filter((p) => p.archived === Boolean(a.archived));
    case 'project_create': {
      const made = project(nextId++, String(a.name), 0, 0, []);
      projects.unshift(made);
      return made;
    }
    case 'project_rename': {
      const p = projects.find((x) => x.id === a.id);
      if (p) p.name = String(a.name);
      return undefined;
    }
    case 'project_set_archived': {
      const p = projects.find((x) => x.id === a.id);
      if (p) p.archived = Boolean(a.archived);
      return undefined;
    }
    case 'project_open':
    case 'sign_out':
      return undefined;
    case 'sign_in':
    case 'accept_invite':
      throw 'This is sample data: there is no server to sign in to.';
    case 'invite_info':
      return String(a.link).includes('/invite/sample')
        ? { kind: 'found', invite: { name: 'Ayesha Noor', email: 'ayesha@example.com', role: 'editor', server_name: 'team.example' } }
        : { kind: 'unknown' };
    case 'sign_in_ways':
      return { google: !noGoogle };
    case 'google_sign_in':
    case 'google_join': {
      // the wait for the browser: three seconds, or until Cancel
      const ended = await new Promise<string>((done) => {
        stopGoogle = () => done('Google sign-in was cancelled.');
        setTimeout(() => done(
          cmd === 'google_join'
            ? 'This invite is for ayesha@example.com, but you signed in to Google as ayesha.personal@example.net. Sign in to Google as ayesha@example.com, or ask your manager to change the invite.'
            : 'Nobody on this team signs in with someone@example.net. Pick another Google account, or ask a manager for an invite.',
        ), 3000);
      });
      stopGoogle = null;
      throw ended;
    }
    case 'google_cancel':
      stopGoogle?.();
      return undefined;
    case 'update_ready':
      return null;
    case 'update_deadline':
    case 'update_deadline_manage':
      return { ...deadline, now: Date.now() };
    case 'update_deadline_set':
      deadline = { ...deadline, min_version: deadline.newest, deadline: Number(a.deadline), set_by: auth.user?.name ?? null, set_at: Date.now() };
      return { ...deadline, now: Date.now() };
    case 'update_deadline_clear':
      deadline = { ...deadline, min_version: null, deadline: null };
      return { ...deadline, now: Date.now() };
    case 'update_now': {
      // the sample shows every step, then says why nothing is installed here
      const say = (detail: unknown) => window.dispatchEvent(new CustomEvent('dev:update-progress', { detail }));
      say({ step: 'checking', done: 0, total: null });
      await new Promise((done) => setTimeout(done, 900));
      for (let done = 0; done <= 8; done += 1) {
        say({ step: 'downloading', done: done * 1_000_000, total: 8_000_000 });
        await new Promise((next) => setTimeout(next, 250));
      }
      say({ step: 'saving', done: 0, total: null });
      await new Promise((done) => setTimeout(done, 700));
      throw 'This is sample data: there is no new version to install here.';
    }
    case 'claude_tools': {
      const tool = (name: string, title: string, about: string, risk: string, who = 'everyone', properties = {}, required: string[] = []) =>
        ({ name, title, about, for: who, risk, input: { type: 'object', properties, required } });
      const tools = [
        tool('briefing', 'Briefing', 'Who you act for and their role, the models chosen for them, their newest projects, and what is being made now.', 'read'),
        tool('generate', 'Make videos and pictures', 'Sends requests to be made in a project. Answers each one with its id.', 'spend', 'everyone',
          { project: { type: 'string', description: 'The project: its id, its short id or its exact name.' }, dry_run: { type: 'boolean', description: 'true only checks the requests.' } }, ['project']),
        tool('manage_update_deadline', 'The update deadline', 'Reads, sets or clears the moment by which everyone must be on a version or newer.', 'change', 'managers and the owner',
          { by: { type: 'string', description: 'The moment, or a wait such as 2h.' }, clear: { type: 'boolean', description: 'true clears the deadline.' } }),
        tool('ui_show', 'Show a page in the app', 'Opens a page in the app running on this computer, with filters set, for the person to look at.', 'change', 'everyone',
          { page: { type: 'string', enum: ['projects', 'docs', 'settings'], description: 'The page to open.' } }, ['page']),
      ];
      return { tools: tools.filter((t) => t.for === 'everyone' || auth.user?.role !== 'editor') };
    }
    case 'claude_connect_line':
      return {
        line: 'claude mcp add --scope user tavio-generator -- "C:/Program Files/Tavio Generator/takes.exe" mcp',
        undo_line: 'claude mcp remove --scope user tavio-generator',
        claude_found: true,
        takes_found: true,
        signed_in: claudeSignedIn,
      };
    case 'claude_connect':
      claudeSignedIn = true;
      return 'Claude Code is connected and signed in as you. Open a new Claude Code session to use it.';
    case 'claude_disconnect':
      claudeSignedIn = false;
      return 'Claude Code is disconnected and signed out.';
    case 'manage_keys':
      return keys;
    case 'manage_people':
      return people;
    case 'manage_patch_person': {
      const p = people.people.find((x) => x.id === a.id);
      const patch = (a.patch ?? {}) as { name?: string; key_id?: string | null; disabled?: boolean };
      if (p && patch.disabled !== undefined) p.disabled = patch.disabled;
      if (p && patch.key_id !== undefined) {
        p.key_id = patch.key_id;
        p.key_label = keys.keys.find((k) => k.id === patch.key_id)?.label ?? null;
      }
      return p;
    }
    case 'manage_invite': {
      const id = `i${nextId++}`;
      people.invites.push({ id, name: String(a.name), email: String(a.email), role: String(a.role), created_at: Date.now(), expires_at: Date.now() + 7 * DAY });
      const link = 'https://team.example/invite/sample-link';
      return {
        id,
        invite_url: link,
        download_url: 'https://team.example/download',
        expires_at: Date.now() + 7 * DAY,
        message: `Hi ${String(a.name)}, you are invited to Tavio Generator.
1. Download the app: https://team.example/download
2. Open it and paste this link: ${link}
The link works once, for 7 days.`,
      };
    }
    case 'manage_cancel_invite':
      people.invites = people.invites.filter((i) => i.id !== a.id);
      return undefined;
    case 'manage_reset_link': {
      const p = people.people.find((x) => x.id === a.id);
      if (!p) throw 'There is no such person.';
      if (p.id === auth.user?.id) throw 'You change your own password in Settings, under Your account.';
      if (p.role !== 'editor' && auth.user?.role !== 'admin') throw 'Only the owner can make a reset link for a manager or for the owner.';
      const id = `r${nextId++}`;
      p.reset_link = { id, created_at: Date.now(), expires_at: Date.now() + DAY };
      const link = 'https://team.example/reset/sample-link';
      return {
        id,
        reset_url: link,
        expires_at: Date.now() + DAY,
        person: { id: p.id, name: p.name, email: p.email },
        message: `Hello ${p.name}, here is your link to set a new password for Tavio Generator.
Open Tavio Generator. On the sign-in screen press "I have a reset link" and paste this link: ${link}
The link works once, within 24 hours.`,
      };
    }
    case 'manage_cancel_reset_link': {
      const p = people.people.find((x) => x.reset_link?.id === a.id);
      if (p) p.reset_link = null;
      return undefined;
    }
    case 'reset_info': {
      const link = String(a.link);
      if (link.includes('/reset/sample')) return { kind: 'found', reset: { name: 'Hira Qureshi', email: 'hira@example.com', server_name: 'team.example' } };
      if (link.includes('/reset/old')) return { kind: 'refused', message: 'This reset link does not work any more. Ask a manager for a new one.' };
      return { kind: 'unknown' };
    }
    case 'use_reset_link':
      throw 'This is sample data: there is no server to set a password on.';
    case 'my_password':
      return { has_password: hasPassword };
    case 'set_my_password': {
      // the sample takes any current password but "wrong"
      if (hasPassword && a.current === 'wrong') throw 'The current password is not right.';
      const had = hasPassword;
      hasPassword = true;
      return { has_password: true, sessions_ended: had ? 1 : 0 };
    }
    case 'manage_patch_key': {
      const k = keys.keys.find((x) => x.id === a.id);
      const patch = (a.patch ?? {}) as { enabled?: boolean; default?: true; label?: string };
      if (k && patch.enabled !== undefined) k.enabled = patch.enabled;
      if (k && patch.label !== undefined) k.label = patch.label;
      if (k && patch.default) for (const other of keys.keys) other.is_default = other === k;
      return k;
    }
    case 'manage_remove_key': {
      const at = keys.keys.findIndex((x) => x.id === a.id);
      if (at >= 0) keys.keys.splice(at, 1);
      return undefined;
    }
    case 'manage_refresh_balance': {
      const k = keys.keys.find((x) => x.id === a.id);
      if (k) k.balance_at = Date.now();
      return k;
    }
    case 'manage_add_key': {
      const added = key(`k${nextId++}`, String(a.provider), String(a.label), String(a.key).slice(-4));
      keys.keys.push(added);
      return added;
    }
    case 'manage_replace_key': {
      const k = keys.keys.find((x) => x.id === a.id);
      if (k) {
        k.key_last4 = String(a.key).slice(-4);
        k.last_fault = null;
      }
      return k;
    }
    case 'running_count':
      return projects.reduce((n, p) => n + p.running, 0);
    case 'project_sharing':
      return sharingOf(Number(a.id), true);
    case 'project_share': {
      const p = projects.find((x) => x.id === a.id);
      const who = people.people.find((x) => x.id === a.user);
      if (!p || !who) throw 'There is no such person on the team.';
      const list = sharedWith(p);
      const access = a.access === 'view' ? 'view' : 'edit';
      const there = list.find((m) => m.id === who.id);
      if (there) there.access = access;
      else list.push(member(who.id, who.name, access, 0, ME.name));
      if (p.mine !== false) p.shared_with = list.length;
      window.dispatchEvent(new CustomEvent('dev:projects-changed'));
      return sharingOf(p.id, false);
    }
    case 'project_unshare': {
      const p = projects.find((x) => x.id === a.id);
      if (!p) throw 'That project does not exist.';
      shares.set(p.id, sharedWith(p).filter((m) => m.id !== a.user));
      if (p.mine !== false) p.shared_with = sharedWith(p).length;
      window.dispatchEvent(new CustomEvent('dev:projects-changed'));
      return sharingOf(p.id, false);
    }
    default: {
      // Each person's own Google Drive, and "Send to Drive" on a project.
      if (cmd.startsWith('drive_')) return devDrive(cmd, a, projects);
      // The team's library has its sample clips in its own file; it reads an item of the sample project page to save it.
      if (cmd.startsWith('library_')) {
        const { devLibrary } = await import('./devLibrary');
        const { devProject } = await import('./devProject');
        return devLibrary(cmd, a, auth.user?.role !== 'editor', (ids) => devProject('rows', { ids }, undefined, projects) as Promise<Row[]>);
      }
// The manager pages of version 2 (models, production, history, costs) keep their sample data in their own file.
      if (MANAGE_V2.includes(cmd)) {
        const { devManage } = await import('./devManage');
        return devManage(cmd, a);
      }
      // The project page (the models, the gallery, generating, references) has its sample answers in its own file.
      const { devProject } = await import('./devProject');
      return devProject(cmd, a, args, projects);
    }
  }
}
