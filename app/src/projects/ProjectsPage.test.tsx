import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo, ProjectCard } from '../lib/ipc';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const now = Math.floor(Date.now() / 1000);
const A: ProjectCard = { id: 1, name: 'Joint drops UGC', archived: false, opened_at: 300, count: 64, last_created_at: now - 540, running: 2, covers: ['aa', 'bb', 'cc', 'dd', 'ee'] };
const B: ProjectCard = { id: 2, name: 'Hair serum b-rolls', archived: false, opened_at: 200, count: 48, last_created_at: now - 7200, running: 0, covers: ['ff'] };
const C: ProjectCard = { id: 3, name: 'Avatar tests', archived: false, opened_at: 100, count: 0, last_created_at: null, running: 0, covers: [] };

const ipc = vi.hoisted(() => ({
  listProjects: vi.fn(),
  projectCreate: vi.fn(),
  projectRename: vi.fn(),
  projectSetArchived: vi.fn(),
  projectOpen: vi.fn(),
  signOut: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

const events = vi.hoisted(() => ({
  projects: null as (() => void) | null,
  stop: vi.fn(),
}));
vi.mock('../lib/events', () => ({
  onProjectsChanged: (cb: () => void) => {
    events.projects = cb;
    return Promise.resolve(events.stop);
  },
}));

import { ProjectsPage, sortProjects } from './ProjectsPage';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.listProjects.mockImplementation(async (archived: boolean) => (archived ? [] : [A, B, C]));
  ipc.projectOpen.mockResolvedValue(undefined);
  ipc.projectSetArchived.mockResolvedValue(undefined);
  useNav.setState({ page: 'projects', projectId: null });
  useUi.setState({ toast: null });
  useSession.setState({ auth: null });
  events.projects = null;
  events.stop.mockReset();
});
afterEach(cleanup);

const names = () => Array.from(document.querySelectorAll('.pcard strong')).map((e) => e.textContent);

test('cards show the count, the last activity and the running badge', async () => {
  render(<ProjectsPage info={info} />);
  expect(await screen.findByText('64 videos, last one 9 min ago')).toBeTruthy();
  expect(screen.getByText('2 generating')).toBeTruthy();
  expect(screen.getAllByText('No videos yet').length).toBeGreaterThan(0);
  const first = document.querySelectorAll('.pcard')[0];
  expect(Array.from(first.querySelectorAll('img')).map((i) => i.getAttribute('src'))).toEqual([
    'http://media.localhost/poster/aa.webp', 'http://media.localhost/poster/bb.webp',
    'http://media.localhost/poster/cc.webp', 'http://media.localhost/poster/dd.webp',
  ]);
});

test('search, sort and the archived tab', async () => {
  const user = userEvent.setup();
  render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  expect(names()).toEqual(['Joint drops UGC', 'Hair serum b-rolls', 'Avatar tests']);

  await user.type(screen.getByLabelText('Search projects'), 'hair');
  expect(names()).toEqual(['Hair serum b-rolls']);
  await user.type(screen.getByLabelText('Search projects'), 'zzz');
  expect(screen.getByText('No project matches that search.')).toBeTruthy();
  await user.clear(screen.getByLabelText('Search projects'));
  expect(names()).toHaveLength(3);

  await user.click(document.getElementById('pSort')!);
  await user.click(await screen.findByText('Name'));
  await waitFor(() => expect(names()).toEqual(['Avatar tests', 'Hair serum b-rolls', 'Joint drops UGC']));

  await user.click(screen.getByRole('button', { name: 'Archived' }));
  await waitFor(() => expect(ipc.listProjects).toHaveBeenCalledWith(true));
  expect(await screen.findByText('Nothing archived.')).toBeTruthy();
});

test('a new project needs a name and opens when made', async () => {
  const user = userEvent.setup();
  render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  await user.click(document.getElementById('pNew')!);
  const input = await screen.findByLabelText('Project name');
  await user.type(input, '{Enter}');
  expect(ipc.projectCreate).not.toHaveBeenCalled();

  ipc.projectCreate.mockRejectedValueOnce('You already have a project with that name.');
  await user.type(input, 'Joint drops UGC{Enter}');
  expect(await screen.findByText('You already have a project with that name.')).toBeTruthy();
  expect(screen.getByLabelText('Project name')).toBeTruthy();
  expect(ipc.projectCreate).toHaveBeenCalledWith('Joint drops UGC');

  ipc.projectCreate.mockResolvedValueOnce({ ...C, id: 9, name: 'Fresh' });
  await user.clear(screen.getByLabelText('Project name'));
  await user.type(screen.getByLabelText('Project name'), 'Fresh{Enter}');
  await waitFor(() => expect(useNav.getState().page).toBe('project'));
  expect(useNav.getState().projectId).toBe(9);
  expect(ipc.projectOpen).toHaveBeenCalledWith(9);
});

test('archive from the card menu', async () => {
  const user = userEvent.setup();
  render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  await user.click(screen.getByLabelText('More for Joint drops UGC'));
  await user.click(await screen.findByText('Archive'));
  await waitFor(() => expect(ipc.projectSetArchived).toHaveBeenCalledWith(1, true));
  await waitFor(() => expect(names()).not.toContain('Joint drops UGC'));
  expect(useUi.getState().toast).toBe('Archived. It is under Archived now.');
});

test('rename from the card menu and open from the card', async () => {
  const user = userEvent.setup();
  render(<ProjectsPage info={info} />);
  await screen.findByText('Avatar tests');
  await user.click(screen.getByLabelText('More for Avatar tests'));
  await user.click(await screen.findByText('Rename'));
  const input = (await screen.findByLabelText('Project name')) as HTMLInputElement;
  expect(input.value).toBe('Avatar tests');
  fireEvent.change(input, { target: { value: 'Avatar tests 2' } });
  await user.click(screen.getByRole('button', { name: 'Save' }));
  await waitFor(() => expect(ipc.projectRename).toHaveBeenCalledWith(3, 'Avatar tests 2'));
  expect(await screen.findByText('Avatar tests 2')).toBeTruthy();

  await user.click(screen.getByLabelText('Open Hair serum b-rolls'));
  await waitFor(() => expect(useNav.getState().projectId).toBe(2));
});

test('a list that cannot be loaded says so and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.listProjects.mockRejectedValueOnce(new Error('db locked'));
  render(<ProjectsPage info={info} />);
  expect(await screen.findByText('Could not load the projects.')).toBeTruthy();
  expect(useUi.getState().toast).toBe('Could not load the projects.');
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByText('Joint drops UGC')).toBeTruthy();
  expect(screen.queryByText('Could not load the projects.', { selector: 'b' })).toBeNull();
  err.mockRestore();
});

test('a project that cannot be opened or archived says so', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  const user = userEvent.setup();
  render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  ipc.projectOpen.mockRejectedValueOnce(new Error('gone'));
  await user.click(screen.getByLabelText('Open Hair serum b-rolls'));
  await waitFor(() => expect(useUi.getState().toast).toBe('Could not open that project.'));
  expect(useNav.getState().page).toBe('projects');

  ipc.projectSetArchived.mockRejectedValueOnce(new Error('locked'));
  await user.click(screen.getByLabelText('More for Joint drops UGC'));
  await user.click(await screen.findByText('Archive'));
  await waitFor(() => expect(useUi.getState().toast).toBe('Could not archive that project.'));
  expect(names()).toContain('Joint drops UGC');
  err.mockRestore();
});

test('sortProjects orders by opened, name and size', () => {
  const list = [C, A, B];
  expect(sortProjects(list, 'opened').map((p) => p.id)).toEqual([1, 2, 3]);
  expect(sortProjects(list, 'name').map((p) => p.id)).toEqual([3, 2, 1]);
  expect(sortProjects(list, 'size').map((p) => p.id)).toEqual([1, 2, 3]);
  expect(list.map((p) => p.id)).toEqual([3, 1, 2]);
});

test('reloads on projects-changed and signs out', async () => {
  const user = userEvent.setup();
  const sara = { id: 'u1', email: 'sara@x.co', name: 'Sara', role: 'editor' };
  const auth = { mode: 'server' as const, signed_in: true, server: 'http://127.0.0.1:8787', user: sara, online: true, presignin: 0 };
  useSession.setState({ auth });
  ipc.signOut.mockResolvedValue({ ...auth, signed_in: false, user: null });
  const { unmount } = render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  await waitFor(() => expect(events.projects).not.toBeNull());
  expect(ipc.listProjects).toHaveBeenCalledTimes(1);

  const D: ProjectCard = { ...C, id: 4, name: 'From the server', opened_at: 50 };
  ipc.listProjects.mockImplementation(async (archived: boolean) => (archived ? [] : [A, B, C, D]));
  events.projects!();
  expect(await screen.findByText('From the server')).toBeTruthy();
  expect(ipc.listProjects).toHaveBeenCalledTimes(2);
  expect(ipc.listProjects).toHaveBeenLastCalledWith(false);

  expect(screen.getByText('Sara')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Sign out' }));
  expect(ipc.signOut).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(useSession.getState().auth?.signed_in).toBe(false));
  unmount();
  expect(events.stop).toHaveBeenCalled();
});

test('local mode shows no name and no Sign out', async () => {
  render(<ProjectsPage info={info} />);
  await screen.findByText('Joint drops UGC');
  expect(screen.queryByRole('button', { name: 'Sign out' })).toBeNull();
});
