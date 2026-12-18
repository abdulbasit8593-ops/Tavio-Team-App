import path from 'node:path';

const w = path.win32;

export const DEFAULT_DB = 'takes_dev';
export const SERVER = { listen: '127.0.0.1:8787', url: 'http://127.0.0.1:8787' };
export const STANDIN = { api: 'http://127.0.0.1:8788', files: 'http://127.0.0.1:8789', key: 'standin-key', account: 'standin', model: 'seedance-2.5' };

// A database name goes into SQL, so it is a plain lower-case identifier and never a built-in database.
export function databaseName(name) {
  if (name === undefined) return DEFAULT_DB;
  if (!/^[a-z_][a-z0-9_]{0,62}$/.test(name) || name === 'postgres' || name.startsWith('template')) {
    throw new Error(`the database name must be lower-case letters, digits and _ (not postgres or template*): ${JSON.stringify(name)}`);
  }
  return name;
}

// The same URL with another database (default takes_dev).
export function devDatabaseUrl(adminUrl, database = DEFAULT_DB) {
  const u = new URL(adminUrl);
  u.pathname = `/${databaseName(database)}`;
  return u.toString();
}

export function stackPaths(root) {
  const data = w.join(root, 'dev-data');
  return {
    samples: w.join(data, 'samples', 'samples.json'),
    serverDir: w.join(data, 'server'),
    media: w.join(data, 'server', 'media'),
    masterKey: w.join(data, 'server', 'master.key'),
    stack: w.join(data, 'stack'),
    pids: w.join(data, 'stack', 'pids.json'),
    standinLog: w.join(data, 'stack', 'standin.log'),
    serverLog: w.join(data, 'stack', 'server.log'),
  };
}

/**
 * What a test window of the app is told about Google Flow: where the helper program and the Chrome extension are,
 * when the helper was built in this checkout (`node flow/build.mjs` makes `flow/dist/tavio-flow-helper`; it is not in
 * git). Without it the app says in plain words that the helper is missing. Port 8612 belongs to one helper: only one
 * window on a computer can use Google Flow at a time.
 */
export function flowEnv(root, exists) {
  const helper = path.join(root, 'flow', 'dist', 'tavio-flow-helper', 'tavio-flow-helper.exe');
  if (!exists(helper)) return {};
  return { TAKES_FLOW_HELPER: helper, TAKES_FLOW_EXTENSION: path.join(root, 'flow', 'extension') };
}

// The environment of `takes-server serve` for development: loopback only, development commands on.
export function serverEnv(root, pgUrl, masterKey) {
  const p = stackPaths(root);
  return {
    TAKES_DATABASE_URL: pgUrl,
    TAKES_MEDIA_DIR: p.media,
    TAKES_MASTER_KEY: masterKey,
    TAKES_LISTEN: SERVER.listen,
    TAKES_PUBLIC_URL: SERVER.url,
    TAKES_DEV: '1',
  };
}

export function parseArgs(argv) {
  const usage = 'usage: node tools/dev/stack.mjs <up|down|status|drive-connect> [--job-ms <n>] [--database <name>] [--drive]';
  const [command, ...rest] = argv;
  if (!['up', 'down', 'status', 'drive-connect'].includes(command)) throw new Error(usage);
  let jobMs;
  let database = DEFAULT_DB;
  let drive = false;
  for (let i = 0; i < rest.length; i += 1) {
    const value = rest[i + 1];
    if (rest[i] === '--drive') {
      drive = true;
    } else if (rest[i] === '--job-ms' && value !== undefined) {
      if (!/^\d+$/.test(value) || Number(value) < 1) throw new Error('--job-ms must be a whole number of milliseconds above 0');
      jobMs = Number(value);
      i += 1;
    } else if (rest[i] === '--database' && value !== undefined) {
      database = databaseName(value);
      i += 1;
    } else {
      throw new Error(usage);
    }
  }
  return { command, jobMs, database, drive };
}

// The Drive archive's top folder when the stack runs with --drive: a test folder, never the real archive's name.
export const DRIVE_TEST_ROOT = 'Tavio Generator Archive (test)';

// `--drive`: the Google client from the live key file (`dev-data/live/.env`, `KEY=value` lines), for the owner's live
// archive test. Only the two Google values and the test folder's name reach the server; other keys in the file do not.
// An error names what is missing and never shows a value.
export function driveEnv(text) {
  const values = {};
  for (const line of text.split(/\r?\n/)) {
    const t = line.trim();
    if (!t || t.startsWith('#') || !t.includes('=')) continue;
    const i = t.indexOf('=');
    values[t.slice(0, i).trim()] = t.slice(i + 1).trim().replace(/^(["'])(.*)\1$/, '$2');
  }
  for (const name of ['TAKES_GOOGLE_CLIENT_ID', 'TAKES_GOOGLE_CLIENT_SECRET']) {
    if (!values[name]) throw new Error(`--drive needs ${name} in dev-data/live/.env`);
  }
  return {
    TAKES_GOOGLE_CLIENT_ID: values.TAKES_GOOGLE_CLIENT_ID,
    TAKES_GOOGLE_CLIENT_SECRET: values.TAKES_GOOGLE_CLIENT_SECRET,
    TAKES_DRIVE_ROOT_NAME: DRIVE_TEST_ROOT,
  };
}

// The other models the stand-in plays (version 2, step P1), each with its list prices on the two providers
// (docs/v2/providers.md, section 10.3): a video model per second of output and of input video, a picture model per
// picture and per input picture.
export const MORE_MODELS = [
  { model: 'kling-4.0',
    revana: ['--per-second', '720p=0.135', '--per-second', '1080p=0.20', '--video-input', '720p=0.08', '--video-input', '1080p=0.12'],
    kie: ['--per-second', '720p=0.1425', '--per-second', '1080p=0.2125', '--video-input', '720p=0.085', '--video-input', '1080p=0.1275'] },
  { model: 'nano-banana-2.1',
    revana: ['--per-image', '1K=0.03', '--per-image', '2K=0.03', '--per-image', '4K=0.04'],
    kie: ['--per-image', '1K=0.02', '--per-image', '2K=0.03', '--per-image', '4K=0.045'] },
  { model: 'seedream-5.5',
    revana: ['--per-image', '1K=0.02', '--per-image', '1.5K=0.02', '--per-image', '2K=0.055'],
    kie: ['--per-image', '1K=0.018', '--per-image', '1.5K=0.018', '--per-image', '2K=0.0315', '--input-image', '1K=0.0072', '--input-image', '1.5K=0.0072', '--input-image', '2K=0.0072'] },
];

// The `takes-server` commands that set up the stand-in as a first provider (Revana shape) and a fallback (Kie shape),
// for Seedance 2.5 and then for every other model the stand-in plays.
// Keys are passed in the child's environment (TAKES_PROVIDER_KEY), never as arguments.
export function providerSetup(standinApi) {
  const m = STANDIN.model;
  const more = MORE_MODELS.flatMap(({ model, revana, kie }) => [
    ['price', 'set', '--provider', 'revana', '--model', model, ...revana],
    ['route', 'set', '--model', model, '--account', STANDIN.account],
    ['price', 'set', '--provider', 'kie', '--model', model, ...kie],
    ['route', 'add', '--model', model, '--account', 'standin-kie'],
  ]);
  return [
    ['provider', 'add', '--provider', 'revana', '--label', STANDIN.account, '--base-url', standinApi],
    ['price', 'set', '--provider', 'revana', '--model', m, '--per-second', '480p=0.09', '--per-second', '720p=0.21', '--video-input', '480p=0.06', '--video-input', '720p=0.15'],
    ['route', 'set', '--model', m, '--account', STANDIN.account],
    ['provider', 'add', '--provider', 'kie', '--label', 'standin-kie', '--base-url', standinApi, '--option', 'usd_per_credit=0.005', '--option', `upload_base=${standinApi}`],
    ['price', 'set', '--provider', 'kie', '--model', m, '--per-second', '480p=0.14', '--per-second', '720p=0.30', '--video-input', '480p=0.10', '--video-input', '720p=0.22'],
    ['route', 'add', '--model', m, '--account', 'standin-kie'],
    ...more,
  ];
}
