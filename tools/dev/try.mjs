// Try version 2 by yourself on this computer: the whole app with fake, free videos, apart from everything real.
//   node tools/dev/try.mjs                  start (the same as: node tools/dev/try.mjs start)
//   node tools/dev/try.mjs stop             stops what this tool started, and nothing else
//   node tools/dev/try.mjs status
//   node tools/dev/try.mjs window <name>    another app window as another person (its own data folder)
// start: builds what changed (the debug server, stand-in, app and `takes`), starts the project's Postgres when it is
// not running, then the stand-in (127.0.0.1:8798, files 8799), the key guard (127.0.0.1:8796: the same
// guard/worker.js that runs on Cloudflare; the app's requests to the stand-in go through it, with a sealed key and
// never the key itself) and the team server (http://127.0.0.1:8797, database
// takes_try), makes the first owner account, makes sure a page server answers on port 1420 (the debug app loads its
// pages there; one that already runs is used and never stopped) and opens the app on its own data folder
// (dev-data/try/owner). No provider is ever called: a key added in the app goes to the stand-in (TAKES_REVANA_URL,
// TAKES_KIE_URL, TAKES_KIE_UPLOAD_URL). Everything it writes is under dev-data/try (never in git), and it deletes
// nothing. The sandbox (sandbox.mjs: ports 8787 to 8789, database takes_sandbox) is another thing and is left alone.
// So is the team server (team.mjs: port 8787, database takes_team): while it runs, `stop` here leaves Postgres running.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes, randomInt } from 'node:crypto';
import { closeSync, existsSync, fstatSync, mkdirSync, openSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { STANDIN, devDatabaseUrl, flowEnv, serverEnv } from './lib.mjs';
import { GUARD_SCRIPT, guardAnswers, guardSettings, newGuardKey } from './guard.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const DB = 'takes_try';
const SERVER = { listen: '127.0.0.1:8797', url: 'http://127.0.0.1:8797' };
const FAKE = { api: '127.0.0.1:8798', files: '127.0.0.1:8799' };
// the key guard of this tool: it runs on this computer, one port below the server
const GUARD = { port: 8796, url: 'http://127.0.0.1:8796' };
const PAGES_PORT = 1420;
const OWNER = { email: 'owner@try.test', name: 'Owner' };
// the whole path, so a line this tool prints can be pasted into a terminal in any folder
const ME = `node "${fileURLToPath(import.meta.url)}"`;

const home = path.join(root, 'dev-data', 'try');
const at = {
  state: path.join(home, 'pids.json'),
  signIn: path.join(home, 'sign-in.txt'),
  google: path.join(home, 'google.txt'),
  masterKey: path.join(home, 'server', 'master.key'),
  guardKey: path.join(home, 'server', 'guard.key'),
  media: path.join(home, 'server', 'media'),
  logs: path.join(home, 'logs'),
  samples: path.join(root, 'dev-data', 'samples', 'samples.json'),
};
const log = (name) => path.join(at.logs, `${name}.log`);
const shown = (file) => path.relative(root, file);
const pgp = pgPaths(root);
const pgTool = path.join(root, 'tools', 'pg', 'pg.mjs');
const exe = (name) => path.join(root, 'target', 'debug', `${name}.exe`);

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';
// The server refuses a database whose migrations were changed after it was made (stack.mjs says the same of its own).
const oldDatabase = (said) => (/checksum|previously applied but has been modified|was previously applied/i.test(said)
  ? ` The test database ${DB} was made by older code that has changed since. Ask Claude to move it aside, then start again.`
  : '');

// A program started here gets no TAKES_* setting from the terminal it was started in: only what is given here.
const cleanEnv = () => Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^TAKES_/i.test(k)));

function run(file, args, { env = {}, show = false } = {}) {
  const r = spawnSync(file, args, { cwd: root, encoding: 'utf8', env: { ...cleanEnv(), ...env }, stdio: show ? 'inherit' : 'pipe', windowsHide: !show });
  if (r.error) fail(`could not run ${path.basename(file)}: ${r.error.message}`);
  return r;
}

// ---------- what this tool started ----------

// dev-data/try/pids.json: { postgres, standin, server, pages, windows: { <name>: ... } }. A started program is kept as
// { pid, name, started }: a PID alone can be handed to another program later, a PID with its start time cannot.
function readState() {
  try { return JSON.parse(readFileSync(at.state, 'utf8')); } catch { return {}; }
}
function save(state) {
  mkdirSync(home, { recursive: true });
  writeFileSync(at.state, `${JSON.stringify(state, null, 2)}\n`);
}

/** The name and start time of each of `pids` that is running now (one PowerShell call). */
function look(pids) {
  const found = new Map();
  if (!pids.length) return found;
  const r = run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
    `Get-Process -Id ${pids.join(',')} -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1} {2}' -f $_.Id, $_.StartTime.ToFileTimeUtc(), $_.ProcessName }`]);
  for (const line of r.stdout.split(/\r?\n/)) {
    const [pid, started, ...name] = line.trim().split(' ');
    if (started) found.set(Number(pid), { pid: Number(pid), name: name.join(' '), started });
  }
  return found;
}

/** Those of `procs` that still run and are still the very programs started here. Only these are ever stopped. */
function alive(procs) {
  const list = procs.filter((p) => p && Number.isInteger(p.pid));
  const now = look(list.map((p) => p.pid));
  return list.filter((p) => now.get(p.pid)?.started === p.started && now.get(p.pid)?.name === p.name);
}
const isUp = (proc) => alive([proc]).length === 1;

/** Starts a program that keeps running after this tool ends. Its output is added to `logFile`; `said()` is what this
 *  start wrote there. */
function launch(file, args, { env = {}, logFile, hide = true }) {
  mkdirSync(at.logs, { recursive: true });
  const fd = openSync(logFile, 'a');
  const from = fstatSync(fd).size;
  const child = spawn(file, args, { cwd: root, env: { ...cleanEnv(), ...env }, detached: true, windowsHide: hide, stdio: ['ignore', fd, fd] });
  child.on('error', () => {});
  child.unref();
  closeSync(fd);
  const said = () => { try { return readFileSync(logFile).subarray(from).toString('utf8'); } catch { return ''; } };
  const proc = child.pid ? look([child.pid]).get(child.pid) : null;
  if (!proc) fail(`${path.basename(file)} did not start: ${lastLine(said())} (log: ${shown(logFile)})`);
  return { proc, said, gone: () => child.exitCode !== null || child.signalCode !== null };
}

/** Stops one program started here: by its PID, and only while it is still that program. `ask` closes a window like a
 *  click on its X instead. */
function stopProc(proc, { ask = false } = {}) {
  if (!isUp(proc)) return false;
  run('taskkill', ['/PID', String(proc.pid), ...(ask ? [] : ['/F'])]);
  return true;
}

// ---------- Postgres, the server, the stand-in ----------

// The admin password reaches psql through the environment, never the command line and never the output.
function psql(sql, db = 'postgres') {
  const r = run(path.join(pgp.bin, 'psql.exe'), ['-h', '127.0.0.1', '-p', String(PG.port), '-U', PG.user, '-d', db, '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1', '-c', sql],
    { env: { PGPASSWORD: readFileSync(pgp.password, 'utf8').trim() } });
  if (r.status !== 0) fail(`psql failed: ${lastLine(r.stderr)}`);
  return r.stdout.trim();
}
const pgRunning = () => run(process.execPath, [pgTool, 'status']).stdout.startsWith('running');

/** The running Postgres as a started program (its PID is the first line of its postmaster.pid), or null. */
function pgProc() {
  try {
    const pid = Number(readFileSync(path.join(pgp.data, 'postmaster.pid'), 'utf8').split(/\r?\n/)[0]);
    return look([pid]).get(pid) ?? null;
  } catch { return null; }
}

/** The team servers on this computer that run now (team.mjs keeps each in dev-data/<name>/team-server.json). They
 *  use the same Postgres: while one runs, `stop` leaves Postgres running. */
function teamServers() {
  const data = path.join(root, 'dev-data');
  const names = [];
  for (const dir of existsSync(data) ? readdirSync(data) : []) {
    try {
      if (isUp(JSON.parse(readFileSync(path.join(data, dir, 'team-server.json'), 'utf8')).server)) names.push(dir);
    } catch { /* no team server of that name */ }
  }
  return names;
}

async function health() {
  try { return (await fetch(`${SERVER.url}/v1/health`, { signal: AbortSignal.timeout(1500) })).ok; } catch { return false; }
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

/** The server's settings: the dev stack's, on this tool's own port, database, master key and media folder, with every
 *  provider address at the stand-in. */
function serverSettings() {
  const adminUrl = readAdminUrl(root);
  if (!adminUrl) fail('no Postgres admin URL. Run: node tools/pg/pg.mjs up');
  mkdirSync(at.media, { recursive: true });
  if (!existsSync(at.masterKey)) writeFileSync(at.masterKey, randomBytes(32).toString('base64'));
  const fake = `http://${FAKE.api}`;
  return {
    ...serverEnv(root, devDatabaseUrl(adminUrl, DB), readFileSync(at.masterKey, 'utf8').trim()),
    TAKES_LISTEN: SERVER.listen,
    TAKES_PUBLIC_URL: SERVER.url,
    TAKES_MEDIA_DIR: at.media,
    TAKES_REVANA_URL: fake,
    TAKES_KIE_URL: fake,
    TAKES_KIE_UPLOAD_URL: fake,
    TAKES_BUDGET_TZ: Intl.DateTimeFormat().resolvedOptions().timeZone,
    ...googleClient(),
  };
}

const GOOGLE_NOTE = [
  '# To try Google sign-in and "Send to Drive" in the test app with the real Google:',
  '# paste the two values of your Google client (type "Desktop app") after the colons, save this file,',
  '# then stop the test app and start it again. Leave them empty and the test app has no Google part.',
  'Client ID:',
  'Client secret:',
  '',
].join('\r\n');

/** The owner's own Google client for the test app, from dev-data/try/google.txt (made empty when it is missing): the
 *  test server then offers Google sign-in, and the company's Google Drive (the owner connects the company's Google
 *  account once: Settings > Company Google Drive), both with the REAL Google. Nothing of it is printed, and it reaches
 *  only the test server's settings. Empty or missing: no Google part in the test app. */
function googleClient() {
  if (!existsSync(at.google)) {
    mkdirSync(home, { recursive: true });
    writeFileSync(at.google, GOOGLE_NOTE);
  }
  try {
    const text = readFileSync(at.google, 'utf8');
    const value = (name) => new RegExp(`^[ \\t]*${name}[ \\t]*[:=][ \\t]*(\\S+)[ \\t]*$`, 'mi').exec(text)?.[1];
    const id = value('Client ID');
    const secret = value('Client secret');
    return id && secret ? { TAKES_GOOGLE_SIGNIN_CLIENT_ID: id, TAKES_GOOGLE_SIGNIN_CLIENT_SECRET: secret } : {};
  } catch { return {}; }
}

/** The secret the test server and its key guard share. It is made anew when neither of the two runs (`fresh`), and
 *  kept in a file so that one of them can be started again beside the other. Never printed. */
function guardKey(fresh) {
  if (fresh || !existsSync(at.guardKey)) {
    mkdirSync(path.dirname(at.guardKey), { recursive: true });
    writeFileSync(at.guardKey, newGuardKey());
  }
  return readFileSync(at.guardKey, 'utf8').trim();
}

/** The owner's test password: the one in dev-data/try/sign-in.txt, or null. */
function savedPassword() {
  try { return /^Password:\s*(\S+)/m.exec(readFileSync(at.signIn, 'utf8'))?.[1] ?? null; } catch { return null; }
}

/** Makes the first owner account of a new database. Its sign-in is kept in a file on this computer only. */
function firstOwner(settings) {
  if (psql('SELECT count(*) FROM users', DB) !== '0') return;
  let password = savedPassword();
  if (!password) {
    const letters = 'abcdefghjkmnpqrstuvwxyz23456789';
    password = [0, 1, 2].map(() => Array.from({ length: 4 }, () => letters[randomInt(letters.length)]).join('')).join('-');
    writeFileSync(at.signIn, [
      `The test sign-in of "${ME}" (fake videos, this computer only).`,
      `Server address: ${SERVER.url}`,
      `Email: ${OWNER.email}`,
      `Password: ${password}`,
      '',
    ].join('\r\n'));
  }
  const r = run(exe('takes-server'), ['admin', 'create', '--email', OWNER.email, '--name', OWNER.name], { env: { ...settings, TAKES_ADMIN_PASSWORD: password } });
  if (r.status !== 0) fail(`the owner account could not be made: ${lastLine(r.stderr)}`);
}

// ---------- the app windows ----------

const dataOf = (name) => path.join(home, name);

/** True when the app of this data folder has a saved sign-in (its settings.json names the person; it holds no secret). */
function signedIn(name) {
  try { return Boolean(JSON.parse(readFileSync(path.join(dataOf(name), 'settings.json'), 'utf8')).user); } catch { return false; }
}

/** Opens the app as `name`, unless that window is open. Its own data folder, web view profile and downloads folder: two
 *  windows are two people, and a download never lands in the real Downloads folder. */
async function openWindow(state, name) {
  if (isUp(state.windows?.[name])) return false;
  const data = dataOf(name);
  mkdirSync(data, { recursive: true });
  const { proc, gone, said } = launch(exe('takes-app'), ['--server', SERVER.url, '--data', data, '--downloads', path.join(data, 'downloads')],
    // TAKES_CONFIG_DIR and TAKES_KEYCHAIN_SERVICE: Connect Claude in a test window signs `takes` in under this folder
    // and its own keychain name, so the person's own `takes` sign-in is never replaced by a test one
    // flowEnv: the Google Flow helper and its extension, when the helper is built in this checkout
    { env: { WEBVIEW2_USER_DATA_FOLDER: path.join(data, 'webview'), TAKES_CONFIG_DIR: path.join(data, 'takes'), TAKES_KEYCHAIN_SERVICE: 'takes-try', ...flowEnv(root, existsSync) },
      logFile: log(`window-${name}`), hide: false });
  state.windows = { ...state.windows, [name]: proc };
  save(state);
  await sleep(2000);
  if (gone()) fail(`the app closed at once: ${lastLine(said())}`);
  return true;
}

// ---------- the commands ----------

async function start() {
  const state = readState();
  const live = alive([state.server, state.standin, state.guard, ...Object.values(state.windows ?? {})]);
  if (live.length > 0) {
    console.log(`Already running, so nothing is built again. (For the newest code: ${ME} stop, then start again.)`);
  } else {
    console.log('Building what changed (a few seconds when nothing did, some minutes after a big change) ...');
    const b = run('cargo', ['build', '-p', 'takes-server', '-p', 'takes-standin', '-p', 'takes-app', '-p', 'takes-cli'], { show: true });
    if (b.status !== 0) fail('The build failed, so nothing was started. The lines above say why: show them to Claude. (If the sandbox is running, stop it first with node tools/dev/sandbox.mjs stop: a running program cannot be replaced.)');
  }

  // Postgres: `stop` stops it again only when this tool started it (kept with its PID and start time, like the rest).
  const pgWas = pgRunning();
  const pg = run(process.execPath, [pgTool, 'up']);
  if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr) || lastLine(pg.stdout)}`);
  if (!pgWas) {
    state.postgres = pgProc();
    save(state);
  }
  if (psql(`SELECT 1 FROM pg_database WHERE datname = '${DB}'`) !== '1') {
    psql(`CREATE DATABASE "${DB}"`);
    console.log(`made the database ${DB}`);
  }
  const settings = serverSettings();
  const sharedKey = guardKey(!live.includes(state.server) && !live.includes(state.guard));
  Object.assign(settings, guardSettings(GUARD.url, sharedKey));

  // A port that another program holds is never shared: its answers would be taken for this tool's own server.
  const free = async (address) => {
    const port = Number(address.split(':').pop());
    if (await listening(port)) fail(`Another program is using port ${port} on this computer. Stop that program, then start again.`);
  };
  let standin = null;
  if (!live.includes(state.standin)) {
    if (!existsSync(at.samples)) fail('no sample clips. Run: node tools/sample-media/make.mjs --out dev-data/samples');
    await free(FAKE.api);
    await free(FAKE.files);
    // Revana's own list of models, when a copy of it is here: the stand-in answers its list with it and plays every
    // model in it (else it has a small list of its own). The real Revana key never goes into the try app.
    const catalogue = path.join(root, 'dev-data', 'revana', 'models.json');
    const listArgs = existsSync(catalogue) ? ['--catalogue', catalogue] : [];
    standin = launch(exe('takes-standin'), ['--samples', at.samples, '--api', FAKE.api, '--files', FAKE.files, '--job-ms', '8000', '--key', STANDIN.key, ...listArgs], { logFile: log('standin') });
    state.standin = standin.proc;
    save(state);
  }
  let guard = null;
  if (!live.includes(state.guard)) {
    await free(`127.0.0.1:${GUARD.port}`);
    guard = launch(process.execPath, [GUARD_SCRIPT, '--port', String(GUARD.port)], { env: { GUARD_KEY: sharedKey }, logFile: log('guard') });
    state.guard = guard.proc;
    save(state);
  }
  if (!live.includes(state.server)) {
    await free(SERVER.listen);
    const { proc, gone, said } = launch(exe('takes-server'), ['serve'], { env: settings, logFile: log('server') });
    state.server = proc;
    save(state);
    for (let i = 0; i < 100 && !gone() && !(await health()); i++) await sleep(300);
    if (gone()) fail(`the server stopped at start: ${lastLine(said())}.${oldDatabase(said())} (log: ${shown(log('server'))})`);
  }
  if (!(await health())) fail(`the server does not answer on ${SERVER.url} (log: ${shown(log('server'))})`);
  if (standin?.gone()) fail(`the stand-in stopped at start: ${lastLine(standin.said())} (log: ${shown(log('standin'))})`);
  for (let i = 0; i < 50 && !guard?.gone() && !(await guardAnswers(GUARD.url)); i++) await sleep(200);
  if (guard?.gone() || !(await guardAnswers(GUARD.url))) fail(`the key guard does not answer on ${GUARD.url} (log: ${shown(log('guard'))})`);
  firstOwner(settings);

  // The pages of the debug app. A page server that already answers is used as it is, and is never stopped by this tool.
  if (!(await listening(PAGES_PORT))) {
    const vite = path.join(root, 'app', 'node_modules', 'vite', 'bin', 'vite.js');
    if (!existsSync(vite)) fail('the page server is not installed. Run once, in the folder app: npm install');
    const { proc, gone, said } = launch(process.execPath, [vite, path.join(root, 'app'), '--port', String(PAGES_PORT), '--strictPort'], { logFile: log('pages') });
    state.pages = proc;
    save(state);
    for (let i = 0; i < 200 && !gone() && !(await listening(PAGES_PORT)); i++) await sleep(300);
    if (gone()) fail(`the page server stopped at start: ${lastLine(said())} (log: ${shown(log('pages'))})`);
    if (!(await listening(PAGES_PORT))) fail(`the page server does not answer on port ${PAGES_PORT} (log: ${shown(log('pages'))})`);
  }

  const opened = await openWindow(state, 'owner');
  const password = savedPassword();
  const steps = [];
  if (!signedIn('owner')) {
    steps.push(['Sign in there (the server address is already filled in):',
      `    Email      ${OWNER.email}`,
      `    Password   ${password ?? `the one you chose (the file ${shown(at.signIn)} is gone)`}`,
      ...(password ? [`It is also kept in ${shown(at.signIn)}. Next time you are still signed in.`] : [])]);
  }
  if (psql('SELECT count(*) FROM provider_accounts', DB) === '0') {
    steps.push(['Add the test key, once:  Manage > Keys > Add key',
      `    API: Revana     Label: any name     Key: ${STANDIN.key}`]);
  }
  steps.push(['Make a video:  Projects > New project, open it, write a prompt, Generate.',
    'It counts up for some seconds and becomes a clip of coloured stripes.']);
  const numbered = steps.length > 1;
  console.log(['',
    opened ? 'The test app is open: a new window named Tavio Generator.' : 'The test app was already open: look for the window named Tavio Generator.',
    'Its videos are fake and free. Nothing real is used: not the installed app, not the real server, no real key.',
    'TAKES_GOOGLE_SIGNIN_CLIENT_ID' in settings
      ? 'Google sign-in and Google Drive are ON, with your own Google client: these two use the real Google.\n'
        + 'For Drive, connect the company\'s Google account once: Settings > Company Google Drive > Connect.'
      : `Google sign-in and Google Drive are off. To try them: put your Google client's two values into ${shown(at.google)}.`,
    '',
    ...(signedIn('owner') ? ['You are still signed in, and your test projects are there.',
      `(If it ever asks: Email ${OWNER.email}, and the password is in ${shown(at.signIn)})`, ''] : []),
    ...steps.flatMap(([first, ...more], i) => [numbered ? `${i + 1}. ${first}` : first, ...more.map((line) => (numbered ? `   ${line}` : line))]),
    '',
    `Another person in a second window:   ${ME} window editor`,
    `Stop (your test projects stay):       ${ME} stop`,
  ].join('\n'));
}

async function windowFor(args) {
  // lower case: "Editor" and "editor" are one folder on this disk, so they are one person
  const name = (args[0] ?? 'editor').replace(/[^A-Za-z0-9 _-]/g, '').trim().toLowerCase() || 'editor';
  if (['server', 'logs'].includes(name)) fail(`"${name}" is a folder of this tool. Pick another name.`);
  const state = readState();
  if (!isUp(state.server) || !(await health())) fail(`The test server is not running. Start first: ${ME}`);
  if (!(await openWindow(state, name))) {
    console.log(`The window of "${name}" is already open.`);
    return;
  }
  const lines = [`Opened a window as "${name}" (its data: ${shown(dataOf(name))}).`];
  if (signedIn(name)) {
    lines.push('This person is still signed in.');
  } else if (name === 'owner') {
    lines.push(`Sign in with Email ${OWNER.email}; the password is in ${shown(at.signIn)}`);
  } else {
    lines.push('It shows the sign-in screen. To let this person in:');
    lines.push('  1. In the owner\'s window: Manage > People > Invite. Make the invite and copy the link out of the message.');
    lines.push('  2. In the new window: "Join with an invite link", paste the link, choose a password.');
  }
  console.log(lines.join('\n'));
}

async function stop() {
  const state = readState();
  const windows = Object.entries(state.windows ?? {});
  // a window is asked to close like a click on its X; one that stays is stopped by its PID
  const asked = windows.filter(([, proc]) => stopProc(proc, { ask: true }));
  for (let i = 0; i < 10 && alive(asked.map(([, proc]) => proc)).length > 0; i++) await sleep(500);
  for (const [, proc] of asked) stopProc(proc);
  console.log(`windows   ${asked.length ? `closed: ${asked.map(([name]) => name).join(', ')}` : 'none was open'}`);
  console.log(`server    ${stopProc(state.server) ? 'stopped' : 'was not running'}`);
  console.log(`stand-in  ${stopProc(state.standin) ? 'stopped' : 'was not running'}`);
  console.log(`key guard ${stopProc(state.guard) ? 'stopped' : 'was not running'}`);
  if (stopProc(state.pages)) console.log('pages     stopped');
  else console.log(`pages     ${(await listening(PAGES_PORT)) ? `left alone: the page server on port ${PAGES_PORT} was not started by this tool` : 'was not running'}`);
  let kept = {};
  if (!pgRunning()) {
    console.log('postgres  was not running');
  } else if (!isUp(state.postgres)) {
    console.log('postgres  left running: this tool did not start it');
  } else if (teamServers().length > 0) {
    console.log(`postgres  left running: the team server uses it (stop that first: node tools/dev/team.mjs stop, then run "${ME} stop" again)`);
    kept = { postgres: state.postgres };
  } else if (psql(`SELECT count(*) FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND backend_type = 'client backend' AND datname IS DISTINCT FROM '${DB}'`) !== '0') {
    console.log(`postgres  left running: something else is using it now (run "${ME} stop" again later)`);
    kept = { postgres: state.postgres };
  } else {
    const r = run(process.execPath, [pgTool, 'stop']);
    if (r.status !== 0) fail(`Postgres did not stop: ${lastLine(r.stderr)}`);
    console.log('postgres  stopped');
  }
  save(kept);
  console.log(`Nothing was deleted: your test projects and your sign-in stay in ${shown(home)} for the next start.`);
}

async function status() {
  const state = readState();
  const windows = Object.entries(state.windows ?? {});
  const live = alive([state.postgres, state.server, state.standin, state.guard, state.pages, ...windows.map(([, proc]) => proc)]);
  const up = (proc) => (live.includes(proc) ? `running (pid ${proc.pid})` : 'stopped');
  console.log(`postgres  ${pgRunning() ? `running on 127.0.0.1:${PG.port}${live.includes(state.postgres) ? ' (started by this tool)' : ' (not started by this tool)'}` : 'stopped'}`);
  console.log(`server    ${up(state.server)}${live.includes(state.server) ? `, ${SERVER.url} ${(await health()) ? 'answers' : 'does not answer'}` : ''}`);
  console.log(`stand-in  ${up(state.standin)}`);
  console.log(`key guard ${up(state.guard)}${live.includes(state.guard) ? `, ${GUARD.url} ${(await guardAnswers(GUARD.url)) ? 'answers' : 'does not answer'}` : ''}`);
  console.log(`pages     ${live.includes(state.pages) ? up(state.pages) : (await listening(PAGES_PORT)) ? `port ${PAGES_PORT} is answered by a page server this tool did not start` : 'stopped'}`);
  const open = windows.filter(([, proc]) => live.includes(proc));
  console.log(`windows   ${open.length ? open.map(([name, proc]) => `${name} (pid ${proc.pid})`).join(', ') : 'none open'}`);
}

try {
  const [command = 'start', ...rest] = process.argv.slice(2);
  const commands = { start, stop, status, window: () => windowFor(rest) };
  if (!Object.hasOwn(commands, command)) fail(`usage: ${ME} [start|stop|status|window <name>]`);
  await commands[command]();
} catch (e) {
  console.error(e instanceof Fail ? e.message : `unexpected error: ${e.message}`);
  process.exit(1);
}
