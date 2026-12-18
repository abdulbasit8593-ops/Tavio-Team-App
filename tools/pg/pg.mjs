// Portable PostgreSQL for development and tests. Run from the repository root:
//   node tools/pg/pg.mjs <install|init|start|stop|status|url|up|clean>
// Everything lives inside the project folder (dev-tools/, dev-data/); nothing is installed on the machine.
import { spawnSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, statSync, unlinkSync, writeFileSync } from 'node:fs';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { PG, TEST_DB, paths, adminUrl, initdbArgs, startArgs, stopArgs } from './lib.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
const p = paths(root);
const lockFile = path.join(here, 'pg.lock.json');
const exe = (name) => path.join(p.bin, `${name}.exe`);
const TAR = 'C:\\Windows\\System32\\tar.exe';

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };

function run(file, args, { env, quiet = false } = {}) {
  const r = spawnSync(file, args, {
    stdio: quiet ? ['ignore', 'ignore', 'ignore'] : ['ignore', 'pipe', 'pipe'],
    encoding: 'utf8',
    env: env ? { ...process.env, ...env } : process.env,
    // this tool is often started without a window of its own (by try.mjs): each program it starts would then open a
    // console window for a moment
    windowsHide: true,
  });
  if (r.error) fail(`could not run ${path.basename(file)}: ${r.error.message}`);
  return r;
}

const oneLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';

async function sha256Of(file) {
  const h = createHash('sha256');
  await pipeline(createReadStream(file), h);
  return h.digest('hex');
}

async function install() {
  if (existsSync(exe('postgres'))) return;
  mkdirSync(p.tools, { recursive: true });
  const lock = JSON.parse(readFileSync(lockFile, 'utf8'));
  if (!existsSync(p.zip) || statSync(p.zip).size !== PG.bytes) {
    console.log(`downloading PostgreSQL ${PG.version} (${(PG.bytes / 1048576).toFixed(0)} MB)`);
    const res = await fetch(PG.url);
    if (!res.ok) fail(`download failed: HTTP ${res.status}`);
    await pipeline(Readable.fromWeb(res.body), createWriteStream(p.zip));
  }
  const size = statSync(p.zip).size;
  if (size !== PG.bytes) {
    unlinkSync(p.zip);
    fail(`downloaded file is ${size} bytes, expected ${PG.bytes}; it was deleted`);
  }
  const sum = await sha256Of(p.zip);
  if (!lock.sha256) {
    lock.sha256 = sum;
    writeFileSync(lockFile, `${JSON.stringify(lock, null, 2)}\n`);
    console.log('first download: sha256 written to tools/pg/pg.lock.json');
  } else if (lock.sha256 !== sum) {
    unlinkSync(p.zip);
    fail('downloaded file does not match the sha256 in tools/pg/pg.lock.json; it was deleted');
  }
  console.log('unpacking');
  const r = run(TAR, ['-xf', p.zip, '-C', p.tools]);
  if (r.status !== 0 || !existsSync(exe('postgres'))) fail(`unpack failed: ${oneLine(r.stderr)}`);
}

function init() {
  if (existsSync(path.join(p.data, 'PG_VERSION'))) return;
  if (!existsSync(exe('initdb'))) fail('PostgreSQL is not installed. Run: node tools/pg/pg.mjs install');
  mkdirSync(path.dirname(p.data), { recursive: true });
  const password = randomBytes(16).toString('hex');
  writeFileSync(p.password, `${password}\n`);
  const r = run(exe('initdb'), initdbArgs(p));
  if (r.status !== 0) fail(`initdb failed: ${oneLine(r.stderr)}`);
  writeFileSync(p.urlFile, `${adminUrl(password)}\n`);
}

const running = () => run(exe('pg_ctl'), ['status', '-D', p.data], { quiet: true }).status === 0;

function start() {
  if (!existsSync(path.join(p.data, 'PG_VERSION'))) fail('the database is not initialised. Run: node tools/pg/pg.mjs init');
  if (running()) return;
  // stdio is ignored: the postgres child must not hold this process's pipes open.
  const r = run(exe('pg_ctl'), startArgs(p), { quiet: true });
  if (r.status !== 0) fail(`start failed; see ${p.log}`);
}

function stop() {
  if (!existsSync(exe('pg_ctl')) || !running()) return;
  const r = run(exe('pg_ctl'), stopArgs(p));
  if (r.status !== 0) fail(`stop failed: ${oneLine(r.stderr)}`);
}

const password = () => {
  if (!existsSync(p.password)) fail('no password file. Run: node tools/pg/pg.mjs init');
  return readFileSync(p.password, 'utf8').trim();
};

// The password reaches psql through the environment, never on the command line.
function psql(sql, db = 'postgres') {
  const r = run(exe('psql'), ['-h', '127.0.0.1', '-p', String(PG.port), '-U', PG.user, '-d', db, '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1', '-c', sql],
    { env: { PGPASSWORD: password() } });
  if (r.status !== 0) fail(`psql failed: ${oneLine(r.stderr)}`);
  return r.stdout;
}

function clean() {
  if (!running()) fail('Postgres is not running. Start it with: node tools/pg/pg.mjs up');
  // The exact shape twice, in the query and again here, because the drop uses FORCE.
  const names = psql("SELECT datname FROM pg_database WHERE datname ~ '^takes_t_[0-9a-f]{16}$'")
    .split(/\r?\n/).map((s) => s.trim()).filter((n) => TEST_DB.test(n));
  for (const n of names) psql(`DROP DATABASE "${n}" WITH (FORCE)`);
  console.log(`dropped ${names.length} test database(s)`);
}

const commands = {
  install: async () => { await install(); console.log('installed'); },
  init: () => { init(); console.log('initialised'); },
  start: () => { start(); console.log(`running on 127.0.0.1:${PG.port}`); },
  stop: () => { stop(); console.log('stopped'); },
  status: () => console.log(existsSync(exe('pg_ctl')) && running() ? `running on 127.0.0.1:${PG.port}` : 'stopped'),
  // The password is never printed: this shows the URL with the password hidden and the file that holds the real one.
  url: () => {
    if (!existsSync(p.urlFile)) fail('no URL yet. Run: node tools/pg/pg.mjs init');
    console.log(`${adminUrl('***')}  (full URL with the password: ${p.urlFile})`);
  },
  up: async () => { await install(); init(); start(); console.log(`running on 127.0.0.1:${PG.port}`); },
  clean: () => clean(),
};

const cmd = process.argv[2];
if (!commands[cmd]) {
  console.error(`usage: node tools/pg/pg.mjs <${Object.keys(commands).join('|')}>`);
  process.exit(1);
}
try {
  await commands[cmd]();
} catch (e) {
  console.error(e instanceof Fail ? e.message : `unexpected error: ${e.message}`);
  process.exit(1);
}
