import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';

const auth = (presignin: number): AuthState => ({
  mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787',
  user: { id: 'u1', email: 'a@x.co', name: 'Sara', role: 'editor' }, online: true, presignin,
});

const ipc = vi.hoisted(() => ({
  presigninAnswer: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

import { PreSignIn } from './PreSignIn';
import { useSession } from '../state/session';

beforeEach(() => {
  ipc.presigninAnswer.mockReset();
  ipc.presigninAnswer.mockResolvedValue(auth(0));
});
afterEach(cleanup);

test('asks once, in the singular and the plural', async () => {
  const user = userEvent.setup();
  useSession.setState({ auth: auth(1) });
  const { rerender } = render(<PreSignIn />);
  expect(await screen.findByRole('dialog', { name: 'Send 1 request made before you signed in?' })).toBeTruthy();
  expect(screen.getByText('They were made on this computer before you signed in. Sending them makes 1 video.')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Keep them here' }));
  expect(ipc.presigninAnswer).toHaveBeenCalledWith(false);
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

  useSession.setState({ auth: auth(3) });
  rerender(<PreSignIn />);
  expect(await screen.findByRole('dialog', { name: 'Send 3 requests made before you signed in?' })).toBeTruthy();
  expect(screen.getByText('They were made on this computer before you signed in. Sending them makes 3 videos.')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Send' }));
  expect(ipc.presigninAnswer).toHaveBeenLastCalledWith(true);
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(ipc.presigninAnswer).toHaveBeenCalledTimes(2);
});

test('nothing to ask, no dialog', () => {
  useSession.setState({ auth: auth(0) });
  render(<PreSignIn />);
  expect(screen.queryByRole('dialog')).toBeNull();
  useSession.setState({ auth: null });
  render(<PreSignIn />);
  expect(screen.queryByRole('dialog')).toBeNull();
});
