import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Toast } from './Toast';
import { useUi } from '../state/ui';

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  useUi.setState({ toast: null, toastAction: null });
});

test('the toast shows a message and clears itself after 2800 ms', () => {
  render(<Toast />);
  expect(screen.queryByText('Saved')).toBeNull();
  act(() => useUi.getState().say('Saved'));
  expect(screen.getByRole('status').textContent).toBe('Saved');
  act(() => { vi.advanceTimersByTime(2799); });
  expect(screen.getByRole('status').textContent).toBe('Saved');
  act(() => { vi.advanceTimersByTime(2); });
  expect(screen.queryByText('Saved')).toBeNull();
});

test('a toast with an action shows its button; pressing it runs the action once and closes the toast', () => {
  render(<Toast />);
  const run = vi.fn();
  act(() => useUi.getState().say('Saved to C:\\Temp\\Downloads\\Tavio Generator\\Clinic story', { label: 'Show in folder', run }));
  expect(screen.getByText('Saved to C:\\Temp\\Downloads\\Tavio Generator\\Clinic story')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: 'Show in folder' }));
  expect(run).toHaveBeenCalledTimes(1);
  expect(useUi.getState().toast).toBeNull();
  expect(screen.queryByRole('button', { name: 'Show in folder' })).toBeNull();
});

test('a toast with an action stays 6 s, and a plain message after it has no button', () => {
  render(<Toast />);
  act(() => useUi.getState().say('Saved to D:\\x', { label: 'Show in folder', run: () => {} }));
  act(() => { vi.advanceTimersByTime(5999); });
  expect(screen.getByRole('button', { name: 'Show in folder' })).toBeTruthy();
  act(() => { vi.advanceTimersByTime(2); });
  expect(useUi.getState().toast).toBeNull();
  expect(screen.queryByRole('button', { name: 'Show in folder' })).toBeNull();

  act(() => useUi.getState().say('Saved to D:\\x', { label: 'Show in folder', run: () => {} }));
  act(() => useUi.getState().say('Prompt and settings are back in the composer.'));
  expect(screen.getByRole('status').textContent).toBe('Prompt and settings are back in the composer.');
  expect(screen.queryByRole('button')).toBeNull();
});
