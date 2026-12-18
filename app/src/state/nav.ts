import { create } from 'zustand';
import { listProjects, projectOpen } from '../lib/ipc';
import { useUi } from './ui';

/**
 * `failed`: the first screen could not be worked out; the shell offers Try again. `manage`: the manager's page (the
 * shell shows it to managers and admins only, and the projects to anyone else).
 */
type Page = 'loading' | 'failed' | 'projects' | 'project' | 'manage';

interface NavState {
  page: Page;
  projectId: number | null;
  /**
   * The most recently opened active project, else the projects page; a failure is said and never rejects. A page the
   * person chose while it ran is kept.
   */
  start(): Promise<void>;
  openProject(id: number): Promise<void>;
  showProjects(): void;
  showManage(): void;
}

export const useNav = create<NavState>((set, get) => ({
  page: 'loading',
  projectId: null,
  async start() {
    set({ page: 'loading' });
    let list;
    try {
      list = await listProjects(false);
    } catch (e) {
      console.error('list_projects failed', e);
      set({ page: 'failed', projectId: null });
      useUi.getState().say('Could not load your projects.');
      return;
    }
    // a page the person chose while the first screen loaded (the brand, Manage) stays: start leaves it alone
    const stillLoading = () => get().page === 'loading';
    if (!stillLoading()) return;
    if (list.length === 0) {
      set({ page: 'projects', projectId: null });
      return;
    }
    const latest = list.reduce((a, b) => (b.opened_at > a.opened_at ? b : a));
    try {
      await projectOpen(latest.id);
      if (stillLoading()) set({ page: 'project', projectId: latest.id });
    } catch (e) {
      console.error('project_open failed', e);
      if (stillLoading()) set({ page: 'projects', projectId: null });
      useUi.getState().say('Could not open that project.');
    }
  },
  async openProject(id) {
    await projectOpen(id);
    set({ page: 'project', projectId: id });
  },
  showProjects() {
    set({ page: 'projects' });
  },
  showManage() {
    set({ page: 'manage' });
  },
}));
