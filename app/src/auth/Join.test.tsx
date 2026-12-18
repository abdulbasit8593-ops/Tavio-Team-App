// The join screen asks the invite's server who the link is for (`invite_info`, no sign-in). An invite with a name
// greets the person by it and asks only for a password and its confirmation; without a name the screen keeps its name
// field; a link that does not work shows the server's sentence.
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';
import type { InviteLookup } from '../lib/manage';

const ipc = vi.hoisted(() => ({
  signIn: vi.fn(),
  acceptInvite: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);
const manage = vi.hoisted(() => ({ inviteInfo: vi.fn() }));
vi.mock('../lib/manage', () => manage);

import { SignIn } from './SignIn';
import { useSession } from '../state/session';

const LINK = 'http://127.0.0.1:8787/invite/Zz09_-tok';
const signedOut: AuthState = { mode: 'server', signed_in: false, server: null, user: null, online: true, presignin: 0 };
const signedIn: AuthState = {
  ...signedOut, signed_in: true, server: 'http://127.0.0.1:8787', user: { id: 'u1', email: 'sara@x.co', name: 'Sara Khan', role: 'editor' },
};
const found = (name: string | null): InviteLookup => ({
  kind: 'found', invite: { name, email: 'sara@x.co', role: 'editor', server_name: 'Tavio' },
});

beforeEach(() => {
  ipc.signIn.mockReset();
  ipc.acceptInvite.mockReset();
  manage.inviteInfo.mockReset();
  useSession.setState({ auth: signedOut });
});
afterEach(cleanup);

const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement;

async function pasteLink(link = LINK) {
  const user = userEvent.setup();
  render(<SignIn />);
  await user.click(screen.getByRole('button', { name: 'Join with an invite link' }));
  await user.click(field('Invite link'));
  await user.paste(link);
  return user;
}

test("an invite with a name greets the person by it and asks only for a password", async () => {
  manage.inviteInfo.mockResolvedValue(found('Sara Khan'));
  ipc.acceptInvite.mockResolvedValue(signedIn);
  const user = await pasteLink();
  expect(await screen.findByText('Welcome, Sara Khan')).toBeTruthy();
  expect(manage.inviteInfo).toHaveBeenCalledWith(LINK);
  expect(manage.inviteInfo).toHaveBeenCalledTimes(1);
  expect(screen.queryByLabelText('Your name')).toBeNull();
  expect(screen.getByText('You join Tavio as sara@x.co.')).toBeTruthy();
  await user.type(field('Choose a password'), 'long enough pw');
  await user.type(field('Type it again'), 'long enough pw');
  await user.click(screen.getByRole('button', { name: 'Join' }));
  expect(ipc.acceptInvite).toHaveBeenCalledWith(LINK, 'Sara Khan', 'long enough pw');
  await waitFor(() => expect(useSession.getState().auth?.signed_in).toBe(true));
});

test('the two passwords must match before anything is sent', async () => {
  manage.inviteInfo.mockResolvedValue(found('Sara Khan'));
  const user = await pasteLink();
  await screen.findByText('Welcome, Sara Khan');
  await user.type(field('Choose a password'), 'long enough pw');
  await user.type(field('Type it again'), 'long enough pX');
  await user.click(screen.getByRole('button', { name: 'Join' }));
  expect((await screen.findByRole('alert')).textContent).toBe('The two passwords are not the same.');
  expect(ipc.acceptInvite).not.toHaveBeenCalled();
  expect(field('Type it again').value).toBe('');
  expect(document.activeElement).toBe(field('Type it again'));
  // an empty confirmation is not sent either
  await user.click(screen.getByRole('button', { name: 'Join' }));
  expect(ipc.acceptInvite).not.toHaveBeenCalled();
});

test('an invite without a name keeps the name field', async () => {
  manage.inviteInfo.mockResolvedValue(found(null));
  ipc.acceptInvite.mockResolvedValue(signedIn);
  const user = await pasteLink();
  await waitFor(() => expect(manage.inviteInfo).toHaveBeenCalledWith(LINK));
  expect(screen.queryByText(/Welcome/)).toBeNull();
  await user.type(field('Your name'), 'Sara');
  await user.type(field('Choose a password'), 'long enough pw');
  await user.click(screen.getByRole('button', { name: 'Join' }));
  expect(ipc.acceptInvite).toHaveBeenCalledWith(LINK, 'Sara', 'long enough pw');
});

test('a link that does not work shows the server sentence; no answer says nothing', async () => {
  manage.inviteInfo.mockResolvedValue({ kind: 'refused', message: 'This invite link does not work any more. Ask your manager for a new one.' });
  const user = await pasteLink();
  expect((await screen.findByRole('alert')).textContent).toBe('This invite link does not work any more. Ask your manager for a new one.');
  expect(field('Your name')).toBeTruthy();
  // another link: the sentence goes, and an unanswered lookup leaves the form as it is
  manage.inviteInfo.mockResolvedValue({ kind: 'unknown' });
  await user.clear(field('Invite link'));
  await user.paste('http://127.0.0.1:8787/invite/other');
  await waitFor(() => expect(manage.inviteInfo).toHaveBeenLastCalledWith('http://127.0.0.1:8787/invite/other'));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(field('Your name')).toBeTruthy();
  // the app core could not be asked at all: the same
  manage.inviteInfo.mockRejectedValue(new Error('no backend'));
  await user.clear(field('Invite link'));
  await user.paste('http://127.0.0.1:8787/invite/third');
  await waitFor(() => expect(manage.inviteInfo).toHaveBeenLastCalledWith('http://127.0.0.1:8787/invite/third'));
  expect(screen.queryByRole('alert')).toBeNull();
});

test('only a whole invite link is looked up', async () => {
  manage.inviteInfo.mockResolvedValue({ kind: 'unknown' });
  const user = userEvent.setup();
  render(<SignIn />);
  await user.click(screen.getByRole('button', { name: 'Join with an invite link' }));
  await user.type(field('Invite link'), 'http://127.0.0.1:8787/invi');
  await new Promise((r) => setTimeout(r, 450));
  expect(manage.inviteInfo).not.toHaveBeenCalled();
  // the sign-in form never looks anything up
  await user.click(screen.getByRole('button', { name: 'I already have an account' }));
  await user.type(field('Server address'), LINK);
  await new Promise((r) => setTimeout(r, 450));
  expect(manage.inviteInfo).not.toHaveBeenCalled();
});
