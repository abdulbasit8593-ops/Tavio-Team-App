// node tools/dev/flow-models-check.mjs
//
// Google Flow's models are written down twice: the helper has its own tables (flow/helper/tavio/models.py, read from
// flow/helper/app/engine/settings.py: what `GET /api/models` answers), and the team server has a copy as data
// (crates/providers/src/flow.rs), because a server can never ask a laptop's helper. This tool compares the two and
// says every difference in a plain line. It starts no helper and calls nothing: it runs the helper's own Python
// function (Python 3 is needed; the helper's packages are not) and the printer `takes-flow-models`.
//
// Exit code 0: the two agree. 1: they differ, or one of them could not be read.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

function fail(words) {
  console.error(words);
  process.exit(1);
}

/** The helper's own answer to "what can Google Flow make". */
function fromHelper() {
  // the helper's code refuses to load without a data folder: an empty one, removed again
  const data = mkdtempSync(path.join(os.tmpdir(), 'tavio-flow-check-'));
  try {
    const code = "import sys, json\nsys.path.insert(0, '.')\nfrom tavio.models import models_view\nprint(json.dumps(models_view()))";
    for (const python of ['python', 'python3', 'py']) {
      const r = spawnSync(python, ['-c', code], { cwd: path.join(root, 'flow', 'helper'), encoding: 'utf8', env: { ...process.env, TAVIO_FLOW_DATA: data }, windowsHide: true });
      if (r.status === 0) return JSON.parse(r.stdout);
      if (r.error === undefined) fail(`The helper's table could not be read:\n${(r.stderr ?? '').trim().split('\n').slice(-3).join('\n')}`);
    }
    return fail('Python 3 was not found on this computer (python, python3 or py).');
  } finally {
    rmSync(data, { recursive: true, force: true });
  }
}

/** What the Rust code believes. */
function fromRust() {
  const r = spawnSync('cargo', ['run', '-q', '-p', 'takes-devtools', '--bin', 'takes-flow-models'], { cwd: root, encoding: 'utf8', windowsHide: true });
  if (r.status !== 0) fail(`takes-flow-models did not run:\n${(r.stderr ?? '').trim().split('\n').slice(-5).join('\n')}`);
  return JSON.parse(r.stdout);
}

/** A value with the keys of every object in order, so two objects that say the same compare as the same. */
const sorted = (v) => (Array.isArray(v) ? v.map(sorted) : v !== null && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])])) : v);
const same = (a, b) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
const helper = fromHelper();
const rust = fromRust();
const lines = [];

for (const h of helper.models) {
  const r = rust.models.find((m) => m.id === h.id);
  if (!r) {
    lines.push(`The helper has ${h.name} (${h.id}); crates/providers/src/flow.rs does not.`);
    continue;
  }
  for (const field of ['name', 'kind', 'costs_credits', 'needs_allow_credits', 'aspect_ratios', 'sizes', 'resolutions']) {
    if (!same(h[field], r[field])) lines.push(`${h.name}: ${field} is ${JSON.stringify(h[field])} in the helper and ${JSON.stringify(r[field])} in flow.rs.`);
  }
  for (const way of new Set([...Object.keys(h.ways ?? {}), ...Object.keys(r.ways ?? {})])) {
    const [hw, rw] = [h.ways?.[way], r.ways?.[way]];
    if (!hw || !rw) lines.push(`${h.name}: the way "${way}" is only in ${hw ? 'the helper' : 'flow.rs'}.`);
    else if (!same(hw, rw)) lines.push(`${h.name}, ${way}: ${JSON.stringify(hw)} in the helper and ${JSON.stringify(rw)} in flow.rs.`);
  }
}
for (const r of rust.models) {
  if (!helper.models.some((m) => m.id === r.id)) lines.push(`flow.rs has ${r.name} (${r.id}); the helper does not.`);
}
// every pair must name a model the helper has
for (const t of rust.twins) {
  if (!helper.models.some((m) => m.id === t.flow)) lines.push(`flow.rs pairs ${t.model} with ${t.flow}, which the helper does not have.`);
}
// Veo: always the Lower Priority tier, on both sides (the owner, 2026-11-25)
const LOWER = 'Veo 3.1 - Lite [Lower Priority]';
for (const m of helper.models) if (/veo/i.test(m.name) && m.name !== LOWER) lines.push(`The helper offers ${m.name}; the only Veo it may offer is ${LOWER}.`);
for (const t of rust.twins) {
  const made = rust.models.find((m) => m.id === t.flow);
  if (/veo/i.test(t.model) && made?.name !== LOWER) lines.push(`flow.rs pairs ${t.model} with ${made?.name ?? t.flow}; a Veo model is only ever made as ${LOWER}.`);
}

if (lines.length > 0) {
  console.log(`Google Flow's table differs in ${lines.length} ${lines.length === 1 ? 'place' : 'places'}:`);
  for (const line of lines) console.log(`  ${line}`);
  console.log('Bring crates/providers/src/flow.rs in line with flow/helper/tavio/models.py (or the other way round), then run this again.');
  process.exit(1);
}
console.log(`Google Flow's table is the same in both places: ${helper.models.length} models, ${rust.twins.length} pairs with the team's models.`);
