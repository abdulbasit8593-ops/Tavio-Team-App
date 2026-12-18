// The key guard of Tavio Generator (guard/README.md, docs/v2/LAPTOP.md).
//
// A laptop never holds an API key. The team server hands it a sealed key, which only this guard can open, and the
// laptop sends each request that needs the key here:
//
//   <any method> /pass
//     X-Takes-Target: the full https address the request is for
//     X-Takes-Key:    the sealed key
//
// The guard opens the sealed key, checks that the address is one the key is for, puts the real key on the request and
// passes it on. The API's answer goes back as it is (status, body, a short list of headers), marked
// `X-Takes-Guard: pass`. The guard makes nothing and keeps nothing: bodies are streamed both ways.
// Only GET, HEAD and POST are passed on (what the adapters send with a key): never TRACE, which asks a server to
// send the request back, key and all, and never a method that changes or deletes something at the API.
//
// What the guard itself refuses is JSON `{"error": {"code", "message"}}`, marked `X-Takes-Guard: <code>`:
//   guard_bad_request 400   guard_sealed_bad 401   guard_expired 401   guard_host 403   guard_upstream 502
//
// Settings (env): GUARD_KEY (a secret: base64 of 32 random bytes, the same value the team server has),
// ALLOWED_HOSTS (optional: host names separated by commas; a target must then be one of them too) and ALLOW_LOCAL
// (`1` only in the local runner tools/dev/guard.mjs: lets plain http to 127.0.0.1 and localhost through).
//
// This file runs unchanged on Cloudflare Workers and under Node 20 or newer: web standards only, no packages.

/** The extra data every sealed key is bound to (AES-256-GCM). */
const AAD = new TextEncoder().encode('takes-guard-v1');
/** A sealed key is still taken this many seconds after it ran out (two clocks are never quite the same). */
const GRACE_S = 5;
/** The request headers that are passed on. Everything else stays here: Authorization, Cookie, Host, X-Takes-*,
 *  CF-*, X-Forwarded-* and whatever else a client sends. (The adapters in crates/providers send no `x-` header of
 *  their own to an address that needs the key.) */
const PASS_ON = ['content-type', 'content-length', 'accept', 'range', 'content-range', 'idempotency-key'];
/** The answer headers that are passed back, with the API's own request id when it sends one. Never Set-Cookie. */
const PASS_BACK = ['content-type', 'content-length', 'content-range', 'retry-after', 'location', 'etag'];
const REQUEST_ID = /(^|-)(request-?id|trace-?id)$/;
/** The methods that are passed on with a key: the ones the adapters in crates/providers use (GET and POST), and HEAD.
 *  Anything else is refused before the sealed key is opened. */
const METHODS = ['GET', 'HEAD', 'POST'];

function refuse(status, code, message) {
  return new Response(JSON.stringify({ error: { code, message } }), {
    status,
    headers: { 'content-type': 'application/json', 'cache-control': 'no-store', 'x-takes-guard': code },
  });
}

function bytesOf(base64) {
  const text = String(base64).trim().replace(/-/g, '+').replace(/_/g, '/').replace(/=+$/, '');
  const raw = atob(text + '='.repeat((4 - (text.length % 4)) % 4));
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i += 1) out[i] = raw.charCodeAt(i);
  return out;
}

let imported = { from: null, key: null };

/** The guard's secret as a key that can only open. `null` when it is missing or not 32 bytes. */
async function secretOf(env) {
  const text = env && typeof env.GUARD_KEY === 'string' ? env.GUARD_KEY : '';
  if (imported.from === text && imported.key) return imported.key;
  let raw;
  try { raw = bytesOf(text); } catch { return null; }
  if (raw.length !== 32) return null;
  const key = await crypto.subtle.importKey('raw', raw, { name: 'AES-GCM' }, false, ['decrypt']);
  imported = { from: text, key };
  return key;
}

/** What is inside a sealed key, or `null` when it cannot be opened or is not what the team server makes. */
async function open(sealed, key) {
  try {
    const all = bytesOf(sealed);
    if (all.length < 12 + 16 + 2) return null;
    const plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: all.subarray(0, 12), additionalData: AAD, tagLength: 128 }, key, all.subarray(12));
    const inside = JSON.parse(new TextDecoder().decode(plain));
    const good = inside && inside.v === 1 && Number.isFinite(inside.exp) && Array.isArray(inside.hosts) && Array.isArray(inside.set)
      && inside.hosts.every((h) => typeof h === 'string')
      && inside.set.every((pair) => Array.isArray(pair) && pair.length === 2 && typeof pair[0] === 'string' && typeof pair[1] === 'string');
    return good ? inside : null;
  } catch {
    return null;
  }
}

/** A word for the log: an id as the team server writes it, and nothing else. */
const word = (value) => (typeof value === 'string' ? value.replace(/[^A-Za-z0-9_.:-]/g, '').slice(0, 64) : '') || '-';

const listOf = (text) => String(text || '').toLowerCase().split(/[\s,]+/).filter(Boolean);

async function pass(request, env) {
  const said = { gen: '-', who: '-', host: '-' };
  const done = (answer) => {
    // the one log line of a call: never a header's value, never the sealed key, never the address behind the host
    console.log(`${new Date().toISOString()} gen=${said.gen} who=${said.who} host=${said.host} status=${answer.status}`);
    return answer;
  };

  if (!METHODS.includes(request.method)) return done(refuse(400, 'guard_bad_request', 'The key guard passes on GET, HEAD and POST only.'));
  const sealed = request.headers.get('x-takes-key');
  const wanted = request.headers.get('x-takes-target');
  if (!sealed || !wanted) return done(refuse(400, 'guard_bad_request', 'The request needs X-Takes-Target and X-Takes-Key.'));
  let target;
  try { target = new URL(wanted); } catch { return done(refuse(400, 'guard_bad_request', 'X-Takes-Target is not an address.')); }
  if (target.username || target.password) return done(refuse(400, 'guard_bad_request', 'The address must not hold a user name or a password.'));
  const local = env && env.ALLOW_LOCAL === '1' && target.protocol === 'http:' && (target.hostname === '127.0.0.1' || target.hostname === 'localhost');
  if (target.protocol !== 'https:' && !local) return done(refuse(400, 'guard_bad_request', 'The address must start with https://.'));
  const host = target.host.toLowerCase();
  said.host = word(host);

  const key = await secretOf(env);
  if (!key) return done(refuse(401, 'guard_sealed_bad', 'The key guard has no usable secret (GUARD_KEY).'));
  const inside = await open(sealed, key);
  if (!inside) return done(refuse(401, 'guard_sealed_bad', 'The sealed key cannot be opened.'));
  said.gen = word(inside.gen);
  said.who = word(inside.who);
  if (inside.exp + GRACE_S < Date.now() / 1000) return done(refuse(401, 'guard_expired', 'The sealed key has run out.'));
  const allowed = listOf(env && env.ALLOWED_HOSTS);
  if (!inside.hosts.some((h) => h.toLowerCase() === host) || (allowed.length > 0 && !allowed.includes(host))) {
    return done(refuse(403, 'guard_host', 'This sealed key is not for that address.'));
  }

  const headers = new Headers();
  for (const name of PASS_ON) {
    const value = request.headers.get(name);
    if (value !== null) headers.set(name, value);
  }
  // the answer is passed back byte for byte, so its length stays true
  headers.set('accept-encoding', 'identity');
  try {
    for (const [name, value] of inside.set) headers.set(name, value);
  } catch {
    return done(refuse(401, 'guard_sealed_bad', 'The sealed key cannot be used.'));
  }
  const body = request.method === 'GET' || request.method === 'HEAD' ? null : request.body;
  const init = { method: request.method, headers, redirect: 'manual' };
  if (body) {
    init.body = body;
    // Node wants this said for a streamed body; Cloudflare streams anyway
    init.duplex = 'half';
  }
  let answer;
  try {
    // a redirect is never followed: it goes back as it is, so the key is never sent on to another host
    answer = await fetch(target.toString(), init);
  } catch {
    return done(refuse(502, 'guard_upstream', 'The key guard could not reach the API.'));
  }

  const back = new Headers();
  const packed = (answer.headers.get('content-encoding') || 'identity').toLowerCase() !== 'identity';
  for (const [name, value] of answer.headers) {
    const n = name.toLowerCase();
    // a packed body is unpacked on the way through: its old length would be wrong
    if (n === 'content-length' && packed) continue;
    if (PASS_BACK.includes(n) || REQUEST_ID.test(n)) back.set(n, value);
  }
  back.set('x-takes-guard', 'pass');
  back.set('cache-control', 'no-store');
  const empty = request.method === 'HEAD' || [101, 204, 205, 304].includes(answer.status);
  return done(new Response(empty ? null : answer.body, { status: answer.status, headers: back }));
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (request.method === 'GET' && path.endsWith('/health')) {
      return new Response(JSON.stringify({ ok: true }), { status: 200, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } });
    }
    if (path.endsWith('/pass')) return pass(request, env);
    return refuse(400, 'guard_bad_request', 'The key guard answers /pass and /health.');
  },
};
