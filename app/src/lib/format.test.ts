import { describe, expect, test } from 'vitest';
import { ago, clock, mmss, plural } from './format';

const now = Date.UTC(2026, 10, 12, 12, 0, 0);
const at = (minAgo: number) => Math.floor(now / 1000) - minAgo * 60;

describe('format', () => {
  test('ago follows the mockup', () => {
    expect(ago(at(0.5), now)).toBe('just now');
    expect(ago(at(12), now)).toBe('12 min ago');
    expect(ago(at(59), now)).toBe('59 min ago');
    expect(ago(at(60), now)).toBe('1 hour ago');
    expect(ago(at(23 * 60), now)).toBe('23 hours ago');
    expect(ago(at(26 * 60), now)).toBe('yesterday');
    expect(ago(at(9 * 1440), now)).toBe('9 days ago');
    expect(ago(at(40 * 1440), now)).toMatch(/^[A-Z][a-z]{2} \d{1,2}$/);
  });

  test('small formats', () => {
    expect(mmss(10)).toBe('0:10');
    expect(mmss(75.9)).toBe('1:15');
    expect(plural(1)).toBe('1 video');
    expect(plural(64)).toBe('64 videos');
    expect(plural(50000)).toBe('50,000 videos');
  });

  test('clock is a 12-hour time with a plain space', () => {
    const d = new Date(2026, 10, 12, 14, 14, 5);
    expect(clock(d.getTime() / 1000)).toBe('2:14 PM');
    expect(clock(new Date(2026, 10, 12, 0, 5).getTime() / 1000)).toBe('12:05 AM');
    expect(clock(new Date(2026, 10, 12, 12, 0).getTime() / 1000)).toBe('12:00 PM');
  });
});
