// Asks the real APIs one free question through the key guard on Cloudflare: "what is the balance?". It shows whether
// an API accepts requests that come from the guard. Nothing is made and nothing is charged.
//   node tools/dev/guard-api-check.mjs <guard address> <guard key file> [<env file with REVANA_API_KEY>]
// With a made-up key an API that accepts the guard answers "wrong key" in its own words. With the env file the real
// Revana key is used for the balance only. No key is ever printed.
import { createCipheriv, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';

const [, , base, keyFile, envFile] = process.argv;
const secret = Buffer.from(readFileSync(keyFile, 'utf8').trim(), 'base64');
const NIL = '00000000-0000-0000-0000-000000000000';
const FAKE = 'not-a-real-key-1234';

function seal(hosts, key) {
  const inside = { v: 1, exp: Math.floor(Date.now() / 1000) + 300, hosts, set: [['authorization', `Bearer ${key}`]], gen: NIL, who: NIL };
  const nonce = randomBytes(12);
  const c = createCipheriv('aes-256-gcm', secret, nonce);
  c.setAAD(Buffer.from('takes-guard-v1'));
  const body = Buffer.concat([c.update(JSON.stringify(inside), 'utf8'), c.final()]);
  return Buffer.concat([nonce, body, c.getAuthTag()]).toString('base64url');
}
const short = (text) => text.slice(0, 170).replace(/\s+/g, ' ');

/** One GET, through the guard or straight. `show`: how much of the answer may be printed. */
async function ask(name, target, key, { through, show }) {
  try {
    const r = through
      ? await fetch(`${base}/pass`, { headers: { 'x-takes-target': target, 'x-takes-key': seal([new URL(target).host], key), accept: 'application/json' }, redirect: 'manual' })
      : await fetch(target, { headers: { authorization: `Bearer ${key}`, accept: 'application/json' }, redirect: 'manual' });
    const text = await r.text();
    const mark = through ? ` mark ${r.headers.get('x-takes-guard') ?? '-'}` : '';
    console.log(`${name}: status ${r.status}${mark}, ${r.headers.get('content-type') ?? 'no type'} :: ${show(text)}`);
    return { status: r.status, text };
  } catch (e) {
    console.log(`${name}: no answer (${e && e.message})`);
    return null;
  }
}

console.log('--- a made-up key: the API should say "wrong key" the same way on both roads');
for (const [api, target] of [
  ['Kie', 'https://api.kie.ai/api/v1/chat/credit'],
  ['Kie upload host', 'https://kieai.redpandaai.co/'],
  ['Revana', 'https://api.revana.si/v1/balance'],
]) {
  await ask(`${api}, straight       `, target, FAKE, { through: false, show: short });
  await ask(`${api}, through guard  `, target, FAKE, { through: true, show: short });
}

if (envFile) {
  const line = readFileSync(envFile, 'utf8').split(/\r?\n/).find((l) => /^\s*REVANA_API_KEY\s*=/.test(l));
  const real = line ? line.replace(/^\s*REVANA_API_KEY\s*=\s*/, '').trim().replace(/^["']|["']$/g, '') : '';
  if (!real) {
    console.log('--- no REVANA_API_KEY in that file: the real key was not tried');
  } else {
    console.log('--- the real Revana key, the balance only (free)');
    // only the balance figure is printed, never the whole answer
    const figure = (text) => { try { const v = JSON.parse(text); return typeof v.available_usd === 'number' ? `available_usd ${v.available_usd}` : `no balance figure (fields: ${Object.keys(v).join(', ')})`; } catch { return 'not JSON'; } };
    await ask('Revana, straight       ', 'https://api.revana.si/v1/balance', real, { through: false, show: figure });
    await ask('Revana, through guard  ', 'https://api.revana.si/v1/balance', real, { through: true, show: figure });
  }
}
