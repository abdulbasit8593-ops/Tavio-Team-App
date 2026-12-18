import { expect, test } from 'vitest';
import type { AuthState } from './ipc';
import { canManage, maskedKey, providerName, roleName, usd } from './manage';

test('money is dollars with cents and thousands separators', () => {
  expect(usd(12.34)).toBe('$12.34');
  expect(usd(4.2)).toBe('$4.20');
  expect(usd(0)).toBe('$0.00');
  expect(usd(1040.05)).toBe('$1,040.05');
  expect(usd(1234567.891)).toBe('$1,234,567.89');
  expect(usd(0.005)).toBe('$0.01');
  expect(usd(-3.5)).toBe('-$3.50');
  expect(usd(null)).toBe('—');
  expect(usd(undefined)).toBe('—');
  expect(usd(Number.NaN)).toBe('—');
});

test('only a signed-in manager or admin on a team server can manage', () => {
  const auth = (role: string, over: Partial<AuthState> = {}): AuthState => ({
    mode: 'server', signed_in: true, server: 'http://127.0.0.1:8787', user: { id: 'u1', email: 'a@x.co', name: 'A', role }, online: true, presignin: 0, ...over,
  });
  expect(canManage(auth('manager'))).toBe(true);
  expect(canManage(auth('admin'))).toBe(true);
  expect(canManage(auth('editor'))).toBe(false);
  expect(canManage(auth('Manager'))).toBe(false);
  expect(canManage(auth('manager', { signed_in: false }))).toBe(false);
  expect(canManage(auth('admin', { mode: 'local' }))).toBe(false);
  expect(canManage(auth('manager', { user: null }))).toBe(false);
  expect(canManage(null)).toBe(false);
});

test('names as people read them', () => {
  expect([roleName('editor'), roleName('manager'), roleName('admin')]).toEqual(['Editor', 'Manager', 'Owner']);
  expect([providerName('revana'), providerName('kie'), providerName('higgsfield')]).toEqual(['Revana', 'Kie', 'Higgsfield']);
  expect(maskedKey('ab12')).toBe('••••ab12');
});
