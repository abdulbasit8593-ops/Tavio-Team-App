import test from 'node:test';
import assert from 'node:assert/strict';
import {
  STEPS, SHOTS, WORDS4, isSchemaSyntax, wordCheck, notesPhrase, hostWord, usdText, downloadName, maskToken, inviteMessageProblems, releaseFiles,
  attachmentName, PEOPLE_COLUMNS, KEY_COLUMNS, findWords, routeEntries,
} from './lib.mjs';

test('the walk has its ten steps a to j in order, each named, and five window pictures', () => {
  assert.deepEqual(STEPS.map((s) => s.id), ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j']);
  for (const s of STEPS) assert.ok(typeof s.name === 'string' && s.name.length > 0, `step ${s.id}`);
  assert.deepEqual(SHOTS, ['01-invite.png', '02-join.png', '03-keys.png', '04-people.png', '05-tile-menu.png']);
});

test('step i looks for the money, key and provider words as well as phase 3a\'s', () => {
  for (const w of ['$', 'revana', 'kie', 'standin', 'stand-in', 'cost', 'price', 'key', 'provider']) assert.ok(WORDS4.includes(w), w);
  // a key's last four as the Keys tab shows them, a provider's name, a dollar figure: each fails
  assert.equal(wordCheck('••••-key').bad.length, 1);
  assert.equal(wordCheck('Made on Revana walk').bad.length, 1);
  assert.equal(wordCheck('Today $0.45').bad.length, 1);
  assert.equal(wordCheck('the stand-in made it').bad.length, 1); // the dash form; "standin" is not in it
  assert.deepEqual(wordCheck('Download Reuse Saved to D:\\x\\Tavio Generator\\Walk 4').bad, []);
});

test('a key inside a longer word is a note, never a hit', () => {
  const r = wordCheck('client_key keyframes monkey');
  assert.deepEqual(r.bad, []);
  assert.deepEqual(r.notes.map((n) => [n.why, n.host]), [['inside', 'client_key'], ['inside', 'keyframes'], ['inside', 'monkey']]);
  const text = 'ON generations(client_key) WHERE';
  assert.equal(hostWord(text, text.indexOf('key'), 3), 'client_key');
});

test('the notes are summed up by why they do not count', () => {
  const schema = 'CREATE TABLE sync_state(k TEXT PRIMARY KEY, v TEXT NOT NULL, client_key TEXT)';
  const { bad, notes } = wordCheck(schema, 'sqlite_master.sql');
  assert.deepEqual(bad, []);
  assert.deepEqual(notes.map((n) => n.why), ['sql', 'inside']);
  assert.equal(notesPhrase(notes), '2 match(es) decided not to count: 1 "key" of PRIMARY KEY in table definitions, 1 inside a longer word (client_key)');
  assert.equal(notesPhrase([]), 'no match inside a longer word either');
});

test('PRIMARY KEY and FOREIGN KEY in a table\'s definition are SQL, not a key; anywhere else they fail', () => {
  const sql = 'CREATE TABLE sync_state(k TEXT PRIMARY KEY, v TEXT NOT NULL)';
  assert.deepEqual(wordCheck(sql, 'sqlite_master.sql').bad, []);
  assert.equal(wordCheck(sql, 'generations.prompt').bad.length, 1);
  const [hit] = findWords('FOREIGN KEY (a) REFERENCES b', ['key']);
  assert.ok(isSchemaSyntax(hit, 'sqlite_master.sql'));
  assert.ok(!isSchemaSyntax(hit, 'projects.name'));
  const [plain] = findWords('CREATE TABLE key (x)', ['key']);
  assert.ok(!isSchemaSyntax(plain, 'sqlite_master.sql'), 'a table named key is not the PRIMARY KEY phrase');
  // other words are never excused as SQL
  assert.equal(wordCheck('CREATE TABLE t(cost REAL PRIMARY KEY)', 'sqlite_master.sql').bad.length, 1);
});

test('dollars are written as the Manage page writes them', () => {
  assert.equal(usdText(0.45), '$0.45');
  assert.equal(usdText(1040.05), '$1,040.05');
  assert.equal(usdText(0), '$0.00');
  assert.equal(usdText('0.450000'), '$0.45');
  assert.equal(usdText(-2), '-$2.00');
  assert.equal(usdText(null), '—');
});

test('a download is named by the creation time in the given offset and the short id', () => {
  // 2026-11-14 10:05:30 UTC
  const t = Date.UTC(2026, 10, 14, 10, 5, 30) / 1000;
  assert.equal(downloadName(t, 0, 'g1a'), '2026-11-14_1005_g1a.mp4');
  assert.equal(downloadName(t, 300, 'g1a'), '2026-11-14_1505_g1a.mp4'); // UTC+5
  assert.equal(downloadName(t, -660, 'g2'), '2026-11-13_2305_g2.mp4'); // UTC-11: the day before
});

test('an invite token is never left in a picture\'s text', () => {
  const token = 'Abc_123-xyz';
  const text = `Then open Tavio Generator and paste this link: http://127.0.0.1:8787/invite/${token}\nagain ${token}`;
  const masked = maskToken(text, token);
  assert.ok(!masked.includes(token));
  assert.ok(masked.includes('/invite/••••••••'));
  assert.equal(maskToken('no token here', ''), 'no token here');
});

test('the Slack message is checked line by line', () => {
  const urls = { name: 'Sara Khan (walk)', inviteUrl: 'http://127.0.0.1:8787/invite/tok', downloadUrl: 'http://127.0.0.1:8787/download' };
  const good = 'Hello Sara Khan (walk), you are invited to Tavio Generator.\nDownload and install it: http://127.0.0.1:8787/download\nThen open Tavio Generator and paste this link: http://127.0.0.1:8787/invite/tok\nThe link works for 7 days.';
  assert.deepEqual(inviteMessageProblems(good, urls), []);
  assert.equal(inviteMessageProblems(good.replace('Sara Khan (walk)', 'Sara'), urls).length, 1);
  assert.equal(inviteMessageProblems(good.replace('/invite/tok', '/invite/other'), urls).length, 1);
  assert.equal(inviteMessageProblems(good.replace('Download and install it: http://127.0.0.1:8787/download\n', ''), urls).length, 1);
  assert.equal(inviteMessageProblems(good.replaceAll('Tavio Generator', 'Takes'), urls).length, 3);
  assert.equal(inviteMessageProblems(good.replace('The link works for 7 days.', ''), urls).length, 1);
});

test('the test releases folder names the dummy installer after the app', () => {
  const { installer, latest } = releaseFiles('0.1.0', '2026-11-14T00:00:00Z');
  assert.equal(installer, 'Tavio_Generator_0.1.0_x64-setup.exe');
  assert.equal(latest.version, '0.1.0');
  assert.equal(latest.platforms['windows-x86_64'].url, installer);
  assert.equal(typeof latest.platforms['windows-x86_64'].signature, 'string');
});

test('the file name of an attachment header', () => {
  assert.equal(attachmentName('attachment; filename="Tavio_Generator_0.1.0_x64-setup.exe"'), 'Tavio_Generator_0.1.0_x64-setup.exe');
  assert.equal(attachmentName('inline'), null);
  assert.equal(attachmentName(null), null);
});

test('the route list is read line by line, a label with spaces included', () => {
  assert.deepEqual(routeEntries('1 standin revana on\r\n2 standin-kie kie on\n3 Revana walk revana off\n'), [
    { n: 1, label: 'standin', provider: 'revana', on: true },
    { n: 2, label: 'standin-kie', provider: 'kie', on: true },
    { n: 3, label: 'Revana walk', provider: 'revana', on: false },
  ]);
  assert.deepEqual(routeEntries('seedance-2.5 has no route'), []);
});

test('the table columns the walk reads match the Manage page\'s order', () => {
  assert.deepEqual(Object.values(PEOPLE_COLUMNS), [1, 2, 3, 4, 5, 6, 7]);
  assert.deepEqual(Object.values(KEY_COLUMNS), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
});
