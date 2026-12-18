// The development stack on this computer. Run from the repository root:
//   node tools/dev/stack.mjs <up|down|status|drive-connect> [--job-ms <n>] [--database <name>] [--drive]
// up: Postgres, the database, the master key, the provider stand-in, the key guard and `takes-server serve`, all on
// 127.0.0.1.
// Since making moved to the laptop (docs/v2/LAPTOP.md) the server sends nothing to the stand-in for a generation: each
// app does, through the key guard (guard.mjs on port 8786: the same guard/worker.js that runs on Cloudflare), with a
// sealed key the server hands it and never the key itself (the server says `local_ok` because these addresses are
// local). The server gets no ffmpeg and no worker setting; `--job-ms` is the stand-in's own (how long its fake jobs
// take).
// down: stops exactly the three processes `up` recorded, then Postgres. Nothing else is touched.
// --drive (with up): passes the old Drive archive's Google client (dev-data/live/.env) and its test folder to the
// server. The server's archive is switched off for good, so this changes nothing a running server does.
// drive-connect: gone. The company's Google Drive is connected by the owner in the app (Settings > Company Google
// Drive), with the Google client people sign in with; the command only says so.
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { paths as pgPaths, PG, readAdminUrl } from '../pg/lib.mjs';
import { DRIVE_TEST_ROOT, STANDIN, SERVER, devDatabaseUrl, driveEnv, flowEnv, parseArgs, providerSetup, serverEnv, stackPaths } from './lib.mjs';
import { GUARD_SCRIPT, guardAnswers, guardSettings, newGuardKey } from './guard.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const sp = stackPaths(root);
const pgp = pgPaths(root);
const pgTool = path.join(root, 'tools', 'pg', 'pg.mjs');
const exe = (name) => path.join(root, 'target', 'debug', `${name}.exe`);
const IMAGE = { server: 'takes-server.exe', standin: 'takes-standin.exe', guard: path.basename(process.execPath) };
// the key guard of this stack: it runs on this computer, one port below the server
const GUARD = { port: 8786, url: 'http://127.0.0.1:8786', log: path.join(sp.stack, 'guard.log') };

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function run(file, args, { env, cwd = root } = {}) {
  const r = spawnSync(file, args, { cwd, encoding: 'utf8', env: env ? { ...process.env, ...env } : process.env });
  if (r.error) fail(`could not run ${path.basename(file)}: ${r.error.message}`);
  return r;
}
const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';

// Is `pid` alive and really the image we started? (A recycled PID must never be stopped.)
function aliveAs(pid, image) {
  if (!pid) return false;
  const r = run('tasklist', ['/FI', `PID eq ${pid}`, '/FO', 'CSV', '/NH']);
  return r.status === 0 && r.stdout.toLowerCase().includes(`"${image.toLowerCase()}"`);
}

function readPids() {
  try { return JSON.parse(readFileSync(sp.pids, 'utf8')); } catch { return null; }
}

// The admin password reaches psql through the environment, never the command line and never the output.
function psql(sql, db = 'postgres') {
  const password = readFileSync(pgp.password, 'utf8').trim();
  const r = run(path.join(pgp.bin, 'psql.exe'), ['-h', '127.0.0.1', '-p', String(PG.port), '-U', PG.user, '-d', db, '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1', '-c', sql], { env: { PGPASSWORD: password } });
  if (r.status !== 0) fail(`psql failed: ${lastLine(r.stderr)}`);
  return r.stdout.trim();
}

async function health() {
  try {
    const res = await fetch(`${SERVER.url}/v1/health`, { signal: AbortSignal.timeout(1500) });
    return res.ok;
  } catch { return false; }
}

function cargoBuild() {
  console.log('building takes-server and takes-standin');
  const r = run('cargo', ['build', '-p', 'takes-server', '-p', 'takes-standin']);
  if (r.status !== 0) fail(`build failed: ${lastLine(r.stderr)}`);
}

function launch(file, args, env, logFile) {
  const fd = openSync(logFile, 'w');
  const child = spawn(file, args, { cwd: root, env: { ...process.env, ...env }, detached: true, windowsHide: true, stdio: ['ignore', fd, fd] });
  child.unref();
  closeSync(fd);
  return child;
}

const migrationHint = (log) => (/checksum|previously applied but has been modified|was previously applied/i.test(log)
  ? ' The database was made by an older migration: drop it, or start again with --database <a new name>.'
  : '');

async function up({ jobMs, database, drive }) {
  const existing = readPids();
  if (existing && (aliveAs(existing.server, IMAGE.server) || aliveAs(existing.standin, IMAGE.standin) || aliveAs(existing.guard, IMAGE.guard))) {
    fail('the stack is already running (see: node tools/dev/stack.mjs status). Stop it first with: node tools/dev/stack.mjs down');
  }
  const pg = run('node', [pgTool, 'up']);
  if (pg.status !== 0) fail(`Postgres did not start: ${lastLine(pg.stderr) || lastLine(pg.stdout)}`);
  const adminUrl = readAdminUrl(root);
  if (!adminUrl) fail('no Postgres admin URL. Run: node tools/pg/pg.mjs up');
  if (psql(`SELECT 1 FROM pg_database WHERE datname = '${database}'`) !== '1') {
    psql(`CREATE DATABASE "${database}"`);
    console.log(`created database ${database}`);
  }
  mkdirSync(sp.serverDir, { recursive: true });
  mkdirSync(sp.stack, { recursive: true });
  if (!existsSync(sp.masterKey)) writeFileSync(sp.masterKey, randomBytes(32).toString('base64'));
  const env = serverEnv(root, devDatabaseUrl(adminUrl, database), readFileSync(sp.masterKey, 'utf8').trim());
  if (drive) {
    const keyFile = path.join(root, 'dev-data', 'live', '.env');
    if (!existsSync(keyFile)) fail('--drive needs dev-data/live/.env with TAKES_GOOGLE_CLIENT_ID and TAKES_GOOGLE_CLIENT_SECRET');
    Object.assign(env, driveEnv(readFileSync(keyFile, 'utf8')));
  }
  if (!existsSync(sp.samples)) fail('no sample clips. Run: node tools/sample-media/make.mjs --out dev-data/samples');

  cargoBuild();
  // Revana's own list of models, when a copy of it is here (dev-data/revana/models.json): the stand-in answers its
  // list with it and plays every model in it. Without the file it has a small list of its own. The real Revana key
  // never goes into this stack: everything made here is made by the stand-in and costs nothing.
  const catalogue = path.join(root, 'dev-data', 'revana', 'models.json');
  const standinArgs = ['--samples', sp.samples, ...(jobMs ? ['--job-ms', String(jobMs)] : []), ...(existsSync(catalogue) ? ['--catalogue', catalogue] : [])];
  const standin = launch(exe('takes-standin'), standinArgs, {}, sp.standinLog);
  // the key guard and the server share a secret that is made anew for every start and lives in their memory only
  const guardKey = newGuardKey();
  const guard = launch(process.execPath, [GUARD_SCRIPT, '--port', String(GUARD.port)], { GUARD_KEY: guardKey }, GUARD.log);
  Object.assign(env, guardSettings(GUARD.url, guardKey));
  const server = launch(exe('takes-server'), ['serve'], env, sp.serverLog);
  writeFileSync(sp.pids, JSON.stringify({ standin: standin.pid, server: server.pid, guard: guard.pid, database }));
  let exited = false;
  server.on('exit', () => { exited = true; });
  for (let i = 0; i < 100 && !(await health()); i++) {
    if (exited) {
      const log = readFileSync(sp.serverLog, 'utf8');
      fail(`takes-server stopped at start: ${lastLine(log)}.${migrationHint(log)} (log: ${sp.serverLog})`);
    }
    await sleep(300);
  }
  if (!(await health())) fail(`takes-server did not answer on ${SERVER.url} (log: ${sp.serverLog})`);
  if (!(await guardAnswers(GUARD.url))) fail(`the key guard did not answer on ${GUARD.url} (log: ${GUARD.log})`);

  if (psql('SELECT count(*) FROM provider_accounts', database) === '0') {
    const cli = (args, extra = {}) => {
      const r = run(exe('takes-server'), args, { env: { ...env, ...extra } });
      if (r.status !== 0) fail(`takes-server ${args.slice(0, 2).join(' ')} failed: ${lastLine(r.stderr)}`);
    };
    for (const args of providerSetup(STANDIN.api)) cli(args, { TAKES_PROVIDER_KEY: STANDIN.key });
    console.log(`added the stand-in accounts (revana first, kie as the fallback) and routed ${STANDIN.model}`);
  }
  console.log(`server    ${SERVER.url}  (database ${database})`);
  console.log(`stand-in  ${STANDIN.api}  (files ${STANDIN.files})`);
  console.log(`key guard ${GUARD.url}  (every app's requests to the stand-in go through it)`);
  console.log(`postgres  127.0.0.1:${PG.port}`);
  console.log(`logs      ${sp.stack}`);
  // the stack starts no app window; whoever starts one gives it the Google Flow helper with these two settings
  const flow = flowEnv(root, existsSync);
  if (flow.TAKES_FLOW_HELPER) console.log(`google flow  start the app with TAKES_FLOW_HELPER=${flow.TAKES_FLOW_HELPER} and TAKES_FLOW_EXTENSION=${flow.TAKES_FLOW_EXTENSION}`);
  else console.log('google flow  the helper is not built here (node flow/build.mjs): the app will say it is missing');
  if (drive) console.log(`drive     on, into the Drive folder "${DRIVE_TEST_ROOT}" (connect once: node tools/dev/stack.mjs drive-connect --database ${database})`);
}

// `drive-connect` was the old archive's sign-in from the command line (`takes-server drive connect`, which is gone).
// The company's Google Drive is connected in the app now.
async function driveConnect() {
  fail('The company Google Drive is connected in the app now, by the owner: Settings > Company Google Drive > Connect. (To see what is connected: takes-server drive status.)');
}

// Stops one recorded process, only when it is still the image we started.
function stopPid(pid, image) {
  if (!aliveAs(pid, image)) return false;
  run('taskkill', ['/PID', String(pid), '/F']);
  return true;
}

async function down() {
  const pids = readPids();
  if (pids) {
    console.log(`server ${stopPid(pids.server, IMAGE.server) ? 'stopped' : 'was not running'}`);
    console.log(`stand-in ${stopPid(pids.standin, IMAGE.standin) ? 'stopped' : 'was not running'}`);
    console.log(`key guard ${stopPid(pids.guard, IMAGE.guard) ? 'stopped' : 'was not running'}`);
    rmSync(sp.pids, { force: true });
  } else {
    console.log('no recorded processes');
  }
  const r = run('node', [pgTool, 'stop']);
  if (r.status !== 0) fail(`Postgres did not stop: ${lastLine(r.stderr)}`);
  console.log('postgres stopped');
}

async function status() {
  const pids = readPids();
  console.log(`postgres  ${run('node', [pgTool, 'status']).stdout.trim()}`);
  console.log(`server    ${pids && aliveAs(pids.server, IMAGE.server) ? `pid ${pids.server}, health ${(await health()) ? 'ok' : 'not answering'}` : 'stopped'}`);
  console.log(`stand-in  ${pids && aliveAs(pids.standin, IMAGE.standin) ? `pid ${pids.standin}` : 'stopped'}`);
  console.log(`key guard ${pids && aliveAs(pids.guard, IMAGE.guard) ? `pid ${pids.guard}, ${(await guardAnswers(GUARD.url)) ? 'answers' : 'not answering'}` : 'stopped'}`);
}

try {
  const args = parseArgs(process.argv.slice(2));
  await { up, down, status, 'drive-connect': driveConnect }[args.command](args);
} catch (e) {
  console.error(e instanceof Fail || /^(usage|--|the database)/.test(e.message) ? e.message : `unexpected error: ${e.message}`);
  process.exit(1);
}
