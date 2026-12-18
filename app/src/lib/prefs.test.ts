import { afterEach, describe, expect, test, vi } from 'vitest';
import { loadPref, savePref } from './prefs';

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe('prefs', () => {
  test('saves and loads JSON under takes.<key>', () => {
    savePref('view', { cols: 4 });
    expect(localStorage.getItem('takes.view')).toBe('{"cols":4}');
    expect(loadPref('view', null)).toEqual({ cols: 4 });
  });

  test('a missing key gives the fallback', () => {
    expect(loadPref('nothing', 7)).toBe(7);
  });

  test('broken JSON gives the fallback', () => {
    localStorage.setItem('takes.view', '{oops');
    expect(loadPref('view', { cols: 3 })).toEqual({ cols: 3 });
  });

  test('a throwing localStorage gives the fallback and does not throw', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full');
    });
    expect(loadPref('view', 'fb')).toBe('fb');
    expect(() => savePref('view', 1)).not.toThrow();
  });
});
