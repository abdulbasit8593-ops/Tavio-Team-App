import { fireEvent, render, screen } from '@testing-library/react';
import { failLong } from '../lib/record';
import { Tile } from './Tile';

test('a tile without a poster keeps its thumbnail and has no img or video', () => {
  const { container } = render(<Tile id={1} i={0} x={0} y={0} w={100} h={178} thumb="data:image/png;base64,AA==" poster={null} status={2} progress={100} selected={false} onClick={() => {}} durationDs={0} resolution={0} reason={0} />);
  const el = container.querySelector('.tile') as HTMLElement;
  expect(el.style.backgroundImage).toContain('data:image/png');
  expect(container.querySelector('img')).toBeNull();
  expect(container.querySelector('video')).toBeNull();
});
test('tiles say their state as the mockup does', () => {
  const p = { i: 0, id: 1, x: 0, y: 0, w: 100, h: 178, thumb: '', poster: null, selected: false, onClick() {}, durationDs: 100, resolution: 1, reason: 0 };
  const { container, rerender } = render(<Tile {...p} status={1} progress={42} />);
  expect(screen.getByText('42%')).toBeTruthy(); expect(screen.getByText(/Generating/)).toBeTruthy();
  expect((container.querySelector('.ring') as HTMLElement).style.getPropertyValue('--p')).toBe('42');
  expect(container.querySelector('.tile.run')).not.toBeNull();
  rerender(<Tile {...p} status={0} progress={0} />); expect(screen.getByText('Queued')).toBeTruthy();
  expect((container.querySelector('.ring') as HTMLElement).style.getPropertyValue('--p')).toBe('0');
  rerender(<Tile {...p} status={3} progress={0} reason={1} />); expect(screen.getByText('Refused')).toBeTruthy();
  expect(container.querySelector('.tile.fail')).not.toBeNull();
  expect((container.querySelector('.tile') as HTMLElement).title).toBe(failLong(1));
  rerender(<Tile {...p} status={3} progress={0} reason={2} />); expect(screen.getByText('Timed out')).toBeTruthy();
  rerender(<Tile {...p} status={3} progress={0} reason={9} />); expect(screen.getByText('Failed')).toBeTruthy();
  rerender(<Tile {...p} status={2} progress={100} poster="http://m/poster/a.webp" />);
  expect(screen.getByText('0:10')).toBeTruthy(); expect(screen.getByText('720p')).toBeTruthy();
  expect(container.querySelector('.t-play')).not.toBeNull();
  expect(container.querySelector('video')).toBeNull();
});
test('a finished tile with no length shows no time, and a selected tile is marked', () => {
  const p = { i: 0, id: 1, x: 0, y: 0, w: 100, h: 178, thumb: '', poster: null, onClick() {}, durationDs: 0, resolution: 0, progress: 100, reason: 0 };
  const { container, rerender } = render(<Tile {...p} status={2} selected={false} />);
  expect(screen.getByText('480p')).toBeTruthy();
  expect(container.textContent).toBe('480p');
  expect(container.querySelector('.tile.sel')).toBeNull();
  rerender(<Tile {...p} status={2} selected />);
  expect(container.querySelector('.tile.sel')).not.toBeNull();
});
test('a tile re-renders when only its length, quality or reason changes', () => {
  const p = { i: 0, id: 1, x: 0, y: 0, w: 100, h: 178, thumb: '', poster: null, selected: false, onClick() {}, progress: 100 };
  const { container, rerender } = render(<Tile {...p} status={2} durationDs={100} resolution={0} reason={0} />);
  expect(container.textContent).toBe('0:10480p');
  rerender(<Tile {...p} status={2} durationDs={250} resolution={1} reason={0} />);
  expect(container.textContent).toBe('0:25720p');
  rerender(<Tile {...p} status={3} durationDs={250} resolution={1} reason={1} />);
  expect(container.textContent).toBe('Refused');
  rerender(<Tile {...p} status={3} durationDs={250} resolution={1} reason={2} />);
  expect(container.textContent).toBe('Timed out');
});
test('a tile carries its item index', () => {
  const { container } = render(<Tile id={1} i={42} x={0} y={0} w={100} h={178} thumb="" poster={null} status={2} progress={100} selected={false} onClick={() => {}} durationDs={0} resolution={0} reason={0} />);
  expect((container.querySelector('.tile') as HTMLElement).dataset.i).toBe('42');
});

test('a failed poster is hidden for that address only', () => {
  const p = { i: 0, id: 7, x: 0, y: 0, w: 100, h: 178, thumb: 'data:image/png;base64,AA==', status: 2, progress: 100, selected: false, onClick() {}, durationDs: 0, resolution: 0, reason: 0 };
  const { container, rerender } = render(<Tile {...p} poster="http://m/poster/a.webp" />);
  fireEvent.error(container.querySelector('img')!);
  expect(container.querySelector('img')).toBeNull();
  expect((container.querySelector('.tile') as HTMLElement).style.backgroundImage).toContain('data:image/png');
  rerender(<Tile {...p} poster="http://m/poster/b.webp" />);
  expect(container.querySelector('img')).not.toBeNull();
  expect((container.querySelector('.tile') as HTMLElement).dataset.id).toBe('7');
});
test('a failed poster is tried again when the flags change', () => {
  const p = { i: 0, id: 7, x: 0, y: 0, w: 100, h: 178, thumb: '', poster: 'http://m/poster/a.webp', progress: 100, selected: false, onClick() {}, durationDs: 0, resolution: 0, reason: 0 };
  const { container, rerender } = render(<Tile {...p} status={2} flags={0} />);
  fireEvent.error(container.querySelector('img')!);
  expect(container.querySelector('img')).toBeNull();
  rerender(<Tile {...p} status={2} flags={0} progress={99} />);
  expect(container.querySelector('img')).toBeNull();
  rerender(<Tile {...p} status={2} flags={4} />);
  expect(container.querySelector('img')).not.toBeNull();
});
