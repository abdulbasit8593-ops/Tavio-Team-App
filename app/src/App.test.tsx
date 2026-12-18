import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo, AuthState } from './lib/ipc';

const info = vi.hoisted((): AppInfo => ({ name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' }));
const serverInfo: AppInfo = { ...info, mode: 'server' };
const auth = (over: Partial<AuthState> = {}): AuthState => ({
  mode: 'server', signed_in: false, server: 'http://127.0.0.1:8787', user: null, online: true, presignin: 0, ...over,
});
const sara = { id: 'u1', email: 'sara@x.co', name: 'Sara', role: 'editor' };

const ipc = vi.hoisted(() => ({
  appInfo: vi.fn(),
  listProjects: vi.fn(),
  projectOpen: vi.fn(),
  tileIndex: vi.fn(),
  rows: vi.fn(),
  authState: vi.fn(),
}));
vi.mock('./lib/ipc', () => ipc);

const events = vi.hoisted(() => ({
  session: null as ((a: AuthState) => void) | null,
}));
vi.mock('./lib/events', () => ({
  onSessionChanged: (cb: (a: AuthState) => void) => {
    events.session = cb;
    return Promise.resolve(() => {});
  },
  onProjectsChanged: () => Promise.resolve(() => {}),
  onGensChanged: () => Promise.resolve(() => {}),
}));

import App from './App';
import { useNav } from './state/nav';
import { useSession } from './state/session';
import { useUi } from './state/ui';

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.appInfo.mockResolvedValue(info);
  ipc.listProjects.mockResolvedValue([]);
  useNav.setState({ page: 'loading', projectId: null });
  useSession.setState({ auth: null });
  useUi.setState({ toast: null });
});
afterEach(cleanup);

test('shows the projects page with an empty state', async () => {
  render(<App />);
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
});

test('when the app information cannot be read, it says so and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.appInfo.mockRejectedValueOnce(new Error('no backend'));
  render(<App />);
  expect(await screen.findByText('Tavio Generator could not start.')).toBeTruthy();
  expect(useUi.getState().toast).toBe('Tavio Generator could not start. Try again.');
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  expect(ipc.appInfo).toHaveBeenCalledTimes(2);
  err.mockRestore();
});

test('when the projects cannot be listed at start, the first screen says so and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.listProjects.mockRejectedValueOnce(new Error('db locked'));
  render(<App />);
  expect(await screen.findByText('Could not load your projects.', { selector: 'b' })).toBeTruthy();
  expect(useUi.getState().toast).toBe('Could not load your projects.');
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  await waitFor(() => expect(useNav.getState().page).toBe('projects'));
  err.mockRestore();
});

test('shows the sign-in screen in server mode and the shell in local mode', async () => {
  ipc.appInfo.mockResolvedValue(serverInfo);
  ipc.authState.mockResolvedValue(auth());
  render(<App />);
  expect(await screen.findByLabelText('Server address')).toBeTruthy();
  expect(screen.queryByText('No projects yet.')).toBeNull();
  expect(ipc.listProjects).not.toHaveBeenCalled();
  cleanup();

  ipc.appInfo.mockResolvedValue(info);
  render(<App />);
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  expect(screen.queryByLabelText('Server address')).toBeNull();
  expect(ipc.authState).toHaveBeenCalledTimes(1);
});

test('a saved sign-in opens the shell in server mode', async () => {
  ipc.appInfo.mockResolvedValue(serverInfo);
  ipc.authState.mockResolvedValue(auth({ signed_in: true, user: sara }));
  render(<App />);
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  expect(screen.getByText('Sara')).toBeTruthy();
});

test('returns to the sign-in screen when the session ends', async () => {
  ipc.appInfo.mockResolvedValue(serverInfo);
  ipc.authState.mockResolvedValue(auth({ signed_in: true, user: sara }));
  render(<App />);
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  act(() => events.session!(auth({ signed_in: false })));
  expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeTruthy();
  expect(useNav.getState().page).toBe('loading');
});

test('after a sign-in the projects are read again', async () => {
  ipc.appInfo.mockResolvedValue(serverInfo);
  ipc.authState.mockResolvedValue(auth());
  render(<App />);
  await screen.findByLabelText('Server address');
  act(() => useSession.setState({ auth: auth({ signed_in: true, user: sara }) }));
  expect(await screen.findByText('No projects yet.')).toBeTruthy();
  await waitFor(() => expect(ipc.listProjects).toHaveBeenCalledWith(false));
});

test('when the session cannot be read, it says so and tries again', async () => {
  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.appInfo.mockResolvedValue(serverInfo);
  ipc.authState.mockRejectedValueOnce('backend gone').mockResolvedValue(auth());
  render(<App />);
  expect(await screen.findByText('Tavio Generator could not start.')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByLabelText('Server address')).toBeTruthy();
  err.mockRestore();
});
