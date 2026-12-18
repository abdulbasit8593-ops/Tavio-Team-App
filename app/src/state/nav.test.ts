import { beforeEach, expect, test, vi } from 'vitest';
import type { ProjectCard } from '../lib/ipc';

const card = (id: number, opened_at: number): ProjectCard => ({
  id, name: `P${id}`, archived: false, opened_at, count: 0, last_created_at: null, running: 0, covers: [],
});

const ipc = vi.hoisted(() => ({
  listProjects: vi.fn(),
  projectOpen: vi.fn().mockResolvedValue(undefined),
}));
vi.mock('../lib/ipc', () => ipc);

import { useNav } from './nav';
import { useUi } from './ui';

beforeEach(() => {
  ipc.listProjects.mockReset();
  ipc.projectOpen.mockClear();
  useNav.setState({ page: 'loading', projectId: null });
  useUi.setState({ toast: null });
});

test('start opens the most recently opened active project', async () => {
  ipc.listProjects.mockResolvedValue([card(4, 100), card(7, 300), card(2, 200)]);
  await useNav.getState().start();
  expect(ipc.listProjects).toHaveBeenCalledWith(false);
  expect(ipc.projectOpen).toHaveBeenCalledWith(7);
  expect(useNav.getState().page).toBe('project');
  expect(useNav.getState().projectId).toBe(7);
});

test('start with no projects shows the projects page', async () => {
  ipc.listProjects.mockResolvedValue([]);
  await useNav.getState().start();
  expect(ipc.projectOpen).not.toHaveBeenCalled();
  expect(useNav.getState().page).toBe('projects');
  expect(useNav.getState().projectId).toBeNull();
});

test('showProjects goes back to the projects page', async () => {
  await useNav.getState().openProject(3);
  expect(ipc.projectOpen).toHaveBeenCalledWith(3);
  expect(useNav.getState().page).toBe('project');
  useNav.getState().showProjects();
  expect(useNav.getState().page).toBe('projects');
});

test('a failed start says so and shows the failed page; trying again works', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.listProjects.mockRejectedValueOnce(new Error('db locked'));
  await useNav.getState().start(); // never rejects
  expect(useNav.getState().page).toBe('failed');
  expect(useUi.getState().toast).toBe('Could not load your projects.');

  ipc.listProjects.mockResolvedValue([card(4, 100)]);
  await useNav.getState().start();
  expect(useNav.getState().page).toBe('project');
  expect(useNav.getState().projectId).toBe(4);
  err.mockRestore();
});

/** A promise and the function that resolves it. */
function later<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

test('a page chosen while the projects are still being read is kept: start does not open the latest project over it', async () => {
  const list = later<ProjectCard[]>();
  ipc.listProjects.mockReturnValueOnce(list.promise);
  const starting = useNav.getState().start();
  useNav.getState().showProjects(); // the brand, pressed while the first screen loads
  list.resolve([card(4, 100), card(7, 300)]);
  await starting;
  expect(ipc.projectOpen).not.toHaveBeenCalled();
  expect(useNav.getState().page).toBe('projects');
  expect(useNav.getState().projectId).toBeNull();
});

test('a page chosen while the latest project is being opened is kept too', async () => {
  const opened = later<undefined>();
  ipc.listProjects.mockResolvedValue([card(4, 100), card(7, 300)]);
  ipc.projectOpen.mockReturnValueOnce(opened.promise);
  const starting = useNav.getState().start();
  await vi.waitFor(() => expect(ipc.projectOpen).toHaveBeenCalledWith(7));
  useNav.getState().showManage(); // Manage, pressed while the first screen loads
  opened.resolve(undefined);
  await starting;
  expect(useNav.getState().page).toBe('manage');
});

test('when the latest project cannot be opened, start shows the projects page and says so', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.listProjects.mockResolvedValue([card(4, 100)]);
  ipc.projectOpen.mockRejectedValueOnce(new Error('gone'));
  await useNav.getState().start();
  expect(useNav.getState().page).toBe('projects');
  expect(useNav.getState().projectId).toBeNull();
  expect(useUi.getState().toast).toBe('Could not open that project.');
  err.mockRestore();
});
