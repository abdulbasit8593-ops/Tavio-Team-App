// The team server on this computer: the real `takes-server`, for the installed app to sign in to. This computer is
// the server until the team has one in the cloud (deploy/); the page for the owner is docs/v2/INSTALL.md.
//   node tools/dev/team.mjs start              builds the server when it changed, starts Postgres and the server
//   node tools/dev/team.mjs stop               stops what this tool started, and nothing else
//   node tools/dev/team.mjs status
//   node tools/dev/team.mjs people             makes the three sign-ins when they are missing (start does this too)
//   node tools/dev/team.mjs key <file>         stores the team's Revana key from a file, the way the Keys page does
//   node tools/dev/team.mjs key <file> --server https://<the cloud server>
//                                              the same on the team server in the cloud (docs/v2/LIGHTSAIL.md). It signs
//                                              in as the owner with the sign-in in dev-data/cloud/sign-in.txt, or in
//                                              the file named with --sign-in <file>. Nothing local is started or read.
// Options: --name <n> (default "team": database takes_team, files in dev-data/team) and --port <p> (default 8787)
// make a second server beside the first; `stop`, `status`, `people` and `key` take the same --name.
//
// start: the project's Postgres (127.0.0.1:54329), a database of its own, and `takes-server serve` (a release build)
// with its own master key, media folder and releases folder under dev-data/<name>/. There is no stand-in: a key that
// is stored goes to the real API. The key guard is the one on Cloudflare: its secret is read from
// dev-data/live/guard.key and handed to the server only; `takes-server guard check` must pass before the server is
// started. Google sign-in and the company's Google Drive use the owner's Google client, read from
// dev-data/<name>/google.txt when there is one, else from dev-data/try/google.txt (the file try.mjs uses).
// Nothing secret is ever printed. The three sign-ins are written to dev-data/<name>/sign-in.txt.
//
// For a check only: `start --revana-url <address>` puts another address in Revana's place, so that a made-up key
// never reaches Revana (a plain http address switches the server's development mode on).
//
// TAKES_MAIN_ROOT=<another checkout>: Postgres, the guard's secret and the Google client are taken from that
// checkout (for a worktree that has none of its own). Postgres must be running there; this tool then never starts
// or stops it.
import { randomBytes, randomInt } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { devDatabaseUrl } from './lib.mjs';
import { guardSettings } from './guard.mjs';
import { alive, launch, look, run, stopProc } from './procs.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const mainRoot = process.env.TAKES_MAIN_ROOT ? path.resolve(process.env.TAKES_MAIN_ROOT) : root;
const borrowed = mainRoot !== root;
const ME = `node "${fileURLToPath(import.meta.url)}"`;
/** The key guard on Cloudflare (guard/README.md). Set via TAKES_GUARD_URL. */
const GUARD_URL = (process.env.TAKES_GUARD_URL || '').trim();
const PEOPLE = [
  { role: 'admin', title: 'Owner', email: 'owner@example.com', name: 'Owner' },
  { role: 'manager', title: 'Manager', email: 'manager@example.com', name: 'Manager' },
  { role: 'editor', title: 'Editor', email: 'editor@example.com', name: 'Editor' },
];
// names that are other things in dev-data, or other tools' databases
const TAKEN_NAMES = ['try', 'live', 'sandbox', 'dev', 'pg', 'release', 'revana', 'samples', 'server', 'stack', 'walk'];
// ports of other tools on this computer
const TAKEN_PORTS = [1420, 1451, 8001, 8002, 8612, 8796, 8797, 8798, 8799, 9031, 9032, 9033, 9034, PG.port];

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';

// ---------- the command line ----------

function parse(argv) {
  const opts = { name: 'team' };
  const words = [];
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (['--name', '--port', '--label', '--revana-url', '--server', '--sign-in'].includes(a)) {
      if (argv[i + 1] === undefined) fail(`${a} needs a value`);
      opts[a.slice(2)] = argv[i + 1];
      i += 1;
    } else if (a.startsWith('--')) fail(`${a} is not an option of this tool`);
    else words.push(a);
  }
  // the command is the first word that is not an option (none: start); what follows it is the command's own
  const [command = 'start', ...plain] = words;
  if (!/^[a-z][a-z0-9]{0,30}$/.test(opts.name) || TAKEN_NAMES.includes(opts.name)) {
    fail(`--name must be lower-case letters and digits, and not one of: ${TAKEN_NAMES.join(', ')}`);
  }
  if (opts.port !== undefined) {
    const p = Number(opts.port);
    if (!Number.isInteger(p) || p < 1024 || p > 65535 || TAKEN_PORTS.includes(p)) fail('--port must be a free port from 1024 to 65535 that no other tool here uses');
    opts.port = p;
  }
  return { command, opts, plain };
}

let at;      // this server's files
let pgp;     // the Postgres it uses
let DB;
function setUp(opts) {
  const home = path.join(root, 'dev-data', opts.name);
  DB = `takes_${opts.name}`;
  pgp = pgPaths(mainRoot);
  at = {
    home,
    state: path.join(home, 'team-server.json'),
    signIn: path.join(home, 'sign-in.txt'),
    google: [path.join(home, 'google.txt'), path.join(mainRoot, 'dev-data', 'try', 'google.txt')],
    guardKey: path.join(mainRoot, 'dev-data', 'live', 'guard.key'),
    masterKey: path.join(home, 'server', 'master.key'),
    media: path.join(home, 'server', 'media'),
    releases: path.join(home, 'releases'),
    log: path.join(home, 'logs', 'server.log'),
    pgTool: path.join(mainRoot, 'tools', 'pg', 'pg.mjs'),
    // the owner's sign-in of the team server in the cloud (tools/deploy/lightsail.mjs writes it)
    cloudSignIn: path.join(root, 'dev-data', 'cloud', 'sign-in.txt'),
  };
}
const shown = (file) => path.relative(root, file) || file;

function readState() {
  try { return JSON.parse(readFileSync(at.state, 'utf8')); } catch { return {}; }
}
function save(state) {
  mkdirSync(at.home, { recursive: true });
  writeFileSync(at.state, `${JSON.stringify(state, null, 2)}\n`);
}
const isUp = (proc) => alive([proc]).length === 1;

/** The port this server has: the one it was started on, else the one asked for, else 8787. */
const portOf = (state, opts) => opts.port ?? state.port ?? 8787;
const urlOf = (port) => `http://127.0.0.1:${port}`;

function targetDir() {
  const t = process.env.CARGO_TARGET_DIR;
  return t ? path.resolve(root, t) : path.join(root, 'target');
}
const serverExe = () => path.join(targetDir(), 'release', 'takes-server.exe');

// ---------- Postgres ----------

// The admin password reaches psql through the environment, never the command line and never the output.
function psql(sql, db = 'postgres') {
  const r = run(path.join(pgp.bin, 'psql.exe'), ['-h', '127.0.0.1', '-p', String(PG.port), '-U', PG.user, '-d', db, '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1', '-c', sql],
    { cwd: root, env: { PGPASSWORD: readFileSync(pgp.password, 'utf8').trim() } });
  if (r.error || r.status !== 0) fail(`psql failed: ${lastLine(r.stderr)}`);
  return r.stdout.trim();
}
const pgRunning = () => (run(process.execPath, [at.pgTool, 'status'], { cwd: mainRoot }).stdout ?? '').startsWith('running');

/** The running Postgres as a started program (its PID is the first line of its postmaster.pid), or null. */
function pgProc() {
  try {
    const pid = Number(readFileSync(path.join(pgp.data, 'postmaster.pid'), 'utf8').split(/\r?\n/)[0]);
    return look([pid]).get(pid) ?? null;
  } catch { return null; }
}

/** The other dev servers on this Postgres that run now: the test app (try.mjs) and team servers of other names. */
function othersRunning(myName) {
  const names = [];
  const read = (file) => { try { return JSON.parse(readFileSync(file, 'utf8')); } catch { return null; } };
  const tryState = read(path.join(mainRoot, 'dev-data', 'try', 'pids.json'));
  if (tryState && alive([tryState.server, tryState.standin, tryState.guard, ...Object.values(tryState.windows ?? {})]).length) names.push('the test app (try.mjs)');
  const data = path.join(root, 'dev-data');
  for (const dir of existsSync(data) ? readdirSync(data) : []) {
    if (dir === myName) continue;
    const s = read(path.join(data, dir, 'team-server.json'));
    if (s && isUp(s.server)) names.push(`the team server "${dir}"`);
  }
  return names;
}

// ---------- the server ----------

async function health(url, wait = 1500) {
  try { return (await fetch(`${url}/v1/health`, { signal: AbortSignal.timeout(wait) })).ok; } catch { return false; }
}

/** True when something on this computer accepts connections on `port`. */
function listening(port) {
  const one = (host) => new Promise((resolve) => {
    const s = net.connect({ host, port });
    const done = (yes) => { s.destroy(); resolve(yes); };
    s.setTimeout(800, () => done(false));
    s.once('connect', () => done(true));
    s.once('error', () => done(false));
  });
  return Promise.all([one('127.0.0.1'), one('::1')]).then((r) => r.includes(true));
}

/** The owner's Google client (two values), from the first of the two files that has both. Nothing of it is printed,
 *  and it reaches only the server's settings. No file or empty values: the server has no Google part. */
function googleClient() {
  for (const file of at.google) {
    try {
      const text = readFileSync(file, 'utf8');
      const value = (name) => new RegExp(`^[ \\t]*${name}[ \\t]*[:=][ \\t]*(\\S+)[ \\t]*$`, 'mi').exec(text)?.[1];
      const id = value('Client ID');
      const secret = value('Client secret');
      if (id && secret) return { TAKES_GOOGLE_SIGNIN_CLIENT_ID: id, TAKES_GOOGLE_SIGNIN_CLIENT_SECRET: secret };
    } catch { /* the next file */ }
  }
  return {};
}

/** The settings of this server. No TAKES_DEV: it is the real server, and a key that is stored goes to the real API
 *  (`revanaUrl` is for a check only: another address in Revana's place; a plain http one needs development mode). */
function serverSettings(port, revanaUrl) {
  const adminUrl = readAdminUrl(mainRoot);
  if (!adminUrl) fail(`no Postgres here yet. Run: node "${at.pgTool}" up`);
  if (!GUARD_URL) fail('Set TAKES_GUARD_URL to your deployed key guard URL (see guard/README.md). Without it the server hands out no work.');
  if (!existsSync(at.guardKey)) fail(`The key guard's secret is not on this computer (${shown(at.guardKey)}). Without it the server hands out no work.`);
  mkdirSync(at.media, { recursive: true });
  mkdirSync(at.releases, { recursive: true });
  if (!existsSync(at.masterKey)) writeFileSync(at.masterKey, randomBytes(32).toString('base64'));
  const url = urlOf(port);
  return {
    TAKES_DATABASE_URL: devDatabaseUrl(adminUrl, DB),
    TAKES_MASTER_KEY: readFileSync(at.masterKey, 'utf8').trim(),
    TAKES_MEDIA_DIR: at.media,
    TAKES_LISTEN: `127.0.0.1:${port}`,
    TAKES_PUBLIC_URL: url,
    TAKES_RELEASES_DIR: at.releases,
    TAKES_BUDGET_TZ: Intl.DateTimeFormat().resolvedOptions().timeZone,
    ...guardSettings(GUARD_URL, readFileSync(at.guardKey, 'utf8').trim()),
    ...googleClient(),
    ...(revanaUrl ? { TAKES_REVANA_URL: revanaUrl, ...(revanaUrl.startsWith('http://') ? { TAKES_DEV: '1' } : {}) } : {}),
  };
}

/** A `takes-server` command with this server's settings; its output is returned, never shown. */
function serverTool(settings, args, extra = {}) {
  const r = run(serverExe(), args, { cwd: root, env: { ...settings, ...extra } });
  if (r.error) fail(`could not run takes-server: ${r.error.message}`);
  return r;
}

async function api(url, method, route, { token, body } = {}) {
  let res;
  try {
    res = await fetch(`${url}${route}`, {
      method,
      headers: { ...(body ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body ? JSON.stringify(body) : undefined,
      signal: AbortSignal.timeout(120000),
    });
  } catch { fail(`The team server does not answer on ${url}.${/^http:/.test(url) ? ` Start it: ${ME} start` : ''}`); }
  let json = null;
  try { json = await res.json(); } catch { /* an empty answer */ }
  return { ok: res.ok, status: res.status, json };
}
/** What the server said was wrong, in its own words (they never hold a secret). */
const said = (r) => r.json?.message ?? `the server answered ${r.status}`;

// ---------- the three sign-ins ----------

/** The passwords in sign-in.txt, by email. */
function savedPasswords() {
  const found = new Map();
  try {
    const text = readFileSync(at.signIn, 'utf8');
    for (const m of text.matchAll(/Email:\s*(\S+)\s*\r?\n\s*Password:\s*(\S+)/g)) found.set(m[1].toLowerCase(), m[2]);
  } catch { /* none yet */ }
  return found;
}

function writeSignIns(url, passwords) {
  const lines = [
    'The sign-ins of the team server on this computer. Keep this file to yourself.',
    `Server address: ${url}`,
    '',
  ];
  for (const p of PEOPLE) lines.push(p.title, `  Email: ${p.email}`, `  Password: ${passwords.get(p.email) ?? '(not made yet)'}`, '');
  lines.push('A password can be changed in the app: Settings > Your account > Change the password.',
    'If you change the owner\'s, write the new one here too: "team.mjs key" signs in with it.', '');
  mkdirSync(at.home, { recursive: true });
  writeFileSync(at.signIn, lines.join('\r\n'));
}

function newPassword() {
  const letters = 'abcdefghjkmnpqrstuvwxyz23456789';
  return [0, 1, 2, 3].map(() => Array.from({ length: 4 }, () => letters[randomInt(letters.length)]).join('')).join('-');
}

/** Makes the owner, the manager and the editor when they are missing. Returns the titles of the ones it made. */
async function makePeople(url, settings) {
  const have = new Set(psql('SELECT lower(email) FROM users', DB).split(/\r?\n/).map((s) => s.trim()).filter(Boolean));
  const passwords = savedPasswords();
  const made = [];
  for (const p of PEOPLE) {
    if (have.has(p.email)) continue;
    if (!passwords.has(p.email)) passwords.set(p.email, newPassword());
    // written before the account is made: a password is never lost between the two
    writeSignIns(url, passwords);
    const password = passwords.get(p.email);
    if (p.role === 'admin') {
      const r = serverTool(settings, ['admin', 'create', '--email', p.email, '--name', p.name], { TAKES_ADMIN_PASSWORD: password });
      if (r.status !== 0) fail(`The owner's sign-in could not be made: ${lastLine(r.stderr)}`);
    } else {
      // an invite, and its link is used at once with the password from the file; the link is never shown
      const r = serverTool(settings, ['invite', '--email', p.email, '--role', p.role, '--name', p.name]);
      const token = /\/invite\/([A-Za-z0-9_-]+)/.exec(r.stdout ?? '')?.[1];
      if (r.status !== 0 || !token) fail(`The ${p.title.toLowerCase()}'s sign-in could not be made: ${lastLine(r.stderr)}`);
      const joined = await api(url, 'POST', '/v1/invites/accept', { body: { token, name: p.name, password, device: 'team.mjs' } });
      if (!joined.ok) fail(`The ${p.title.toLowerCase()}'s sign-in could not be made: ${said(joined)}`);
      await api(url, 'DELETE', '/v1/sessions/current', { token: joined.json.token });
    }
    made.push(p.title);
  }
  if (!existsSync(at.signIn)) writeSignIns(url, passwords);
  return made;
}

// ---------- the commands ----------

async function start(opts) {
  const state = readState();
  const port = portOf(state, opts);
  const url = urlOf(port);
  const up = isUp(state.server);
  if (up && state.port !== port) fail(`This server already runs on port ${state.port}. Stop it first: ${ME} stop`);

  if (up) {
    console.log(`Already running, so nothing is built again. (For the newest code: ${ME} stop, then start again.)`);
  } else {
    console.log('Building the server when it changed (a few seconds when nothing did, many minutes the first time) ...');
    const b = run('cargo', ['build', '--release', '-p', 'takes-server'], { cwd: root, show: true });
    if (b.error || b.status !== 0) fail('The build failed, so nothing was started. The lines above say why: show them to Claude.');
  }

  // Postgres: `stop` stops it again only when this tool started it.
  if (borrowed) {
    if (!pgRunning()) fail(`Postgres of ${mainRoot} is not running. Start it there first.`);
  } else {
    const was = pgRunning();
    const pg = run(process.execPath, [at.pgTool, 'up'], { cwd: root });
    if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr) || lastLine(pg.stdout)}`);
    if (!was) {
      state.postgres = pgProc();
      save(state);
    }
  }
  if (psql(`SELECT 1 FROM pg_database WHERE datname = '${DB}'`) !== '1') {
    psql(`CREATE DATABASE "${DB}"`);
    console.log(`made the database ${DB}`);
  }

  const settings = serverSettings(port, opts['revana-url']);
  // the key guard must open what this server seals, or nobody could make anything
  const guard = serverTool(settings, ['guard', 'check']);
  if (guard.status !== 0) fail(`The key guard check failed: ${lastLine(guard.stderr) || lastLine(guard.stdout)}`);
  console.log(`key guard ${lastLine(guard.stdout)}`);

  if (!up) {
    if (await listening(port)) fail(`Another program is using port ${port} on this computer. Stop that program, or start with --port <another>.`);
    const { proc, gone, said: log } = launch(serverExe(), ['serve'], { cwd: root, env: settings, logFile: at.log });
    if (!proc) fail(`the server did not start: ${lastLine(log())} (log: ${shown(at.log)})`);
    state.server = proc;
    state.port = port;
    save(state);
    for (let i = 0; i < 100 && !gone() && !(await health(url)); i++) await sleep(300);
    if (gone()) fail(`the server stopped at start: ${lastLine(log())} (log: ${shown(at.log)})`);
  }
  if (!(await health(url))) fail(`the server does not answer on ${url} (log: ${shown(at.log)})`);

  const made = await makePeople(url, settings);
  const google = 'TAKES_GOOGLE_SIGNIN_CLIENT_ID' in settings;
  const keys = psql("SELECT count(*) FROM provider_accounts WHERE provider <> 'flow'", DB);
  console.log(['',
    `The team server is running: ${url}`,
    'It is the real server: it has no fake videos. Leave this computer on while people use the app.',
    made.length ? `Made the sign-in of: ${made.join(', ')}.` : 'The three sign-ins are there already.',
    `The three sign-ins (owner, manager, editor) are in ${shown(at.signIn)}`,
    google
      ? 'Google sign-in and the company\'s Google Drive are ON, with your own Google client.'
      : 'Google sign-in and Google Drive are off: no Google client was found.',
    keys === '0' ? `No API key is stored yet. Store the Revana key: ${ME} key <file with the key>` : `API keys stored: ${keys}.`,
    `App installers for the download page go into ${shown(at.releases)} (node tools/release/release.mjs publish <version> --to that folder).`,
    '',
    `Stop it (nothing is deleted):  ${ME} stop${opts.name === 'team' ? '' : ` --name ${opts.name}`}`,
  ].join('\n'));
}

async function people(opts) {
  const state = readState();
  const url = urlOf(portOf(state, opts));
  if (!isUp(state.server) || !(await health(url))) fail(`The team server is not running. Start it first: ${ME} start`);
  const made = await makePeople(url, serverSettings(portOf(state, opts)));
  console.log(made.length ? `Made the sign-in of: ${made.join(', ')}.` : 'The three sign-ins are there already.');
  console.log(`They are in ${shown(at.signIn)}`);
}

/** The key in a file: the bare key on a line of its own, or a `NAME=value` line (the one named REVANA when there
 *  are several). It is never printed. */
function keyFrom(file) {
  let text;
  try { text = readFileSync(file, 'utf8'); } catch { fail('That file cannot be read. Give the path of the file that holds the key.'); }
  const lines = text.replace(/^﻿/, '').split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith('#'));
  const named = lines.map((l) => /^([A-Za-z_][A-Za-z0-9_]*)\s*[=:]\s*(\S.*)$/.exec(l)).map((m) => (m ? { name: m[1], value: m[2].trim().replace(/^(["'])(.*)\1$/, '$2') } : null));
  let key;
  if (lines.length === 1) key = named[0] ? named[0].value : lines[0];
  else {
    const revana = named.filter((n) => n && /revana/i.test(n.name));
    if (revana.length !== 1) fail('The file has more than one line. Leave one line with the key, or name the line: REVANA_API_KEY=...');
    key = revana[0].value;
  }
  if (!key || /\s/.test(key)) fail('No key was found in that file.');
  return key;
}

/** A server that is not this computer's own: https always, plain http only for this computer (the app's own rule). */
function otherServer(raw) {
  let u;
  try { u = new URL(raw.trim()); } catch { fail('--server needs the address of the server, for example https://203-0-113-7.sslip.io'); }
  const local = ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname);
  if (u.username || u.password || !(u.protocol === 'https:' || (u.protocol === 'http:' && local))) fail('--server must be an https:// address (plain http only for this computer).');
  return u.origin;
}

/** The owner's sign-in for `key`: on this computer's server the owner of sign-in.txt; with --server the first
 *  sign-in of the file named with --sign-in, else of dev-data/cloud/sign-in.txt. The password is never printed. */
function ownerSignIn(opts) {
  if (!opts.server) {
    const owner = PEOPLE[0];
    const password = savedPasswords().get(owner.email);
    if (!password) fail(`The owner's password is not in ${shown(at.signIn)}. Run: ${ME} people`);
    return { email: owner.email, password };
  }
  const file = opts['sign-in'] ? path.resolve(opts['sign-in']) : at.cloudSignIn;
  let text;
  try { text = readFileSync(file, 'utf8'); } catch { fail(`The owner's sign-in for that server is not in ${shown(file)}. Name the file that holds it: --sign-in <file> (two lines: "Email: ..." and "Password: ...").`); }
  const m = /Email:\s*(\S+)\s*\r?\n\s*Password:\s*(\S+)/.exec(text);
  if (!m) fail(`No sign-in was found in ${shown(file)}. It needs two lines: "Email: ..." and "Password: ...".`);
  return { email: m[1], password: m[2] };
}

async function key(opts, plain) {
  if (!plain[0]) fail(`Say which file holds the key: ${ME} key <file>`);
  const label = opts.label ?? 'Revana';
  let url;
  if (opts.server) {
    url = otherServer(opts.server);
    // a server far away answers slower than this computer's own
    if (!(await health(url, 15000))) fail(`The team server does not answer on ${url}.`);
  } else {
    const state = readState();
    url = urlOf(portOf(state, opts));
    if (!isUp(state.server) || !(await health(url))) fail(`The team server is not running. Start it first: ${ME} start`);
  }
  const secret = keyFrom(path.resolve(plain[0]));
  const owner = ownerSignIn(opts);
  const session = await api(url, 'POST', '/v1/sessions', { body: { email: owner.email, password: owner.password, device: 'team.mjs' } });
  if (!session.ok) fail(`Could not sign in as the owner: ${said(session)}`);
  const token = session.json.token;
  try {
    const list = await api(url, 'GET', '/v1/admin/keys', { token });
    if (!list.ok) fail(`The keys could not be read: ${said(list)}`);
    const old = (list.json.keys ?? []).find((k) => k.provider === 'revana' && k.label === label);
    // the same two calls the Keys page makes: a new key, or a new text for the key of that name
    const put = old
      ? await api(url, 'POST', `/v1/admin/keys/${old.id}/key`, { token, body: { key: secret } })
      : await api(url, 'POST', '/v1/admin/keys', { token, body: { provider: 'revana', label, key: secret } });
    if (!put.ok) fail(`The key was not stored: ${said(put)}`);
    console.log(old ? `The key "${label}" has its new text.` : `The key is stored as "${label}" (Manage > Keys shows it).`);
    if (put.json?.last_fault === 'key refused') console.log('The API refused this key. Check the file and run this command again.');
    else if (put.json?.balance_usd != null) console.log('The API took the key: it answered with the balance.');
    else console.log('The API did not answer just now. The key is stored; the server asks again by itself.');
  } finally {
    await api(url, 'DELETE', '/v1/sessions/current', { token });
  }
}

async function stop() {
  const state = readState();
  console.log(`server    ${stopProc(state.server) ? 'stopped' : 'was not running'}`);
  let kept = {};
  if (borrowed) {
    console.log(`postgres  left running: it belongs to ${mainRoot}`);
  } else if (!pgRunning()) {
    console.log('postgres  was not running');
  } else if (!isUp(state.postgres)) {
    console.log('postgres  left running: this tool did not start it');
  } else {
    const others = othersRunning(path.basename(at.home));
    const busy = psql(`SELECT count(*) FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND backend_type = 'client backend' AND datname IS DISTINCT FROM '${DB}'`) !== '0';
    if (others.length || busy) {
      console.log(`postgres  left running: ${others.length ? `${others.join(' and ')} use${others.length > 1 ? '' : 's'} it` : 'something else is using it now'} (run this stop again later)`);
      kept = { postgres: state.postgres };
    } else {
      const r = run(process.execPath, [at.pgTool, 'stop'], { cwd: root });
      if (r.status !== 0) fail(`Postgres did not stop: ${lastLine(r.stderr)}`);
      console.log('postgres  stopped');
    }
  }
  save({ ...kept, ...(state.port ? { port: state.port } : {}) });
  console.log(`Nothing was deleted: the team's data and the sign-ins stay in ${shown(at.home)} for the next start.`);
}

async function status(opts) {
  const state = readState();
  const url = urlOf(portOf(state, opts));
  const up = isUp(state.server);
  const pg = pgRunning();
  console.log(`postgres  ${pg ? `running on 127.0.0.1:${PG.port}${isUp(state.postgres) ? ' (started by this tool)' : ' (not started by this tool)'}` : 'stopped'}`);
  console.log(`server    ${up ? `running (pid ${state.server.pid}), ${url} ${(await health(url)) ? 'answers' : 'does not answer'}` : 'stopped'}`);
  if (pg && psql(`SELECT 1 FROM pg_database WHERE datname = '${DB}'`) === '1') {
    // before its first start the database has no tables yet
    if (psql("SELECT to_regclass('public.users') IS NOT NULL", DB) === 't') {
      console.log(`people    ${psql('SELECT count(*) FROM users', DB)} (the three sign-ins: ${existsSync(at.signIn) ? shown(at.signIn) : 'not made yet'})`);
      console.log(`API keys  ${psql("SELECT count(*) FROM provider_accounts WHERE provider <> 'flow'", DB)}`);
    }
  } else if (pg) {
    console.log(`database  ${DB} is not made yet`);
  }
}

try {
  const { command, opts, plain } = parse(process.argv.slice(2));
  setUp(opts);
  const commands = { start: () => start(opts), stop, status: () => status(opts), people: () => people(opts), key: () => key(opts, plain) };
  if (!Object.hasOwn(commands, command)) fail(`usage: ${ME} [start|stop|status|people|key <file> [--server <https address>]] [--name <n>] [--port <p>]`);
  if ((opts.server || opts['sign-in']) && command !== 'key') fail('--server and --sign-in belong to the command key only.');
  await commands[command]();
} catch (e) {
  console.error(e instanceof Fail ? e.message : `unexpected error: ${e.message}`);
  process.exit(1);
}
