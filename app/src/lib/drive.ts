// The team's Google Drive, and "Send to Drive" on a project. There is one Google account for the whole team (the
// company's). Only the owner ever signs in to it, once, in Settings; the team server keeps that sign-in. Everyone
// else just presses Send to Drive: the app core asks the team server for a one-time upload link per file and sends
// the file straight to Google. Nothing here ever carries a token, a code, an upload link or a file's path: the web
// view names a project, and gets counts, file names and links to look at.
import { create } from 'zustand';
import { invoke, listen } from './invoke';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

/** Whether the team's Google Drive can be used. */
export interface DriveStatus {
  /** False: the team server has no Google client. "Google Drive is not set up for this team yet." */
  set_up: boolean;
  /** The company's Google account is connected and its sign-in is good. */
  connected: boolean;
  /** Google ended the sign-in: the owner has to connect again. Nothing is lost meanwhile. */
  needs_connect: boolean;
  /** The owner only: the company's Google address. Nobody else is ever told. */
  email?: string | null;
  /** The owner only: since when it is connected (Unix milliseconds), and who connected it. */
  since?: number | null;
  by?: string | null;
}

/** What a press on "Send to Drive" would send now. */
export interface DrivePlan {
  /** The full files of this person in the project that this laptop has and Drive does not: what still has to be sent. */
  files: number;
  bytes: number;
  /** The ones Drive already has. */
  in_drive: number;
  /**
   * How many of those the team server has not been told about yet (a send ended between Drive's answer and the note
   * to the server). The next send only tells them: nothing of them is sent again.
   */
  to_tell: number;
  /** The names of files that were moved or deleted. */
  gone: string[];
}

/** Where the send of a project is. */
export interface DriveProgress {
  project_id: number;
  /** "none": this project was never sent from this laptop. */
  state: 'none' | 'sending' | 'stopped' | 'done' | 'failed';
  /** The files of this send (without the skipped ones), and how many of them are in Drive. */
  total: number;
  done: number;
  bytes_total: number;
  bytes_sent: number;
  /** The name of the file that is being sent. */
  current: string | null;
  /** The names of the files that were moved or deleted, and so skipped. */
  skipped: string[];
  /** Why the send could not go on, in a sentence. */
  error: string | null;
  /** While it waits: for the connection, or for the team's Drive to be connected. */
  note: string | null;
  /** The send waits for the team's Google Drive to be connected, which only the owner can do. It goes on by itself. */
  blocked?: boolean;
}

/** A project's folder in the team's Google Drive, as the team server says it. */
export interface DriveFolder {
  by_name: string;
  mine: boolean;
  link: string;
  /** A manager let anyone with the link view it. Without that, the link opens for the owner only. */
  anyone: boolean;
}

export const driveStatus = () => invoke<DriveStatus>('drive_status');
/** The owner only: opens the browser at Google and waits until the owner is back. Rejects with the sentence to show. */
export const driveConnect = () => invoke<DriveStatus>('drive_connect');
/** Stops waiting for the browser: the waiting `driveConnect` then rejects. */
export const driveCancel = () => invoke<void>('drive_cancel');
/** The owner only: the team server forgets the company account's sign-in. */
export const driveDisconnect = () => invoke<DriveStatus>('drive_disconnect');
export const drivePlan = (id: number) => invoke<DrivePlan>('drive_plan', { id });
export const driveSend = (id: number) => invoke<DriveProgress>('drive_send', { id });
export const driveStop = (id: number) => invoke<DriveProgress>('drive_stop', { id });
export const driveProgress = (id: number) => invoke<DriveProgress>('drive_progress', { id });
/** Managers and the owner: "Anyone with the link can view" for the project's folder (`id`: the project on this laptop). Answers what holds now. */
export const driveShare = (id: number, anyone: boolean) => invoke<boolean>('drive_share', { id, anyone });
/** The same for a project by the team server's id (a manager's page lists projects the manager is not in). */
export const driveShareOf = (project: string, anyone: boolean) => invoke<boolean>('drive_share', { project, anyone });
/** Opens a file or a folder of Google Drive in the person's own browser. */
export const driveOpen = (link: string) => invoke<void>('drive_open', { link });

/** Opens a Drive link in the person's own browser; a refusal is said in a toast. */
export function openInDrive(link: string): Promise<void> {
  return driveOpen(link).catch((e) => useUi.getState().say(typeof e === 'string' && e !== '' ? e : 'Could not open Google Drive.'));
}

/**
 * The owner is the one person who can sign in to the company's Google account in a browser, so every link into the
 * team's Drive opens for them. For everyone else a link opens only while anyone with the link can view it.
 */
const ownerNow = () => useSession.getState().auth?.user?.role === 'admin';

/**
 * Whether a link into the team's Google Drive opens for the signed-in person. `open`: anyone who has the link can
 * view it (absent counts as yes: an older link, into its maker's own Drive). When this is false the app shows the
 * plain words "In Drive" and no button: the link would only show Google's sign-in.
 */
export function linkOpens(open: boolean | null | undefined): boolean {
  return open !== false || ownerNow();
}

/** `linkOpens` for a component: it follows the signed-in person. */
export function useLinkOpens(open: boolean | null | undefined): boolean {
  const owner = useSession((s) => s.auth?.user?.role === 'admin');
  return open !== false || owner;
}

/** "340 MB", "1.2 GB", "18 KB": a size in the words of Windows Explorer. */
export function sizeWords(bytes: number): string {
  if (bytes < 1000) return `${bytes} bytes`;
  if (bytes < 1e6) return `${Math.round(bytes / 1e3)} KB`;
  if (bytes < 1e9) return `${bytes < 1e7 ? (bytes / 1e6).toFixed(1) : Math.round(bytes / 1e6)} MB`;
  return `${(bytes / 1e9).toFixed(1)} GB`;
}

export const filesWords = (n: number) => `${n.toLocaleString('en-US')} ${n === 1 ? 'file' : 'files'}`;

/** How far a send is, in percent of its bytes (0 to 100). */
export function sendPercent(p: DriveProgress): number {
  if (p.bytes_total <= 0) return p.total > 0 ? Math.round((p.done / p.total) * 100) : 0;
  return Math.max(0, Math.min(100, Math.floor((p.bytes_sent / p.bytes_total) * 100)));
}

/**
 * The one line of a send that runs: "Sending file 2 of 3 · 12 MB of 310 MB". The first part counts files, the second
 * says how much of all of them together has gone (a percent of the bytes read wrong beside a count of files: a small
 * picture first, and it said "2 of 3 · 1%"). A send that waits for the team's Drive to be connected says that.
 */
export function sendLine(p: DriveProgress): string {
  if (p.blocked) return `Waiting to send ${filesWords(Math.max(0, p.total - p.done))}`;
  const now = Math.min(p.total, p.done + 1);
  const files = `Sending file ${now} of ${p.total}`;
  return p.bytes_total > 0 ? `${files} · ${sizeWords(p.bytes_sent)} of ${sizeWords(p.bytes_total)}` : files;
}

interface DriveState {
  /** Null until it was read. */
  status: DriveStatus | null;
  /** The send of each project that was asked about or that told of itself, by the project's id. */
  sends: Record<number, DriveProgress>;
  /** Reads whether the team's Drive is set up and connected (Settings, a project page, Needs you). */
  readStatus(): Promise<DriveStatus | null>;
  setStatus(status: DriveStatus | null): void;
  setSend(p: DriveProgress): void;
  /** Reads where the send of a project is. */
  readSend(id: number): Promise<void>;
}

export const useDrive = create<DriveState>((set) => ({
  status: null,
  sends: {},
  async readStatus() {
    try {
      const status = await driveStatus();
      set({ status });
      return status;
    } catch (e) {
      console.error('drive_status failed', e);
      return null;
    }
  },
  setStatus(status) {
    set({ status });
  },
  setSend(p) {
    set((s) => ({ sends: { ...s.sends, [p.project_id]: p } }));
  },
  async readSend(id) {
    try {
      const p = await driveProgress(id);
      set((s) => ({ sends: { ...s.sends, [id]: p } }));
    } catch (e) {
      console.error('drive_progress failed', e);
    }
  },
}));

// The app core tells where a send is as it goes (`drive-changed`); the store keeps the newest word of each project.
// A send that starts to wait for the team's Drive, or goes on after waiting, means the Drive's state changed: it is
// read again, so the window and the list of what needs the person say the same.
void listen<DriveProgress>('drive-changed', (e) => {
  const before = useDrive.getState().sends[e.payload.project_id];
  useDrive.getState().setSend(e.payload);
  if ((before?.blocked ?? false) !== (e.payload.blocked ?? false)) void useDrive.getState().readStatus();
});

// Another person signs in (or nobody): what was read belongs to the person before.
let who: string | null = useSession.getState().auth?.user?.id ?? null;
useSession.subscribe((s) => {
  const now = s.auth?.user?.id ?? null;
  if (now === who) return;
  who = now;
  useDrive.setState({ status: null, sends: {} });
});
