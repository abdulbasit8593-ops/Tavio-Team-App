// The Manage page as a manager sees it: People (team spend, everyone's spend, keys and status, open invites) and Keys
// (provider, last four, status, balance, people, spend). The real `lib/manage` runs over a mocked `invoke`, so the
// command names and their arguments are checked too.
import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { AuthState } from '../lib/ipc';
import type { Key, KeyPatch, Keys, People, Person, PersonPatch } from '../lib/manage';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { ManagePage } from './ManagePage';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';

const signedIn = (role: string): AuthState => ({
  mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787',
  user: { id: 'p9', email: 'maryam@x.co', name: 'Maryam', role }, online: true, presignin: 0,
});

const zero = { spent_today_usd: 0, spent_week_usd: 0, spent_month_usd: 0, spent_total_usd: 0 };
const person = (over: Partial<Person>): Person => ({
  id: 'p0', name: '', email: 'x@x.co', role: 'editor', disabled: false, key_id: null, key_label: null, ...zero,
  videos_today: 0, videos_total: 0, last_active_at: null, ...over,
});
const key = (over: Partial<Key>): Key => ({
  id: 'k0', provider: 'revana', label: '', key_last4: 'ab12', enabled: true, is_default: false, people: 0, in_flight: 0,
  last_fault: null, balance_usd: null, balance_at: null, ...zero, ...over,
});

let people: People;
let keys: Keys;
/** What each command answers; a test swaps one to make it refuse. */
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

beforeEach(() => {
  people = {
    team: { spent_today_usd: 2.5, spent_week_usd: 9.75, spent_month_usd: 31.2, spent_total_usd: 1040.05 },
    people: [
      person({ id: 'p2', name: 'Ali Raza', email: 'ali@x.co', role: 'manager', disabled: true, key_id: 'k2', key_label: 'Kie spare', spent_today_usd: 0.5, spent_week_usd: 2, spent_month_usd: 7.25, spent_total_usd: 1234.5 }),
      person({ id: 'p3', name: 'Hina Malik', email: 'hina@x.co', role: 'admin' }),
      person({ id: 'p9', name: 'Maryam', email: 'maryam@x.co', role: 'manager' }),
      person({ id: 'p1', name: 'Sara Khan', email: 'sara@x.co', spent_today_usd: 1.35, spent_week_usd: 4.2, spent_month_usd: 12.6, spent_total_usd: 40.05 }),
    ],
    invites: [{ id: 'i1', name: 'Noor', email: 'noor@x.co', role: 'editor', created_at: 1_763_000_000_000, expires_at: 1_763_604_800_000 }],
  };
  keys = {
    keys: [
      key({ id: 'k1', label: 'Revana main', is_default: true, people: 3, balance_usd: 12.34, balance_at: Date.now() - 5 * 60e3, spent_today_usd: 2, spent_week_usd: 9.25, spent_month_usd: 30, spent_total_usd: 1000 }),
      key({ id: 'k2', provider: 'kie', label: 'Kie spare', key_last4: '9z9z', people: 1, last_fault: 'key refused' }),
      key({ id: 'k3', provider: 'kie', label: 'Kie old', key_last4: 'q1q1', enabled: false }),
    ],
    providers: ['revana', 'kie'],
  };
  answers = {
    manage_people: () => people,
    manage_keys: () => keys,
    manage_patch_person: ({ id, patch }) => {
      const p = people.people.find((x) => x.id === id)!;
      const change = patch as PersonPatch;
      if (change.name !== undefined) p.name = change.name;
      if (change.disabled !== undefined) p.disabled = change.disabled;
      if (change.key_id !== undefined) {
        p.key_id = change.key_id;
        p.key_label = keys.keys.find((k) => k.id === change.key_id)?.label ?? null;
      }
      return p;
    },
    manage_cancel_invite: ({ id }) => {
      people.invites = people.invites.filter((i) => i.id !== id);
    },
    manage_patch_key: ({ id, patch }) => {
      const change = patch as KeyPatch;
      for (const k of keys.keys) {
        if (k.id === id && change.enabled !== undefined) k.enabled = change.enabled;
        if (change.default) k.is_default = k.id === id;
      }
      keys.keys.sort((a, b) => Number(b.is_default) - Number(a.is_default) || a.label.localeCompare(b.label));
      return keys.keys.find((k) => k.id === id);
    },
    manage_refresh_balance: ({ id }) => {
      const k = keys.keys.find((x) => x.id === id)!;
      k.balance_usd = 99.5;
      k.balance_at = Date.now();
      return k;
    },
  };
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    const answer = answers[cmd];
    if (!answer) throw new Error(`unexpected command ${cmd}`);
    return structuredClone(answer(args));
  });
  useSession.setState({ auth: signedIn('manager') });
  useUi.setState({ toast: null });
});
afterEach(cleanup);

const row = (name: RegExp) => screen.getByRole('row', { name });
const cellsOf = (r: HTMLElement) => Array.from(r.querySelectorAll('td')).map((td) => td.textContent);
const called = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, args]) => args);

test('People shows the team spend and each person with role, key, spend and status', async () => {
  render(<ManagePage />);
  const strip = await screen.findByRole('region', { name: 'Team spend' });
  expect(Array.from(strip.querySelectorAll('.mg-stat')).map((s) => s.textContent)).toEqual([
    'Today$2.50', 'This week$9.75', 'This month$31.20', 'All time$1,040.05',
  ]);
  const names = Array.from(document.querySelectorAll('.mg-people tbody tr b')).map((b) => b.textContent);
  expect(names).toEqual(['Ali Raza', 'Hina Malik', 'Maryam', 'Sara Khan']);
  expect(cellsOf(row(/Sara Khan/)).slice(1, 8)).toEqual(['Editor', 'Team default', '$1.35', '$4.20', '$12.60', '$40.05', 'Active']);
  expect(cellsOf(row(/Ali Raza/)).slice(1, 8)).toEqual(['Manager', 'Kie spare', '$0.50', '$2.00', '$7.25', '$1,234.50', 'Switched off']);
  expect(within(row(/Sara Khan/)).getByText('sara@x.co')).toBeTruthy();
  // nobody changes an admin here, and nobody switches themselves off
  expect(within(row(/Hina Malik/)).queryByRole('button', { name: /More for/ })).toBeNull();
  const user = userEvent.setup();
  await user.click(within(row(/Maryam/)).getByRole('button', { name: 'More for Maryam' }));
  const mine = await screen.findByRole('dialog', { name: 'Menu for Maryam' });
  expect(Array.from(mine.querySelectorAll('.opt')).map((o) => o.textContent)).toEqual(['Change key', 'Rename']);
  // the open invite, with its cancel
  const noor = row(/Noor/);
  expect(within(noor).getByText('noor@x.co')).toBeTruthy();
  expect(within(noor).getByRole('button', { name: 'Cancel invite' })).toBeTruthy();
  expect(called('manage_people')).toHaveLength(1);
});

test('Keys shows each key with provider, last four, status, balance, people and spend', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('tab', { name: 'Keys' }));
  const main = await screen.findByRole('row', { name: /Revana main/ });
  expect(cellsOf(main).slice(0, 10)).toEqual([
    'Revana', 'Revana mainDefault••••ab12', 'On', '$12.345 min ago', '3', '$2.00', '$9.25', '$30.00', '$1,000.00', '',
  ]);
  expect(cellsOf(row(/Kie spare/)).slice(0, 5)).toEqual(['Kie', 'Kie spare••••9z9z', 'key refused', '—Not read yet', '1']);
  expect(cellsOf(row(/Kie old/))[2]).toBe('Off');
  expect(screen.getAllByText('Default')).toHaveLength(1);
  expect(screen.getByRole('tab', { name: 'Keys' }).getAttribute('aria-selected')).toBe('true');
  // back to People
  await user.click(screen.getByRole('tab', { name: 'People' }));
  expect(await screen.findByRole('region', { name: 'Team spend' })).toBeTruthy();
});

test('Change key puts a person on a key, or back on the team default', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('button', { name: 'More for Sara Khan' }));
  let menu = await screen.findByRole('dialog', { name: 'Menu for Sara Khan' });
  await user.click(within(menu).getByText('Change key'));
  // every key and the team default, the current one checked
  expect(Array.from(menu.querySelectorAll('.opt')).map((o) => o.querySelector('span')!.textContent)).toEqual([
    'Team default', 'Revana main', 'Kie spare', 'Kie old',
  ]);
  expect(menu.querySelector('.opt.on')!.textContent).toContain('Team default');
  await user.click(within(menu).getByText('Kie spare'));
  await waitFor(() => expect(called('manage_patch_person')).toEqual([{ id: 'p1', patch: { key_id: 'k2' } }]));
  await waitFor(() => expect(cellsOf(row(/Sara Khan/))[2]).toBe('Kie spare'));

  await user.click(screen.getByRole('button', { name: 'More for Ali Raza' }));
  menu = await screen.findByRole('dialog', { name: 'Menu for Ali Raza' });
  await user.click(within(menu).getByText('Change key'));
  await user.click(within(menu).getByText('Team default'));
  await waitFor(() => expect(called('manage_patch_person')[1]).toEqual({ id: 'p2', patch: { key_id: null } }));
  await waitFor(() => expect(cellsOf(row(/Ali Raza/))[2]).toBe('Team default'));
});

test('Switch off asks in one line, then switches the person off; Switch on brings them back', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('button', { name: 'More for Sara Khan' }));
  let menu = await screen.findByRole('dialog', { name: 'Menu for Sara Khan' });
  await user.click(within(menu).getByText('Switch off'));
  expect(within(menu).getByText('Switch off Sara Khan? They cannot sign in until you switch them on.')).toBeTruthy();
  expect(called('manage_patch_person')).toEqual([]);
  await user.click(within(menu).getByRole('button', { name: 'Switch off' }));
  await waitFor(() => expect(called('manage_patch_person')).toEqual([{ id: 'p1', patch: { disabled: true } }]));
  await waitFor(() => expect(cellsOf(row(/Sara Khan/))[7]).toBe('Switched off'));

  await user.click(screen.getByRole('button', { name: 'More for Ali Raza' }));
  menu = await screen.findByRole('dialog', { name: 'Menu for Ali Raza' });
  await user.click(within(menu).getByText('Switch on'));
  await user.click(within(menu).getByRole('button', { name: 'Switch on' }));
  await waitFor(() => expect(called('manage_patch_person')[1]).toEqual({ id: 'p2', patch: { disabled: false } }));
  await waitFor(() => expect(cellsOf(row(/Ali Raza/))[7]).toBe('Active'));
});

test('a refusal shows the server sentence and changes nothing', async () => {
  const user = userEvent.setup();
  answers.manage_patch_person = () => { throw 'You cannot switch off the last admin.'; };
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('button', { name: 'More for Sara Khan' }));
  const menu = await screen.findByRole('dialog', { name: 'Menu for Sara Khan' });
  await user.click(within(menu).getByText('Switch off'));
  await user.click(within(menu).getByRole('button', { name: 'Switch off' }));
  await waitFor(() => expect(useUi.getState().toast).toBe('You cannot switch off the last admin.'));
  expect(cellsOf(row(/Sara Khan/))[7]).toBe('Active');
});

test('Rename sends the name as it shows in Slack', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('button', { name: 'More for Sara Khan' }));
  const menu = await screen.findByRole('dialog', { name: 'Menu for Sara Khan' });
  await user.click(within(menu).getByText('Rename'));
  const input = within(menu).getByLabelText('Name as it shows in Slack') as HTMLInputElement;
  expect(input.value).toBe('Sara Khan');
  await user.clear(input);
  await user.type(input, '  Sara K. {Enter}');
  await waitFor(() => expect(called('manage_patch_person')).toEqual([{ id: 'p1', patch: { name: 'Sara K.' } }]));
  expect(await screen.findByRole('row', { name: /Sara K\./ })).toBeTruthy();
});

test('Cancel invite asks once, then the invite is gone', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Noor/ });
  await user.click(within(row(/Noor/)).getByRole('button', { name: 'Cancel invite' }));
  const ask = await screen.findByRole('dialog', { name: 'Cancel the invite for Noor' });
  expect(within(ask).getByText('Cancel the invite for Noor? The link stops working.')).toBeTruthy();
  await user.click(within(ask).getByRole('button', { name: 'Cancel invite' }));
  await waitFor(() => expect(called('manage_cancel_invite')).toEqual([{ id: 'i1' }]));
  await waitFor(() => expect(screen.queryByRole('row', { name: /Noor/ })).toBeNull());
  expect(screen.getByText('No open invites.')).toBeTruthy();
});

test('Make default, Switch off and a balance read on the Keys tab', async () => {
  const user = userEvent.setup();
  render(<ManagePage />);
  await screen.findByRole('row', { name: /Sara Khan/ });
  await user.click(screen.getByRole('tab', { name: 'Keys' }));
  await screen.findByRole('row', { name: /Kie spare/ });

  await user.click(screen.getByRole('button', { name: 'More for Kie spare' }));
  let menu = await screen.findByRole('dialog', { name: 'Menu for Kie spare' });
  expect(Array.from(menu.querySelectorAll('.opt')).map((o) => o.textContent)).toEqual(['Make default', 'Replace key', 'Switch off']);
  await user.click(within(menu).getByText('Make default'));
  await waitFor(() => expect(called('manage_patch_key')).toEqual([{ id: 'k2', patch: { default: true } }]));
  await waitFor(() => expect(within(row(/Kie spare/)).getByText('Default')).toBeTruthy());

  await user.click(screen.getByRole('button', { name: 'More for Revana main' }));
  menu = await screen.findByRole('dialog', { name: 'Menu for Revana main' });
  await user.click(within(menu).getByText('Switch off'));
  expect(within(menu).getByText('Switch off Revana main? No videos go to it until you switch it on.')).toBeTruthy();
  await user.click(within(menu).getByRole('button', { name: 'Switch off' }));
  await waitFor(() => expect(called('manage_patch_key')[1]).toEqual({ id: 'k1', patch: { enabled: false } }));
  await waitFor(() => expect(cellsOf(row(/Revana main/))[2]).toBe('Off'));

  await user.click(screen.getByRole('button', { name: 'Read the balance of Revana main now' }));
  await waitFor(() => expect(called('manage_refresh_balance')).toEqual([{ id: 'k1' }]));
  await waitFor(() => expect(cellsOf(row(/Revana main/))[3]).toBe('$99.50just now'));
  // a provider that does not answer: the server's sentence
  answers.manage_refresh_balance = () => { throw 'Revana did not answer. Try again in a moment.'; };
  await user.click(screen.getByRole('button', { name: 'Read the balance of Revana main now' }));
  await waitFor(() => expect(useUi.getState().toast).toBe('Revana did not answer. Try again in a moment.'));
});

test('a list that cannot be read shows the server sentence and tries again', async () => {
  const user = userEvent.setup();
  let refuse = true;
  answers.manage_people = () => {
    if (refuse) throw 'Only managers can see this.';
    return people;
  };
  render(<ManagePage />);
  expect(await screen.findByText('Only managers can see this.')).toBeTruthy();
  refuse = false;
  await user.click(screen.getByRole('button', { name: 'Try again' }));
  expect(await screen.findByRole('row', { name: /Sara Khan/ })).toBeTruthy();
});
