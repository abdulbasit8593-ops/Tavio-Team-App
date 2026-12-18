// Add key and Replace key: the key is typed into a password field, sent once through the app core, and cleared the
// moment it is sent. It never shows again: not in the field, not on the page, only its last four characters.
import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';
import type { Key, Keys } from '../lib/manage';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { ManagePage } from './ManagePage';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

const SECRET = 'kie-made-up-7c1f0e9d3456';
const auth: AuthState = {
  mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787',
  user: { id: 'p9', email: 'maryam@x.co', name: 'Maryam', role: 'manager' }, online: true, presignin: 0,
};
const zero = { spent_today_usd: 0, spent_week_usd: 0, spent_month_usd: 0, spent_total_usd: 0 };
const key = (over: Partial<Key>): Key => ({
  id: 'k0', provider: 'revana', label: '', key_last4: 'ab12', enabled: true, is_default: false, people: 0, in_flight: 0,
  last_fault: null, balance_usd: null, balance_at: null, ...zero, ...over,
});

let keys: Keys;
let add: (args: Record<string, unknown>) => Promise<Key>;
let replace: (args: Record<string, unknown>) => Promise<Key>;

beforeEach(() => {
  keys = { keys: [key({ id: 'k1', label: 'Revana main', is_default: true })], providers: ['revana', 'kie'] };
  add = async ({ provider, label, key: text }) => {
    const k = key({ id: 'k2', provider: String(provider), label: String(label), key_last4: String(text).slice(-4) });
    keys.keys.push(k);
    return k;
  };
  replace = async ({ id, key: text }) => {
    const k = keys.keys.find((x) => x.id === id)!;
    k.key_last4 = String(text).slice(-4);
    return k;
  };
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'manage_people') return { team: zero, people: [], invites: [] };
    if (cmd === 'manage_keys') return structuredClone(keys);
    if (cmd === 'manage_add_key') return add(args);
    if (cmd === 'manage_replace_key') return replace(args);
    throw new Error(`unexpected command ${cmd}`);
  });
  useSession.setState({ auth });
  useUi.setState({ toast: null });
});
afterEach(cleanup);

async function onKeys() {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByText('No people yet.');
  await user.click(screen.getByRole('tab', { name: 'Keys' }));
  await screen.findByRole('row', { name: /Revana main/ });
  return user;
}

async function openAdd(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'Add key' }));
  return screen.findByRole('dialog', { name: 'Add key' });
}

const keyField = (dialog: HTMLElement) => within(dialog).getByLabelText('Key') as HTMLInputElement;

test('Add key sends the key once, clears it at once and never shows it again', async () => {
  const user = await onKeys();
  let finish: () => void = () => {};
  const sent = add;
  add = (args) => new Promise((r) => { finish = () => r(sent(args)); });
  const dialog = await openAdd(user);
  expect(keyField(dialog).type).toBe('password');
  await user.click(within(dialog).getByRole('radio', { name: 'Kie' }));
  expect(within(dialog).getByText('Dollars paid divided by credits received, for example $50 for 10,000 credits is 0.005.')).toBeTruthy();
  await user.type(within(dialog).getByLabelText('Label'), 'Kie main');
  await user.type(keyField(dialog), SECRET);
  await user.type(within(dialog).getByLabelText('Dollars per credit'), '0.005');
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  expect(invoke).toHaveBeenCalledWith('manage_add_key', { provider: 'kie', label: 'Kie main', key: SECRET, usdPerCredit: 0.005 });
  // cleared while the answer is still on its way
  expect(keyField(dialog).value).toBe('');
  expect(document.body.innerHTML).not.toContain(SECRET);
  finish();
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Add key' })).toBeNull());
  // the list shows the new key by its last four only
  expect(await screen.findByRole('row', { name: /Kie main/ })).toBeTruthy();
  expect(within(screen.getByRole('row', { name: /Kie main/ })).getByText('••••3456')).toBeTruthy();
  expect(useUi.getState().toast).toBe('Key added.');
  expect(document.body.innerHTML).not.toContain(SECRET);
  // opened again, the dialog starts empty
  const again = await openAdd(user);
  expect(keyField(again).value).toBe('');
  expect((within(again).getByLabelText('Label') as HTMLInputElement).value).toBe('');
  expect(invoke.mock.calls.filter(([cmd]) => cmd === 'manage_add_key')).toHaveLength(1);
});

test('a Revana key goes without dollars per credit', async () => {
  const user = await onKeys();
  const dialog = await openAdd(user);
  expect(within(dialog).getByRole('radio', { name: 'Revana' }).getAttribute('aria-checked')).toBe('true');
  expect(within(dialog).queryByLabelText('Dollars per credit')).toBeNull();
  await user.type(within(dialog).getByLabelText('Label'), 'Revana two');
  await user.type(keyField(dialog), 'rv-made-up-0001');
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('manage_add_key', { provider: 'revana', label: 'Revana two', key: 'rv-made-up-0001', usdPerCredit: null }));
});

test('a refused key shows the server sentence, and the key is cleared all the same', async () => {
  const user = await onKeys();
  add = async () => { throw 'That label is already used by another key.'; };
  const dialog = await openAdd(user);
  await user.type(within(dialog).getByLabelText('Label'), 'Revana main');
  await user.type(keyField(dialog), SECRET);
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  expect((await within(dialog).findByRole('alert')).textContent).toBe('That label is already used by another key.');
  expect(keyField(dialog).value).toBe('');
  expect(document.body.innerHTML).not.toContain(SECRET);
  // a key the provider refused is saved with its fault: the list says so at once
  add = async ({ label }) => {
    const k = key({ id: 'k3', label: String(label), key_last4: '9876', last_fault: 'key refused' });
    keys.keys.push(k);
    return k;
  };
  await user.clear(within(dialog).getByLabelText('Label'));
  await user.type(within(dialog).getByLabelText('Label'), 'Revana spare');
  await user.type(keyField(dialog), 'refused-made-up-9876');
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Add key' })).toBeNull());
  expect(useUi.getState().toast).toBe('The key was added, but it does not work: key refused.');
  expect(within(await screen.findByRole('row', { name: /Revana spare/ })).getByText('key refused')).toBeTruthy();
});

test('Kie needs its dollars per credit and every field filled; nothing is sent until then', async () => {
  const user = await onKeys();
  const dialog = await openAdd(user);
  await user.click(within(dialog).getByRole('radio', { name: 'Kie' }));
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  expect(document.activeElement).toBe(within(dialog).getByLabelText('Label'));
  await user.type(within(dialog).getByLabelText('Label'), 'Kie main');
  await user.type(keyField(dialog), SECRET);
  await user.type(within(dialog).getByLabelText('Dollars per credit'), 'abc');
  await user.click(within(dialog).getByRole('button', { name: 'Add key' }));
  expect((await within(dialog).findByRole('alert')).textContent).toBe('Enter the dollars per credit, for example 0.005.');
  expect(invoke).not.toHaveBeenCalledWith('manage_add_key', expect.anything());
  // closing the dialog drops what was typed
  await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Add key' })).toBeNull());
  expect(document.body.innerHTML).not.toContain(SECRET);
  const again = await openAdd(user);
  expect(keyField(again).value).toBe('');
});

test('Replace key sends the new key once and clears it', async () => {
  const user = await onKeys();
  await user.click(screen.getByRole('button', { name: 'More for Revana main' }));
  const menu = await screen.findByRole('dialog', { name: 'Menu for Revana main' });
  await user.click(within(menu).getByText('Replace key'));
  const dialog = await screen.findByRole('dialog', { name: 'Replace key for Revana main' });
  expect(within(dialog).getByText('The new key is used at once.')).toBeTruthy();
  await user.type(keyField(dialog), SECRET);
  await user.click(within(dialog).getByRole('button', { name: 'Replace key' }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('manage_replace_key', { id: 'k1', key: SECRET }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Replace key for Revana main' })).toBeNull());
  expect(within(screen.getByRole('row', { name: /Revana main/ })).getByText('••••3456')).toBeTruthy();
  expect(useUi.getState().toast).toBe('Key replaced.');
  expect(document.body.innerHTML).not.toContain(SECRET);
});
