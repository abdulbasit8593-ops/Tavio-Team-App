import { listen } from './invoke';
import type { AuthState } from './ipc';

/** The videos of one project that changed (progress, finished or failed). */
export interface GensChanged {
  project_id: number;
  ids: number[];
  /** True when the project's list should be read again instead of refreshing only `ids`. */
  resync?: boolean;
}

/** Calls `cb` for every `gens-changed` event; resolves to the function that stops listening. */
export function onGensChanged(cb: (c: GensChanged) => void): Promise<() => void> {
  return listen<GensChanged>('gens-changed', (e) => cb(e.payload));
}

/** Calls `cb` each time the projects changed (`projects-changed`, no payload). */
export function onProjectsChanged(cb: () => void): Promise<() => void> {
  return listen('projects-changed', () => cb());
}

/**
 * Calls `cb` each time the list of models this person is offered changed (`models-changed`, no payload): a manager
 * switched a model on or off, changed what can be picked, changed the API or the keys behind a model, or added the
 * first key. `models` then answers the new list.
 */
export function onModelsChanged(cb: () => void): Promise<() => void> {
  return listen('models-changed', () => cb());
}

/** Calls `cb` with the new session after an expiry, a sign-out elsewhere or an online flip (`session-changed`). */
export function onSessionChanged(cb: (a: AuthState) => void): Promise<() => void> {
  return listen<AuthState>('session-changed', (e) => cb(e.payload));
}
