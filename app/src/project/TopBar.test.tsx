import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { ProjectCard } from '../lib/ipc';

const card = (id: number, name: string, opened_at: number, count: number, archived = false): ProjectCard => ({
  id, name, archived, opened_at, count, last_created_at: null, running: 0, covers: [],
});

const ipc = vi.hoisted(() => ({
  listProjects: vi.fn(),
  projectOpen: vi.fn(),
  runningCount: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { TopBar } from './TopBar';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.listProjects.mockImplementation(async (archived: boolean) =>
    archived
      ? [card(9, 'Old sale', 50, 41, true)]
      : [card(1, 'Joint drops UGC', 100, 64), card(2, 'Hair serum b-rolls', 300, 48), card(3, 'Clinic story', 200, 29)]);
  ipc.projectOpen.mockResolvedValue(undefined);
  useNav.setState({ page: 'project', projectId: 1 });
  useUi.setState({ running: 0, toast: null });
  useSession.setState({ auth: null });
});
afterEach(cleanup);

test("shows the project's name", async () => {
  render(<TopBar projectId={1} />);
  expect(await screen.findByText('Joint drops UGC')).toBeTruthy();
  expect(screen.getByText('Projects')).toBeTruthy();
});

test('an archived project still shows its name', async () => {
  render(<TopBar projectId={9} />);
  expect(await screen.findByText('Old sale')).toBeTruthy();
});

test('the generating pill shows the running count and hides at 0', async () => {
  useUi.setState({ running: 3 });
  const { rerender } = render(<TopBar projectId={1} />);
  expect(screen.getByText('3 generating')).toBeTruthy();
  expect(document.querySelector('.running .spin')).toBeTruthy();
  useUi.setState({ running: 0 });
  rerender(<TopBar projectId={1} />);
  expect(screen.queryByText(/generating/)).toBeNull();
  expect(document.querySelector('.running')).toBeNull();
});

test('the switcher lists active projects by last opened and "All projects" shows the projects page', async () => {
  const user = userEvent.setup();
  render(<TopBar projectId={1} />);
  await screen.findByText('Joint drops UGC');
  await user.click(document.getElementById('projSwitch')!);
  const pop = await screen.findByLabelText('Switch project');
  const rows = Array.from(pop.querySelectorAll('.opt')).map((o) => o.textContent);
  expect(rows).toEqual(['Hair serum b-rolls48', 'Clinic story29', 'Joint drops UGC64', 'All projects']);
  expect(pop.querySelector('.opt.on')?.textContent).toContain('Joint drops UGC');
  await user.click(screen.getByText('All projects'));
  expect(useNav.getState().page).toBe('projects');
});

test('picking another project opens it', async () => {
  const user = userEvent.setup();
  render(<TopBar projectId={1} />);
  await screen.findByText('Joint drops UGC');
  await user.click(document.getElementById('projSwitch')!);
  await user.click(await screen.findByText('Clinic story'));
  await waitFor(() => expect(ipc.projectOpen).toHaveBeenCalledWith(3));
  expect(useNav.getState().projectId).toBe(3);
});

test('the Projects crumb shows the projects page', async () => {
  const user = userEvent.setup();
  render(<TopBar projectId={1} />);
  await user.click(screen.getByText('Projects'));
  expect(useNav.getState().page).toBe('projects');
});

test('a failed project list says so', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.listProjects.mockRejectedValue('database is locked');
  render(<TopBar projectId={1} />);
  await waitFor(() => expect(useUi.getState().toast).toBe('Could not load your projects.'));
  expect(err).toHaveBeenCalled();
  err.mockRestore();
});

test('says Offline with its explanation', async () => {
  const user = { id: 'u1', email: 'a@x.co', name: 'Sara', role: 'editor' };
  const auth = { mode: 'server' as const, signed_in: true, server: 'http://127.0.0.1:8787', user, online: false, presignin: 0 };
  useSession.setState({ auth });
  const { rerender } = render(<TopBar projectId={1} />);
  await screen.findByText('Joint drops UGC');
  const label = screen.getByText('Offline');
  expect(label.getAttribute('title')).toBe('No connection to the server. Your requests are kept and sent when it is back.');

  useSession.setState({ auth: { ...auth, online: true } });
  rerender(<TopBar projectId={1} />);
  expect(screen.queryByText('Offline')).toBeNull();

  useSession.setState({ auth: { ...auth, mode: 'local', online: false } });
  rerender(<TopBar projectId={1} />);
  expect(screen.queryByText('Offline')).toBeNull();
});
