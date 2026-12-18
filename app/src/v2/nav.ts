import { create } from 'zustand';
import { projectOpen } from '../lib/ipc';

/** Every page of the app. `project` is one open project; the Manage pages are for managers and the owner. */
export type Page =
  | 'projects'
  | 'project'
  | 'library'
  | 'needs'
  | 'docs'
  | 'settings'
  | 'production'
  | 'history'
  | 'people'
  | 'models'
  | 'keys'
  | 'costs';

export const MANAGE_PAGES: ReadonlyArray<Page> = ['production', 'history', 'people', 'models', 'keys', 'costs'];

/** Every page by name, for what is read back from this computer (the tabs of the last time). */
export const PAGES: ReadonlyArray<Page> = ['projects', 'project', 'library', 'needs', 'docs', 'settings', ...MANAGE_PAGES];

/**
 * Where the open tab is: its page and its project. The window has a row of tabs (`tabs.ts`), and this store is always
 * the place of the one that is open, so the left menu, a page's own buttons and an AI agent's "show me" all move the
 * open tab and nothing else.
 */
interface NavState {
  page: Page;
  projectId: number | null;
  go(page: Page): void;
  /** Rejects with the sentence to show when the project cannot be opened. */
  openProject(id: number): Promise<void>;
}

export const useNav = create<NavState>((set) => ({
  page: 'projects',
  projectId: null,
  go(page) {
    set({ page });
  },
  async openProject(id) {
    await projectOpen(id);
    set({ page: 'project', projectId: id });
  },
}));
