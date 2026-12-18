import test from 'node:test';
import assert from 'node:assert/strict';
import { STEPS, SHOTS, SENTENCES, ledgerOf, ledgerSeq, sameUsd, sumUsd, statusRuns, taskNumber, routeLines, WORDS, findWords } from './lib.mjs';

test('ledger rows group into holds, releases and settles per generation', () => {
  // five rows of two generations in mixed order
  const rows = [
    { id: 4, generation_id: 'g2', kind: 'release', amount_usd: 0.45 },
    { id: 1, generation_id: 'g1', kind: 'hold', amount_usd: 0.45 },
    { id: 5, generation_id: 'g2', kind: 'hold', amount_usd: 0.7 },
    { id: 3, generation_id: 'g2', kind: 'hold', amount_usd: 0.45 },
    { id: 2, generation_id: 'g1', kind: 'release', amount_usd: 0.45 },
    { id: 6, generation_id: 'g1', kind: 'settle', amount_usd: 0.45 },
  ];
  assert.deepEqual(ledgerOf(rows), {
    g1: { holds: [0.45], releases: [0.45], settles: [0.45] },
    g2: { holds: [0.45, 0.7], releases: [0.45], settles: [] },
  });
});

test('ledgerOf reads amounts given as text (numeric columns) and keeps the order of the rows ids', () => {
  const rows = [
    { id: 9, generation_id: 'g', kind: 'settle', amount_usd: '0.450000' },
    { id: 7, generation_id: 'g', kind: 'hold', amount_usd: '0.700000' },
    { id: 8, generation_id: 'g', kind: 'release', amount_usd: '0.700000' },
  ];
  assert.deepEqual(ledgerOf(rows), { g: { holds: [0.7], releases: [0.7], settles: [0.45] } });
  assert.deepEqual(ledgerOf([]), {});
  assert.throws(() => ledgerOf([{ id: 1, generation_id: 'g', kind: 'refund', amount_usd: 1 }]), /refund/);
});

test('ledgerSeq writes one generation\'s rows in order with their provider and why', () => {
  const rows = [
    { id: 3, generation_id: 'g', kind: 'hold', amount_usd: 0.7, provider: 'kie', why: null },
    { id: 1, generation_id: 'g', kind: 'hold', amount_usd: 0.45, provider: 'revana', why: null },
    { id: 2, generation_id: 'g', kind: 'release', amount_usd: 0.45, provider: 'revana', why: 'rerouted' },
    { id: 4, generation_id: 'other', kind: 'hold', amount_usd: 1, provider: 'revana', why: null },
  ];
  assert.deepEqual(ledgerSeq(rows, 'g'), ['hold revana 0.45', 'release revana 0.45 (rerouted)', 'hold kie 0.70']);
});

test('money is compared to the micro-dollar and summed without float dust', () => {
  assert.ok(sameUsd(0.1 + 0.2, 0.3));
  assert.ok(sameUsd('0.450000', 0.45));
  assert.ok(!sameUsd(0.45, 0.46));
  assert.equal(sumUsd([0.45, 0.45, 0.45]), 1.35);
  assert.equal(sumUsd(['0.450000', '0.900000']), 1.35);
  assert.equal(sumUsd([]), 0);
});

test('a list of answers is written as runs ("1-29: 401, 30-31: 429")', () => {
  assert.equal(statusRuns([401, 401, 401, 429, 429]), '1-3: 401, 4-5: 429');
  assert.equal(statusRuns([429]), '1: 429');
  assert.equal(statusRuns([]), 'none');
});

test('the number of a stand-in task id, and the route list read line by line', () => {
  assert.equal(taskNumber('task_000123'), 123);
  assert.equal(taskNumber('gen_000007'), 7);
  assert.equal(taskNumber('upl_u000001'), null);
  assert.equal(taskNumber(null), null);
  assert.deepEqual(routeLines('1 standin revana on\r\n2 standin-kie kie on\n'), [
    { n: 1, label: 'standin', provider: 'revana', on: true },
    { n: 2, label: 'standin-kie', provider: 'kie', on: true },
  ]);
  assert.deepEqual(routeLines('seedance-2.5 has no route'), []);
});

test('the walk has its fifteen steps in order, each named, and six window pictures', () => {
  assert.deepEqual(STEPS.map((s) => s.id), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
  for (const s of STEPS) assert.ok(typeof s.name === 'string' && s.name.length > 0, `step ${s.id}`);
  assert.ok(STEPS.find((s) => s.id === 10).name.toLowerCase().includes('cancel'));
  assert.deepEqual(SHOTS, ['01-done.png', '02-over-limit.png', '03-last-frame.png', '04-server-trouble.png', '05-switched-off.png', '06-cancelled.png']);
});

test('the sentences an editor sees carry no figure and no cost, price or provider word', () => {
  assert.equal(SENTENCES.personDay, 'You have reached your limit for today. Ask your manager.');
  assert.equal(SENTENCES.teamDay, 'Your team has reached its limit for today. Ask your manager.');
  for (const s of Object.values(SENTENCES)) {
    assert.ok(!/\d/.test(s), s);
    assert.deepEqual(findWords(s, WORDS), [], s);
  }
});
