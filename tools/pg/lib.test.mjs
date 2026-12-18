import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { PG, TEST_DB, paths, adminUrl, initdbArgs, startArgs, stopArgs, readAdminUrl } from './lib.mjs';

test('paths keep the space in the root and stay inside the project', () => {
  const p = paths('D:\\My Work\\Takes');
  assert.equal(p.bin, 'D:\\My Work\\Takes\\dev-tools\\pgsql\\bin');
  assert.equal(p.data, 'D:\\My Work\\Takes\\dev-data\\pg\\data');
  assert.equal(p.zip, 'D:\\My Work\\Takes\\dev-tools\\postgresql-17.9-1-windows-x64-binaries.zip');
});
test('initdb: one superuser, password file, scram, UTF8', () => {
  assert.deepEqual(initdbArgs(paths('C:\\r')), ['-D', 'C:\\r\\dev-data\\pg\\data', '-U', 'takes', '--pwfile', 'C:\\r\\dev-data\\pg\\password.txt',
    '--auth=scram-sha-256', '-E', 'UTF8', '--locale=C']);
});
test('start listens on 127.0.0.1:54329 only and logs to a file', () => {
  const a = startArgs(paths('C:\\r'));
  assert.deepEqual(a.slice(0, 5), ['start', '-D', 'C:\\r\\dev-data\\pg\\data', '-l', 'C:\\r\\dev-data\\pg\\pg.log']);
  assert.ok(a.includes('-w') && a.at(-1) === '-p 54329 -c listen_addresses=127.0.0.1');
});
test('stop is a fast pg_ctl stop, never a kill', () => assert.deepEqual(stopArgs(paths('C:\\r')), ['stop', '-D', 'C:\\r\\dev-data\\pg\\data', '-m', 'fast', '-w']));
test('the admin URL', () => assert.equal(adminUrl('s3cret'), 'postgres://takes:s3cret@127.0.0.1:54329/postgres'));
test('fixed values', () => {
  assert.equal(PG.version, '17.9-1');
  assert.equal(PG.bytes, 334313473);
  assert.equal(PG.port, 54329);
  assert.equal(PG.user, 'takes');
});
test('clean drops only takes_t_ and 16 lower-case hex digits', () => {
  assert.ok(TEST_DB.test('takes_t_0123456789abcdef'));
  for (const name of ['takes_dev', 'takesXt_0123456789abcdef', 'takes_tX0123456789abcdef', 'takes_t_0123456789ABCDEF',
    'takes_t_0123456789abcde', 'takes_t_0123456789abcdef0', 'takes_t_my_real_data_00', 'xtakes_t_0123456789abcdef']) {
    assert.ok(!TEST_DB.test(name), name);
  }
});
test('readAdminUrl reads url.txt under a root with a space, null before init', () => {
  const root = mkdtempSync(path.join(tmpdir(), 'pg root '));
  try {
    assert.equal(readAdminUrl(root), null);
    mkdirSync(path.join(root, 'dev-data', 'pg'), { recursive: true });
    writeFileSync(path.join(root, 'dev-data', 'pg', 'url.txt'), `${adminUrl('generated')}
`);
    assert.equal(readAdminUrl(root), 'postgres://takes:generated@127.0.0.1:54329/postgres');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
