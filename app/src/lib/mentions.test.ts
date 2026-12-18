import { expect, test } from 'vitest';
import { atTrigger, highlight, insertMention, renumber } from './mentions';

test('mentions follow their files when one is removed', () => {
  // the removed file's own mention becomes @Image0 (a bad mention), never another file
  expect(renumber('@Image1 holds @Image2 near @Image3 and @Video2', 'Image', 1)).toBe('@Image0 holds @Image1 near @Image2 and @Video2');
  expect(renumber('@Image1 and @Image2', 'Image', 2)).toBe('@Image1 and @Image0');
  expect(renumber('@Image10 @Image2 @Imagery @Image', 'Image', 2)).toBe('@Image9 @Image0 @Imagery @Image');
  expect(renumber('@Image99999999999999999999 x', 'Image', 1)).toBe('@Image99999999999999999999 x');
});

test('highlight marks good and bad mentions', () => {
  expect(highlight('@Image1 and @Image4, mail @home', ['Image1', 'Image2'], ['Image', 'Video', 'Audio']).filter((p) => p.kind !== 'plain'))
    .toEqual([{ text: '@Image1', kind: 'ok' }, { text: '@Image4', kind: 'bad' }]);
  expect(highlight('a @Image1 b', ['Image1'], ['Image']).map((p) => p.text)).toEqual(['a ', '@Image1', ' b']);
  expect(highlight('plain @Image text', [], ['Image'])).toEqual([{ text: 'plain @Image text', kind: 'plain' }]);
  expect(highlight('@Image0', ['Image1'], ['Image'])).toEqual([{ text: '@Image0', kind: 'bad' }]);
  expect(highlight('@Image01 @Image00', ['Image1'], ['Image']).map((p) => p.kind)).toEqual(['ok', 'plain', 'bad']);
  expect(highlight('', [], [])).toEqual([]);
});

test('typing and inserting', () => {
  expect(atTrigger('hello @', 7)).toBe(true);
  expect(atTrigger('a@', 2)).toBe(false);
  expect(atTrigger('@', 1)).toBe(true);
  expect(atTrigger('x\n@', 3)).toBe(true);
  expect(atTrigger('hello', 0)).toBe(false);
  expect(insertMention('hello @', 7, 'Image1', true)).toEqual({ text: 'hello @Image1 ', caret: 14 });
  expect(insertMention('hello', 5, 'Image1', false)).toEqual({ text: 'hello @Image1 ', caret: 14 });
  expect(insertMention('', 0, 'Image1', false)).toEqual({ text: '@Image1 ', caret: 8 });
  expect(insertMention('ab cd', 3, 'Video1', false)).toEqual({ text: 'ab @Video1 cd', caret: 11 });
});
