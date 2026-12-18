import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

// the notice talks to the app's Rust core only through lib/updates.ts: mock the two Tauri calls under it
type Handler = (e: { payload: { version: string } }) => void;
const tauri = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(),
  handler: null as null | ((e: { payload: { version: string } }) => void),
  unlisten: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: tauri.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: tauri.listen }));

import { UpdateNotice } from './UpdateNotice';
import { useUi } from '../state/ui';

const win = window as unknown as Record<string, unknown>;

beforeEach(() => {
  tauri.invoke.mockReset();
  tauri.listen.mockReset();
  tauri.unlisten.mockReset();
  tauri.handler = null;
  tauri.listen.mockImplementation((_name: string, cb: Handler) => {
    tauri.handler = cb;
    return Promise.resolve(tauri.unlisten);
  });
  // nothing is waiting by default
  tauri.invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === 'update_ready' ? null : undefined));
  win.__TAURI_INTERNALS__ = {};
});
afterEach(() => {
  cleanup();
  delete win.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

async function ready(version = '0.2.0') {
  await waitFor(() => expect(tauri.handler).not.toBeNull());
  act(() => tauri.handler!({ payload: { version } }));
}

test('nothing shows until update-ready', async () => {
  const { container } = render(<UpdateNotice />);
  await waitFor(() => expect(tauri.listen).toHaveBeenCalledWith('update-ready', expect.any(Function)));
  await waitFor(() => expect(tauri.invoke).toHaveBeenCalledWith('update_ready'));
  expect(container.innerHTML).toBe('');
  expect(screen.queryByText('A new version is ready.')).toBeNull();
  expect(screen.queryByRole('button', { name: 'Restart' })).toBeNull();
});

test('update-ready shows "A new version is ready." and Restart', async () => {
  render(<UpdateNotice />);
  await ready('0.2.0');
  expect(await screen.findByText('A new version is ready.')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Restart' })).toBeTruthy();
  expect(screen.getByTitle('Version 0.2.0')).toBeTruthy();
  // showing it installs nothing
  expect(tauri.invoke).not.toHaveBeenCalledWith('update_install');
});

test('a version downloaded before the bar mounted shows at once', async () => {
  tauri.invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === 'update_ready' ? '0.3.1' : undefined));
  render(<UpdateNotice />);
  expect(await screen.findByText('A new version is ready.')).toBeTruthy();
  expect(screen.getByTitle('Version 0.3.1')).toBeTruthy();
});

test('Restart calls update_install, then the process restart, and only when pressed', async () => {
  const user = userEvent.setup();
  const calls: string[] = [];
  tauri.invoke.mockImplementation((cmd: string) => {
    calls.push(cmd);
    return Promise.resolve(cmd === 'update_ready' ? null : undefined);
  });
  render(<UpdateNotice />);
  await ready();
  await screen.findByRole('button', { name: 'Restart' });
  expect(calls).not.toContain('update_install');
  await user.click(screen.getByRole('button', { name: 'Restart' }));
  await waitFor(() => expect(calls).toContain('plugin:process|restart'));
  expect(calls.filter((c) => c === 'update_install')).toHaveLength(1);
  expect(calls.indexOf('update_install')).toBeLessThan(calls.indexOf('plugin:process|restart'));
});

test('Restart is disabled while it works, so it cannot be pressed twice', async () => {
  const user = userEvent.setup();
  let finish: () => void = () => {};
  tauri.invoke.mockImplementation((cmd: string) => {
    if (cmd === 'update_ready') return Promise.resolve(null);
    if (cmd === 'update_install') return new Promise<void>((r) => { finish = r; });
    return Promise.resolve();
  });
  render(<UpdateNotice />);
  await ready();
  const button = await screen.findByRole('button', { name: 'Restart' });
  await user.click(button);
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(true));
  await user.click(button);
  expect(tauri.invoke.mock.calls.filter((c) => c[0] === 'update_install')).toHaveLength(1);
  finish();
});

test('a failed install says why in words and lets the editor try again', async () => {
  const user = userEvent.setup();
  const say = vi.fn();
  useUi.setState({ say });
  tauri.invoke.mockImplementation((cmd: string) => {
    if (cmd === 'update_ready') return Promise.resolve(null);
    if (cmd === 'update_install') return Promise.reject('The new version could not be installed. Try again later.');
    return Promise.resolve();
  });
  vi.spyOn(console, 'error').mockImplementation(() => {});
  render(<UpdateNotice />);
  await ready();
  await user.click(await screen.findByRole('button', { name: 'Restart' }));
  await waitFor(() => expect(say).toHaveBeenCalledWith('The new version could not be installed. Try again later.'));
  expect((screen.getByRole('button', { name: 'Restart' }) as HTMLButtonElement).disabled).toBe(false);
  expect(tauri.invoke).not.toHaveBeenCalledWith('plugin:process|restart');
});

test('stops listening when it goes away', async () => {
  const { unmount } = render(<UpdateNotice />);
  await waitFor(() => expect(tauri.handler).not.toBeNull());
  await act(async () => {});
  unmount();
  expect(tauri.unlisten).toHaveBeenCalled();
});

test('nothing happens without __TAURI_INTERNALS__', async () => {
  delete win.__TAURI_INTERNALS__;
  const { container } = render(<UpdateNotice />);
  await act(async () => {});
  expect(tauri.listen).not.toHaveBeenCalled();
  expect(tauri.invoke).not.toHaveBeenCalled();
  expect(container.innerHTML).toBe('');
});
