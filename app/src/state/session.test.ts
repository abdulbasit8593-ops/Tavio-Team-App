import { beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';

const auth = (over: Partial<AuthState> = {}): AuthState => ({
  mode: 'server', signed_in: false, server: 'http://127.0.0.1:8787', user: null, online: true, presignin: 0, ...over,
});
const sara = { id: 'u1', email: 'sara@x.co', name: 'Sara', role: 'editor' };

const ipc = vi.hoisted(() => ({
  authState: vi.fn(),
  signIn: vi.fn(),
  acceptInvite: vi.fn(),
  signOut: vi.fn(),
  presigninAnswer: vi.fn(),
}));
vi.mock('../lib/ipc', () => ipc);

const events = vi.hoisted(() => ({
  session: null as ((a: AuthState) => void) | null,
  listens: 0,
}));
vi.mock('../lib/events', () => ({
  onSessionChanged: (cb: (a: AuthState) => void) => {
    events.session = cb;
    events.listens += 1;
    return Promise.resolve(() => {});
  },
}));

import { useSession } from './session';
import { useHistory } from './history';
import { useNav } from './nav';
import { useUi } from './ui';

beforeEach(() => {
  for (const f of Object.values(ipc)) f.mockReset();
  useSession.setState({ auth: null });
  useNav.setState({ page: 'loading', projectId: null });
  useUi.setState({ toast: null });
});

test('load reads the session once and follows session-changed', async () => {
  ipc.authState.mockResolvedValue(auth());
  await useSession.getState().load();
  await useSession.getState().load();
  expect(useSession.getState().auth).toEqual(auth());
  expect(events.listens).toBe(1);
  events.session!(auth({ signed_in: true, user: sara, online: false }));
  expect(useSession.getState().auth?.online).toBe(false);
  expect(useSession.getState().auth?.user?.name).toBe('Sara');
});

test('load rejects when the session cannot be read', async () => {
  ipc.authState.mockRejectedValue('backend gone');
  await expect(useSession.getState().load()).rejects.toBe('backend gone');
});

test('sign-in applies the state it returns; a refusal resolves to its sentence', async () => {
  ipc.signIn.mockResolvedValueOnce(auth({ signed_in: true, user: sara }));
  expect(await useSession.getState().signIn('http://127.0.0.1:8787', 'sara@x.co', 'long enough pw')).toBeNull();
  expect(ipc.signIn).toHaveBeenCalledWith('http://127.0.0.1:8787', 'sara@x.co', 'long enough pw');
  expect(useSession.getState().auth?.signed_in).toBe(true);

  useSession.setState({ auth: auth() });
  ipc.signIn.mockRejectedValueOnce('The email or the password is not right.');
  expect(await useSession.getState().signIn('http://127.0.0.1:8787', 'sara@x.co', 'wrong one')).toBe(
    'The email or the password is not right.',
  );
  expect(useSession.getState().auth?.signed_in).toBe(false);
});

test('join applies the state it returns; a refusal resolves to its sentence', async () => {
  ipc.acceptInvite.mockResolvedValueOnce(auth({ signed_in: true, user: sara }));
  expect(await useSession.getState().join('http://127.0.0.1:8787/invite/t', 'Sara', 'long enough pw')).toBeNull();
  expect(ipc.acceptInvite).toHaveBeenCalledWith('http://127.0.0.1:8787/invite/t', 'Sara', 'long enough pw');
  expect(useSession.getState().auth?.user).toEqual(sara);

  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  ipc.acceptInvite.mockRejectedValueOnce(new Error('boom'));
  expect(await useSession.getState().join('x', 'Sara', 'long enough pw')).toBe('Could not join. Try again.');
  err.mockRestore();
});

test('the end of a session resets the page and the history', async () => {
  useSession.setState({ auth: auth({ signed_in: true, user: sara }) });
  useNav.setState({ page: 'project', projectId: 7 });
  useHistory.setState({ projectId: 7, selectedId: 5 });
  ipc.authState.mockResolvedValue(auth({ signed_in: true, user: sara }));
  await useSession.getState().load();
  events.session!(auth({ signed_in: false }));
  expect(useNav.getState()).toMatchObject({ page: 'loading', projectId: null });
  expect(useHistory.getState()).toMatchObject({ projectId: null, index: null, selectedId: null });
});

test('an online flip keeps the page', async () => {
  useSession.setState({ auth: auth({ signed_in: true, user: sara }) });
  useNav.setState({ page: 'project', projectId: 7 });
  ipc.authState.mockResolvedValue(auth({ signed_in: true, user: sara }));
  await useSession.getState().load();
  events.session!(auth({ signed_in: true, user: sara, online: false }));
  expect(useNav.getState()).toMatchObject({ page: 'project', projectId: 7 });
});

test('sign out applies its state; a failure is said and the state is read again', async () => {
  useSession.setState({ auth: auth({ signed_in: true, user: sara }) });
  useNav.setState({ page: 'projects', projectId: null });
  ipc.signOut.mockResolvedValueOnce(auth());
  await useSession.getState().signOut();
  expect(useSession.getState().auth?.signed_in).toBe(false);
  expect(useNav.getState().page).toBe('loading');

  useSession.setState({ auth: auth({ signed_in: true, user: sara }) });
  ipc.signOut.mockRejectedValueOnce('You are signed out, but the saved sign-in could not be removed from this computer.');
  ipc.authState.mockResolvedValueOnce(auth());
  await useSession.getState().signOut();
  expect(useUi.getState().toast).toBe('You are signed out, but the saved sign-in could not be removed from this computer.');
  expect(useSession.getState().auth?.signed_in).toBe(false);
});

test('the pre-sign-in answer goes to the app and its state is applied', async () => {
  useSession.setState({ auth: auth({ signed_in: true, user: sara, presignin: 3 }) });
  ipc.presigninAnswer.mockResolvedValueOnce(auth({ signed_in: true, user: sara, presignin: 0 }));
  await useSession.getState().answer(true);
  expect(ipc.presigninAnswer).toHaveBeenCalledWith(true);
  expect(useSession.getState().auth?.presignin).toBe(0);

  const err = vi.spyOn(console, 'error').mockImplementation(() => {});
  useSession.setState({ auth: auth({ signed_in: true, user: sara, presignin: 3 }) });
  ipc.presigninAnswer.mockRejectedValueOnce(new Error('db locked'));
  await useSession.getState().answer(false);
  expect(useUi.getState().toast).toBe('Could not keep those requests here. Try again.');
  expect(useSession.getState().auth?.presignin).toBe(3);
  err.mockRestore();
});

test('a session-changed event that comes while load reads the session is not overwritten by the older read', async () => {
  // the listener is in place (an earlier load registered it)
  ipc.authState.mockResolvedValueOnce(auth());
  await useSession.getState().load();
  let answer!: (a: AuthState) => void;
  ipc.authState.mockReturnValueOnce(new Promise<AuthState>((r) => { answer = r; }));
  const loading = useSession.getState().load();
  events.session!(auth({ signed_in: true, user: sara }));
  answer(auth());
  await loading;
  expect(useSession.getState().auth?.signed_in).toBe(true);
  expect(useSession.getState().auth?.user?.id).toBe('u1');
});
