import { evaluate, percentile, pickTransport } from './budgets';
import type { Measured } from './budgets';
import type { Transport } from '../lib/mediaUrl';

const ok: Measured = { machine: {}, items: 50000, indexMs: 90, layoutMs: 20, fling: Array(600).fill(16.7), jumpsThumbMissing: 0, jumpPosters: Array(40).fill(120),
  transports: { scheme: { open: Array(36).fill(90), seek: Array(120).fill(60), hover: Array(60).fill(140) },
                loopback: { open: Array(36).fill(300), seek: Array(120).fill(60), hover: Array(60).fill(140) } },
  maxVideos: 4, videoInTile: false, patch: Array(360).fill(16.7), patchTiles: 50, patchRemounted: false, patchScrollMoved: false,
  arrive: Array(20).fill(45), arriveAnchorMoved: false, arriveSelectionChanged: false };
const verdict = (m: Measured, id: string, t: Transport = 'scheme') => evaluate(m, t).find(v => v.id === id)!.pass;

test('nearest-rank percentile', () => {
  expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 95)).toBe(10);
  expect(percentile([3, 1, 2], 50)).toBe(2);
  expect(percentile([5], 95)).toBe(5);
});
test('a clean run passes all eight on the scheme and picks it', () => {
  expect(evaluate(ok, 'scheme').map(v => v.id)).toEqual(['B1', 'B2', 'B3', 'B4', 'B5', 'B6', 'B7', 'B8']);
  expect(evaluate(ok, 'scheme').every(v => v.pass)).toBe(true);
  expect(verdict(ok, 'B4', 'loopback')).toBe(false);
  expect(pickTransport(ok)).toBe('scheme');
});
test('scheme wins whenever it passes all six, even when loopback opens faster', () => {
  const fasterLoopback: Measured = { ...ok, transports: { ...ok.transports, loopback: { ...ok.transports.scheme, open: Array(36).fill(30) } } };
  expect(evaluate(fasterLoopback, 'loopback').every(v => v.pass)).toBe(true);
  expect(pickTransport(fasterLoopback)).toBe('scheme');
});
test('when scheme fails a budget, more passing verdicts wins', () => {
  const slowScheme: Measured = { ...ok, transports: { scheme: { ...ok.transports.scheme, seek: Array(120).fill(200) },
    loopback: { ...ok.transports.scheme, open: Array(36).fill(150) } } };
  expect(pickTransport(slowScheme)).toBe('loopback');
  const bothFail: Measured = { ...ok, transports: { scheme: { ...ok.transports.scheme, seek: Array(120).fill(200) },
    loopback: { open: Array(36).fill(300), seek: Array(120).fill(200), hover: Array(60).fill(300) } } };
  expect(pickTransport(bothFail)).toBe('scheme');
});
test('when scheme fails a budget and both pass as many, the lower open p95 wins', () => {
  const tie: Measured = { ...ok, transports: { scheme: { ...ok.transports.scheme, seek: Array(120).fill(200) },
    loopback: { ...ok.transports.scheme, open: Array(36).fill(50), hover: Array(60).fill(300) } } };
  expect(pickTransport(tie)).toBe('loopback');
  const tieSchemeOpensFaster: Measured = { ...tie, transports: { ...tie.transports, loopback: { ...tie.transports.loopback, open: Array(36).fill(150) } } };
  expect(pickTransport(tieSchemeOpensFaster)).toBe('scheme');
});
test('each budget can fail on its own', () => {
  expect(verdict({ ...ok, fling: [...Array(590).fill(16.7), ...Array(10).fill(60)] }, 'B1')).toBe(false);   // 1.7 % of frames over 50 ms
  expect(verdict({ ...ok, fling: Array(600).fill(21) }, 'B1')).toBe(false);
  expect(verdict({ ...ok, jumpsThumbMissing: 1 }, 'B2')).toBe(false);
  expect(verdict({ ...ok, jumpPosters: Array(40).fill(301) }, 'B2')).toBe(false);
  expect(verdict({ ...ok, indexMs: 151 }, 'B3')).toBe(false);
  expect(verdict({ ...ok, layoutMs: 51 }, 'B3')).toBe(false);
  expect(verdict({ ...ok, maxVideos: 5 }, 'B6')).toBe(false);
  expect(verdict({ ...ok, videoInTile: true }, 'B6')).toBe(false);
});
test('B7 passes clean and fails on each of its parts', () => {
  expect(evaluate(ok, 'scheme').map((v) => v.id)).toEqual(['B1', 'B2', 'B3', 'B4', 'B5', 'B6', 'B7', 'B8']);
  expect(verdict(ok, 'B7')).toBe(true);
  expect(verdict({ ...ok, patch: Array(360).fill(21) }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patch: [...Array(350).fill(16.7), ...Array(10).fill(60)] }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchTiles: 49 }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchRemounted: true }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patchScrollMoved: true }, 'B7')).toBe(false);
  expect(verdict({ ...ok, patch: [] }, 'B7')).toBe(false);
  expect(pickTransport(ok)).toBe('scheme');
});
test('scheme failing only B7 is not a full pass: more passing verdicts still decides', () => {
  const b7Fails: Measured = { ...ok, patchTiles: 0 };
  expect(evaluate(b7Fails, 'scheme').filter((v) => v.pass).length).toBe(7);
  expect(pickTransport({ ...b7Fails, transports: { ...ok.transports, loopback: { ...ok.transports.scheme, open: Array(36).fill(30) } } })).toBe('loopback');
});
test('B8 passes at 100 ms with a still anchor and fails on either', () => {
  expect(verdict({ ...ok, arrive: [40, 60, 100], arriveAnchorMoved: false }, 'B8')).toBe(true);
  expect(verdict({ ...ok, arrive: [40, 60, 101], arriveAnchorMoved: false }, 'B8')).toBe(false);
  expect(verdict({ ...ok, arrive: [40], arriveAnchorMoved: true }, 'B8')).toBe(false);
  expect(verdict({ ...ok, arrive: [], arriveAnchorMoved: false }, 'B8')).toBe(false);
  expect(verdict({ ...ok, arriveSelectionChanged: true }, 'B8')).toBe(false);
  expect(evaluate(ok, 'scheme')).toHaveLength(8);
  expect(evaluate({ ...ok, arrive: [40, 60, 100] }, 'scheme').find((v) => v.id === 'B8')!.detail)
    .toBe('arrival p95 100 ms (max 100), 3 arrivals, anchor moved: no');
  expect(evaluate({ ...ok, arriveAnchorMoved: true }, 'loopback').find((v) => v.id === 'B8')!.detail).toContain('anchor moved: yes');
});
test('scheme failing only B8 is not a full pass', () => {
  const b8Fails: Measured = { ...ok, arriveAnchorMoved: true };
  expect(evaluate(b8Fails, 'scheme').filter((v) => v.pass).length).toBe(7);
  expect(pickTransport({ ...b8Fails, transports: { ...ok.transports, loopback: { ...ok.transports.scheme, open: Array(36).fill(30) } } })).toBe('loopback');
});
