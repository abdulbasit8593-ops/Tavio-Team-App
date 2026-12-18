// Fake answers for the Google Drive commands (Settings, "Company Google Drive"; "Send to Drive" on a project). Used
// only when the UI runs in a plain browser (the Vite page): `dev.ts` hands every `drive_...` command here. A send
// counts up by itself, file by file, so the dialog, its one line and "In Drive" can be looked at without the app or a
// server. Nothing here is ever loaded inside the desktop app.
//
// In the address: ?nodrive is a team whose server has no Google client ("not set up for this team yet"), ?drivenew a
// team whose owner has not connected the company's Drive yet, ?driveended one whose sign-in Google ended. Without
// any of them the company's Drive is connected. ?owner is the owner (the one who is told whose account it is, and for
// whom every Drive link opens), ?editor an editor.
import type { DriveFolder, DrivePlan, DriveProgress, DriveStatus } from './drive';
import type { ProjectCard } from './ipc';

const MB = 1_000_000;
const has = (word: string) => typeof location !== 'undefined' && location.search.includes(word);
/** Only the owner is ever told whose Google account it is. */
const owner = has('owner');
const told = { email: 'drive@company.example', since: Date.now() - 3 * 24 * 3600 * 1000, by: 'Demo Manager' };

let status: DriveStatus = has('nodrive')
  ? { set_up: false, connected: false, needs_connect: false }
  : has('drivenew')
    ? { set_up: true, connected: false, needs_connect: false }
    : has('driveended')
      ? { set_up: true, connected: false, needs_connect: true, ...(owner ? told : {}) }
      : { set_up: true, connected: true, needs_connect: false, ...(owner ? told : {}) };

/** A link as Google Drive makes them. `id` only makes it look real. */
const fileLink = (id: number) => `https://drive.google.com/file/d/1sample${id.toString(36)}Zq8/view?usp=drivesdk`;
const folderLink = (project: number) => `https://drive.google.com/drive/folders/1sampleteam${project.toString(36)}Xk2`;

/** What each sample project has to send: the files this laptop has and Drive does not, the ones Drive has, and the ones that were moved away. */
const plans = new Map<number, DrivePlan>([
  [1, { files: 12, bytes: 340 * MB, in_drive: 0, to_tell: 0, gone: [] }],
  [2, { files: 5, bytes: 96 * MB, in_drive: 0, to_tell: 0, gone: ['2026-11-21_1412_g7x2.mp4'] }],
  [3, { files: 0, bytes: 0, in_drive: 42, to_tell: 0, gone: [] }],
  [5, { files: 31, bytes: 2_180 * MB, in_drive: 126, to_tell: 0, gone: [] }],
  [6, { files: 96, bytes: 4_950 * MB, in_drive: 0, to_tell: 0, gone: [] }],
  [7, { files: 6, bytes: 152 * MB, in_drive: 0, to_tell: 0, gone: [] }],
  [9, { files: 0, bytes: 0, in_drive: 20, to_tell: 0, gone: [] }],
]);
const planOf = (project: number): DrivePlan => plans.get(project) ?? { files: 0, bytes: 0, in_drive: 0, to_tell: 0, gone: [] };

/** The projects that have a folder in the sample team Drive, from the start or since a sample send. */
const sent = new Set<number>([3, 7, 9]);
/** The ones whose folder anyone with the link can view. */
const open = new Set<number>([7]);
const sends = new Map<number, DriveProgress>();
const timers = new Map<number, ReturnType<typeof setInterval>>();

/** The folder a sample card has in the team's Drive: one a manager opened to anyone with the link, and two that only the owner can open. */
export function sampleFolders(project: number): DriveFolder[] | undefined {
  return sent.has(project) ? [{ by_name: '', mine: false, link: folderLink(project), anyone: open.has(project) }] : undefined;
}

/**
 * The link of a sample item's copy in the team's Drive: every own item of a project that was sent, and (so "In Drive"
 * can be seen on another person's item) every second item of a teammate in a shared project.
 */
export function sampleDriveLink(project: number, id: number, mine: boolean): string | null {
  if (!sent.has(project)) return null;
  return mine || id % 2 === 0 ? fileLink(id) : null;
}

/** Whether that link opens for anyone who has it: the project's folder was opened to anyone with the link. */
export const sampleDriveOpen = (project: number): boolean => open.has(project);

function emit(p: DriveProgress): void {
  sends.set(p.project_id, p);
  window.dispatchEvent(new CustomEvent('dev:drive-changed', { detail: p }));
}

const none = (project: number): DriveProgress => ({
  project_id: project,
  state: sent.has(project) ? 'done' : 'none',
  total: 0,
  done: 0,
  bytes_total: 0,
  bytes_sent: 0,
  current: null,
  skipped: [],
  error: null,
  note: null,
  blocked: false,
});

function stopTimer(project: number): void {
  clearInterval(timers.get(project));
  timers.delete(project);
}

/** A send that counts up by itself: a sixth of a file every 400 ms. While the team's Drive is not connected it waits. */
function start(project: number, cards: ProjectCard[]): DriveProgress {
  const plan = planOf(project);
  const before = sends.get(project);
  // one that was stopped goes on from where it stopped
  const kept = before && before.state === 'stopped' ? before : null;
  const total = kept ? kept.total : plan.files;
  const bytes = kept ? kept.bytes_total : plan.bytes;
  const each = bytes / Math.max(1, total);
  let at = kept ? kept.bytes_sent : 0;
  const name = (n: number) => `2026-11-23_${String(900 + n * 7).padStart(4, '0')}_g${(1340 + n).toString(36)}.mp4`;
  const now = (): DriveProgress => {
    const done = Math.min(total, Math.floor(at / each + 1e-6));
    const blocked = !status.connected && done < total;
    return {
      project_id: project,
      state: done >= total ? 'done' : 'sending',
      total,
      done,
      bytes_total: bytes,
      bytes_sent: Math.min(bytes, Math.round(at)),
      current: done >= total ? null : name(done),
      skipped: plan.gone,
      error: null,
      note: blocked ? "Your team's Google Drive is not connected. Ask the owner. This send goes on by itself when it is connected." : null,
      blocked,
    };
  };
  stopTimer(project);
  timers.set(
    project,
    setInterval(() => {
      if (status.connected) at += each / 6;
      const p = now();
      if (p.state === 'done') {
        stopTimer(project);
        sent.add(project);
        plans.set(project, { files: 0, bytes: 0, in_drive: plan.in_drive + total, to_tell: 0, gone: plan.gone });
        // the card gets its folder, and the items of the project say "In Drive"
        const card = cards.find((c) => c.id === project);
        if (card) card.drive = sampleFolders(project);
        window.dispatchEvent(new CustomEvent('dev:projects-changed'));
        window.dispatchEvent(new CustomEvent('dev:gens-changed', { detail: { project_id: project, ids: [], resync: true } }));
      }
      emit(p);
    }, 400),
  );
  const first = now();
  sends.set(project, first);
  return first;
}

/** Answers one Drive command. `cards` is dev.ts's list of project cards. */
export async function devDrive(cmd: string, a: Record<string, unknown>, cards: ProjectCard[]): Promise<unknown> {
  const project = Number(a.id);
  switch (cmd) {
    case 'drive_status':
      return { ...status };
    case 'drive_connect':
      if (!owner) throw "Only the owner can connect or disconnect the team's Google Drive.";
      // long enough to see "Finish in your browser"
      await new Promise((done) => setTimeout(done, 2500));
      status = { set_up: true, connected: true, needs_connect: false, ...told, since: Date.now() };
      return { ...status };
    case 'drive_cancel':
      return null;
    case 'drive_disconnect':
      if (!owner) throw "Only the owner can connect or disconnect the team's Google Drive.";
      status = { set_up: true, connected: false, needs_connect: false };
      return { ...status };
    case 'drive_plan':
      return planOf(project);
    case 'drive_progress':
      return sends.get(project) ?? none(project);
    case 'drive_send': {
      if (planOf(project).files === 0) throw "Every file of this project that is on this laptop is already in your team's Google Drive.";
      return start(project, cards);
    }
    case 'drive_stop': {
      stopTimer(project);
      const p = { ...(sends.get(project) ?? none(project)), state: 'stopped' as const, current: null, note: null, blocked: false };
      emit(p);
      return p;
    }
    case 'drive_share': {
      // by the project's id on this laptop, or (a manager's page) by the team server's id: the sample cards use one number for both
      const which = Number.isFinite(project) ? project : Number(String(a.project ?? '').replace(/\D/g, ''));
      if (a.anyone === true) open.add(which);
      else open.delete(which);
      const card = cards.find((c) => c.id === which);
      if (card) card.drive = sampleFolders(which);
      window.dispatchEvent(new CustomEvent('dev:projects-changed'));
      window.dispatchEvent(new CustomEvent('dev:gens-changed', { detail: { project_id: which, ids: [], resync: true } }));
      return a.anyone === true;
    }
    case 'drive_open':
      throw 'This is sample data: there is no Drive to open.';
    default:
      throw `The sample data has no answer for "${cmd}" yet.`;
  }
}
