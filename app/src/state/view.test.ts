import { expect, test } from 'vitest';
import { autoCols, useView } from './view';

test('auto columns follow the width between 2 and 7', () => {
  expect(autoCols(300)).toBe(2);
  expect(autoCols(960)).toBe(4);
  expect(autoCols(1100)).toBe(5);
  expect(autoCols(4000)).toBe(7);
});

test('view choices start at the defaults and are kept under takes.view', () => {
  expect(useView.getState()).toMatchObject({ layout: 'masonry', cols: null, split: true, previewW: null });
  useView.getState().set({ cols: 3, previewW: 600 });
  expect(useView.getState()).toMatchObject({ layout: 'masonry', cols: 3, split: true, previewW: 600 });
  expect(JSON.parse(localStorage.getItem('takes.view')!)).toEqual({ layout: 'masonry', cols: 3, split: true, previewW: 600 });
});
