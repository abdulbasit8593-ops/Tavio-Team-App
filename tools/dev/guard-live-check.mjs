// Checks the key guard on Cloudflare with sealed keys made here, the way the team server makes them. It reads the
// secret from its file and never prints it. No API key is in any of these calls: the "key" that is put on is a
// made-up word. The targets are example.com and a public echo page.
//   node tools/dev/guard-live-check.mjs <guard address> <key file> [<echo host>]
// Example: https://tavio-key-guard.<your-subdomain>.workers.dev and dev-data/live/guard.key.
import { createCipheriv, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';

const [, , base, keyFile, echoHost = 'httpbin.org'] = process.argv;
const key = Buffer.from(readFileSync(keyFile, 'utf8').trim(), 'base64');
const NIL = '00000000-0000-0000-0000-000000000000';
const FAKE = 'Bearer not-a-real-key-1234';

function seal(inside, withKey = key) {
  const nonce = randomBytes(12);
  const c = createCipheriv('aes-256-gcm', withKey, nonce);
  c.setAAD(Buffer.from('takes-guard-v1'));
  const body = Buffer.concat([c.update(JSON.stringify(inside), 'utf8'), c.final()]);
  return Buffer.concat([nonce, body, c.getAuthTag()]).toString('base64url');
}
const now = () => Math.floor(Date.now() / 1000);
const inside = (hosts, set = [], exp = now() + 600) => ({ v: 1, exp, hosts, set, gen: NIL, who: NIL });

let failed = 0;
async function call(name, path, opts, want) {
  const { target, sealed, method = 'GET', body, headers = {} } = opts;
  const h = { ...headers };
  if (target) h['x-takes-target'] = target;
  if (sealed) h['x-takes-key'] = sealed;
  try {
    const r = await fetch(base + path, { method, headers: h, body, redirect: 'manual' });
    const text = await r.text();
    const mark = r.headers.get('x-takes-guard');
    const verdict = want({ status: r.status, mark, text, headers: r.headers });
    const ok = verdict === true;
    if (!ok) failed += 1;
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}: status ${r.status}, mark ${mark ?? '-'}${ok ? '' : ` :: ${typeof verdict === 'string' ? verdict : text.slice(0, 160).replace(/\s+/g, ' ')}`}`);
    return { status: r.status, mark, text, headers: r.headers };
  } catch (e) {
    failed += 1;
    console.log(`FAIL  ${name}: ${e && e.message}`);
    return null;
  }
}
const is = (status, mark) => (r) => r.status === status && r.mark === mark;

await call('health answers', '/health', {}, (r) => r.status === 200 && r.text.trim() === '{"ok":true}');
await call('another path is refused', '/', {}, is(400, 'guard_bad_request'));
await call('no headers', '/pass', {}, is(400, 'guard_bad_request'));
await call('a rubbish sealed key', '/pass', { target: 'https://example.com/', sealed: 'not-a-sealed-key' }, is(401, 'guard_sealed_bad'));
await call('a sealed key made with another secret', '/pass', { target: 'https://example.com/', sealed: seal(inside(['example.com']), randomBytes(32)) }, is(401, 'guard_sealed_bad'));
const good = seal(inside(['example.com']));
await call('a changed sealed key (one letter)', '/pass', { target: 'https://example.com/', sealed: good.slice(0, 30) + (good[30] === 'A' ? 'B' : 'A') + good.slice(31) }, is(401, 'guard_sealed_bad'));
await call('a sealed key for no host (the server\'s own check)', '/pass', { target: 'https://check.invalid/', sealed: seal(inside([])) }, is(403, 'guard_host'));
await call('a sealed key that ran out', '/pass', { target: 'https://example.com/', sealed: seal(inside(['example.com'], [], now() - 60)) }, is(401, 'guard_expired'));
await call('an address that is not on the key\'s list', '/pass', { target: 'https://example.org/', sealed: good }, is(403, 'guard_host'));
await call('plain http is refused', '/pass', { target: 'http://example.com/', sealed: good }, is(400, 'guard_bad_request'));
await call('this computer\'s own address is refused (ALLOW_LOCAL is off)', '/pass', { target: 'http://127.0.0.1:9/', sealed: seal(inside(['127.0.0.1:9'])) }, is(400, 'guard_bad_request'));
await call('a name and password in the address are refused', '/pass', { target: 'https://user:pw@example.com/', sealed: good }, is(400, 'guard_bad_request'));
await call('a good sealed key passes the request on', '/pass', { target: 'https://example.com/', sealed: good }, (r) => r.status === 200 && r.mark === 'pass' && /Example Domain/.test(r.text));

// the made-up key is put on, and what the laptop sent of its own is left behind
const echo = seal(inside([echoHost], [['authorization', FAKE]]));
const seen = await call('the key is put on the request; the laptop\'s own headers are dropped', '/pass', {
  target: `https://${echoHost}/headers`,
  sealed: echo,
  headers: { authorization: 'Bearer from-the-laptop', cookie: 'a=b', 'x-from-laptop': '1', accept: 'application/json' },
}, (r) => {
  if (r.status !== 200 || r.mark !== 'pass') return false;
  let got;
  try { got = JSON.parse(r.text).headers; } catch { return 'the echo page did not answer with JSON'; }
  const low = Object.fromEntries(Object.entries(got).map(([k, v]) => [k.toLowerCase(), v]));
  if (low.authorization !== FAKE) return 'the key header did not arrive as sealed';
  if ('cookie' in low || 'x-from-laptop' in low) return 'a header of the laptop went through';
  if (Object.keys(low).some((k) => k.startsWith('x-takes-'))) return 'an X-Takes header went through';
  return true;
});
if (seen && seen.status === 200) {
  try {
    const got = JSON.parse(seen.text).headers;
    const names = Object.keys(got).map((k) => k.toLowerCase()).sort();
    console.log('      header names the API sees:', names.join(', '));
    const worker = Object.entries(got).find(([k]) => k.toLowerCase() === 'cf-worker');
    console.log('      cf-worker:', worker ? worker[1] : '(not sent)');
  } catch { /* said above */ }
}

await call('a request body goes through', '/pass', {
  target: `https://${echoHost}/post`,
  sealed: echo,
  method: 'POST',
  body: JSON.stringify({ hello: 'guard', n: 42 }),
  headers: { 'content-type': 'application/json' },
}, (r) => {
  if (r.status !== 200 || r.mark !== 'pass') return false;
  try { const j = JSON.parse(r.text).json; return j && j.hello === 'guard' && j.n === 42 ? true : 'the body did not arrive whole'; } catch { return 'the echo page did not answer with JSON'; }
});

await call('a redirect is handed back, not followed', '/pass', {
  target: `https://${echoHost}/redirect-to?url=https%3A%2F%2Fexample.com%2F`,
  sealed: echo,
}, (r) => (r.status === 302 && r.mark === 'pass' && r.headers.get('location') === 'https://example.com/' ? true : `location ${r.headers.get('location')}`));

console.log(failed === 0 ? '\nALL PASS' : `\n${failed} FAILED`);
process.exit(failed === 0 ? 0 : 1);
