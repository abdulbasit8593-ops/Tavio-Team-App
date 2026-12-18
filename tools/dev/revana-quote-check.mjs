// Asks Revana's FREE quote whether it would take what the app sends, for every video and picture model of its list
// and every way of making of each. Nothing is made and nothing is charged: a quote "creates nothing and holds
// nothing" (Revana's own words), and a wrong request is refused with the reason.
//
//   node tools/dev/revana-quote-check.mjs                    every model the app offers, as the app would send it
//   node tools/dev/revana-quote-check.mjs --all              also the ways earlier checks found refused
//   node tools/dev/revana-quote-check.mjs --only kling-3.0   one model (the start of an id is enough)
//   node tools/dev/revana-quote-check.mjs --fresh            read the list of models again first (GET /v1/models)
//   node tools/dev/revana-quote-check.mjs --prices           show the dollar figures in the table
//
// The requests are made by the app's own code (`takes-revana-bodies`, built from `crates/providers`), so what is
// checked is what is sent. The table says for each: accepted or refused with Revana's words, and how the quote
// compares with the list price. The full answers go to dev-data/revana/quote-results.json (git ignores dev-data).
//
// THE KEY. This tool reads the one line REVANA_API_KEY= of the env file and puts the key into the Authorization
// header of requests to https://api.revana.si and nowhere else. It is never printed, logged or written. Only two
// calls can be made with it, both free: GET /v1/models and POST /v1/generations/quote. `call` refuses anything else.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const API = 'https://api.revana.si';
const ALLOWED = [
  ['GET', '/v1/models'],
  ['POST', '/v1/generations/quote'],
];
// Public sample files a quote may name (it reads their size and length): a small picture, a 5 second video, a short
// sound. Nothing of the owner's is sent.
const SAMPLE = {
  image: 'https://www.gstatic.com/webp/gallery/1.jpg',
  video: 'https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4',
  audio: 'https://samplelib.com/mp3/sample-6s.mp3',
};

const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const value = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback);
const catalogueFile = resolve(value('--catalogue', join(ROOT, 'dev-data', 'revana', 'models.json')));
const envFile = value('--env', join(ROOT, 'dev-data', 'live', '.env'));
const outFile = resolve(value('--out', join(ROOT, 'dev-data', 'revana', 'quote-results.json')));
const only = value('--only', '');

function readKey() {
  const line = readFileSync(envFile, 'utf8').split(/\r?\n/).find((l) => /^\s*REVANA_API_KEY\s*=/.test(l));
  const key = line ? line.replace(/^\s*REVANA_API_KEY\s*=\s*/, '').trim().replace(/^["']|["']$/g, '') : '';
  if (!key) throw new Error('There is no REVANA_API_KEY line in the env file.');
  return key;
}
const key = readKey();

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** One of the two free calls. Anything else is refused here, before a request exists. */
async function call(method, path, body) {
  if (!ALLOWED.some(([m, p]) => m === method && p === path)) throw new Error(`This tool does not call ${method} ${path}.`);
  for (let attempt = 0; attempt < 6; attempt++) {
    let r;
    try {
      r = await fetch(`${API}${path}`, {
        method,
        headers: { authorization: `Bearer ${key}`, accept: 'application/json', ...(body ? { 'content-type': 'application/json' } : {}) },
        body: body ? JSON.stringify(body) : undefined,
        redirect: 'manual',
        signal: AbortSignal.timeout(90_000),
      });
    } catch (e) {
      if (attempt === 5) return { status: 0, json: { error: { code: 'no_answer', message: String(e && e.message) } } };
      await sleep(2000 * (attempt + 1));
      continue;
    }
    // busy, or a passing fault of the service itself (502, 504): the same question is asked again
    if (r.status === 429 || r.status === 503 || r.status === 502 || r.status === 504) {
      const wait = Number(r.headers.get('retry-after') ?? '2');
      await r.arrayBuffer();
      await sleep(Math.min(30, Number.isFinite(wait) ? wait : 2) * 1000 + 250);
      continue;
    }
    const text = await r.text();
    let json;
    try {
      json = JSON.parse(text);
    } catch {
      json = { error: { code: 'not_json', message: text.slice(0, 200) } };
    }
    return { status: r.status, json };
  }
  return { status: 429, json: { error: { code: 'rate_limited', message: 'still busy after six tries' } } };
}

if (flag('--fresh') || !existsSync(catalogueFile)) {
  const got = await call('GET', '/v1/models');
  if (got.status !== 200 || !Array.isArray(got.json.data)) throw new Error(`The list of models could not be read (status ${got.status}).`);
  mkdirSync(dirname(catalogueFile), { recursive: true });
  writeFileSync(catalogueFile, JSON.stringify(got.json));
  console.log(`Read the list again: ${got.json.data.length} models.`);
}

// one body given by hand (a file with the JSON), for finding out what Revana takes: still only the free quote
if (args.includes('--body')) {
  const body = JSON.parse(readFileSync(value('--body', ''), 'utf8'));
  for (const one of Array.isArray(body) ? body : [body]) {
    const got = await call('POST', '/v1/generations/quote', one);
    const e = got.json.error ?? {};
    const input = Object.fromEntries(Object.entries(one.input ?? {}).map(([k, v]) => [k, /url/.test(k) ? '...' : v]));
    console.log(`${one.model} ${JSON.stringify(input)} -> ${got.status === 200 ? `accepted${flag('--prices') ? ` (quote ${got.json.quoted_usd})` : ''}` : `REFUSED ${got.status} ${e.code}: ${e.message}`}`);
    await sleep(300);
  }
  process.exit(0);
}

// the app's own bodies
const exe = join(ROOT, 'target', 'debug', process.platform === 'win32' ? 'takes-revana-bodies.exe' : 'takes-revana-bodies');
const bodyArgs = ['--catalogue', catalogueFile, '--image', SAMPLE.image, '--video', SAMPLE.video, '--audio', SAMPLE.audio, ...(flag('--all') ? ['--all'] : [])];
const printed = existsSync(exe) && !flag('--build')
  ? execFileSync(exe, bodyArgs, { maxBuffer: 64 * 1024 * 1024 })
  : execFileSync('cargo', ['run', '-q', '-p', 'takes-devtools', '--bin', 'takes-revana-bodies', '--', ...bodyArgs], { cwd: ROOT, maxBuffer: 64 * 1024 * 1024 });
let rows = JSON.parse(printed.toString('utf8'));
if (only) rows = rows.filter((r) => r.model.startsWith(only));

const usd = (n) => (typeof n === 'number' ? `$${n.toFixed(4).replace(/0{1,2}$/, '')}` : '-');
const results = [];
let n = 0;
for (const row of rows) {
  if (!row.way) {
    results.push({ ...row, verdict: 'cannot be used', words: row.reason });
    continue;
  }
  const got = await call('POST', '/v1/generations/quote', row.body);
  n += 1;
  // the list price of this very request: per second times its seconds (5 when the model names no length), or per picture
  const list = typeof row.rate_usd === 'number' ? (row.unit === 'per_second' ? row.rate_usd * (row.seconds ?? 5) : row.rate_usd) : null;
  if (got.status === 200 && typeof got.json.quoted_usd === 'number') {
    const q = got.json.quoted_usd;
    // Revana rounds a quote up to a whole cent
    const same = list !== null && (Math.abs(q - list) < 0.00011 || Math.abs(q - Math.ceil(list * 100 - 1e-6) / 100) < 0.00011);
    const against = list === null ? 'no list price' : same ? 'same as the list' : q > list ? 'above the list' : 'below the list';
    results.push({ ...row, verdict: 'accepted', quoted_usd: q, reserved_usd: got.json.reserved_usd, list_usd: list, against });
  } else {
    const e = got.json.error ?? {};
    results.push({ ...row, verdict: 'refused', status: got.status, code: e.code ?? '', words: String(e.message ?? '').slice(0, 300), list_usd: list });
  }
  if (n % 20 === 0) console.error(`  ... ${n} of ${rows.filter((r) => r.way).length} asked`);
  await sleep(300);
}

mkdirSync(dirname(outFile), { recursive: true });
writeFileSync(outFile, JSON.stringify({ at: new Date().toISOString(), all: flag('--all'), results }, null, 1));

const showPrices = flag('--prices');
const pad = (s, w) => String(s).padEnd(w);
console.log(`${pad('model', 32)} ${pad('way', 12)} answer`);
for (const r of results) {
  let said;
  if (r.verdict === 'accepted') said = `accepted, ${r.against}${showPrices ? ` (quote ${usd(r.quoted_usd)}, list ${usd(r.list_usd)})` : ''}`;
  else if (r.verdict === 'refused') said = `REFUSED ${r.status} ${r.code}: ${r.words}`;
  else said = `cannot be used yet: ${r.words}`;
  console.log(`${pad(r.model, 32)} ${pad(r.way ?? '-', 12)} ${said}`);
}
const models = new Set(results.map((r) => r.model));
const accepted = results.filter((r) => r.verdict === 'accepted');
const refused = results.filter((r) => r.verdict === 'refused');
const unusable = results.filter((r) => r.verdict === 'cannot be used');
console.log('');
console.log(`${models.size} models, ${results.filter((r) => r.way).length} ways asked: ${accepted.length} accepted, ${refused.length} refused. ${unusable.length} models cannot be used yet.`);
console.log(`Quotes against the list price: ${accepted.filter((r) => r.against === 'same as the list').length} the same, ${accepted.filter((r) => r.against === 'above the list').length} above, ${accepted.filter((r) => r.against === 'below the list').length} below, ${accepted.filter((r) => r.against === 'no list price').length} with no list price.`);
console.log(`The full answers: ${outFile}`);
