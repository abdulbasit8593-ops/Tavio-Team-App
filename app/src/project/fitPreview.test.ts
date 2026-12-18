import { expect, test } from 'vitest';
import { fitPreview } from './fitPreview';

test('the preview fits a 9:16 video and leaves the history 380 px', () => {
  expect(fitPreview(1600, 900, null)).toBe(497);
  expect(fitPreview(1100, 700, null)).toBe(352);
  expect(fitPreview(1600, 900, 900)).toBe(736);
  expect(fitPreview(1100, 700, 100)).toBe(280);
});

test('a dragged width inside the limits is kept', () => {
  expect(fitPreview(1600, 900, 600)).toBe(600);
});
