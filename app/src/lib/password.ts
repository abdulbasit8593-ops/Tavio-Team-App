// A forgotten password: a manager's reset link for a person (People page), the sign-in screen's reset form, and a
// signed-in person's own password (Settings). A password goes to the app core once; nothing here keeps one.
import { clock } from './format';
import { invoke } from './invoke';
import type { AuthState } from './ipc';

/** A reset link that was just made. The link and the message are for the person it was made for. */
export interface ResetMade {
  id: string;
  reset_url: string;
  expires_at: number;
  /** A short text to send to the person. */
  message: string;
  person: { id: string; name: string; email: string };
}

export interface ResetInfo {
  name: string;
  email: string;
  server_name: string | null;
}

/** What a pasted reset link says: whose password it sets, the server's sentence when it does not work, or no answer. */
export type ResetLookup =
  | { kind: 'found'; reset: ResetInfo }
  | { kind: 'refused'; message: string }
  | { kind: 'unknown' };

/** Whether the signed-in person has a password; after a change, how many of their other sign-ins it ended. */
export interface PasswordState {
  has_password: boolean;
  sessions_ended?: number;
}

/** A password needs at least this many characters (the team server checks it too). */
export const MIN_PASSWORD_CHARS = 10;

/** Makes a reset link for a person. Rejects with the sentence to show. */
export function manageResetLink(id: string): Promise<ResetMade> {
  return invoke<ResetMade>('manage_reset_link', { id });
}

export function manageCancelResetLink(id: string): Promise<void> {
  return invoke<void>('manage_cancel_reset_link', { id });
}

/** Never rejects for a link that does not work: that is `refused`. Rejects only when the app core cannot be asked. */
export function resetInfo(link: string): Promise<ResetLookup> {
  return invoke<ResetLookup>('reset_info', { link });
}

/** Sets the new password with a reset link; the person is then signed in. Rejects with the sentence to show. */
export function setPasswordWithLink(link: string, password: string): Promise<AuthState> {
  return invoke<AuthState>('use_reset_link', { link, password });
}

export function myPassword(): Promise<PasswordState> {
  return invoke<PasswordState>('my_password');
}

/** `current` is null for a person who has no password yet. Rejects with the sentence to show. */
export function setMyPassword(current: string | null, password: string): Promise<PasswordState> {
  return invoke<PasswordState>('set_my_password', { current, password });
}

/** How long from `now` until a moment, in a few words: `24 h left`, `40 min left`. */
export function leftWords(ms: number, now: number): string {
  const left = Math.max(0, ms - now);
  return left >= 3_600_000 ? `${Math.round(left / 3_600_000)} h left` : `${Math.max(1, Math.round(left / 60_000))} min left`;
}

/** A moment in a few words: `Tue 24 Nov, 2:05 PM` (the time of day as `clock` writes it everywhere). */
export function untilWords(ms: number): string {
  return `${new Date(ms).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })}, ${clock(Math.floor(ms / 1000))}`;
}
