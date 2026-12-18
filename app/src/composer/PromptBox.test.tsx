import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, RefFile } from '../lib/ipc';
import type { Manifest, ModelView } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;
const model: ModelView = { manifest, caps: [] };

vi.mock('../lib/ipc', () => ({}));

import { useComposer } from '../state/composer';
import { PromptBox } from './PromptBox';

function file(id: number, kind: 'image' | 'video' | 'audio' = 'image'): RefFile {
  const ext = { image: 'png', video: 'mp4', audio: 'mp3' }[kind];
  return { id, hash: `h${id}`, kind, ext, name: `f${id}`, bytes: 1, width: 0, height: 0, duration_ms: 0, thumb: kind === 'audio' ? null : `t${id}` };
}
const box = () => document.getElementById('prompt') as HTMLTextAreaElement;
const popup = () => screen.queryByRole('dialog', { name: 'Use a reference' });
const marks = () => Array.from(document.querySelectorAll('#mirror mark'));

function setup(draft: Partial<ReturnType<typeof emptyDraft>> = {}) {
  localStorage.clear();
  useComposer.setState({ model, draft: { ...emptyDraft(manifest), ...draft } });
  render(<PromptBox info={info} toggles={[]} />);
}
beforeEach(() => {
  useComposer.setState({ model: null, draft: emptyDraft(manifest) });
});
afterEach(cleanup);

test('typing @ offers the references and Enter inserts one', async () => {
  setup({ refs: [file(1)] });
  await userEvent.type(box(), 'hello @');
  const pop = await screen.findByRole('dialog', { name: 'Use a reference' });
  expect(pop.textContent).toContain('@Image1');
  await userEvent.keyboard('{Enter}');
  expect(box().value).toBe('hello @Image1 ');
  expect(useComposer.getState().draft.prompt).toBe('hello @Image1 ');
  expect(marks().map((m) => m.textContent)).toEqual(['@Image1']);
  expect(marks()[0].className).toBe('');
  expect(popup()).toBeNull();
  expect(document.activeElement).toBe(box());
});

test('Up and Down move the highlight, Tab inserts the highlighted one', async () => {
  setup({ refs: [file(1), file(2, 'video'), file(3, 'audio')] });
  await userEvent.type(box(), '@');
  await screen.findByRole('dialog', { name: 'Use a reference' });
  const rows = () => Array.from(document.querySelectorAll('.pop .opt'));
  expect(rows().map((r) => r.textContent)).toEqual(['@Image1', '@Video1', '@Audio1']);
  expect(rows()[0].classList.contains('on')).toBe(true);
  await userEvent.keyboard('{ArrowDown}{ArrowDown}');
  expect(rows()[2].classList.contains('on')).toBe(true);
  await userEvent.keyboard('{ArrowUp}');
  expect(rows()[1].classList.contains('on')).toBe(true);
  await userEvent.keyboard('{Tab}');
  expect(box().value).toBe('@Video1 ');
});

test('Escape and any other key close the popup without inserting', async () => {
  setup({ refs: [file(1)] });
  await userEvent.type(box(), '@');
  await screen.findByRole('dialog', { name: 'Use a reference' });
  await userEvent.keyboard('{Escape}');
  expect(popup()).toBeNull();
  expect(box().value).toBe('@');
  await userEvent.type(box(), ' @');
  await screen.findByRole('dialog', { name: 'Use a reference' });
  await userEvent.keyboard('x');
  expect(popup()).toBeNull();
  expect(box().value).toBe('@ @x');
});

test('an @ inside a word does not open it', async () => {
  setup({ refs: [file(1)] });
  await userEvent.type(box(), 'mail@');
  expect(popup()).toBeNull();
});

test('a mention is put in the middle of the text, at the caret', async () => {
  setup({ refs: [file(1)], prompt: 'a b' });
  box().focus();
  box().setSelectionRange(2, 2);
  await userEvent.keyboard('@');
  await screen.findByRole('dialog', { name: 'Use a reference' });
  await userEvent.keyboard('{Enter}');
  expect(box().value).toBe('a @Image1 b');
});

test('the Reference chip opens the list and a click inserts', async () => {
  setup({ refs: [file(1), file(2)] });
  await userEvent.click(document.getElementById('mentionBtn')!);
  const pop = await screen.findByRole('dialog', { name: 'Use a reference' });
  expect(pop.querySelector('img.mini')).toBeTruthy();
  await userEvent.click(screen.getByRole('button', { name: '@Image2' }));
  expect(box().value).toBe('@Image2 ');
});

test('in Frames mode the popup shows the Frames hint', async () => {
  setup({ mode: 'frames', refs: [file(1)] });
  await userEvent.type(box(), '@');
  const pop = await screen.findByRole('dialog', { name: 'Use a reference' });
  expect(pop.textContent).toBe('Frames use only the start and end frame. Switch to References to mention files in the prompt.');
  await userEvent.keyboard('{Enter}');
  expect(box().value).toBe('@\n'); // Enter has nothing to insert: it is the plain key
});

test('with no references the popup says to add one first', async () => {
  setup();
  await userEvent.type(box(), '@');
  const pop = await screen.findByRole('dialog', { name: 'Use a reference' });
  expect(pop.textContent).toBe('Add a reference first, then mention it in the prompt.');
});

test('a mention with no file is marked bad', () => {
  setup({ refs: [file(1)], prompt: 'see @Image1 and @Image2' });
  expect(marks().map((m) => [m.textContent, m.className])).toEqual([['@Image1', ''], ['@Image2', 'bad']]);
});
