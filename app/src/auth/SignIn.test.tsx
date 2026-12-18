import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';

const auth = (over: Partial<AuthState> = {}): AuthState => ({
  mode: 'server', signed_in: false, server: null, user: null, online: true, presignin: 0, ...over,
});
const signedIn = auth({ signed_in: true, server: 'http://127.0.0.1:8787', user: { id: 'u1', email: 'a@x.co', name: 'Sara', role: 'editor' } });

const ipc = vi.hoisted(() => ({
  signIn: vi.fn(),
  acceptInvite: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { SignIn } from './SignIn';
import { useSession } from '../state/session';

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  useSession.setState({ auth: auth() });
});
afterEach(cleanup);

const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement;

test('signs in and clears the password', async () => {
  const user = userEvent.setup();
  let finish: (a: AuthState) => void = () => {};
  ipc.signIn.mockReturnValue(new Promise<AuthState>((r) => { finish = r; }));
  render(<SignIn />);
  expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
  await user.type(field('Server address'), 'http://127.0.0.1:8787');
  await user.type(field('Email'), 'a@x.co');
  await user.type(field('Password'), 'long enough pw');
  await user.click(screen.getByRole('button', { name: 'Sign in' }));
  expect(ipc.signIn).toHaveBeenCalledWith('http://127.0.0.1:8787', 'a@x.co', 'long enough pw');
  expect((screen.getByRole('button', { name: 'Sign in' }) as HTMLButtonElement).disabled).toBe(true);
  expect(field('Password').value).toBe('');
  finish(signedIn);
  await waitFor(() => expect(useSession.getState().auth?.signed_in).toBe(true));
});

test('shows the sentence the server gave', async () => {
  const user = userEvent.setup();
  ipc.signIn.mockRejectedValue('The email or the password is not right.');
  useSession.setState({ auth: auth({ server: 'http://127.0.0.1:8787' }) });
  render(<SignIn />);
  expect(field('Server address').value).toBe('http://127.0.0.1:8787');
  await user.type(field('Email'), 'a@x.co');
  // Enter submits
  await user.type(field('Password'), 'not the one{Enter}');
  expect((await screen.findByRole('alert')).textContent).toBe('The email or the password is not right.');
  expect(ipc.signIn).toHaveBeenCalledWith('http://127.0.0.1:8787', 'a@x.co', 'not the one');
  expect((screen.getByRole('button', { name: 'Sign in' }) as HTMLButtonElement).disabled).toBe(false);
  expect(field('Password').value).toBe('');
});

test('an empty field is not sent', async () => {
  const user = userEvent.setup();
  render(<SignIn />);
  await user.type(field('Email'), 'a@x.co');
  await user.click(screen.getByRole('button', { name: 'Sign in' }));
  expect(ipc.signIn).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(field('Server address'));
});

test('joins with an invite link', async () => {
  const user = userEvent.setup();
  ipc.acceptInvite.mockResolvedValue(signedIn);
  render(<SignIn />);
  await user.click(screen.getByRole('button', { name: 'Join with an invite link' }));
  expect(screen.getByRole('heading', { name: 'Join your team' })).toBeTruthy();
  await user.type(field('Invite link'), 'http://127.0.0.1:8787/invite/t');
  await user.type(field('Your name'), 'Sara');
  await user.type(field('Choose a password'), 'long enough pw');
  await user.click(screen.getByRole('button', { name: 'Join' }));
  expect(ipc.acceptInvite).toHaveBeenCalledWith('http://127.0.0.1:8787/invite/t', 'Sara', 'long enough pw');
  await waitFor(() => expect(useSession.getState().auth?.signed_in).toBe(true));
});

test('a refused invite says why and the link goes back to sign-in', async () => {
  const user = userEvent.setup();
  ipc.acceptInvite.mockRejectedValue('This invite link is not valid any more. Ask for a new one.');
  render(<SignIn />);
  await user.click(screen.getByRole('button', { name: 'Join with an invite link' }));
  await user.type(field('Invite link'), 'http://127.0.0.1:8787/invite/old');
  await user.type(field('Your name'), 'Sara');
  await user.type(field('Choose a password'), 'long enough pw{Enter}');
  expect((await screen.findByRole('alert')).textContent).toBe('This invite link is not valid any more. Ask for a new one.');
  expect(field('Choose a password').value).toBe('');
  await user.click(screen.getByRole('button', { name: 'I already have an account' }));
  expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
});
