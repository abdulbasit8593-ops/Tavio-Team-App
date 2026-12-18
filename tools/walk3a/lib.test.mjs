import test from 'node:test';
import assert from 'node:assert/strict';
import { STEPS, inviteToken, countBy, WORDS, findWords, typeInput, credTarget, cmdkeyTargets, SHOTS } from './lib.mjs';

test('the walk has its thirteen steps in order', () => assert.deepEqual(STEPS.map((s) => s.id), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]));
test('the invite token is the last path part', () => assert.equal(inviteToken('http://127.0.0.1:8787/invite/abc_-9'), 'abc_-9'));
test('countBy', () => assert.deepEqual(countBy([{ s: 2 }, { s: 2 }, { s: 3 }], 's'), { 2: 2, 3: 1 }));

test('every step has a name and the six screenshots are 01 to 06', () => {
  for (const s of STEPS) assert.ok(typeof s.name === 'string' && s.name.length > 0, `step ${s.id}`);
  assert.deepEqual(SHOTS, ['01-sign-in.png', '02-generating.png', '03-done.png', '04-refused.png', '05-offline.png', '06-second-editor.png']);
});

test('the invite token ignores a trailing slash and refuses a link with no path', () => {
  assert.equal(inviteToken('https://t.example/invite/xyz/'), 'xyz');
  assert.throws(() => inviteToken('http://127.0.0.1:8787/'));
});

test('findWords matches case-insensitively and says whether each match stands as a word', () => {
  assert.deepEqual(WORDS, ['$', 'revana', 'kie', 'standin', 'cost', 'price']);
  const hits = findWords('A Cookie for KIE, Cost: $5, priceless', WORDS);
  const by = (w) => hits.filter((h) => h.word === w);
  assert.equal(by('kie').length, 2);
  assert.deepEqual(by('kie').map((h) => h.boundary), [false, true]); // "cookie" is not the word, "KIE" is
  assert.equal(by('cost')[0].boundary, true);
  assert.equal(by('$')[0].boundary, true); // a dollar sign always counts
  assert.equal(by('price')[0].boundary, true); // inside "priceless" still counts: cost and price are strict
  assert.ok(by('kie')[0].context.includes('Cookie'));
  assert.deepEqual(findWords('a clean prompt about a meadow', WORDS), []);
  assert.deepEqual(findWords(null, WORDS), []);
});

test('cost and price count wherever they appear, in any case; the other words only as words', () => {
  const hits = findWords('providerCOST_usd, PRICELESS, unpriced, costume, Revanas, skied', WORDS);
  const strict = hits.filter((h) => h.word === 'cost' || h.word === 'price');
  assert.equal(strict.length, 4);
  assert.ok(strict.every((h) => h.boundary));
  assert.ok(hits.filter((h) => h.word === 'revana' || h.word === 'kie').every((h) => !h.boundary));
});

test('typeInput embeds the selector and text as JSON and stays valid JavaScript', () => {
  const src = typeInput('#authName', `O'Brien "x"`);
  assert.doesNotThrow(() => new Function(`return (${src})`));
  assert.ok(src.includes(JSON.stringify('#authName')) && src.includes(JSON.stringify(`O'Brien "x"`)));
});

test('the Credential Manager target is <server>|<user id>.<app name> and cmdkey output is parsed', () => {
  // the app's name has a space in it (productName "Tavio Generator"): the target keeps it whole
  assert.equal(credTarget('http://127.0.0.1:8787', 'u-1', 'Tavio Generator'), 'http://127.0.0.1:8787|u-1.Tavio Generator');
  const out = '\r\nCurrently stored credentials:\r\n\r\n    Target: LegacyGeneric:target=http://127.0.0.1:8787|u-1.Tavio Generator\r\n    Type: Generic \r\n    User: u-1\r\n\r\n    Target: WindowsLive:target=virtualapp/didlogical\r\n';
  assert.deepEqual(cmdkeyTargets(out), ['http://127.0.0.1:8787|u-1.Tavio Generator', 'virtualapp/didlogical']);
});
