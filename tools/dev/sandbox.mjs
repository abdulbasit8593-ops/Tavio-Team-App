// The owner's hand-check server on this computer (2026-11-15): the whole team app with fake, free videos.
//   node tools/dev/sandbox.mjs start                  the server on http://127.0.0.1:8787 (database takes_sandbox)
//   node tools/dev/sandbox.mjs stop                   stops it (and Postgres)
//   node tools/dev/sandbox.mjs status
//   node tools/dev/sandbox.mjs invite --role admin --email owner@sandbox.test [--name "Name"]   prints an invite link
//   node tools/dev/sandbox.mjs window <name>          opens another app window as another person (its own data folder)
// The stand-in makes every video (no provider is ever called), and a key a manager adds in the app is made at the
// stand-in too (TAKES_REVANA_URL, TAKES_KIE_URL, TAKES_KIE_UPLOAD_URL). /download serves the newest installer that
// `release.mjs build` made (dist-release/<version>). Since making moved to the laptop (docs/v2/LAPTOP.md) the server
// makes nothing itself: it needs no ffmpeg and starts no job workers, and its Drive archive is off, so nothing of that
// is asked for here any more (each app does the work, and calls the stand-in itself).
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readAdminUrl } from '../pg/lib.mjs';
import { SERVER, STANDIN, devDatabaseUrl, serverEnv, stackPaths } from './lib.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
export const SANDBOX_DB = 'takes_sandbox';
const stack = path.join(root, 'tools', 'dev', 'stack.mjs');

/** `a` before `b` for versions like 0.1.0 and 0.10.2 (numeric parts; anything else sorts first). */
export function compareVersions(a, b) {
  const parts = (v) => v.split('.').map((n) => (/^\d+$/.test(n) ? Number(n) : -1));
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** The newest `dist-release/<version>` folder that holds a latest.json, or null. */
export function newestRelease(dir, list = (d) => (existsSync(d) ? readdirSync(d) : []), has = existsSync) {
  const versions = list(dir).filter((v) => has(path.join(dir, v, 'latest.json'))).sort(compareVersions);
  return versions.length ? path.join(dir, versions[versions.length - 1]) : null;
}

/** What the sandbox adds to the stack's server: provider addresses at the stand-in, the installers, the local calendar. */
export function sandboxEnv(releases, timeZone) {
  return {
    TAKES_REVANA_URL: STANDIN.api,
    TAKES_KIE_URL: STANDIN.api,
    TAKES_KIE_UPLOAD_URL: STANDIN.api,
    ...(releases ? { TAKES_RELEASES_DIR: releases } : {}),
    ...(timeZone ? { TAKES_BUDGET_TZ: timeZone } : {}),
  };
}

const localZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
const env = () => sandboxEnv(newestRelease(path.join(root, 'dist-release')), localZone());

function fail(words) {
  console.error(`sandbox: ${words}`);
  process.exit(1);
}

function flag(args, name) {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
}

function start() {
  const extra = env();
  // `--job-ms` is the stand-in's own setting (how long its fake provider takes over a job), not the server's
  const r = spawnSync('node', [stack, 'up', '--database', SANDBOX_DB, '--job-ms', '8000'], {
    cwd: root, stdio: 'inherit', env: { ...process.env, ...extra },
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
  console.log(`sandbox   fake videos from the stand-in; keys added in the app go to the stand-in (its test key: ${STANDIN.key})`);
  console.log(`installer ${extra.TAKES_RELEASES_DIR ? `${SERVER.url}/download` : 'none built yet (node tools/release/release.mjs build <version>)'}`);
}

function invite(args) {
  const role = flag(args, '--role');
  const email = flag(args, '--email');
  const name = flag(args, '--name');
  if (!role || !email) fail('usage: invite --role <editor|manager|admin> --email <address> [--name "<name>"]');
  const sp = stackPaths(root);
  const all = { ...serverEnv(root, devDatabaseUrl(readAdminUrl(root), SANDBOX_DB), readFileSync(sp.masterKey, 'utf8').trim()), ...env() };
  const r = spawnSync(path.join(root, 'target', 'debug', 'takes-server.exe'), ['invite', '--email', email, '--role', role, ...(name ? ['--name', name] : [])], {
    cwd: root, env: { ...process.env, ...all }, encoding: 'utf8',
  });
  process.stdout.write(r.stdout);
  process.stderr.write(r.stderr);
  process.exit(r.status ?? 1);
}

/** The installed app (per-user install folder), else the release build in this repository. */
function appExe() {
  const installed = path.join(process.env.LOCALAPPDATA ?? '', 'Tavio Generator');
  if (existsSync(installed)) {
    const exe = readdirSync(installed).find((f) => f.toLowerCase().endsWith('.exe') && !/^uninstall/i.test(f));
    if (exe) return path.join(installed, exe);
  }
  const built = path.join(root, 'target', 'release', 'takes-app.exe');
  return existsSync(built) ? built : null;
}

function window(args) {
  const name = (args[0] ?? 'editor').replace(/[^A-Za-z0-9 _-]/g, '').trim() || 'editor';
  const exe = appExe();
  if (!exe) fail('no app found: install it from the invite page, or build it with: npm run tauri build -- --no-bundle (in app/)');
  const data = path.join(root, 'dev-data', 'sandbox', name);
  mkdirSync(data, { recursive: true });
  // its own data folder and its own web view profile, so two windows are two people
  const child = spawn(exe, ['--server', SERVER.url, '--data', data], {
    cwd: root, detached: true, stdio: 'ignore', env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: path.join(data, 'webview') },
  });
  child.unref();
  console.log(`opened ${path.basename(exe)} as "${name}" (its data: ${data})`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, ...rest] = process.argv.slice(2);
  const pass = (c) => {
    const r = spawnSync('node', [stack, c], { cwd: root, stdio: 'inherit' });
    process.exit(r.status ?? 1);
  };
  if (command === 'start') start();
  else if (command === 'stop') pass('down');
  else if (command === 'status') pass('status');
  else if (command === 'invite') invite(rest);
  else if (command === 'window') window(rest);
  else fail('usage: node tools/dev/sandbox.mjs <start|stop|status|invite|window>');
}
