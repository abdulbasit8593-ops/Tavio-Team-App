// The manager's screens (People, Keys) and the join screen's invite lookup: their commands, the server's JSON as the
// app core passes it on (money in dollars, times in Unix milliseconds) and small display formats. Only managers and
// admins ever call the manage_* commands; the app core refuses anyone else without asking the server.
import { invoke } from './invoke';
import type { AuthState } from './ipc';

/** Spend in dollars: today, this week (Monday start), this month and all time. */
export interface Spend {
  spent_today_usd: number;
  spent_week_usd: number;
  spent_month_usd: number;
  spent_total_usd: number;
}

export interface Person extends Spend {
  id: string;
  name: string;
  email: string;
  role: string;
  disabled: boolean;
  /** null: the team default key. */
  key_id: string | null;
  key_label: string | null;
  videos_today: number;
  videos_total: number;
  last_active_at: number | null;
  /** How the person signs in. Absent from an older server. */
  signs_in_with?: 'google' | 'password' | 'google_or_password';
  /** The person's reset link that nobody has used yet (never the link itself). */
  reset_link?: OpenReset | null;
}

/** A reset link that can still be used: when it was made and when it stops working. */
export interface OpenReset {
  id: string;
  created_at: number;
  expires_at: number;
}

export interface OpenInvite {
  id: string;
  name: string | null;
  email: string;
  role: string;
  created_at: number;
  expires_at: number;
  /** The newest Google address someone tried to join with and was refused for, because it is not the invite's. */
  wrong_google?: string | null;
}

export interface People {
  team: Spend;
  people: Person[];
  invites: OpenInvite[];
}

/** Only the fields that are set change; `key_id: null` puts the person on the team default. */
export interface PersonPatch {
  name?: string;
  key_id?: string | null;
  disabled?: boolean;
  /** Only the owner changes a role, between editor and manager. */
  role?: 'editor' | 'manager';
}

export interface InviteMade {
  id: string;
  invite_url: string;
  download_url: string;
  expires_at: number;
  /** A short text to paste into Slack. */
  message: string;
}

export interface Key extends Spend {
  id: string;
  provider: string;
  label: string;
  key_last4: string;
  enabled: boolean;
  is_default: boolean;
  people: number;
  in_flight: number;
  last_fault: string | null;
  balance_usd: number | null;
  balance_at: number | null;
}

/** The key guard as the team server sees it. `problem` is one plain sentence while takes wait for it (it is not set
 *  up, or laptops cannot get a request through it); null when nothing is known to be wrong. `since`: Unix seconds. */
export interface GuardState {
  set_up: boolean;
  problem?: string | null;
  since?: number | null;
}

export interface Keys {
  keys: Key[];
  providers: string[];
  /** The APIs that had a key once and have none switched on now: nothing can be made with them. */
  without_key?: string[];
  guard?: GuardState | null;
  /** The team's Google Flow option: a way of making that has no key. */
  flow?: FlowOption | null;
}

/** The team's Google Flow option, beside the keys. It has no key, no balance and no price in dollars. */
export interface FlowOption {
  /** It was switched on at least once. */
  exists: boolean;
  enabled: boolean;
  /** How many models are set to be made with Google Flow (on Models and APIs). */
  models: number;
  /** Its takes that are not finished. */
  in_hand: number;
}

export interface KeyPatch {
  label?: string;
  enabled?: boolean;
  default?: true;
}

export interface InviteInfo {
  name: string | null;
  email: string;
  role: string;
  server_name: string | null;
}

/** What a pasted invite link says: who it is for, the server's sentence when it does not work, or no answer. */
export type InviteLookup =
  | { kind: 'found'; invite: InviteInfo }
  | { kind: 'refused'; message: string }
  | { kind: 'unknown' };

/** True for a signed-in manager or admin on a team server: they see the Manage button. */
export function canManage(auth: AuthState | null): boolean {
  const role = auth?.mode === 'server' && auth.signed_in ? auth.user?.role : undefined;
  return role === 'manager' || role === 'admin';
}

export function managePeople(): Promise<People> {
  return invoke<People>('manage_people');
}

export function managePatchPerson(id: string, patch: PersonPatch): Promise<Person> {
  return invoke<Person>('manage_patch_person', { id, patch });
}

export function manageInvite(name: string, email: string, role: string): Promise<InviteMade> {
  return invoke<InviteMade>('manage_invite', { name, email, role });
}

export function manageCancelInvite(id: string): Promise<void> {
  return invoke<void>('manage_cancel_invite', { id });
}

export function manageKeys(): Promise<Keys> {
  return invoke<Keys>('manage_keys');
}

/** Switches the team's Google Flow option on or off. */
export function manageFlowSwitch(enabled: boolean): Promise<FlowOption> {
  return invoke<FlowOption>('manage_flow_switch', { enabled });
}

/** The key text goes to the app core once; the caller keeps no copy of it. */
export function manageAddKey(provider: string, label: string, key: string, usdPerCredit: number | null): Promise<Key> {
  return invoke<Key>('manage_add_key', { provider, label, key, usdPerCredit });
}

export function manageReplaceKey(id: string, key: string): Promise<Key> {
  return invoke<Key>('manage_replace_key', { id, key });
}

export function managePatchKey(id: string, patch: KeyPatch): Promise<Key> {
  return invoke<Key>('manage_patch_key', { id, patch });
}

/** Removes the key for good: the team server erases it. Its costs and history stay. */
export function manageRemoveKey(id: string): Promise<void> {
  return invoke<void>('manage_remove_key', { id });
}

export function manageRefreshBalance(id: string): Promise<Key> {
  return invoke<Key>('manage_refresh_balance', { id });
}

/** Never rejects for a link that does not work: that is `refused`. Rejects only when the app core cannot be asked. */
export function inviteInfo(link: string): Promise<InviteLookup> {
  return invoke<InviteLookup>('invite_info', { link });
}

/** Dollars with cents and thousands separators: `$12.34`, `$1,040.05`; `—` when there is no figure. */
export function usd(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return '—';
  const text = Math.abs(v).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return v < 0 ? `-$${text}` : `$${text}`;
}

/** How a person signs in, in a word or three; empty when the server does not say. */
export function signInName(way: Person['signs_in_with']): string {
  return way === 'google' ? 'Google' : way === 'password' ? 'Password' : way === 'google_or_password' ? 'Google or password' : '';
}

export function roleName(role: string): string {
  return role === 'editor' ? 'Editor' : role === 'manager' ? 'Manager' : role === 'admin' ? 'Owner' : role;
}

/** The name of Google Flow as a way of making (it is no API and has no key). */
export const GOOGLE_FLOW = 'Google Flow';

export function providerName(provider: string): string {
  if (provider === 'flow') return GOOGLE_FLOW;
  return provider === 'revana' ? 'Revana' : provider === 'kie' ? 'Kie' : provider.charAt(0).toUpperCase() + provider.slice(1);
}

/** All of a key anyone sees: four dots and its last four characters. */
export function maskedKey(last4: string): string {
  return `••••${last4}`;
}

/** The four spend figures, in the order the screens show them. */
export const SPEND_COLUMNS: ReadonlyArray<{ field: keyof Spend; label: string }> = [
  { field: 'spent_today_usd', label: 'Today' },
  { field: 'spent_week_usd', label: 'This week' },
  { field: 'spent_month_usd', label: 'This month' },
  { field: 'spent_total_usd', label: 'All time' },
];

/** The sentence the app core gave, or `fallback` for anything else (logged). */
export function sentenceOf(e: unknown, fallback: string): string {
  if (typeof e === 'string' && e.trim() !== '') return e;
  console.error(fallback, e);
  return fallback;
}
