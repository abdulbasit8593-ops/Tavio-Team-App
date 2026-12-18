import { invoke } from './invoke';
import { listen } from './invoke';

// App updates. The checks and the download run in the app's Rust core (`updates.rs`); the web view only hears that a
// newer version is ready and asks for the restart. Kept apart from `ipc.ts` and `events.ts` so their test mocks stay
// as they are.

/** The app version that is downloaded and waits for a restart, or null. */
export function updateReady(): Promise<string | null> {
  return invoke<string | null>('update_ready');
}

/** Installs the waiting version. On Windows the app closes inside this call and the installer opens the new version. */
export function updateInstall(): Promise<void> {
  return invoke('update_install');
}

/** Restarts the app through the process plugin (where installing does not close it). */
export function relaunch(): Promise<void> {
  return invoke('plugin:process|restart');
}

/** Calls `cb` with the version once a newer app is downloaded and its signature checked (`update-ready`). */
export function onUpdateReady(cb: (version: string) => void): Promise<() => void> {
  return listen<{ version: string }>('update-ready', (e) => cb(e.payload.version));
}

// The update that cannot be put off: the owner says "everyone must be on version X or newer by a moment".

/** The update deadline as the team server gives it. Times are Unix milliseconds. */
export interface Deadline {
  /** The newest version the team server offers; null when it has none. */
  newest: string | null;
  /** The version everyone must be on; null when no deadline is set. */
  min_version: string | null;
  deadline: number | null;
  /** The server's own clock when it answered. */
  now: number;
  /** Who set it and when: only in what managers and the owner read. */
  set_by?: string | null;
  set_at?: number | null;
}

/** What every signed-in app reads, to show "Update by ..." and to count down. */
export function updateDeadline(): Promise<Deadline> {
  return invoke<Deadline>('update_deadline');
}

/** The same with who set it and when, for the owner's part of Settings. */
export function updateDeadlineManage(): Promise<Deadline> {
  return invoke<Deadline>('update_deadline_manage');
}

/** Sets or changes the deadline (the owner only). `version` null: the newest the server offers. */
export function updateDeadlineSet(version: string | null, deadline: number): Promise<Deadline> {
  return invoke<Deadline>('update_deadline_set', { version, deadline });
}

/** Clears the deadline (the owner only). */
export function updateDeadlineClear(): Promise<Deadline> {
  return invoke<Deadline>('update_deadline_clear');
}

/** What the update that cannot be put off is doing (`update-progress`); `done` and `total` are bytes of the download. */
export interface UpdateProgress {
  step: 'checking' | 'downloading' | 'saving' | 'installing';
  done: number;
  total: number | null;
}

/**
 * Gets the newer version when it is not downloaded yet, lets what is being saved finish, then installs it. On
 * Windows the app closes inside this call; it rejects with the one sentence that says what is wrong.
 */
export function updateNow(): Promise<void> {
  return invoke('update_now');
}

export function onUpdateProgress(cb: (progress: UpdateProgress) => void): Promise<() => void> {
  return listen<UpdateProgress>('update-progress', (e) => cb(e.payload));
}

/** Whether `version` is older than `than` (`0.1.0` against `0.2.0`; a leading `v` and anything after a `-` or `+` do not count). */
export function isOlder(version: string, than: string): boolean {
  const parts = (v: string) => v.trim().replace(/^v/, '').split(/[-+]/)[0].split('.').map((n) => Number(n) || 0);
  const [a, b] = [parts(version), parts(than)];
  for (let i = 0; i < 3; i += 1) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) < (b[i] ?? 0);
  }
  return false;
}
