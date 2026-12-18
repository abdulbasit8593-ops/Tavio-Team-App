import test from 'node:test';
import assert from 'node:assert/strict';
import { SAMPLES, previewSize, posterSize, proxyArgs, faststart } from './lib.mjs';

const boxes = (...types) => Buffer.concat(types.map(t => { const b = Buffer.alloc(8); b.writeUInt32BE(8, 0); b.write(t, 4, 'latin1'); return b; }));

test('fourteen samples in six shapes', () => {
  assert.equal(SAMPLES.length, 14);
  assert.equal(new Set(SAMPLES.map(s => `${s.w}x${s.h}`)).size, 6);
  assert.deepEqual(SAMPLES.map(s => s.seconds), [5, 6, 8, 10, 10, 12, 15, 5, 6, 8, 10, 10, 12, 15]);
});
test('preview and poster sizes', () => {
  assert.deepEqual(previewSize(720, 1280), [360, 640]);
  assert.deepEqual(previewSize(1680, 720), [840, 360]);
  assert.deepEqual(posterSize(720, 1280), [270, 480]);
  assert.deepEqual(posterSize(1680, 720), [480, 206]);
});
test('proxy arguments carry the fixed encoding choices', () => {
  const a = proxyArgs(SAMPLES[0]).join(' ');
  for (const part of ['testsrc2=size=720x1280:rate=30', '-t 5', '-c:v libx264', '-crf 23', '-pix_fmt yuv420p', '-g 30', '-movflags +faststart', 'sine=frequency=440'])
    assert.ok(a.includes(part), part);
  assert.ok(!proxyArgs(SAMPLES[1]).join(' ').includes('sine'));
});
test('faststart means moov comes before mdat', () => {
  assert.equal(faststart(boxes('ftyp', 'moov', 'mdat')), true);
  assert.equal(faststart(boxes('ftyp', 'mdat', 'moov')), false);
});
