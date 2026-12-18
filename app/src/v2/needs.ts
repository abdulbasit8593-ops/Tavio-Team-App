// "Needs you": everything that waits for this person's click, as one list, the most urgent first. The bell in the left
// menu shows how many there are and the page lists them; both read `useNeeds`, so they always agree.
//
// The list is put together here, in the web view, from what the app already knows:
//   - the update deadline (updateDeadline.tsx);
//   - the person's own takes on this laptop, read with the gallery's own commands (`list_projects`, `tile_index`,
//     `rows`): the ones that failed in the last 7 days, and the ones that wait and will not go on by themselves;
//   - the person's takes that wait for Google Flow on this laptop (lib/flow.ts): Chrome is not connected, a sign-in,
//     a pause after one of Flow's warnings, with the helper's own sentence and its buttons;
//   - the person's sends to the team's Google Drive that stopped or that wait (lib/drive.ts), and, for the owner
//     only, the team's Drive itself when Google ended its sign-in (the team server says so: `needs_connect`);
//   - for managers and the owner only: the keys and the models, as the Keys and the Models pages read them, and
//     the takes whose laptop went silent (the History page's own command, with its `stuck` filter).
// An editor's app never asks for the managers' part, and nothing of it is ever in what an editor's web view holds.
//
// `followNeeds` reads all of it once and then follows the app's own events (`gens-changed`, `projects-changed`,
// `models-changed`, `drive-changed`, the session); the managers' part is also read again once a minute. It runs for
// as long as the frame is up, whichever page is open, so the bell counts without the page.
import { useMemo } from 'react';
import { create } from 'zustand';
import { driveProgress, useDrive } from '../lib/drive';
import type { DriveProgress } from '../lib/drive';
import { onGensChanged, onModelsChanged, onProjectsChanged } from '../lib/events';
import { useFlow } from '../lib/flow';
import type { FlowView } from '../lib/flow';
import { listProjects, models as readModels, rows as readRows, tileIndex } from '../lib/ipc';
import type { ProjectCard } from '../lib/ipc';
import { manageKeys, sentenceOf } from '../lib/manage';
import type { Key } from '../lib/manage';
import { manageModels } from '../lib/manageModels';
import type { ManagedModel } from '../lib/manageModels';
import { howLong, manageHistory } from '../lib/oversight';
import type { HistoryRow } from '../lib/oversight';
import { loadPref, savePref } from '../lib/prefs';
import { failText } from '../lib/record';
import { parseTileIndex, STATUS } from '../lib/tileIndex';
import { useSession } from '../state/session';
import { dayTime, useDeadline, useStanding } from './updateDeadline';

/** A failed take is listed for this long. */
const WEEK_S = 7 * 24 * 3600;
/** At most this many takes of one project are read whole (the newest). */
const READ_MAX = 200;
/** After a change, the person's own takes are read again this much later (changes come in bursts while something is made). */
const READ_AFTER_MS = 1500;
/** How often the managers' part is read again. */
const TEAM_EVERY_MS = 60_000;
/** The states of a take that is not over: waiting to start, or being made. */
const OPEN: ReadonlySet<number> = new Set([STATUS.queued, STATUS.running, STATUS.submitting, STATUS.downloading, STATUS.processing]);

/** What a row is about: it picks the row's icon and its button. */
export type NeedKind = 'update' | 'no-key' | 'key' | 'model' | 'drive' | 'waiting' | 'failed' | 'send' | 'stuck' | 'flow';

export interface Need {
  /** The row's key: the same for as long as the same thing waits. */
  id: string;
  kind: NeedKind;
  /** What is waiting, in one plain sentence. */
  text: string;
  /** One more line, quiet: the reason, or what happens next. */
  detail?: string;
  /** The project a row is about: its id on this laptop and its name. */
  project?: { id: number; name: string };
  /** The take a "stuck" row is about, as the managers' history gives it. */
  take?: HistoryRow;
  /** Set on a row that can be put away ("Hide"): it stays away until `stamp` changes. */
  hide?: { key: string; stamp: string };
  /** A Google Flow row: the buttons the helper offers now, and whether the Flow window can be shown. */
  flow?: { canResume: boolean; canPause: boolean; canShow: boolean };
}

/** The person's own takes of one project that matter here. */
interface OwnProject {
  id: number;
  name: string;
  /** Their failed takes of the last 7 days, the newest first: why, in a sentence. */
  failed: { id: number; why: string }[];
  /** Their takes that are not finished: still waiting to start or not, the model, and "it waits for its laptop". */
  open: { queued: boolean; model: string; waiting: boolean }[];
}

/** The managers' part, as the Keys, the Models and the History page read it. */
interface Team {
  keys: Key[];
  models: ManagedModel[];
  /** The takes that are still "being made" on a laptop that has not answered for long. */
  stuck: HistoryRow[];
}

interface NeedsData {
  /** Null until the person's own takes were read once. */
  own: OwnProject[] | null;
  /** The name of every project of the person, by its id on this laptop. */
  names: ReadonlyMap<number, string>;
  /** The ids of the models this person is offered now; null until read. */
  offered: string[] | null;
  /** Null for an editor, and for a manager until it was read once. */
  team: Team | null;
  /** Why the managers' part could not be read the last time, in a sentence. */
  teamProblem: string | null;
  /** The rows the person put away: the row's hide key and the stamp it had then. */
  hidden: Record<string, string>;
  /** Whose rows these are (the key the hidden rows are kept under). */
  who: string;
}

const NO_NAMES: ReadonlyMap<number, string> = new Map();
const useNeedsData = create<NeedsData>(() => ({ own: null, names: NO_NAMES, offered: null, team: null, teamProblem: null, hidden: {}, who: 'local' }));

// ---------------------------------------------------------------- reading

// Bumped each time following starts or stops: an answer that was asked for before belongs to the person before.
let follow = 0;
// Whether the person followed now is a manager or the owner.
let asManager = false;
// The projects as they were last listed.
let cards: ProjectCard[] = [];
// Reads of the person's own takes run one after the other.
let chain: Promise<void> = Promise.resolve();
// The projects whose takes changed since the last read ('all': the list of projects itself changed).
let changed: Set<number> | 'all' = new Set();
let soonTimer: ReturnType<typeof setTimeout> | undefined;

/** The person's own takes of one project. `known`: the card says nothing was made in it for a week, so it is not read. */
async function readProject(card: ProjectCard, nowS: number, known: boolean): Promise<OwnProject | null> {
  if (known && (card.last_created_at ?? 0) < nowS - WEEK_S) return null;
  const index = parseTileIndex(await tileIndex(card.id, { query: '', since: nowS - WEEK_S, hide_failed: false, downloaded_only: false }));
  const ids: number[] = [];
  for (let i = 0; i < index.count && ids.length < READ_MAX; i += 1) {
    // failed (a cancelled one is the person's own doing), waiting to start, or being made
    if (index.status[i] === STATUS.failed || OPEN.has(index.status[i])) ids.push(index.id[i]);
  }
  if (ids.length === 0) return null;
  // the whole record says whose take it is (a shared project holds other people's too) and why it failed
  const mine = (await readRows(ids)).filter((r) => r.mine !== false && !r.removed);
  const failed = mine.filter((r) => r.status === STATUS.failed).map((r) => ({ id: r.id, why: failText(r).long }));
  const open = mine
    .filter((r) => OPEN.has(r.status))
    .map((r) => ({ queued: r.status === STATUS.queued, model: r.model, waiting: r.waiting === true }));
  return failed.length + open.length === 0 ? null : { id: card.id, name: card.name, failed, open };
}

/** Reads the person's own takes again: of every project, or of the ones that changed. */
function readOwn(): Promise<void> {
  const mine = follow;
  const run = async () => {
    if (mine !== follow) return;
    const what = changed;
    changed = new Set();
    const nowS = Math.floor(Date.now() / 1000);
    const before = useNeedsData.getState().own;
    let next: OwnProject[];
    if (what === 'all' || before === null || [...what].some((id) => !cards.some((c) => c.id === id))) {
      cards = await listProjects(false);
      next = [];
      for (const card of cards) {
        const read = await readProject(card, nowS, true);
        if (read) next.push(read);
      }
    } else {
      next = before.filter((p) => !what.has(p.id));
      for (const id of what) {
        const card = cards.find((c) => c.id === id);
        const read = card ? await readProject(card, nowS, false) : null;
        if (read) next.push(read);
      }
    }
    if (mine === follow) useNeedsData.setState({ own: next, names: new Map(cards.map((c) => [c.id, c.name])) });
  };
  chain = chain.then(run).catch((e) => {
    console.error('reading what needs the person failed', e);
    // nothing could be read: the page says "nothing" instead of waiting for ever, and the next change reads again
    if (mine === follow && useNeedsData.getState().own === null) useNeedsData.setState({ own: [] });
  });
  return chain;
}

/** A project's takes changed (or, with no id, the projects themselves): read again in a moment, once for a burst. */
function soon(projectId?: number): void {
  if (projectId === undefined) changed = 'all';
  else if (changed !== 'all') changed.add(projectId);
  if (soonTimer === undefined) {
    soonTimer = setTimeout(() => {
      soonTimer = undefined;
      void readOwn();
    }, READ_AFTER_MS);
  }
}

async function readOffered(): Promise<void> {
  const mine = follow;
  try {
    const list = await readModels();
    if (mine === follow) useNeedsData.setState({ offered: list.map((m) => m.manifest.id) });
  } catch (e) {
    console.error('models failed', e);
  }
}

/** Where the send of each project to the team's Google Drive is: read once, then `drive-changed` keeps it. */
async function readSends(): Promise<void> {
  const mine = follow;
  const status = await useDrive.getState().readStatus();
  if (mine !== follow || !status?.set_up) return;
  try {
    for (const card of await listProjects(false)) {
      // a send needs finished takes; a project with nothing in it was never sent
      if (card.count === 0) continue;
      const p = await driveProgress(card.id);
      if (mine !== follow) return;
      if (p.state !== 'none') useDrive.getState().setSend(p);
    }
  } catch (e) {
    console.error('reading the sends to Drive failed', e);
  }
}

/** The managers' part. Only ever called for a manager or the owner. */
async function readTeam(): Promise<void> {
  const mine = follow;
  if (!asManager || useSession.getState().auth?.online === false) return;
  // whether Google ended the sign-in of the team's Drive (the owner's row; the team server tells it to everyone)
  void useDrive.getState().readStatus();
  try {
    const [keys, models, stuck] = await Promise.all([manageKeys(), manageModels(), manageHistory({ stuck: true, limit: 50 })]);
    // only rows the server itself marks: an older server does not know the filter and answers every row
    const silent = stuck.rows.filter((r) => r.stuck === true);
    if (mine === follow) useNeedsData.setState({ team: { keys: keys.keys, models: models.models, stuck: silent }, teamProblem: null });
  } catch (e) {
    if (mine !== follow) return;
    // what was read before stands; the page says that it may be old
    useNeedsData.setState((s) => ({ team: s.team ?? { keys: [], models: [], stuck: [] }, teamProblem: sentenceOf(e, 'The team server did not answer.') }));
  }
}

/** Reads everything again now (the page does when it opens). */
export function refreshNeeds(): void {
  changed = 'all';
  void readOwn();
  void readOffered();
  void readTeam();
}

/**
 * Starts reading and following what needs the signed-in person, until the function it returns is called. `isManager`:
 * the person is a manager or the owner, so the team's keys, its models and the takes stuck on a silent laptop are read
 * too.
 */
export function followNeeds(isManager: boolean): () => void {
  follow += 1;
  const mine = follow;
  asManager = isManager;
  cards = [];
  changed = 'all';
  const auth = useSession.getState().auth;
  const who = auth?.user?.id ?? 'local';
  const kept: unknown = loadPref<unknown>(`needs.hidden.${who}`, {});
  const hidden: Record<string, string> = {};
  if (kept !== null && typeof kept === 'object' && !Array.isArray(kept)) {
    for (const [k, v] of Object.entries(kept)) if (typeof v === 'string') hidden[k] = v;
  }
  useNeedsData.setState({ own: null, names: NO_NAMES, offered: null, team: null, teamProblem: null, hidden, who });

  const stops: (() => void)[] = [];
  const keep = (listening: Promise<() => void>) =>
    void listening.then(
      (un) => (mine === follow ? stops.push(un) : un()),
      (e) => console.error('listening for changes failed', e),
    );
  keep(onProjectsChanged(() => soon()));
  keep(onGensChanged((c) => soon(c.project_id)));
  keep(
    onModelsChanged(() => {
      void readOffered();
      void readTeam();
    }),
  );
  // back on the team server: what it knows is read again
  stops.push(
    useSession.subscribe((s, prev) => {
      if (s.auth?.online && prev.auth?.online === false) void readTeam();
    }),
  );
  // a send that just failed may have failed because the team's Drive is no longer connected: read whether it is
  stops.push(
    useDrive.subscribe((s, prev) => {
      if (s.sends === prev.sends) return;
      if (Object.values(s.sends).some((p) => p.state === 'failed' && prev.sends[p.project_id]?.state !== 'failed')) void s.readStatus();
    }),
  );
  const timer = isManager ? setInterval(() => void readTeam(), TEAM_EVERY_MS) : undefined;

  void readOwn();
  void readOffered();
  if (auth?.mode === 'server') void readSends();
  void readTeam();

  return () => {
    if (mine === follow) follow += 1;
    clearTimeout(soonTimer);
    soonTimer = undefined;
    clearInterval(timer);
    for (const stop of stops) stop();
  };
}

/** Puts a row away until its stamp changes (until another take fails in that project, say). */
export function hideNeed(hide: { key: string; stamp: string }): void {
  const { hidden, who } = useNeedsData.getState();
  const next = { ...hidden, [hide.key]: hide.stamp };
  useNeedsData.setState({ hidden: next });
  savePref(`needs.hidden.${who}`, next);
}

// ---------------------------------------------------------------- the rows

const requests = (n: number) => (n === 1 ? '1 request' : `${n.toLocaleString('en-US')} requests`);
const wait = (n: number) => (n === 1 ? 'waits' : 'wait');

/** A key's fault as the Keys page words it ("key refused", "no credit"), in one sentence. */
function keyWords(k: Key): string {
  const fault = (k.last_fault ?? '').trim();
  if (/refused/i.test(fault)) return `The API refused the key ${k.label}. Replace the key, or switch it off.`;
  if (/credit/i.test(fault)) return `The key ${k.label} has no credit left. Add credit at the API, or switch the key off.`;
  return `The key ${k.label} has a problem: ${fault.replace(/\.$/, '')}.`;
}

/** What "Go on" does for a send that stopped. */
const REST = "Go on sends the files that are not in your team's Google Drive yet.";
/** The app core's sentence for a send that could not go on because the team's Drive is not connected (`drive.rs`). */
const NOT_CONNECTED = "Your team's Google Drive is not connected";

/** Where a send stopped: "stopped at 3 of 8 files". */
function sendWords(p: DriveProgress): string {
  return `stopped at ${p.done} of ${p.total} ${p.total === 1 ? 'file' : 'files'}`;
}

interface Facts extends NeedsData {
  /** The signed-in person's id. */
  me: string | null;
  update: { deadline: number; min: string } | null;
  updating: string | null;
  /** The laptop cannot reach the team server ('offline'), or the server answers and fails ('trouble'). */
  link: 'online' | 'offline' | 'trouble';
  /** The team's Google Drive: connected or not, whether Google ended its sign-in, and this person's sends. */
  drive: { connected: boolean; needsConnect: boolean; sends: DriveProgress[] } | null;
  /** The signed-in person is the owner: the one who can connect the team's Google Drive. */
  isOwner: boolean;
  /** Google Flow on this laptop, as the app core last said it. */
  flow: FlowView | null;
}

/** A take that waits for one of these goes on by itself in a moment: nothing for the person to do. */
const FLOW_PASSING: ReadonlySet<string> = new Set(['STARTING', 'CHECKING', 'ACCOUNT_UNKNOWN', 'RETRY']);

/** The whole list, the most urgent first. */
function compose(f: Facts): Need[] {
  const out: Need[] = [];

  // 1. the update that cannot be put off
  if (f.update) {
    out.push({
      id: 'update',
      kind: 'update',
      text: `This app must be on version ${f.update.min} or newer by ${dayTime(f.update.deadline)}.`,
      detail: f.updating ?? 'Your work is saved. The app closes, updates and opens again.',
    });
  }

  // 2. the team's keys and models (managers and the owner only: `team` is null for everyone else)
  if (f.team) {
    if (f.team.keys.length === 0 && f.team.models.some((m) => m.enabled)) {
      out.push({ id: 'no-key', kind: 'no-key', text: 'The team has no key yet, so nobody can make anything.', detail: 'Add the first key of an API on the Keys page.' });
    } else {
      for (const k of f.team.keys) {
        if (k.enabled && k.last_fault) out.push({ id: `key-${k.id}`, kind: 'key', text: keyWords(k) });
      }
      for (const m of f.team.models) {
        // a model that is made with Google Flow needs no key
        if (m.enabled && !m.on_flow && !m.routes.some((r) => r.enabled && r.account_enabled)) {
          out.push({ id: `model-${m.id}`, kind: 'model', text: `Nobody can use ${m.label}: no key is on for it.`, detail: 'Editors do not see this model until a key is switched on for it.' });
        }
      }
    }
  }

  // 3. the owner only: Google ended the sign-in of the team's Drive (the team server says so)
  const sends = (f.drive?.sends ?? []).filter((p) => p.state === 'stopped' || p.state === 'failed');
  // a send that runs and waits for the team's Drive to be connected (it goes on by itself, or with "Go on")
  const waiting = (f.drive?.sends ?? []).filter((p) => p.state === 'sending' && p.blocked === true);
  const sendName = (p: DriveProgress) => f.names.get(p.project_id) ?? 'a project';
  if (f.drive?.needsConnect && f.isOwner) {
    out.push({
      id: 'drive',
      kind: 'drive',
      text: 'Google Drive needs you to connect again.',
      detail: "Google ended the sign-in of the company's Google account. Until you connect again in Settings, nobody on the team can send files to Drive. Nothing is lost.",
    });
  }

  // 3b. the person's takes that wait for Google Flow on this laptop: the helper's own sentence says for what
  const flowWaits = (f.flow?.waits ?? []).filter((w) => !FLOW_PASSING.has(w.code));
  if (f.flow && flowWaits.length > 0) {
    const n = flowWaits.length;
    const st = f.flow.status;
    const why = !f.flow.running && f.flow.problem ? f.flow.problem : st && st.ready === false && st.text ? st.text : flowWaits[0].text;
    const actions = st?.queue?.paused ? (st.queue.actions ?? []) : [];
    out.push({
      id: 'flow',
      kind: 'flow',
      text: `${requests(n)} ${wait(n)} for Google Flow.`,
      detail: why,
      flow: { canResume: actions.includes('resume'), canPause: actions.includes('pause') && st?.queue?.needs_you === true, canShow: f.flow.running && st?.chrome_connected === true },
    });
  }

  // 4. the person's own requests that wait and will not go on by themselves
  for (const p of f.own ?? []) {
    const project = { id: p.id, name: p.name };
    if (f.link !== 'online') {
      if (p.open.length > 0) {
        out.push({
          id: `waiting-${p.id}-link`,
          kind: 'waiting',
          project,
          text: `${requests(p.open.length)} in ${p.name} ${wait(p.open.length)} for the connection.`,
          detail:
            f.link === 'offline'
              ? `This laptop cannot reach the team server. ${p.open.length === 1 ? 'It goes' : 'They go'} on when it can.`
              : `The team server has a problem. ${p.open.length === 1 ? 'It goes' : 'They go'} on when it is fixed.`,
        });
      }
      continue;
    }
    const laptop = p.open.filter((t) => t.waiting).length;
    if (laptop > 0) {
      out.push({
        id: `waiting-${p.id}-laptop`,
        kind: 'waiting',
        project,
        text: `${requests(laptop)} in ${p.name} ${wait(laptop)} for the laptop ${laptop === 1 ? 'it was' : 'they were'} sent from.`,
        detail: `${laptop === 1 ? 'It goes' : 'They go'} on when the app is open there.`,
      });
    }
    const offered = f.offered;
    const model = offered === null ? 0 : p.open.filter((t) => t.queued && !t.waiting && !offered.includes(t.model)).length;
    if (model > 0) {
      out.push({
        id: `waiting-${p.id}-model`,
        kind: 'waiting',
        project,
        text: `${requests(model)} in ${p.name} ${wait(model)}: ${model === 1 ? 'its model is' : 'their model is'} switched off.`,
        detail: `A manager can switch it on. Or cancel ${model === 1 ? 'it' : 'them'} in the project.`,
      });
    }
  }

  // 5. the person's own takes that failed in the last 7 days, the newest failure first
  const failed = (f.own ?? []).filter((p) => p.failed.length > 0).sort((a, b) => b.failed[0].id - a.failed[0].id);
  for (const p of failed) {
    const n = p.failed.length;
    out.push({
      id: `failed-${p.id}`,
      kind: 'failed',
      project: { id: p.id, name: p.name },
      text: `${n === 1 ? '1 take' : `${n.toLocaleString('en-US')} takes`} failed in ${p.name}.`,
      detail: n === 1 ? p.failed[0].why : `The newest: ${p.failed[0].why}`,
      hide: { key: `failed-${p.id}`, stamp: String(p.failed[0].id) },
    });
  }

  // 6. the person's own sends to the team's Google Drive: one that waits because the team's Drive is not connected
  // (only the owner can connect it; the send goes on by itself afterwards, or at once with the button), and one that
  // stopped (the button goes on with it)
  for (const p of waiting) {
    out.push({
      id: `send-${p.project_id}`,
      kind: 'send',
      project: { id: p.project_id, name: sendName(p) },
      text: `The send of ${sendName(p)} to your team's Google Drive waits.`,
      detail: f.isOwner
        ? "Your team's Google Drive is not connected. Connect it in Settings: the send goes on by itself."
        : "Your team's Google Drive is not connected. Ask the owner. The send goes on by itself when it is connected.",
    });
  }
  for (const p of sends) {
    // while the team's Drive is not connected, "Go on" starts the send and it waits for the owner
    const off = f.drive !== null && !f.drive.connected;
    out.push({
      id: `send-${p.project_id}`,
      kind: 'send',
      project: { id: p.project_id, name: sendName(p) },
      text: `The send of ${sendName(p)} to your team's Google Drive ${sendWords(p)}.`,
      detail: off
        ? `Your team's Google Drive is not connected. ${f.isOwner ? 'Connect it in Settings.' : 'Ask the owner.'}`
        : p.state === 'failed'
          ? // why it failed, unless that was the team's Drive not being connected, which it is again by now
            p.error && !p.error.includes(NOT_CONNECTED)
            ? p.error
            : REST
          : `You stopped it. ${REST}`,
      hide: { key: `send-${p.project_id}`, stamp: `${p.state}-${p.done}-${p.total}-${off ? 'off' : 'on'}` },
    });
  }

  // 7. a take that is still "being made" on a laptop that went silent, the longest wait first (managers only)
  const now = Date.now();
  for (const t of [...(f.team?.stuck ?? [])].sort((a, b) => a.created_at - b.created_at)) {
    const mine = t.user.id === f.me;
    out.push({
      id: `stuck-${t.id}`,
      kind: 'stuck',
      take: t,
      text: `${mine ? 'Your' : `${t.user.name}'s`} take in ${t.project.name} has been being made since ${dayTime(t.created_at)}.`,
      detail: `${mine ? 'Your' : 'Their'} laptop has not answered for ${howLong(now - (t.silent_since ?? t.created_at))}.`,
    });
  }

  return out.filter((n) => !n.hide || f.hidden[n.hide.key] !== n.hide.stamp);
}

/** What the update is doing, while the person's press on "Update now" runs; why it stopped; else nothing. */
function updatingWords(isUpdating: boolean, step: string | undefined, problem: string | null): string | null {
  if (!isUpdating) return problem;
  if (step === 'downloading') return 'Getting the new version.';
  if (step === 'saving') return 'Finishing what is being saved.';
  if (step === 'installing') return 'Installing. The app closes and opens again.';
  return 'Looking for the new version on the team server.';
}

/**
 * Everything that waits for the signed-in person, the most urgent first, and how many there are. `isReady` is false
 * until the first read is done (the page then shows that it is reading, not "nothing"). `problem`: the managers' part
 * could not be read the last time.
 */
export function useNeeds(version: string): { rows: Need[]; count: number; isReady: boolean; problem: string | null } {
  const data = useNeedsData();
  const standing = useStanding(version);
  const isUpdating = useDeadline((s) => s.isUpdating);
  const step = useDeadline((s) => s.progress?.step);
  const updateProblem = useDeadline((s) => s.problem);
  const auth = useSession((s) => s.auth);
  const status = useDrive((s) => s.status);
  const sends = useDrive((s) => s.sends);
  const flow = useFlow((s) => s.view);

  const server = auth?.mode === 'server';
  const link: Facts['link'] = !server || auth === null ? 'online' : !auth.online ? 'offline' : auth.link === 'trouble' ? 'trouble' : 'online';
  const update = standing.needed && standing.deadline !== null && standing.min !== null && (standing.left ?? 0) > 0 ? { deadline: standing.deadline, min: standing.min } : null;
  const updateKey = update ? `${update.deadline}|${update.min}` : '';
  const updating = updatingWords(isUpdating, step, updateProblem);

  const rows = useMemo(
    () =>
      compose({
        ...data,
        me: auth?.user?.id ?? null,
        update,
        updating,
        link,
        drive: server && status?.set_up ? { connected: status.connected, needsConnect: status.needs_connect, sends: Object.values(sends) } : null,
        isOwner: auth?.user?.role === 'admin',
        flow,
      }),
    // `update` is a new object each time: its two values stand for it
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [data, auth?.user?.id, auth?.user?.role, updateKey, updating, link, server, status, sends, flow],
  );
  return { rows, count: rows.length, isReady: data.own !== null, problem: data.teamProblem };
}
