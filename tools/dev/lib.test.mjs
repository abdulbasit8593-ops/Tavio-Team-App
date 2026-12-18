import { test } from 'node:test';
import assert from 'node:assert/strict';
import { devDatabaseUrl, serverEnv, parseArgs, databaseName, driveEnv, DEFAULT_DB, DRIVE_TEST_ROOT } from './lib.mjs';

test('the dev database URL swaps only the database name', () =>
  assert.equal(devDatabaseUrl('postgres://takes:pw@127.0.0.1:54329/postgres'), 'postgres://takes:pw@127.0.0.1:54329/takes_dev'));
test('the dev database URL takes the database name (C12)', () =>
  assert.equal(devDatabaseUrl('postgres://takes:pw@127.0.0.1:54329/postgres', 'takes_dev_t17'), 'postgres://takes:pw@127.0.0.1:54329/takes_dev_t17'));
test('the server environment keeps the space in its paths and binds the loopback only', () => {
  const e = serverEnv('D:\\My Work\\Takes', 'postgres://takes:pw@127.0.0.1:54329/takes_dev', 'a2V5');
  assert.equal(e.TAKES_MEDIA_DIR, 'D:\\My Work\\Takes\\dev-data\\server\\media');
  assert.deepEqual([e.TAKES_LISTEN, e.TAKES_PUBLIC_URL, e.TAKES_DEV], ['127.0.0.1:8787', 'http://127.0.0.1:8787', '1']);
  assert.deepEqual([e.TAKES_DATABASE_URL, e.TAKES_MASTER_KEY], ['postgres://takes:pw@127.0.0.1:54329/takes_dev', 'a2V5']);
});
test('a database name is a plain identifier, so it can be put in SQL', () => {
  assert.equal(databaseName(undefined), DEFAULT_DB);
  assert.equal(databaseName('takes_dev_t17'), 'takes_dev_t17');
  for (const bad of ['', 'a b', 'x"; DROP DATABASE y;--', 'Upper', 'postgres', '1abc', 'a'.repeat(64)]) assert.throws(() => databaseName(bad), /database/, bad);
});
test('arguments: a command, --job-ms, --database and --drive', () => {
  assert.deepEqual(parseArgs(['up']), { command: 'up', jobMs: undefined, database: DEFAULT_DB, drive: false });
  assert.deepEqual(parseArgs(['up', '--job-ms', '3000', '--database', 'takes_dev_t17']), { command: 'up', jobMs: 3000, database: 'takes_dev_t17', drive: false });
  // --drive takes no value and may stand anywhere among the others
  assert.deepEqual(parseArgs(['up', '--drive', '--database', 'takes_live']), { command: 'up', jobMs: undefined, database: 'takes_live', drive: true });
  assert.deepEqual(parseArgs(['up', '--database', 'takes_live', '--drive']), { command: 'up', jobMs: undefined, database: 'takes_live', drive: true });
  // drive-connect: the owner's one-time Google sign-in for a database
  assert.deepEqual(parseArgs(['drive-connect', '--database', 'takes_live']), { command: 'drive-connect', jobMs: undefined, database: 'takes_live', drive: false });
  assert.throws(() => parseArgs(['up', '--job-ms', 'soon']), /job-ms/);
  assert.throws(() => parseArgs(['up', '--database']), /usage/);
  assert.throws(() => parseArgs(['sideways']), /usage/);
  assert.throws(() => parseArgs(['up', '--bogus', '1']), /usage/);
});
test('--drive takes the Google client from the live key file and names a test folder', () => {
  const text = '# keys\r\nREVANA_API_KEY=rk-123\r\nTAKES_GOOGLE_CLIENT_ID="cid.apps.googleusercontent.com"\r\n\r\nTAKES_GOOGLE_CLIENT_SECRET=GOCSPX-sec\r\n';
  assert.deepEqual(driveEnv(text), {
    TAKES_GOOGLE_CLIENT_ID: 'cid.apps.googleusercontent.com',
    TAKES_GOOGLE_CLIENT_SECRET: 'GOCSPX-sec',
    TAKES_DRIVE_ROOT_NAME: DRIVE_TEST_ROOT,
  });
  // the provider key in the same file never reaches the server
  assert.equal(Object.values(driveEnv(text)).includes('rk-123'), false);
});
test('--drive without both Google values names what is missing and shows no value', () => {
  assert.throws(() => driveEnv('TAKES_GOOGLE_CLIENT_ID=cid-123\n'), (e) => /TAKES_GOOGLE_CLIENT_SECRET/.test(e.message) && !e.message.includes('cid-123'));
  assert.throws(() => driveEnv('TAKES_GOOGLE_CLIENT_SECRET=GOCSPX-zzz\n'), (e) => /TAKES_GOOGLE_CLIENT_ID/.test(e.message) && !e.message.includes('GOCSPX-zzz'));
  assert.throws(() => driveEnv(''), /TAKES_GOOGLE_CLIENT_ID/);
});
