import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { STANDIN } from './lib.mjs';
import { compareVersions, newestRelease, sandboxEnv } from './sandbox.mjs';

test('versions compare by their numbers, not as text', () => {
  const sorted = ['0.10.0', '0.2.0', '0.1.9', '1.0.0', '0.2.10'].sort(compareVersions);
  assert.deepEqual(sorted, ['0.1.9', '0.2.0', '0.2.10', '0.10.0', '1.0.0']);
  assert.equal(compareVersions('0.1.0', '0.1.0'), 0);
});

test('the newest release folder is the highest version that holds a latest.json', () => {
  const dir = path.join('D:', 'repo', 'dist-release');
  const folders = ['0.1.0', '0.10.0', '0.9.0', 'notes'];
  const has = (p) => !p.includes(`${path.sep}0.10.0${path.sep}`) && !p.includes(`${path.sep}notes${path.sep}`);
  assert.equal(newestRelease(dir, () => folders, has), path.join(dir, '0.9.0'));
  assert.equal(newestRelease(dir, () => [], has), null);
});

test('the sandbox points both providers at the stand-in, never at a real address', () => {
  const e = sandboxEnv('C:\\r\\0.1.0', 'Asia/Karachi');
  assert.equal(e.TAKES_REVANA_URL, STANDIN.api);
  assert.equal(e.TAKES_KIE_URL, STANDIN.api);
  assert.equal(e.TAKES_KIE_UPLOAD_URL, STANDIN.api);
  assert.ok(STANDIN.api.startsWith('http://127.0.0.1:'), STANDIN.api);
  assert.equal(e.TAKES_RELEASES_DIR, 'C:\\r\\0.1.0');
  assert.equal(e.TAKES_BUDGET_TZ, 'Asia/Karachi');
  const bare = sandboxEnv(null, undefined);
  assert.equal('TAKES_RELEASES_DIR' in bare, false);
  assert.equal('TAKES_BUDGET_TZ' in bare, false);
});
