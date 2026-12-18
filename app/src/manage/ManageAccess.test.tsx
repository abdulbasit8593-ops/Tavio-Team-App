// Who sees the Manage button: managers and admins only. An editor never sees it, never gets the Manage page (not even
// when the page state says so) and no manager command is ever called for them, so nothing about cost, money, keys or
// providers reaches their screen.
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AppInfo, AuthState } from '../lib/ipc';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../lib/events', () => ({
  onSessionChanged: () => Promise.resolve(() => {}),
  onProjectsChanged: () => Promise.resolve(() => {}),
  onGensChanged: () => Promise.resolve(() => {}),
}));

import { Shell } from '../shell/Shell';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

const info: AppInfo = { name: 'Takes', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'server' };
const signedIn = (role: string): AuthState => ({
  mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787',
  user: { id: 'u1', email: 'a@x.co', name: 'Sara', role }, online: true, presignin: 0,
});
const zero = { spent_today_usd: 0, spent_week_usd: 0, spent_month_usd: 0, spent_total_usd: 0 };

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'list_projects') return [];
    if (cmd === 'manage_people') {
      return {
        team: { spent_today_usd: 3.5, spent_week_usd: 3.5, spent_month_usd: 3.5, spent_total_usd: 3.5 },
        people: [{ id: 'u1', name: 'Sara', email: 'a@x.co', role: 'manager', disabled: false, key_id: 'k1', key_label: 'Revana main', ...zero, videos_today: 0, videos_total: 0, last_active_at: null }],
        invites: [],
      };
    }
    if (cmd === 'manage_keys') {
      return { keys: [{ id: 'k1', provider: 'revana', label: 'Revana main', key_last4: 'ab12', enabled: true, is_default: true, people: 1, in_flight: 0, last_fault: null, balance_usd: 12.34, balance_at: null, ...zero }], providers: ['revana', 'kie'] };
    }
    throw new Error(`unexpected command ${cmd}`);
  });
  useNav.setState({ page: 'loading', projectId: null });
  useUi.setState({ toast: null });
});
afterEach(cleanup);

const managerCalls = () => invoke.mock.calls.filter(([cmd]) => String(cmd).startsWith('manage_'));
/** Words about money, keys and providers that an editor's screen never shows. */
const MONEY = /\$|revana|kie|balance|spen[dt]|cost|price|provider|credit|api key|••••/i;

test('an editor sees no Manage button and nothing about money, keys or providers', async () => {
  useSession.setState({ auth: signedIn('editor') });
  render(<Shell info={info} />);
  expect(await screen.findByText('No projects yet.', undefined, { timeout: 10_000 })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /Manage/ })).toBeNull();
  expect(document.body.textContent).not.toMatch(MONEY);
  // even a page state that says "manage" shows the projects, and asks the app core for nothing of a manager's
  act(() => useNav.setState({ page: 'manage' }));
  expect(await screen.findByText('No projects yet.', undefined, { timeout: 10_000 })).toBeTruthy();
  expect(screen.queryByRole('tab', { name: 'People' })).toBeNull();
  expect(document.body.textContent).not.toMatch(MONEY);
  expect(managerCalls()).toEqual([]);
});

test('nobody signed in and local mode have no Manage button', async () => {
  useSession.setState({ auth: null });
  render(<Shell info={{ ...info, mode: 'local' }} />);
  expect(await screen.findByText('No projects yet.', undefined, { timeout: 10_000 })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /Manage/ })).toBeNull();
  expect(managerCalls()).toEqual([]);
});

test('a manager opens Manage from the top bar and goes back to the projects', async () => {
  const user = userEvent.setup();
  useSession.setState({ auth: signedIn('manager') });
  render(<Shell info={info} />);
  await screen.findByText('No projects yet.', undefined, { timeout: 10_000 });
  expect(managerCalls()).toEqual([]);
  const top = document.querySelector('header.topbar') as HTMLElement;
  await user.click(within(top).getByRole('button', { name: 'Manage' }));
  expect(await screen.findByRole('heading', { name: 'Manage' })).toBeTruthy();
  expect(screen.getByRole('tab', { name: 'People' })).toBeTruthy();
  expect(screen.getByRole('tab', { name: 'Keys' })).toBeTruthy();
  await waitFor(() => expect(within(screen.getByRole('region', { name: 'Team spend' })).getAllByText('$3.50')).toHaveLength(4));
  // the way back
  await user.click(within(top).getByRole('link', { name: 'Projects' }));
  expect(await screen.findByText('No projects yet.', undefined, { timeout: 10_000 })).toBeTruthy();
  expect(useNav.getState().page).toBe('projects');
});

test('an admin sees the Manage button too, and the session ending closes the page', async () => {
  const user = userEvent.setup();
  useSession.setState({ auth: signedIn('admin') });
  render(<Shell info={info} />);
  await screen.findByText('No projects yet.', undefined, { timeout: 10_000 });
  await user.click(screen.getByRole('button', { name: 'Manage' }));
  expect(await screen.findByRole('heading', { name: 'Manage' })).toBeTruthy();
  // the same window as an editor after a new sign-in: the page and the button are gone
  act(() => useSession.setState({ auth: signedIn('editor') }));
  await waitFor(() => expect(screen.queryByRole('heading', { name: 'Manage' })).toBeNull());
  expect(screen.queryByRole('button', { name: /Manage/ })).toBeNull();
  expect(document.body.textContent).not.toMatch(MONEY);
});
