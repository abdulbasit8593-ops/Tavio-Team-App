// What managers see of everyone's work (every project of the team, the full history) and an editor's Remove, which
// only hides. The manager types are the server's JSON as the app core passes it on (`GET /v1/manage/projects`,
// `GET /v1/manage/history`): times are Unix milliseconds, money is US dollars. Only managers and admins ever call the
// two manage commands; the app core refuses anyone else ("Only managers can do this.") without asking the server.
// Nothing here is ever sent to an editor: no cost, provider or key reaches their app. An error is a sentence (a string).
import { invoke } from './invoke';

export interface PersonRef {
  id: string;
  name: string;
}

/** How many generations a project holds, everyone's together. `removed` ones are also counted under their state. */
export interface ProjectCounts {
  queued: number;
  /** Sent and not finished yet. */
  running: number;
  done: number;
  failed: number;
  cancelled: number;
  removed: number;
  total: number;
}

export interface TeamProject {
  id: string;
  /** The short id, such as `p12`. */
  short: string;
  name: string;
  /** Who made the project. */
  owner: PersonRef;
  members: PersonRef[];
  created_at: number;
  counts: ProjectCounts;
  /** The newest generation made or finished in it; null for an empty project. */
  last_at: number | null;
  /** Poster hashes of its four newest finished videos (the `media` scheme: `<base>/poster/<hash>.webp`). */
  covers: string[];
  /** The project's folder in the team's Google Drive (one entry at most): its link, and whether anyone with the link can view it. */
  drive?: { by: string; by_name: string; link: string; anyone: boolean }[];
}

/** Every project of the team, the newest first. */
export interface TeamProjects {
  total: number;
  projects: TeamProject[];
}

/** A field left out does not filter. */
export interface ProjectsQuery {
  /** The person who made the project: their id or email. */
  owner?: string;
  /** Words in the project's name. */
  q?: string;
}

/** A reference of a generation. Its compressed picture: `refPreviewUrl`. */
export interface HistoryRef {
  /** "start", "end", "image", "video", "audio" or "source". */
  role: string;
  name: string;
  ref_id: string;
  hash: string;
  /** "image", "video" or "audio" (a sound has no picture). */
  kind: string;
}

export type HistoryState = 'queued' | 'submitting' | 'running' | 'downloading' | 'processing' | 'done' | 'failed' | 'cancelled' | 'unknown';

export interface HistoryRow {
  id: string;
  /** The short id, such as `g8k3`. */
  short: string;
  /** Who asked for it. */
  user: PersonRef;
  /** "human", or "agent" when an agent token sent it. */
  actor: string;
  project: { id: string; short: string; name: string };
  model: string;
  mode: string;
  provider: string | null;
  /** The label of the key it went through. */
  account: string | null;
  prompt: string;
  params: Record<string, unknown>;
  refs: HistoryRef[];
  state: HistoryState;
  progress: number;
  error_code: string | null;
  error_reason: string | null;
  /** The provider's own words of a failure. */
  error_detail: string | null;
  /** What was charged for it; null while nothing is settled (still in the making, or it failed without a charge). */
  cost_usd: number | null;
  created_at: number;
  finished_at: number | null;
  /** When its editor removed it from their own lists; null when they did not. */
  removed_at: number | null;
  width: number;
  height: number;
  duration_ms: number;
  /** Hashes for the `media` scheme (`<base>/poster/<hash>.webp`, `<base>/preview/<hash>.mp4`, `<base>/proxy/<hash>.mp4`). */
  poster: string | null;
  preview: string | null;
  proxy: string | null;
  /** Where the full file of a finished take is, when the server says it: "laptop" (its maker's), "server" or "drive". */
  file?: { where: string; device?: string; ext?: string; bytes?: number; drive?: string | null; drive_open?: boolean } | null;
  /** The take waits for its maker's laptop: the app there is closed or offline. */
  waiting?: boolean;
  /** Since when no laptop holds a take that is still in the making (Unix milliseconds); null or absent otherwise. */
  silent_since?: number | null;
  /** That laptop has been silent for long (12 hours unless the server is set otherwise): a manager may give up on the take. */
  stuck?: boolean;
}

/**
 * Whose laptop the full file of a finished take is on: the team server has only its small picture since making moved
 * to the laptops. Null for a take that is not finished, and for an older one whose files the server still has.
 * `me` is the signed-in person's id.
 */
export function historyOnLaptop(row: HistoryRow, me: string | null): string | null {
  if (row.state !== 'done') return null;
  const where = row.file?.where ?? (row.proxy === null && row.preview === null ? 'laptop' : 'server');
  if (where !== 'laptop') return null;
  return row.user.id === me ? 'On your laptop' : `On ${row.user.name}'s laptop`;
}

/** The link of a finished take's copy in the team's Google Drive, once its maker sent it there; null otherwise. */
export function historyInDrive(row: HistoryRow): string | null {
  return row.state === 'done' && row.file?.drive ? row.file.drive : null;
}

/** One page of everyone's generations, the newest first. `next` goes back as `before` for the page after. */
export interface HistoryPage {
  /** How many generations match the filters, on every page together. */
  total: number;
  rows: HistoryRow[];
  next: string | null;
}

/** A field left out does not filter. Failed and removed rows are in the history unless a filter leaves them out. */
export interface HistoryQuery {
  /** A project's id or short id. */
  project?: string;
  /** A person's id or email. */
  user?: string;
  model?: string;
  /** queued, running, active, done, failed or cancelled; a comma list is fine. */
  state?: string;
  /** true: only removed rows; false: none of them. */
  removed?: boolean;
  /** Words in the prompt. */
  q?: string;
  /** true: only takes whose laptop went silent (`stuck`); false: none of them. */
  stuck?: boolean;
  /** The `next` of the page before. */
  before?: string;
  /** Rows per page: 100 when left out, 200 at most. */
  limit?: number;
}

export function manageProjects(query: ProjectsQuery = {}): Promise<TeamProjects> {
  return invoke<TeamProjects>('manage_projects', { query });
}

export function manageHistory(query: HistoryQuery = {}): Promise<HistoryPage> {
  return invoke<HistoryPage>('manage_history', { query });
}

/** What giving up on a take answers. `released`: the money held for it was released (false: the API was already paid). */
export interface GaveUp {
  id: string;
  short: string;
  state: string;
  released: boolean;
}

/**
 * A manager gives up on a take whose laptop went silent (`id`: the take's id as the history gives it). The server
 * marks it failed, releases the money held for it, and its laptop is told to drop it when it comes back. Rejects with
 * the sentence to show (a take whose laptop came back meanwhile: "... Read the list again.").
 */
export function manageGiveUp(id: string): Promise<GaveUp> {
  return invoke<GaveUp>('manage_give_up', { id });
}

/** How long a moment is ago, in a few words: "40 minutes", "13 hours", "2 days". */
export function howLong(ms: number): string {
  const minutes = Math.max(0, Math.round(ms / 60_000));
  if (minutes < 1) return 'less than a minute';
  if (minutes < 60) return minutes === 1 ? '1 minute' : `${minutes} minutes`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return hours === 1 ? '1 hour' : `${hours} hours`;
  return `${Math.round(hours / 24)} days`;
}

/**
 * Removes one of the editor's own videos (its local id) from their lists. Nothing is deleted: the server keeps the
 * video and managers still see it in the history. A video that is still being made is made all the same. Afterwards
 * the app core sends `gens-changed` with `resync` for the video's project.
 */
export function generationRemove(id: number): Promise<void> {
  return invoke<void>('generation_remove', { id });
}

/**
 * Puts one of the editor's own removed videos (its local id) back into their gallery: an ordinary item again, in
 * every window of that person and for the other members of a shared project. Afterwards the app core sends
 * `gens-changed` with `resync` for the video's project.
 */
export function generationRestore(id: number): Promise<void> {
  return invoke<void>('generation_restore', { id });
}

/**
 * The compressed picture of a reference (a JPEG, long side at most 1024 px; a video's first frame) on the `media`
 * scheme: `<base>/refpreview/<hash>.jpg`, where `base` is `AppInfo.scheme_base` or `loopback_base`. Null for a sound.
 * The owner of a reference gets their own; a manager gets anyone's.
 */
export function refPreviewUrl(base: string, ref: { hash: string; kind: string }): string | null {
  return ref.kind === 'audio' ? null : `${base}/refpreview/${ref.hash}.jpg`;
}
