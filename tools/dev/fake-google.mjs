// A stand-in for Google's sign-in and for Google Drive, for checks on this computer only. It never talks to Google,
// and nothing real ever trusts it: the key that signs its ID tokens is made new at every start and lives in memory.
//
//   node tools/dev/fake-google.mjs [--port 8838] [--client-id <id>] [--client-secret <secret>] [--as <email>]
//                                  [--drive <folder>]
//
// The team server is pointed at it with these settings (TAKES_DEV=1 allows the http addresses):
//   TAKES_GOOGLE_SIGNIN_CLIENT_ID=fake-google-client      (the default --client-id)
//   TAKES_GOOGLE_SIGNIN_CLIENT_SECRET=fake-google-secret  (the default --client-secret)
//   TAKES_GOOGLE_SIGNIN_AUTH_URL=http://127.0.0.1:8838/authorize
//   TAKES_GOOGLE_SIGNIN_TOKEN_URL=http://127.0.0.1:8838/token
//   TAKES_GOOGLE_SIGNIN_KEYS_URL=http://127.0.0.1:8838/certs
//
// GET  /authorize  what the browser opens. It sends the browser straight back to redirect_uri with a code for the
//                  chosen email: the query's own `as`, else the one set with /as (or --as), else the login_hint; with
//                  none of them a small page asks for the email.
// POST /token      checks the client, the code (one use, five minutes), the redirect address and the PKCE verifier,
//                  and answers with an ID token signed with this start's key.
// GET  /certs      that key, the way Google publishes its own.
// GET  /as?email=..[&name=..][&fault=..]   who signs in from now on, and one thing to get wrong on purpose:
//                  unverified, expired, wrong_aud, wrong_iss, bad_signature, unknown_key (or none). /as without an
//                  email forgets the choice.
//
// Google Drive: the company's one account. The owner's app signs it in (the desktop way) and hands the refresh token
// to the team server, which does every Drive call itself; a laptop only ever sends a file's bytes to an upload
// address. The server is pointed here with TAKES_GOOGLE_API_URL=http://127.0.0.1:8838 beside the settings above. With
// --drive <folder> every file is kept there as `<folder>/<email>/Tavio Generator/<project>/<file name>`, so a check
// can look at it; without it files are kept in memory only.
// GET  /authorize  with the scope `.../auth/drive.file`: the same page, a code for the chosen email.
// POST /token      for such a code: an access token and a refresh token; `grant_type=refresh_token` renews it
//                  (`invalid_grant` once the sign-in was ended: /drive/revoke).
// POST /revoke     `token=<a refresh token>`: that sign-in is ended, as Google does when an app says so.
// GET  /drive/v3/about                         whose Drive the token is for
// GET  /drive/v3/files?q=..                    search: name = '..', mimeType = '..', '<id>' in parents, trashed = false,
//                                              appProperties has { key='take' and value='..' }
// POST /drive/v3/files                         a new folder
// GET  /drive/v3/files/<id>                    one file or folder (with `appProperties`)
// POST /upload/drive/v3/files?uploadType=resumable   opens an upload (with a token); `Location` is where the pieces go
// PUT  /upload/session/<id>                    a piece (`Content-Range: bytes a-b/total`), or the question how far it
//                                              is (`bytes */total`): 308 with `Range`, or the file once it is whole.
//                                              NO token is needed here: the address is the permission, as at Google.
//                                              Each of these requests is logged with whether an Authorization header
//                                              came (never its value), and kept for /drive/log.
// POST /drive/v3/files/<id>/permissions        anyone with the link can view it
// DELETE /drive/v3/files/<id>/permissions/anyoneWithLink
// GET  /file/d/<id>/view, /drive/folders/<id>  what a browser would be shown
// For checks: GET /drive/state (everything in every Drive), /drive/log (every upload request: which upload, what it
// was, whether it carried an Authorization header), /drive/slow?ms=N (each piece takes that long),
// /drive/break?pieces=N (the next N pieces: the connection is cut in the middle), /drive/expire (every access token is
// forgotten: the server must renew), /drive/revoke?email=.. (Google "ends" that sign-in), /drive/full?on=1 (no room),
// /drive/demand?on=1 (the other case: an upload address is refused with 401 unless the request carries a good token),
// /drive/forget (every upload that is under way is forgotten, as after a week: 404), /drive/bin?id=<id>&on=1 (a file
// or folder is put in the bin, or taken out with on=0).
import { createHash, createSign, generateKeyPairSync, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const args = process.argv.slice(2);
const flag = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && args[i + 1] !== undefined ? args[i + 1] : fallback;
};
const PORT = Number(flag('port', '8838'));
const CLIENT_ID = flag('client-id', 'fake-google-client');
const CLIENT_SECRET = flag('client-secret', 'fake-google-secret');
const FAULTS = ['none', 'unverified', 'expired', 'wrong_aud', 'wrong_iss', 'bad_signature', 'unknown_key'];
const CODE_LIFE_MS = 5 * 60_000;

/** Who the next sign-ins are, when the request does not say. */
let chosen = flag('as') ? { email: flag('as'), name: null, fault: 'none' } : null;

// this start's signing key, and a second one that /certs never lists (a token "signed by someone else")
const mine = generateKeyPairSync('rsa', { modulusLength: 2048 });
const stranger = generateKeyPairSync('rsa', { modulusLength: 2048 });
const kid = randomBytes(8).toString('hex');
const published = { ...mine.publicKey.export({ format: 'jwk' }), kid, alg: 'RS256', use: 'sig' };

/** code -> what /authorize remembered for /token. */
const codes = new Map();

const b64 = (value) => Buffer.from(typeof value === 'string' ? value : JSON.stringify(value)).toString('base64url');
const sha256 = (text) => createHash('sha256').update(text).digest();
/** A Google account id for an address: digits, the same every time. */
const subOf = (email) => BigInt(`0x${sha256(email.toLowerCase()).toString('hex').slice(0, 16)}`).toString();
const nameOf = (email) => email.split('@')[0].split(/[._-]+/).filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join(' ');
const escape = (text) => String(text).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

function idToken(who, fault) {
  const now = Math.floor(Date.now() / 1000);
  const header = { alg: 'RS256', kid: fault === 'unknown_key' ? 'nobody-has-this-key' : kid, typ: 'JWT' };
  const claims = {
    iss: fault === 'wrong_iss' ? 'https://accounts.example.com' : 'https://accounts.google.com',
    aud: fault === 'wrong_aud' ? 'some-other-app' : CLIENT_ID,
    azp: CLIENT_ID,
    sub: subOf(who.email),
    email: who.email,
    email_verified: fault !== 'unverified',
    name: who.name ?? nameOf(who.email),
    iat: fault === 'expired' ? now - 7200 : now,
    exp: fault === 'expired' ? now - 3600 : now + 3600,
  };
  const signed = `${b64(header)}.${b64(claims)}`;
  const key = fault === 'bad_signature' ? stranger.privateKey : mine.privateKey;
  return `${signed}.${createSign('RSA-SHA256').update(signed).sign(key).toString('base64url')}`;
}

function send(res, status, type, body, more = {}) {
  res.writeHead(status, { 'Content-Type': type, 'Cache-Control': 'no-store', ...more });
  res.end(body);
}
const json = (res, status, value) => send(res, status, 'application/json', JSON.stringify(value));
const say = (line) => console.log(`${new Date().toISOString().slice(11, 19)} ${line}`);

/** Only the app's own listening address, as the real Google allows a desktop app: http://127.0.0.1:<port>/ */
const loopback = (uri) => /^http:\/\/127\.0\.0\.1:\d{1,5}\/$/.test(uri);

function authorize(url, res) {
  const q = url.searchParams;
  const problem = q.get('client_id') !== CLIENT_ID ? 'the client_id is not this stand-in\'s'
    : q.get('response_type') !== 'code' ? 'response_type must be code'
    : !loopback(q.get('redirect_uri') ?? '') ? 'redirect_uri must be http://127.0.0.1:<port>/'
    : q.get('code_challenge_method') !== 'S256' || !q.get('code_challenge') ? 'a PKCE challenge (S256) is needed'
    : !q.get('state') ? 'state is missing'
    : !(q.get('scope') ?? '').split(' ').some((s) => s === 'openid' || s === DRIVE_SCOPE) ? 'the scope must include openid or drive.file'
    : null;
  if (problem) {
    say(`authorize refused: ${problem}`);
    return send(res, 400, 'text/plain; charset=utf-8', `The stand-in for Google refused this request: ${problem}.`);
  }
  const email = (q.get('as') ?? chosen?.email ?? q.get('login_hint') ?? '').trim();
  if (!email) {
    // a person trying it by hand: ask who they want to be
    const hidden = [...q].map(([k, v]) => `<input type="hidden" name="${escape(k)}" value="${escape(v)}">`).join('');
    return send(res, 200, 'text/html; charset=utf-8',
      `<!doctype html><meta charset="utf-8"><title>Stand-in for Google</title><body style="font:16px system-ui;margin:48px">`
      + `<h1>This is not Google</h1><p>It is the stand-in that checks use. Which email address should it say you are?</p>`
      + `<form method="get" action="/authorize">${hidden}<input name="as" type="email" required autofocus> <button>Continue</button></form>`);
  }
  const code = randomBytes(24).toString('base64url');
  codes.set(code, {
    email,
    name: q.get('as') ? null : chosen?.name ?? null,
    fault: chosen?.fault ?? 'none',
    redirect: q.get('redirect_uri'),
    challenge: q.get('code_challenge'),
    until: Date.now() + CODE_LIFE_MS,
    scope: q.get('scope') ?? '',
  });
  const back = new URL(q.get('redirect_uri'));
  back.searchParams.set('code', code);
  back.searchParams.set('state', q.get('state'));
  say(`authorize: a code for ${email}, sent back to the app`);
  return send(res, 302, 'text/plain', '', { Location: back.toString() });
}

function token(body, res) {
  const f = new URLSearchParams(body);
  const refuse = (error, why) => {
    say(`token refused: ${why}`);
    return json(res, error === 'invalid_client' ? 401 : 400, { error, error_description: why });
  };
  if (f.get('client_id') !== CLIENT_ID || f.get('client_secret') !== CLIENT_SECRET) return refuse('invalid_client', 'the client id or secret is not right');
  if (f.get('grant_type') === 'refresh_token') {
    // a Drive sign-in is renewed
    const email = drive.refresh[f.get('refresh_token') ?? ''];
    if (!email) return refuse('invalid_grant', 'the refresh token is unknown or was ended');
    say(`token: the Drive sign-in of ${email} was renewed`);
    return json(res, 200, { access_token: newAccess(email), expires_in: 3599, scope: DRIVE_SCOPE, token_type: 'Bearer' });
  }
  if (f.get('grant_type') !== 'authorization_code') return refuse('unsupported_grant_type', 'only authorization_code and refresh_token');
  const held = codes.get(f.get('code') ?? '');
  codes.delete(f.get('code') ?? '');
  if (!held || held.until < Date.now()) return refuse('invalid_grant', 'the code is unknown, used or too old');
  if (held.redirect !== f.get('redirect_uri')) return refuse('invalid_grant', 'the redirect address is not the one the code was made for');
  if (sha256(f.get('code_verifier') ?? '').toString('base64url') !== held.challenge) return refuse('invalid_grant', 'the PKCE verifier does not fit the challenge');
  if (held.scope.split(' ').includes(DRIVE_SCOPE)) {
    // connecting a person's own Drive: a refresh token the app keeps, and an access token for now
    const refresh = `1//${randomBytes(32).toString('base64url')}`;
    drive.refresh[refresh] = held.email;
    saveDrive();
    say(`token: a Drive sign-in for ${held.email}`);
    return json(res, 200, { access_token: newAccess(held.email), refresh_token: refresh, expires_in: 3599, scope: DRIVE_SCOPE, token_type: 'Bearer' });
  }
  say(`token: an ID token for ${held.email}${held.fault === 'none' ? '' : ` (wrong on purpose: ${held.fault})`}`);
  return json(res, 200, {
    access_token: randomBytes(16).toString('base64url'),
    expires_in: 3599,
    scope: 'openid email profile',
    token_type: 'Bearer',
    id_token: idToken(held, held.fault),
  });
}

/** `POST /revoke` with `token=<a refresh token>`: the sign-in is ended. */
function revoke(body, res) {
  const token = new URLSearchParams(body).get('token') ?? '';
  const email = drive.refresh[token];
  if (!email) return json(res, 400, { error: 'invalid_token' });
  delete drive.refresh[token];
  for (const [held, who] of access) if (who === email) access.delete(held);
  saveDrive();
  say(`revoke: the Drive sign-in of ${email} was ended by the app`);
  return json(res, 200, {});
}

function choose(url, res) {
  const email = (url.searchParams.get('email') ?? '').trim();
  const fault = url.searchParams.get('fault') ?? 'none';
  if (!FAULTS.includes(fault)) return json(res, 400, { error: `fault must be one of: ${FAULTS.join(', ')}` });
  chosen = email ? { email, name: url.searchParams.get('name'), fault } : null;
  say(chosen ? `from now on: ${chosen.email}${fault === 'none' ? '' : ` (wrong on purpose: ${fault})`}` : 'nobody is chosen');
  return json(res, 200, { as: chosen });
}

// ---------------------------------------------------------------------------------------------------------------
// Google Drive
// ---------------------------------------------------------------------------------------------------------------

const DRIVE_SCOPE = 'https://www.googleapis.com/auth/drive.file';
const FOLDER = 'application/vnd.google-apps.folder';
const DRIVE_DIR = flag('drive') ? path.resolve(flag('drive')) : null;
const DRIVE_FILE = DRIVE_DIR ? path.join(DRIVE_DIR, 'drive.json') : null;
/** What every Drive holds: `items` by id (`{id, name, mimeType, parents, owner, size, trashed, anyone}`), and whose
 *  each refresh token is. Kept in `<drive folder>/drive.json`, so a restart of the stand-in loses nothing. */
const drive = { items: {}, refresh: {} };
if (DRIVE_FILE && fs.existsSync(DRIVE_FILE)) Object.assign(drive, JSON.parse(fs.readFileSync(DRIVE_FILE, 'utf8')));
/** access token -> email (this start only). */
const access = new Map();
/** upload id -> {owner, name, parents, total, got: bytes so far, chunks (memory) or tmp (a file)}. */
const uploads = new Map();
/** What a check asked for: every piece takes `slowMs`; the next `breakPieces` pieces are cut; no room in the Drive;
 *  `demand`: an upload address wants a good token with every request (the case the server's fallback switch is for). */
const knobs = { slowMs: 0, breakPieces: 0, full: false, demand: false };
/** Every request an upload address got: `{upload, name, what, authorization}` (`authorization`: a header came). */
const uploadLog = [];

function saveDrive() {
  if (!DRIVE_FILE) return;
  fs.mkdirSync(DRIVE_DIR, { recursive: true });
  fs.writeFileSync(DRIVE_FILE, JSON.stringify(drive, null, 1));
}
function newAccess(email) {
  const token = `ya29.${randomBytes(24).toString('base64url')}`;
  access.set(token, email);
  return token;
}
const newId = () => randomBytes(21).toString('base64url').replace(/[-_]/g, 'x');
const linkOf = (item) => (item.mimeType === FOLDER ? `http://127.0.0.1:${PORT}/drive/folders/${item.id}` : `http://127.0.0.1:${PORT}/file/d/${item.id}/view`);
/** In the bin itself, or inside a folder that is. */
const binned = (item) => {
  for (let at = item; at; at = drive.items[at.parents?.[0]]) if (at.trashed) return true;
  return false;
};
const viewOf = (item) => ({ id: item.id, name: item.name, mimeType: item.mimeType, parents: item.parents, size: item.mimeType === FOLDER ? undefined : String(item.size), trashed: binned(item), webViewLink: linkOf(item), appProperties: item.appProperties });
/** A name as a folder or file name on this computer. */
const safe = (name) => String(name).replace(/[<>:"/\\|?*\x00-\x1f]/g, '_').replace(/[. ]+$/, '') || '_';
/** Where an item is on this computer: `<drive folder>/<email>/<folder>/<folder>/<name>`. */
function diskPath(item) {
  const parts = [safe(item.name)];
  for (let at = drive.items[item.parents?.[0]]; at; at = drive.items[at.parents?.[0]]) parts.unshift(safe(at.name));
  return path.join(DRIVE_DIR, safe(item.owner), ...parts);
}
const driveError = (res, status, reason, message) => json(res, status, { error: { code: status, message, errors: [{ reason, message }] } });

/** The search Drive's `q` asks for, over one person's items. */
function search(owner, q) {
  const name = /name = '((?:[^'\\]|\\.)*)'/.exec(q)?.[1]?.replace(/\\(.)/g, '$1');
  const mime = /mimeType = '([^']*)'/.exec(q)?.[1];
  const parent = /'((?:[^'\\]|\\.)*)' in parents/.exec(q)?.[1];
  const take = /appProperties has \{ key='take' and value='([^']*)' \}/.exec(q)?.[1];
  return Object.values(drive.items).filter((i) => i.owner === owner && !binned(i)
    && (take === undefined || i.appProperties?.take === take)
    && (name === undefined || i.name === name) && (mime === undefined || i.mimeType === mime)
    && (parent === undefined || (parent === 'root' ? i.parents.length === 0 || i.parents[0] === 'root' : i.parents.includes(parent))));
}

function readBody(req, limit) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (c) => {
      size += c.length;
      if (size <= limit) chunks.push(c);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
    req.on('aborted', () => reject(new Error('aborted')));
  });
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Answers a Drive call; false when the address is not Drive's. */
async function driveCall(req, res, url) {
  const p = url.pathname;
  // what a check asks of the stand-in itself (no sign-in)
  if (req.method === 'GET' && p === '/drive/state') {
    const items = Object.values(drive.items).map((i) => ({ ...viewOf(i), owner: i.owner, anyone: Boolean(i.anyone), path: DRIVE_DIR && i.mimeType !== FOLDER ? path.relative(DRIVE_DIR, diskPath(i)).replace(/\\/g, '/') : undefined }));
    return json(res, 200, { items, uploads: [...uploads.values()].map((u) => ({ name: u.name, total: u.total, got: u.got })), accounts: [...new Set(Object.values(drive.refresh))], started: knobs.started ?? 0 });
  }
  if (req.method === 'GET' && p === '/drive/slow') {
    knobs.slowMs = Number(url.searchParams.get('ms') ?? 0) || 0;
    return json(res, 200, knobs);
  }
  if (req.method === 'GET' && p === '/drive/break') {
    knobs.breakPieces = Number(url.searchParams.get('pieces') ?? 1) || 0;
    return json(res, 200, knobs);
  }
  if (req.method === 'GET' && p === '/drive/full') {
    knobs.full = url.searchParams.get('on') === '1';
    return json(res, 200, knobs);
  }
  if (req.method === 'GET' && p === '/drive/log') return json(res, 200, { requests: uploadLog });
  if (req.method === 'GET' && p === '/drive/demand') {
    knobs.demand = url.searchParams.get('on') === '1';
    say(`drive: an upload address ${knobs.demand ? 'now wants a token with every request' : 'needs no token'}`);
    return json(res, 200, knobs);
  }
  if (req.method === 'GET' && p === '/drive/forget') {
    const n = uploads.size;
    uploads.clear();
    say(`drive: ${n} uploads that were under way are forgotten`);
    return json(res, 200, { forgotten: n });
  }
  if (req.method === 'GET' && p === '/drive/bin') {
    const item = drive.items[url.searchParams.get('id') ?? ''];
    if (!item) return json(res, 404, { error: 'no such file or folder' });
    item.trashed = url.searchParams.get('on') !== '0';
    saveDrive();
    say(`drive: ${item.name} ${item.trashed ? 'was put in the bin' : 'was taken out of the bin'}`);
    return json(res, 200, { id: item.id, trashed: item.trashed });
  }
  if (req.method === 'GET' && p === '/drive/expire') {
    access.clear();
    say('drive: every access token is forgotten');
    return json(res, 200, { ok: true });
  }
  if (req.method === 'GET' && p === '/drive/revoke') {
    const email = url.searchParams.get('email') ?? '';
    for (const [token, who] of Object.entries(drive.refresh)) if (who === email) delete drive.refresh[token];
    for (const [token, who] of access) if (who === email) access.delete(token);
    saveDrive();
    say(`drive: the sign-in of ${email} was ended`);
    return json(res, 200, { ok: true });
  }
  // what a browser is shown for a link
  const page = /^\/(?:file\/d|drive\/folders)\/([^/]+)/.exec(p);
  if (req.method === 'GET' && page) {
    const item = drive.items[page[1]];
    if (!item || binned(item)) return send(res, 404, 'text/plain; charset=utf-8', 'The stand-in for Google Drive has no such file or folder.');
    return send(res, 200, 'text/html; charset=utf-8', `<!doctype html><meta charset="utf-8"><title>${escape(item.name)}</title><body style="font:16px system-ui;margin:48px">`
      + `<h1>${escape(item.name)}</h1><p>${item.mimeType === FOLDER ? 'A folder' : `A file of ${item.size} bytes`} in the Drive of ${escape(item.owner)} (the stand-in for Google Drive).</p>`
      + `<p>${item.anyone ? 'Anyone with the link can open it.' : 'Only its owner and the people it is shared with can open it.'}</p>`);
  }
  if (!p.startsWith('/drive/v3/') && !p.startsWith('/upload/')) return false;

  const bearer = access.get((req.headers.authorization ?? '').replace(/^Bearer /, ''));
  // An upload address is the permission to send that one file: no token is asked for (unless a check wants the other
  // case). Every request it gets is written down with whether an Authorization header came, never with its value.
  const session = /^\/upload\/session\/([^/]+)$/.exec(p);
  if (req.method === 'PUT' && session) {
    const upload = uploads.get(session[1]);
    const range = /^bytes (?:(\d+)-(\d+)|\*)\/(\d+)$/.exec(req.headers['content-range'] ?? '');
    const what = !range ? 'a request without Content-Range' : range[1] === undefined ? 'the question how far it is' : `the piece ${range[1]}-${range[2]} of ${range[3]}`;
    const authorization = req.headers.authorization !== undefined;
    uploadLog.push({ upload: session[1], name: upload?.name ?? null, what, authorization });
    say(`upload ${upload?.name ?? '(not known)'}: ${what}; Authorization header: ${authorization ? 'yes' : 'no'}`);
    // a piece that is to be cut: the connection goes in the middle of it, and nothing of it is kept
    if (range?.[1] !== undefined && knobs.breakPieces > 0) {
      knobs.breakPieces -= 1;
      say('drive: a piece was cut on purpose');
      req.socket.destroy();
      return true;
    }
    const piece = await readBody(req, 64 * 1024 * 1024);
    if (knobs.demand && bearer === undefined) return driveError(res, 401, 'authError', 'Login Required');
    if (!upload || (knobs.demand && upload.owner !== bearer)) return driveError(res, 404, 'notFound', 'Upload not found');
    if (!range) return driveError(res, 400, 'badRequest', 'Content-Range is missing or not understood');
    const owner = upload.owner;
    const total = Number(range[3]);
    if (range[1] !== undefined) {
      const from = Number(range[1]);
      // only the piece that follows what is here is taken; any other is answered with how far the upload is
      if (from === upload.got && piece.length === Number(range[2]) - from + 1) {
        if (upload.tmp) fs.appendFileSync(upload.tmp, piece);
        else upload.chunks.push(piece);
        upload.got += piece.length;
      }
      if (knobs.slowMs > 0) await sleep(knobs.slowMs);
    }
    if (upload.got < total) {
      return send(res, 308, 'text/plain', '', upload.got > 0 ? { Range: `bytes=0-${upload.got - 1}` } : {});
    }
    const item = { id: newId(), name: upload.name, mimeType: upload.mimeType, parents: upload.parents, owner, size: upload.got, trashed: false, anyone: false, appProperties: upload.appProperties };
    drive.items[item.id] = item;
    if (upload.tmp) {
      const dest = diskPath(item);
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.renameSync(upload.tmp, dest);
    }
    uploads.delete(session[1]);
    saveDrive();
    say(`drive: ${owner} has ${item.name} (${item.size} bytes)`);
    // Google's last answer on an upload address: the fields the upload was opened with (`fields=id`: the id alone)
    return json(res, 200, upload.fields === 'id' ? { id: item.id } : viewOf(item));
  }

  const owner = bearer;
  if (!owner) return driveError(res, 401, 'authError', 'Invalid Credentials');

  if (req.method === 'GET' && p === '/drive/v3/about') return json(res, 200, { user: { displayName: nameOf(owner), emailAddress: owner } });
  if (req.method === 'GET' && p === '/drive/v3/files') return json(res, 200, { files: search(owner, url.searchParams.get('q') ?? '').map(viewOf) });
  if (req.method === 'POST' && p === '/drive/v3/files') {
    const body = JSON.parse((await readBody(req, 65536)).toString('utf8') || '{}');
    if (body.mimeType !== FOLDER) return driveError(res, 400, 'badRequest', 'the stand-in only makes folders this way');
    const parents = (body.parents ?? []).filter((id) => id !== 'root');
    if (parents.some((id) => drive.items[id]?.owner !== owner)) return driveError(res, 404, 'notFound', 'File not found');
    const item = { id: newId(), name: String(body.name ?? 'Untitled'), mimeType: FOLDER, parents, owner, size: 0, trashed: false, anyone: false };
    drive.items[item.id] = item;
    saveDrive();
    if (DRIVE_DIR) fs.mkdirSync(diskPath(item), { recursive: true });
    say(`drive: ${owner} made the folder ${item.name}`);
    return json(res, 200, viewOf(item));
  }
  const one = /^\/drive\/v3\/files\/([^/]+)$/.exec(p);
  if (req.method === 'GET' && one) {
    const item = drive.items[one[1]];
    if (!item || item.owner !== owner) return driveError(res, 404, 'notFound', 'File not found');
    return json(res, 200, viewOf(item));
  }
  const perm = /^\/drive\/v3\/files\/([^/]+)\/permissions(?:\/([^/]+))?$/.exec(p);
  if (perm) {
    const item = drive.items[perm[1]];
    if (!item || item.owner !== owner) return driveError(res, 404, 'notFound', 'File not found');
    if (req.method === 'POST' && !perm[2]) {
      const body = JSON.parse((await readBody(req, 65536)).toString('utf8') || '{}');
      if (body.type !== 'anyone' || body.role !== 'reader') return driveError(res, 400, 'badRequest', 'the stand-in only knows {role: reader, type: anyone}');
      item.anyone = true;
      saveDrive();
      say(`drive: anyone with the link can open ${item.name}`);
      return json(res, 200, { id: 'anyoneWithLink', type: 'anyone', role: 'reader' });
    }
    if (req.method === 'DELETE' && perm[2] === 'anyoneWithLink') {
      if (!item.anyone) return driveError(res, 404, 'notFound', 'Permission not found');
      item.anyone = false;
      saveDrive();
      say(`drive: ${item.name} is no longer open to anyone with the link`);
      return send(res, 204, 'text/plain', '');
    }
  }
  if (req.method === 'POST' && p === '/upload/drive/v3/files' && url.searchParams.get('uploadType') === 'resumable') {
    const body = JSON.parse((await readBody(req, 65536)).toString('utf8') || '{}');
    const parents = (body.parents ?? []).filter((id) => id !== 'root');
    if (parents.some((id) => drive.items[id]?.owner !== owner)) return driveError(res, 404, 'notFound', 'File not found');
    if (knobs.full) return driveError(res, 403, 'storageQuotaExceeded', 'The user\'s Drive storage quota has been exceeded.');
    const id = newId();
    const upload = {
      owner, name: String(body.name ?? 'Untitled'), parents, total: Number(req.headers['x-upload-content-length'] ?? -1), got: 0, chunks: [], tmp: null,
      mimeType: String(body.mimeType ?? req.headers['x-upload-content-type'] ?? 'application/octet-stream'), appProperties: body.appProperties, fields: url.searchParams.get('fields'),
    };
    knobs.started = (knobs.started ?? 0) + 1;
    if (DRIVE_DIR) {
      fs.mkdirSync(path.join(DRIVE_DIR, '.uploads'), { recursive: true });
      upload.tmp = path.join(DRIVE_DIR, '.uploads', id);
      fs.writeFileSync(upload.tmp, '');
    }
    uploads.set(id, upload);
    say(`drive: ${owner} starts sending ${upload.name} (${upload.total} bytes)`);
    return send(res, 200, 'text/plain', '', { Location: `http://127.0.0.1:${PORT}/upload/session/${id}` });
  }
  return driveError(res, 404, 'notFound', 'the stand-in for Google Drive does not know this call');
}

const server = http.createServer((req, res) => {
  const url = new URL(req.url ?? '/', `http://127.0.0.1:${PORT}`);
  if (url.pathname.startsWith('/drive/') || url.pathname.startsWith('/upload/') || url.pathname.startsWith('/file/')) {
    return void driveCall(req, res, url).then(
      (answered) => (answered === false ? send(res, 404, 'text/plain', 'not found') : undefined),
      (e) => {
        say(`drive: a call failed: ${e.message}`);
        if (!res.headersSent) driveError(res, 500, 'backendError', 'the stand-in failed');
      },
    );
  }
  if (req.method === 'GET' && url.pathname === '/authorize') return authorize(url, res);
  if (req.method === 'GET' && url.pathname === '/certs') return json(res, 200, { keys: [published] });
  if (req.method === 'GET' && url.pathname === '/as') return choose(url, res);
  if (req.method === 'POST' && (url.pathname === '/token' || url.pathname === '/revoke')) {
    let body = '';
    req.on('data', (chunk) => { if (body.length < 16_384) body += chunk; });
    return req.on('end', () => (url.pathname === '/token' ? token(body, res) : revoke(body, res)));
  }
  return send(res, 404, 'text/plain', 'not found');
});
server.on('error', (e) => {
  console.error(`the stand-in for Google could not start on port ${PORT}: ${e.message}`);
  process.exit(1);
});
server.listen(PORT, '127.0.0.1', () => say(`the stand-in for Google listens on http://127.0.0.1:${PORT} (client id ${CLIENT_ID})`));
