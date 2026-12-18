import { invoke } from './invoke';
import type { Transport } from './mediaUrl';
import type { ModelView } from './manifest';
import type { DriveFolder } from './drive';

export interface AppInfo {
  name: string;
  version: string;
  bench: boolean;
  simulate: boolean;
  scheme_base: string;
  loopback_base: string;
  default_transport: Transport;
  /** "local": local files, no server (`--simulate`, `--bench`, `--local`); "server": sign-in first. */
  mode: 'local' | 'server';
  /** The team server this build was made for, when it was built with one. The join and reset forms start with it. */
  default_server?: string | null;
}

/** Who is signed in, to which server, and whether it can be reached. It never carries a token. */
export interface AuthState {
  mode: 'local' | 'server';
  signed_in: boolean;
  server: string | null;
  user: { id: string; email: string; name: string; role: string } | null;
  online: boolean;
  /** "trouble": the server answers but fails. Absent from older events. */
  link?: 'online' | 'offline' | 'trouble';
  /** Requests made before this database's first sign-in that wait for the editor's answer. */
  presignin: number;
}

export interface Filter {
  query: string;
  since: number | null;
  hide_failed: boolean;
  downloaded_only: boolean;
  /** "Removed by me": the items this person removed from their gallery, instead of the ones in it. Absent means false. */
  removed_only?: boolean;
}

export interface RefFile {
  id: number;
  hash: string;
  kind: string;
  ext: string;
  name: string;
  bytes: number;
  width: number;
  height: number;
  duration_ms: number;
  thumb: string | null;
  /**
   * False for a reference whose full file is not on this laptop (it came with another person's item): only its small
   * picture is here. Absent means it is here.
   */
  here?: boolean;
  /**
   * Set only on a file that is on its way into the Make form (`composer/intake.ts`): 'adding' until the app core has
   * it, 'refused' when it could not be taken (`why` says so; such an entry only tells the person, it is never counted,
   * named or sent). Absent on a real reference. A file on its way has a negative `id` and no `hash` yet.
   */
  state?: 'adding' | 'refused';
  /** Why a refused file could not be taken: a sentence for the person. */
  why?: string;
  /** Names a file on its way until the real file takes its place. */
  key?: string;
}

export interface RefUse {
  role: string;
  ord: number;
  file: RefFile;
}

export interface Row {
  id: number;
  project_id: number;
  created_at: number;
  status: number;
  progress: number;
  mode: string;
  prompt: string;
  params_json: string;
  width: number;
  height: number;
  duration_ms: number;
  resolution: number;
  has_audio: boolean;
  downloaded: boolean;
  error_code: string | null;
  error_reason: string | null;
  poster: string | null;
  preview: string | null;
  proxy: string | null;
  model: string;
  download_path: string | null;
  /** The original is in the team's Drive archive (the server checked Drive's copy). */
  archived?: boolean;
  /** False for an item another person made (in a shared project). Absent means true. */
  mine?: boolean;
  /** Who made the item, when the team server said so. */
  made_by_name?: string | null;
  /** True for an item that was removed from the gallery: its maker finds it under "Removed by me". Absent means false. */
  removed?: boolean;
  /**
   * The item's own file on this laptop, as the `media` scheme names it (`own/<id>.<ext>`): the video or the picture
   * itself, in the project's folder. Null or absent when this laptop has no file of it.
   */
  own_file?: string | null;
  /** That file is no longer where it was saved: it was moved or deleted. */
  file_gone?: boolean;
  /**
   * Where the full file is, as the team server says it: "laptop" (on its maker's laptop, and nowhere else), "drive",
   * "server" or absent for an older item whose files the server still has.
   */
  file_where?: string | null;
  /** The item waits for its maker's laptop: the app there is closed or offline. */
  waiting?: boolean;
  /**
   * The link of the full file's copy in the team's Google Drive, once its maker sent it there ("In your team's Google
   * Drive"). Null or absent when it is not in Drive.
   */
  drive_link?: string | null;
  /**
   * Anyone who has that link can open it (a manager let anyone with the link view the project's folder). False: it
   * opens for the owner only, so everyone else is shown the plain words and no "Open in Drive" (`linkOpens`).
   */
  drive_open?: boolean;
  refs: RefUse[];
}

export interface ProjectCard {
  id: number;
  name: string;
  archived: boolean;
  /** When the project was made (Unix milliseconds). Absent from an older app core: the page then uses `opened_at`. */
  created_at?: number;
  /** False for a project someone else made and shared with this person. Absent means true. */
  mine?: boolean;
  /** Who made the project, for a shared one. */
  owner_name?: string | null;
  /** What this person may do in the project: "view" for one that was shared to look at only. Absent means "edit". */
  access?: 'edit' | 'view';
  /** How many other people the project is shared with. */
  shared_with?: number;
  opened_at: number;
  count: number;
  last_created_at: number | null;
  running: number;
  covers: string[];
  /** The project's folder in the team's Google Drive, once a file of it was sent there: one entry at most. */
  drive?: DriveFolder[];
}

export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info');
}

export function authState(): Promise<AuthState> {
  return invoke<AuthState>('auth_state');
}

/** Rejects with the sentence to show (the server's, or the app's own). */
export function signIn(server: string, email: string, password: string): Promise<AuthState> {
  return invoke<AuthState>('sign_in', { server, email, password });
}

/** Rejects with the sentence to show. */
export function acceptInvite(link: string, name: string, password: string): Promise<AuthState> {
  return invoke<AuthState>('accept_invite', { link, name, password });
}

export function signOut(): Promise<AuthState> {
  return invoke<AuthState>('sign_out');
}

/** The ways a server lets a person in. */
export interface SignInWays {
  /** The server offers "Continue with Google". */
  google: boolean;
}

/** `place` is a server address or an invite link. No answer from the server is "no Google"; it rejects only when the app core cannot be asked. */
export function signInWays(place: string): Promise<SignInWays> {
  return invoke<SignInWays>('sign_in_ways', { place });
}

/** Opens the person's browser at Google and waits until they are back. Rejects with the sentence to show. */
export function googleSignIn(server: string): Promise<AuthState> {
  return invoke<AuthState>('google_sign_in', { server });
}

/** Joins with an invite link and the Google account of the invite's address. Rejects with the sentence to show. */
export function googleJoin(link: string, name: string): Promise<AuthState> {
  return invoke<AuthState>('google_join', { link, name });
}

/** Stops waiting for the browser: the waiting `googleSignIn` or `googleJoin` then rejects. */
export function googleCancel(): Promise<void> {
  return invoke<void>('google_cancel');
}

/** The answer to "Send N requests made before you signed in?": true sends them, false keeps them here. */
export function presigninAnswer(send: boolean): Promise<AuthState> {
  return invoke<AuthState>('presignin_answer', { send });
}

export function listProjects(archived: boolean): Promise<ProjectCard[]> {
  return invoke<ProjectCard[]>('list_projects', { archived });
}

export function tileIndex(projectId: number, filter: Filter): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>('tile_index', { projectId, filter });
}

export function tilesFor(projectId: number, filter: Filter, ids: number[]): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>('tiles_for', { projectId, filter, ids });
}

export function rows(ids: number[]): Promise<Row[]> {
  return invoke<Row[]>('rows', { ids });
}

/** Writes the bench report under `<current dir>/bench/results`; resolves to the file's path. */
export function benchReport(report: unknown): Promise<string> {
  return invoke<string>('bench_report', { report });
}

/** Moves the project's running videos on by `step` percent; resolves to their ids. Bench mode only. */
export function benchTick(projectId: number, step: number): Promise<number[]> {
  return invoke<number[]>('bench_tick', { projectId, step });
}

/** A new finished video arrives in the project (a copy of its newest finished one); resolves to its id. Bench mode only. */
export function benchArrive(projectId: number): Promise<number> {
  return invoke<number>('bench_arrive', { projectId });
}

/** Deletes the videos `benchArrive` made. Bench mode only. */
export function benchRemove(ids: number[]): Promise<void> {
  return invoke<void>('bench_remove', { ids });
}

export function exitApp(code: number): Promise<void> {
  return invoke<void>('exit_app', { code });
}

/**
 * Takes one chosen or dropped file into the references, as it is. It answers as soon as the file is checked and
 * copied (nothing is decoded), so each file of a drop is asked for on its own, all at the same time. Rejects with the
 * sentence that says why the file cannot be taken.
 */
export function refAddPath(path: string): Promise<RefFile> {
  return invoke<RefFile>('ref_add_path', { path });
}

/** `refAddPath` for a pasted file: its bytes go to the app core as they are. */
export function refAddBytes(name: string, bytes: Uint8Array): Promise<RefFile> {
  return invoke<RefFile>('ref_add_bytes', bytes, { headers: { 'x-name': encodeURIComponent(name) } });
}

/**
 * Makes the small picture of a picture reference that has none yet; resolves to the file as it is then. Rejects with
 * the sentence to show when the picture cannot be read.
 */
export function refThumb(id: number): Promise<RefFile> {
  return invoke<RefFile>('ref_thumb', { id });
}

export function refSetProbe(
  id: number,
  width: number,
  height: number,
  durationMs: number,
  thumb: number[] | null,
): Promise<RefFile> {
  return invoke<RefFile>('ref_set_probe', { id, width, height, durationMs, thumb });
}

export function refFiles(ids: number[]): Promise<RefFile[]> {
  return invoke<RefFile[]>('ref_files', { ids });
}

export interface GenerateRequest {
  project_id: number;
  model: string;
  mode: string;
  prompt: string;
  params: Record<string, string | number | boolean>;
  refs: { role: string; ref_id: number }[];
}

export interface Generated {
  id: number | null;
  problem: { code: string; message: string } | null;
}

export function models(): Promise<ModelView[]> {
  return invoke<ModelView[]>('models');
}

export function generate(req: GenerateRequest): Promise<Generated> {
  return invoke<Generated>('generate', { req });
}

/** Resolves to the saved file's path. */
export function download(id: number): Promise<string> {
  return invoke<string>('download', { id });
}

/** Opens Windows Explorer at the video's downloaded file, selected (the toast's Show in folder). */
export function showInFolder(id: number): Promise<void> {
  return invoke<void>('show_in_folder', { id });
}

/** A take this laptop made whose small picture is still to be drawn (`v2/laptop/posters.ts`). */
export interface PosterWanted {
  /** The item's id. */
  id: number;
  /** Its own file, as the `media` scheme names it (`own/<id>.mp4`, or a picture's `own/<id>.jpg`). */
  file: string;
}

export function postersWanted(): Promise<PosterWanted[]> {
  return invoke<PosterWanted[]>('posters_wanted');
}

/** Hands the app core one frame of a video (WebP bytes) and what was measured of it. */
export function posterMade(id: number, width: number, height: number, durationMs: number, webp: Uint8Array): Promise<void> {
  return invoke<void>('poster_made', webp, {
    headers: { 'x-id': String(id), 'x-width': String(width), 'x-height': String(height), 'x-duration-ms': String(durationMs) },
  });
}

/** The web view could not read a video this laptop made; `why` is for the record. */
export function posterFailed(id: number, why: string): Promise<void> {
  return invoke<void>('poster_failed', { id, why });
}

/** Cancels a queued video; rejects with the sentence to show when it is already being made. */
export function cancelGeneration(id: number): Promise<void> {
  return invoke<void>('cancel_generation', { id });
}

export function runningCount(): Promise<number> {
  return invoke<number>('running_count');
}

export function projectCreate(name: string): Promise<ProjectCard> {
  return invoke<ProjectCard>('project_create', { name });
}

export function projectRename(id: number, name: string): Promise<void> {
  return invoke<void>('project_rename', { id, name });
}

export function projectSetArchived(id: number, archived: boolean): Promise<void> {
  return invoke<void>('project_set_archived', { id, archived });
}

export function projectOpen(id: number): Promise<void> {
  return invoke<void>('project_open', { id });
}
