// Sharing a project with another person of the team. Sharing adds the person to the project; it never makes a copy.
// The shapes are the team server's own (the app core passes its answers on). Nothing here carries an email, a role,
// a cost or a key: a person who shares only ever sees names.
import { invoke } from './invoke';

/** What a person may do in a project that was shared with them. */
export type Access = 'edit' | 'view';

export const ACCESS_LABEL: Record<Access, string> = { edit: 'Can edit', view: 'Can view' };
export const ACCESS_WORDS: Record<Access, string> = {
  edit: 'Makes things in the project, like in their own',
  view: 'Looks at everything, makes nothing',
};

/** A person a project can be shared with: an id and a name, nothing else. */
export interface TeamPerson {
  id: string;
  name: string;
}

export interface Member {
  id: string;
  name: string;
  access: Access;
  /** The person who made the project: always in it, always "can edit". */
  owner: boolean;
  /** When the project was shared with them (Unix milliseconds). */
  added_at: number;
  /** The name of who shared it with them; null for the maker. */
  added_by: string | null;
}

export interface Sharing {
  project: { id: string; short: string; name: string };
  owner: TeamPerson;
  /** Only the project's maker, a manager or the owner may share it or take a share back. */
  can_share: boolean;
  /** The signed-in person's own access; null for a manager who is not in the project. */
  access: Access | null;
  members: Member[];
  /** The people the project can be shared with (filled only for someone who may share). */
  people?: TeamPerson[];
}

/** Who the project is shared with. Rejects with the sentence to show. */
export function projectSharing(id: number): Promise<Sharing> {
  return invoke<Sharing>('project_sharing', { id });
}

/** Shares the project with a person, or changes what they may do. Rejects with the sentence to show. */
export function projectShare(id: number, user: string, access: Access): Promise<Sharing> {
  return invoke<Sharing>('project_share', { id, user, access });
}

/** Takes a share back: the project leaves that person's lists. Nothing is erased. */
export function projectUnshare(id: number, user: string): Promise<Sharing> {
  return invoke<Sharing>('project_unshare', { id, user });
}
