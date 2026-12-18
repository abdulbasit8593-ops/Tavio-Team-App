import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import seedance from '../../../crates/core/manifests/seedance-2.5.json';
import type { AppInfo, RefFile } from '../lib/ipc';
import type { Manifest, ModelView } from '../lib/manifest';
import { emptyDraft } from '../lib/manifest';

const info: AppInfo = { name: 'Tavio Generator', version: '0', bench: false, simulate: false, scheme_base: 'http://media.localhost', loopback_base: 'http://127.0.0.1:1', default_transport: 'scheme', mode: 'local' };
const manifest = seedance as unknown as Manifest;
const model: ModelView = { manifest, caps: [] };

const ipc = vi.hoisted(() => ({ refAddPaths: vi.fn(), refAddBytes: vi.fn(), refSetProbe: vi.fn() }));
vi.mock('../lib/ipc', () => ipc);
const dialog = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => dialog);

import { useComposer } from '../state/composer';
import { useUi } from '../state/ui';
import { RefsCard } from './RefsCard';
import { FramesCard, SourceCard } from './Slots';

function file(id: number, kind: 'image' | 'video' | 'audio', extra: Partial<RefFile> = {}): RefFile {
  const ext = { image: 'png', video: 'mp4', audio: 'mp3' }[kind];
  return { id, hash: `h${id}`, kind, ext, name: `f${id}.${ext}`, bytes: 1, width: 0, height: 0, duration_ms: 0, thumb: kind === 'audio' ? null : `t${id}`, ...extra };
}
const draftWith = (refs: RefFile[], extra: Partial<ReturnType<typeof emptyDraft>> = {}) => ({ ...emptyDraft(manifest), refs, ...extra });
const tags = () => Array.from(document.querySelectorAll('.ref .rtag')).map((e) => e.textContent);

beforeEach(() => {
  for (const f of [...Object.values(ipc), ...Object.values(dialog)]) f.mockReset();
  localStorage.clear();
  useUi.setState({ toast: null, refPreview: null });
  useComposer.setState({ model, draft: emptyDraft(manifest) });
});
afterEach(cleanup);

test('with no references the card is one large button', async () => {
  render(<RefsCard info={info} />);
  const big = screen.getByRole('button', { name: /Add references/ });
  expect(big.textContent).toContain('Images, video or audio');
  dialog.open.mockResolvedValue(null);
  await userEvent.click(big);
  expect(await screen.findByRole('dialog', { name: 'Add a reference' })).toBeTruthy();
});

test('the add menu counts and opens the right dialog', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image'), file(2, 'image')]) });
  dialog.open.mockResolvedValue(null);
  render(<RefsCard info={info} />);
  await userEvent.click(screen.getByRole('button', { name: 'Add a reference' }));
  const menu = await screen.findByRole('dialog', { name: 'Add a reference' });
  expect(within(menu).getByRole('button', { name: /^Image/ }).textContent).toContain('2 of 30');
  expect(within(menu).getByRole('button', { name: /^Video/ }).textContent).toContain('0 of 10');
  expect(within(menu).getByRole('button', { name: /^Audio/ }).textContent).toContain('0 of 10');
  await userEvent.click(within(menu).getByRole('button', { name: /^Image/ }));
  expect(dialog.open).toHaveBeenCalledWith({ multiple: true, directory: false, filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp'] }] });
});

test('on the Edit tab the menu offers images only', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image')], { tab: 'edit' }) });
  render(<RefsCard info={info} />);
  await userEvent.click(screen.getByRole('button', { name: 'Add a reference' }));
  const menu = await screen.findByRole('dialog', { name: 'Add a reference' });
  expect(within(menu).getAllByRole('button').map((b) => b.textContent)).toEqual(['Image1 of 30']);
});

test('chosen files are taken in as references', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.png', file: file(5, 'image'), error: null }]);
  dialog.open.mockResolvedValue(['C:\\a.png']);
  useComposer.setState({ draft: draftWith([file(1, 'image')]) });
  render(<RefsCard info={info} />);
  await userEvent.click(screen.getByRole('button', { name: 'Add a reference' }));
  await userEvent.click(within(await screen.findByRole('dialog', { name: 'Add a reference' })).getByRole('button', { name: /^Image/ }));
  await vi.waitFor(() => expect(useComposer.getState().draft.refs.map((r) => r.id)).toEqual([1, 5]));
  expect(ipc.refAddPaths).toHaveBeenCalledWith(['C:\\a.png']);
});

test('tiles show the thumbnail, the tag, a play badge on videos and a music tile for audio', () => {
  useComposer.setState({ draft: draftWith([file(1, 'image'), file(2, 'video'), file(3, 'audio'), file(4, 'video', { thumb: null })]) });
  render(<RefsCard info={info} />);
  expect(tags()).toEqual(['Image1', 'Video1', 'Audio1', 'Video2']);
  const imgs = Array.from(document.querySelectorAll('.ref img')).map((i) => i.getAttribute('src'));
  expect(imgs).toEqual(['http://media.localhost/poster/t1.webp', 'http://media.localhost/poster/t2.webp']);
  expect(document.querySelectorAll('.ref .vid').length).toBe(2);
  expect(document.querySelector('.ref.audio svg, .ref.bare svg')).toBeTruthy();
  expect(document.querySelectorAll('.ref.audio, .ref.bare').length).toBe(2); // audio and the video without a picture
});

test('removing renumbers the tags', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image'), file(2, 'video'), file(3, 'image')]) });
  render(<RefsCard info={info} />);
  expect(tags()).toEqual(['Image1', 'Video1', 'Image2']);
  await userEvent.click(screen.getByRole('button', { name: 'Remove Image1' }));
  expect(tags()).toEqual(['Video1', 'Image1']);
});

test('removing rewrites the prompt: the removed mention names nothing, later ones move up', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image'), file(2, 'image')], { prompt: '@Image1 meets @Image2' }) });
  render(<RefsCard info={info} />);
  await userEvent.click(screen.getByRole('button', { name: 'Remove Image1' }));
  expect(useComposer.getState().draft.prompt).toBe('@Image0 meets @Image1');
});

test('clicking an image shows the original in the preview; a video shows its thumbnail', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image'), file(2, 'video'), file(3, 'audio')]) });
  render(<RefsCard info={info} />);
  const tiles = document.querySelectorAll<HTMLElement>('.ref');
  await userEvent.click(tiles[0]);
  expect(useUi.getState().refPreview).toEqual({ src: 'http://media.localhost/ref/h1.png', label: '@Image1' });
  await userEvent.click(tiles[1]);
  expect(useUi.getState().refPreview).toEqual({ src: 'http://media.localhost/poster/t2.webp', label: '@Video1' });
  useUi.getState().showRef(null);
  await userEvent.click(tiles[2]);
  expect(useUi.getState().refPreview).toBeNull(); // audio has nothing to show
});

test('removing does not also open the preview', async () => {
  useComposer.setState({ draft: draftWith([file(1, 'image')]) });
  render(<RefsCard info={info} />);
  await userEvent.click(screen.getByRole('button', { name: 'Remove Image1' }));
  expect(useUi.getState().refPreview).toBeNull();
});

test('the card is a drop target for references', () => {
  render(<RefsCard info={info} />);
  expect(document.getElementById('refsCard')!.getAttribute('data-drop')).toBe('refs');
});

test('frame slots: empty shows label and hint, click picks one image for that slot', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.png', file: file(8, 'image'), error: null }]);
  dialog.open.mockResolvedValue('C:\\a.png');
  render(<FramesCard info={info} />);
  const slots = document.querySelectorAll<HTMLElement>('.slot');
  expect([...slots].map((s) => s.getAttribute('data-drop'))).toEqual(['start', 'end']);
  expect(slots[0].textContent).toContain('Start frame');
  expect(slots[0].textContent).toContain('First image of the video');
  expect(slots[1].textContent).toContain('End frame');
  expect(slots[1].textContent).toContain('Optional');
  await userEvent.click(slots[1]);
  expect(dialog.open).toHaveBeenCalledWith({ multiple: false, directory: false, filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp'] }] });
  await vi.waitFor(() => expect(useComposer.getState().draft.end?.id).toBe(8));
  expect(useComposer.getState().draft.start).toBeNull();
});

test('a filled slot shows the picture, the label as its tag and a remove button', async () => {
  useComposer.setState({ draft: { ...emptyDraft(manifest), start: file(1, 'image') } });
  render(<FramesCard info={info} />);
  const slot = document.querySelector('.slot.filled')!;
  expect(slot.querySelector('img')!.getAttribute('src')).toBe('http://media.localhost/poster/t1.webp');
  expect(slot.querySelector('.rtag')!.textContent).toBe('Start frame');
  await userEvent.click(screen.getByRole('button', { name: 'Remove Start frame' }));
  expect(useComposer.getState().draft.start).toBeNull();
});

test('the source slot takes one video', async () => {
  ipc.refAddPaths.mockResolvedValue([{ name: 'a.mp4', file: file(9, 'video'), error: null }]);
  dialog.open.mockResolvedValue('C:\\a.mp4');
  render(<SourceCard info={info} />);
  const slot = document.querySelector<HTMLElement>('.slot')!;
  expect(slot.getAttribute('data-drop')).toBe('source');
  expect(slot.textContent).toContain('The video you want to change');
  await userEvent.click(slot);
  expect(dialog.open).toHaveBeenCalledWith({ multiple: false, directory: false, filters: [{ name: 'Videos', extensions: ['mp4', 'mov', 'webm'] }] });
  await vi.waitFor(() => expect(useComposer.getState().draft.source?.id).toBe(9));
});
