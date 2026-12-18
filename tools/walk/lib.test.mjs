import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { evalExpr, waitFor, clickExpr, pageLoaded, STEPS, walkPaths } from './lib.mjs';

/** The app's name as tauri.conf.json gives it (the window, the installer and the Downloads folder follow it). */
const productName = () => JSON.parse(readFileSync(new URL('../../app/src-tauri/tauri.conf.json', import.meta.url), 'utf8')).productName;

test('evalExpr has the protocol shape', () => {
  assert.deepEqual(evalExpr('1+1'), {
    method: 'Runtime.evaluate',
    params: { expression: '1+1', awaitPromise: true, returnByValue: true },
  });
});

test('waitFor and clickExpr embed the selector as JSON and stay valid JavaScript', () => {
  const sel = `.tile[data-x="a'b"]`;
  for (const src of [waitFor(sel), clickExpr(sel), waitFor('.tile'), clickExpr('#genBtn')]) {
    assert.equal(typeof src, 'string');
    assert.doesNotThrow(() => new Function(`return (async () => (${src}))`));
  }
  assert.ok(waitFor('.tile').includes(JSON.stringify('.tile')));
  assert.ok(clickExpr('#genBtn').includes(JSON.stringify('#genBtn')));
  assert.ok(waitFor(sel).includes(JSON.stringify(sel)));
  assert.ok(clickExpr(sel).includes(JSON.stringify(sel)));
});

test('pageLoaded waits out the first about:blank and an evaluation cut off by the load', async () => {
  const answers = [new Error('Runtime.evaluate: Execution context was destroyed.'), false, true];
  const asked = [];
  const ev = async (expr) => { asked.push(expr); const a = answers.shift(); if (a instanceof Error) throw a; return a; };
  assert.equal(await pageLoaded(ev, 5000, 1), true);
  assert.equal(answers.length, 0);
  assert.ok(asked.every((e) => e.includes('about:blank')));
  assert.doesNotThrow(() => new Function(`return (${asked[0]})`));
  assert.equal(await pageLoaded(async () => false, 30, 1), false);
});

test('STEPS has nine unique entries and seven shots 01 to 07', () => {
  assert.equal(STEPS.length, 9);
  assert.equal(new Set(STEPS.map((s) => s.name)).size, 9);
  const shots = STEPS.map((s) => s.shot).filter(Boolean);
  assert.equal(shots.length, 7);
  shots.forEach((f, i) => assert.ok(f.startsWith(String(i + 1).padStart(2, '0')) && f.endsWith('.png'), f));
  for (const s of STEPS) {
    assert.ok(Array.isArray(s.run));
    assert.equal(typeof s.expect, 'string');
  }
});

test('Q37: the walk keeps its data and screenshots under dev-data/walk and never writes docs/phase2-screens', () => {
  const p = walkPaths(String.raw`D:\My Work\Takes`);
  assert.equal(p.walkDir, String.raw`D:\My Work\Takes\dev-data\walk`);
  assert.equal(p.shots, String.raw`D:\My Work\Takes\dev-data\walk\screens`);
  assert.ok(!p.shots.toLowerCase().includes('phase2-screens'));
  for (const k of ['db', 'store', 'downloads', 'profile']) assert.ok(p[k].startsWith(p.walkDir + '\\'), k);
  assert.equal(p.fresh, true); // the folder is made again on every run, so earlier runs cannot grow the data
});

test('the download step looks in the Downloads folder the app names after itself (Tavio Generator)', () => {
  const step = STEPS.find((s) => s.files);
  assert.equal(productName(), 'Tavio Generator');
  assert.equal(step.files.dir, `dev-data/walk/downloads/${productName()}`);
});
