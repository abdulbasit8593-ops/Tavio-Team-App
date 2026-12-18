// Invite person: the name exactly as it shows in Slack, the email and the role (Admin only for admins); the server's
// message comes back in a box with Copy, with both links, ready to paste into Slack.
import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';
import type { InviteMade, People } from '../lib/manage';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { ManagePage } from './ManagePage';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

const signedIn = (role: string): AuthState => ({
  mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787',
  user: { id: 'p9', email: 'maryam@x.co', name: 'Maryam', role }, online: true, presignin: 0,
});
const MESSAGE = 'Hello Sara Khan, you are invited to Tavio Generator.\nDownload it here: https://t.example.com/download\nThen open Tavio Generator and paste this link: https://t.example.com/invite/Zz09tok';
const made: InviteMade = {
  id: 'i7', invite_url: 'https://t.example.com/invite/Zz09tok', download_url: 'https://t.example.com/download', expires_at: 1_763_604_800_000, message: MESSAGE,
};

let people: People;
let invite: (args: Record<string, unknown>) => unknown;

beforeEach(() => {
  people = { team: { spent_today_usd: 0, spent_week_usd: 0, spent_month_usd: 0, spent_total_usd: 0 }, people: [], invites: [] };
  invite = () => {
    people.invites = [{ id: 'i7', name: 'Sara Khan', email: 'sara@x.co', role: 'editor', created_at: 1_763_000_000_000, expires_at: 1_763_604_800_000 }];
    return made;
  };
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'manage_people') return structuredClone(people);
    if (cmd === 'manage_keys') return { keys: [], providers: ['revana', 'kie'] };
    if (cmd === 'manage_invite') return invite(args);
    throw new Error(`unexpected command ${cmd}`);
  });
  useSession.setState({ auth: signedIn('manager') });
  useUi.setState({ toast: null });
});
afterEach(cleanup);

async function openInvite() {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByText('No people yet.');
  await user.click(screen.getByRole('button', { name: 'Invite person' }));
  return { user, dialog: await screen.findByRole('dialog', { name: 'Invite person' }) };
}

test('the invite comes back as a message with Copy and both links', async () => {
  const { user, dialog } = await openInvite();
  expect(within(dialog).getByText('Exactly as it shows in Slack.')).toBeTruthy();
  await user.type(within(dialog).getByLabelText('Name'), 'Sara Khan');
  await user.type(within(dialog).getByLabelText('Email'), 'sara@x.co');
  expect(within(dialog).getByRole('radio', { name: 'Editor' }).getAttribute('aria-checked')).toBe('true');
  await user.click(within(dialog).getByRole('button', { name: 'Create invite' }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('manage_invite', { name: 'Sara Khan', email: 'sara@x.co', role: 'editor' }));

  const box = await within(dialog).findByLabelText('Message for Slack');
  expect(box.textContent).toBe(MESSAGE);
  expect(within(dialog).getByText('https://t.example.com/invite/Zz09tok')).toBeTruthy();
  expect(within(dialog).getByText('https://t.example.com/download')).toBeTruthy();
  await user.click(within(dialog).getByRole('button', { name: 'Copy' }));
  expect(await navigator.clipboard.readText()).toBe(MESSAGE);
  expect(within(dialog).getByRole('button', { name: 'Copied' })).toBeTruthy();
  // the new invite is listed once the dialog is done
  await user.click(within(dialog).getByRole('button', { name: 'Done' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Invite person' })).toBeNull());
  expect(await screen.findByRole('row', { name: /Sara Khan/ })).toBeTruthy();
});

test('a manager invites editors and managers; only an admin can invite an admin', async () => {
  const { user, dialog } = await openInvite();
  expect(within(dialog).getAllByRole('radio').map((r) => r.textContent)).toEqual(['Editor', 'Manager']);
  await user.type(within(dialog).getByLabelText('Name'), 'Ali Raza');
  await user.type(within(dialog).getByLabelText('Email'), 'ali@x.co');
  await user.click(within(dialog).getByRole('radio', { name: 'Manager' }));
  await user.click(within(dialog).getByRole('button', { name: 'Create invite' }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('manage_invite', { name: 'Ali Raza', email: 'ali@x.co', role: 'manager' }));
  cleanup();

  useSession.setState({ auth: signedIn('admin') });
  const again = await openInvite();
  expect(within(again.dialog).getAllByRole('radio').map((r) => r.textContent)).toEqual(['Editor', 'Manager', 'Admin']);
});

test('a refused invite shows the server sentence and an empty field is not sent', async () => {
  invite = () => { throw 'That email already has an account.'; };
  const { user, dialog } = await openInvite();
  await user.type(within(dialog).getByLabelText('Email'), 'sara@x.co');
  await user.click(within(dialog).getByRole('button', { name: 'Create invite' }));
  expect(document.activeElement).toBe(within(dialog).getByLabelText('Name'));
  expect(invoke).not.toHaveBeenCalledWith('manage_invite', expect.anything());
  await user.type(within(dialog).getByLabelText('Name'), 'Sara Khan');
  await user.click(within(dialog).getByRole('button', { name: 'Create invite' }));
  expect((await within(dialog).findByRole('alert')).textContent).toBe('That email already has an account.');
  expect(within(dialog).queryByLabelText('Message for Slack')).toBeNull();
});
