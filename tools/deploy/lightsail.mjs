#!/usr/bin/env node
// Puts the team server on the cloud machine (Amazon Lightsail, Ubuntu) from this computer, over SSH, and looks after
// it. The page for the owner is docs/v2/LIGHTSAIL.md; the technical reference is deploy/README.md.
//
//   node tools/deploy/lightsail.mjs up --host <the static IP> --ssh-key <the .pem file>
//        [--domain <your own domain>] [--guard-url <worker url>] [--owner-email <email>] [--owner-name <name>] [--contact-email <email>]
//        [--user ubuntu] [--dry-run]
//       Packs the code (pack.mjs), sends it with the settings, and runs deploy/setup.sh there: Docker, the swap file,
//       the secrets, the build, the start, the owner's first account. Then it brings the owner's first sign-in to
//       dev-data/cloud/sign-in.txt and checks the https address from this computer. Run it again for every update:
//       the machine and the key file are remembered (dev-data/cloud/lightsail.json), so `up` alone is enough.
//       --dry-run: says each step and what is missing; it connects to nothing and reads no secret.
//   node tools/deploy/lightsail.mjs release <version> [--force]
//       Sends dist-release/<version>/ into the server's releases folder (the installer first, latest.json last), so
//       the download page offers it and installed apps update themselves.
//   node tools/deploy/lightsail.mjs backup
//       Writes a dated copy on the machine (deploy/backup.sh) and brings it to dev-data/cloud/backups/.
//   node tools/deploy/lightsail.mjs check
//       The three checks: does the https address answer, do the three parts run, what do the server's last lines say.
//
// Secrets. The SSH key file is used by the ssh program and never read here. The key guard's secret
// (dev-data/live/guard.key) and the Google client (dev-data/team/google.txt, else dev-data/try/google.txt) are read
// in memory and travel inside the SSH connection straight into a file only the machine's user can read; setup.sh
// moves them into its settings file and deletes that file. Nothing secret is printed, written to a file on this
// computer, or put on a command line. TAKES_MAIN_ROOT=<another checkout> takes those two from there.
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { pack } from './pack.mjs';

const here = fileURLToPath(import.meta.url);
const ROOT = path.resolve(path.dirname(here), '..', '..');
const MAIN = process.env.TAKES_MAIN_ROOT ? path.resolve(process.env.TAKES_MAIN_ROOT) : ROOT;
const CLOUD = path.join(ROOT, 'dev-data', 'cloud');
const STATE = path.join(CLOUD, 'lightsail.json');
const SIGN_IN = path.join(CLOUD, 'sign-in.txt');
const GUARD_KEY = path.join(MAIN, 'dev-data', 'live', 'guard.key');
const GOOGLE = [path.join(MAIN, 'dev-data', 'team', 'google.txt'), path.join(MAIN, 'dev-data', 'try', 'google.txt')];
/** The key guard on Cloudflare (guard/README.md). Set via TAKES_GUARD_URL or --guard-url. */
const DEFAULT_GUARD_URL = (process.env.TAKES_GUARD_URL || '').trim();
const ME = 'node tools/deploy/lightsail.mjs';

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const shown = (file) => path.relative(ROOT, file) || file;
const say = (line = '') => console.log(line);

// ---------- the command line and what is remembered ----------

function parse(argv) {
  const opts = {};
  const words = [];
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (['--host', '--ssh-key', '--user', '--domain', '--guard-url', '--owner-email', '--owner-name', '--contact-email'].includes(a)) {
      if (argv[i + 1] === undefined) fail(`${a} needs a value`);
      opts[a.slice(2)] = argv[i + 1];
      i += 1;
    } else if (a === '--dry-run' || a === '--force') opts[a.slice(2)] = true;
    else if (a.startsWith('--')) fail(`${a} is not an option of this tool`);
    else words.push(a);
  }
  return { command: words[0], rest: words.slice(1), opts };
}

function remembered() {
  try { return JSON.parse(readFileSync(STATE, 'utf8')); } catch { return {}; }
}

/** The machine: from the command line, else what the last `up` remembered. */
function machine(opts) {
  const was = remembered();
  const host = opts.host ?? was.host;
  const key = opts['ssh-key'] ? path.resolve(opts['ssh-key']) : was.sshKey;
  const user = opts.user ?? was.user ?? 'ubuntu';
  if (!host || !key) fail(`Say which machine and which key file: ${ME} up --host <the static IP> --ssh-key <the .pem file>`);
  if (!/^[A-Za-z0-9][A-Za-z0-9.-]*$/.test(host)) fail('--host is the machine\'s address only, for example 203.0.113.7');
  if (!/^[a-z_][a-z0-9_-]*$/.test(user)) fail('--user is the machine\'s user name, for example ubuntu');
  if (!existsSync(key)) fail(`The SSH key file is not there: ${key}`);
  return { host, key, user, serverName: was.host === host ? was.serverName : undefined };
}

function remember(m, serverName) {
  mkdirSync(CLOUD, { recursive: true });
  writeFileSync(STATE, `${JSON.stringify({ host: m.host, user: m.user, sshKey: m.key, serverName }, null, 2)}\n`);
}

// ---------- ssh ----------

let sshProgram;
function sshExe() {
  if (sshProgram) return sshProgram;
  for (const exe of ['ssh', 'C:\\Windows\\System32\\OpenSSH\\ssh.exe', 'C:\\Program Files\\Git\\usr\\bin\\ssh.exe']) {
    const r = spawnSync(exe, ['-V'], { windowsHide: true });
    if (!r.error && r.status === 0) { sshProgram = exe; return exe; }
  }
  return fail('No ssh program was found on this computer. Git for Windows brings one; or Windows Settings > Apps > Optional features > OpenSSH Client.');
}

/** The ssh options: this key only, never a question, and the machine's identity kept in this project's own file. */
function sshArgs(m) {
  const known = path.join(CLOUD, 'known_hosts').replace(/\\/g, '/');
  return ['-i', m.key, '-o', 'IdentitiesOnly=yes', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=accept-new',
    '-o', `UserKnownHostsFile="${known}"`, '-o', 'ConnectTimeout=20', '-o', 'ServerAliveInterval=30', '-o', 'ServerAliveCountMax=6',
    `${m.user}@${m.host}`];
}

/** Runs one command on the machine. `input` (text or bytes) or `fromFile` goes to its standard input; its output is
 *  shown (`show`), written to `toFile`, or returned. Never throws for a non-zero exit: the caller reads `status`. */
function remote(m, command, { input, fromFile, toFile, show = false } = {}) {
  return new Promise((resolve) => {
    const child = spawn(sshExe(), [...sshArgs(m), command], { windowsHide: true, stdio: ['pipe', show ? 'inherit' : 'pipe', show ? 'inherit' : 'pipe'] });
    const out = [];
    const err = [];
    let file;
    if (!show) {
      if (toFile) { file = createWriteStream(toFile); child.stdout.pipe(file); } else child.stdout.on('data', (d) => out.push(d));
      child.stderr.on('data', (d) => err.push(d));
    }
    child.stdin.on('error', () => {});
    if (fromFile) createReadStream(fromFile).pipe(child.stdin);
    else child.stdin.end(input ?? '');
    child.on('error', (e) => resolve({ status: -1, stdout: '', stderr: e.message }));
    child.on('close', (status) => {
      const done = () => resolve({ status, stdout: Buffer.concat(out).toString('utf8'), stderr: Buffer.concat(err).toString('utf8') });
      if (file) file.end(done); else done();
    });
  });
}

const lastLine = (s) => (s || '').trim().split(/\r?\n/).filter(Boolean).slice(-1)[0] || 'no details';

/** Why ssh could not get in, in plain words. */
function whyNot(m, stderr) {
  if (/UNPROTECTED PRIVATE KEY|bad permissions|too open/i.test(stderr)) {
    return `Windows lets other accounts of this computer read the key file, so ssh refuses it. Put the file in your own folder (for example Downloads), or run:\n  icacls "${m.key}" /inheritance:r /grant:r "%USERNAME%:R"`;
  }
  if (/Permission denied/i.test(stderr)) return `The machine refused this key for the user "${m.user}". Is it the key of this instance's region (Lightsail > Account > SSH keys), and is the user "ubuntu"?`;
  if (/timed out|No route|Connection refused|Could not resolve/i.test(stderr)) return `The machine does not answer on ${m.host} port 22. Is the instance running, and is ${m.host} its static IP?`;
  if (/REMOTE HOST IDENTIFICATION HAS CHANGED/i.test(stderr)) return `The machine on ${m.host} is not the one seen before (a new instance on the same address?). If that is right, delete ${shown(path.join(CLOUD, 'known_hosts'))} and run this again.`;
  return lastLine(stderr);
}

async function mustRun(m, command, what, options) {
  const r = await remote(m, command, options);
  if (r.status !== 0) fail(`${what} failed: ${options?.show ? 'the lines above say why' : whyNot(m, r.stderr)}`);
  return r.stdout;
}

/** Sends a local file to `to` on the machine (a path under the home folder), whole or not at all, and checks it. */
async function sendFile(m, file, to, mode = '644') {
  const sum = createHash('sha256').update(readFileSync(file)).digest('hex');
  const got = (await mustRun(m, `set -e; cat > '${to}.part'; sha256sum '${to}.part' | cut -d' ' -f1`, `Sending ${path.basename(file)}`, { fromFile: file })).trim();
  if (got !== sum) fail(`${path.basename(file)} did not arrive whole. Run this again.`);
  await mustRun(m, `chmod ${mode} '${to}.part' && mv -f '${to}.part' '${to}'`, `Putting ${path.basename(file)} in place`);
}

// ---------- the settings that travel ----------

/** The owner's Google client (two values) from the first of the two files that has both, as team.mjs reads it. */
function googleClient() {
  for (const file of GOOGLE) {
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

/** The lines of settings.env for this run. Values are checked the way setup.sh checks them; none is ever printed. */
export function settingsText(m, opts) {
  const all = {
    PUBLIC_IP: /^\d{1,3}(\.\d{1,3}){3}$/.test(m.host) ? m.host : '',
    TAKES_DOMAIN: opts.domain ?? '',
    TAKES_GUARD_URL: (opts['guard-url'] ?? DEFAULT_GUARD_URL).trim(),
    TAKES_GUARD_KEY: existsSync(GUARD_KEY) ? readFileSync(GUARD_KEY, 'utf8').trim() : '',
    ...googleClient(),
    TAKES_BUDGET_TZ: Intl.DateTimeFormat().resolvedOptions().timeZone,
    TAKES_CONTACT_EMAIL: opts['contact-email'] ?? '',
    OWNER_EMAIL: opts['owner-email'] ?? '',
    OWNER_NAME: opts['owner-name'] ?? '',
  };
  const lines = [];
  for (const [name, value] of Object.entries(all)) {
    if (!value) continue;
    if (/[\r\n]/.test(value) || (name !== 'OWNER_NAME' && /[\s"'$#\\]/.test(value))) fail(`The value for ${name} has a space or a sign that cannot be in the settings file.`);
    lines.push(`${name}=${value}`);
  }
  return `${lines.join('\n')}\n`;
}

// ---------- the commands ----------

async function httpsAnswers(name) {
  try { return (await fetch(`https://${name}/v1/health`, { signal: AbortSignal.timeout(15000) })).ok; } catch { return false; }
}

async function up(opts) {
  const m = machine(opts);
  const haveGuard = existsSync(GUARD_KEY);
  const haveGoogle = GOOGLE.some((f) => existsSync(f));
  if (opts.domain && !/^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?$/.test(opts.domain)) fail('--domain is a name only, for example generator.example.com (no https://, no path).');

  say('1. Packing the server\'s code ...');
  const p = pack();
  say(`   ${shown(p.out)}: ${p.files.length} files, ${(p.bytes / 1024).toFixed(0)} KiB, version ${p.version}, commit ${p.commit.slice(0, 7)}`);
  if (p.dirty.length) say(`   NOT in it, because not committed yet: ${p.dirty.join(', ')}`);
  if (!haveGuard) say(`   The key guard's secret is not on this computer (${shown(GUARD_KEY)}): the server will run, but hand out no work.`);
  if (!haveGoogle) say(`   No Google client file was found (${GOOGLE.map(shown).join(', ')}): no Google sign-in and no company Drive.`);

  if (opts['dry-run']) {
    say(['', 'Dry run: nothing was sent and no secret was read. A real run would now:',
      `2. connect:  ssh -i "${m.key}" ${m.user}@${m.host}`,
      `3. send the settings for this run into ~/tavio/settings.env (readable by ${m.user} only): the machine's address${opts.domain ? `, the domain ${opts.domain}` : ''}, the key guard's address${haveGuard ? ' and secret' : ''}${haveGoogle ? ', the Google client' : ''}, the time zone ${Intl.DateTimeFormat().resolvedOptions().timeZone}`,
      '4. send the archive to ~/tavio/tavio-server.tar.gz and compare its SHA-256',
      '5. unpack it into ~/tavio/code (the old code folder is replaced; .env, releases and backups are beside it and stay)',
      '6. run:  bash ~/tavio/code/deploy/setup.sh   (the first time 20 to 40 minutes: it builds the server there)',
      `7. bring the owner's first sign-in to ${shown(SIGN_IN)} and delete it on the machine`,
      '8. ask the https address for /v1/health from this computer',
    ].join('\n'));
    return;
  }

  say(`2. Connecting to ${m.user}@${m.host} ...`);
  mkdirSync(CLOUD, { recursive: true });
  const hello = await remote(m, 'echo connected; uname -sm; . /etc/os-release && echo "$PRETTY_NAME"');
  if (hello.status !== 0) fail(`Could not connect. ${whyNot(m, hello.stderr)}`);
  say(`   ${hello.stdout.trim().split(/\r?\n/).join(', ')}`);
  remember(m, m.serverName);

  say('3. Sending the settings for this run ...');
  await mustRun(m, 'umask 077; mkdir -p ~/tavio && cat > ~/tavio/settings.env', 'Sending the settings', { input: settingsText(m, opts) });

  say('4. Sending the archive ...');
  await sendFile(m, p.out, 'tavio/tavio-server.tar.gz', '600');

  say('5. Unpacking, and 6. setting up (what the machine says follows) ...');
  const unpack = 'set -e; cd ~/tavio; rm -rf code.new code.old; mkdir code.new; tar -xzf tavio-server.tar.gz -C code.new; if [ -d code ]; then mv code code.old; fi; mv code.new code; rm -rf code.old';
  await mustRun(m, unpack, 'Unpacking');
  const setup = await remote(m, 'bash ~/tavio/code/deploy/setup.sh', { show: true });
  if (setup.status !== 0 && setup.status !== 2) fail(`The setup stopped (the lines above say why). When that is mended, run this again: ${ME} up`);

  const serverName = (await mustRun(m, "sed -n 's/^SERVER_NAME=//p' ~/tavio/.env | tail -n 1", 'Reading the server\'s name')).trim();
  remember(m, serverName);

  say('7. The owner\'s first sign-in ...');
  const first = await remote(m, 'if [ -f ~/tavio/first-sign-in.txt ]; then cat ~/tavio/first-sign-in.txt; fi');
  if (first.status === 0 && /Password:\s*\S+/.test(first.stdout)) {
    if (existsSync(SIGN_IN) && readFileSync(SIGN_IN, 'utf8') !== first.stdout) renameSync(SIGN_IN, path.join(CLOUD, `sign-in.before-${Date.now()}.txt`));
    writeFileSync(SIGN_IN, first.stdout.replace(/\r?\n/g, '\r\n'));
    await mustRun(m, 'rm -f ~/tavio/first-sign-in.txt', 'Deleting the sign-in file on the machine');
    say(`   It is in ${shown(SIGN_IN)} now (not shown here) and no longer on the machine.`);
  } else {
    say(`   No new account was made${existsSync(SIGN_IN) ? `: the owner's sign-in is in ${shown(SIGN_IN)} as before` : ''}.`);
  }

  say(`8. Asking https://${serverName}/v1/health from this computer ...`);
  const ok = await httpsAnswers(serverName);
  say(ok ? '   It answers, with a certificate this computer trusts.' : '   It does NOT answer from this computer yet.');
  say(['',
    ok ? `The team server is running: https://${serverName}` : `The machine is set up, but https://${serverName} does not answer yet. See "When something is wrong" in docs/v2/LIGHTSAIL.md, then: ${ME} up`,
    setup.status === 2 ? 'The setup named things that need attention: see NEEDS ATTENTION above.' : '',
    '', 'Next:',
    `  store the API key:   node tools/dev/team.mjs key <the file with the key> --server https://${serverName}`,
    `  build the installer: node tools/release/release.mjs build <version> --server https://${serverName}`,
    `  offer it for download and for updates: ${ME} release <version>`,
  ].filter((l) => l !== '').join('\n'));
  if (!ok) process.exitCode = 1;
}

async function release(opts, rest) {
  const version = rest[0];
  if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) fail(`Give the version: ${ME} release 2.0.0`);
  const m = machine(opts);
  const src = path.join(ROOT, 'dist-release', version);
  if (!existsSync(path.join(src, 'latest.json'))) fail(`Nothing is built for ${version}: run "node tools/release/release.mjs build ${version} --server https://<the server>" first.`);
  // the release tool's own publish, into a folder on this computer: it holds the rule that a version never goes down
  const local = path.join(CLOUD, 'releases');
  const pub = spawnSync(process.execPath, [path.join(ROOT, 'tools', 'release', 'release.mjs'), 'publish', version, '--to', local, ...(opts.force ? ['--force'] : [])], { encoding: 'utf8', windowsHide: true });
  if (pub.status !== 0) fail(lastLine(pub.stderr || pub.stdout));
  const files = readdirSync(src).filter((f) => f !== 'latest.json' && statSync(path.join(src, f)).isFile());
  await mustRun(m, 'mkdir -p ~/tavio/releases', 'Connecting');
  for (const f of files) {
    if (!/^[A-Za-z0-9._-]+$/.test(f)) fail(`A file in ${shown(src)} has a name that cannot be sent: ${f}`);
    say(`sending ${f} (${(statSync(path.join(src, f)).size / 1048576).toFixed(1)} MiB) ...`);
    await sendFile(m, path.join(src, f), `tavio/releases/${f}`);
  }
  // latest.json last: the server never offers an installer that is not there yet
  await sendFile(m, path.join(src, 'latest.json'), 'tavio/releases/latest.json');
  say(`Version ${version} is in the server's releases folder.`);
  if (m.serverName) {
    try {
      const r = await fetch(`https://${m.serverName}/v1/app/update/windows/x86_64/0.0.0`, { signal: AbortSignal.timeout(15000) });
      const offered = r.status === 200 ? (await r.json()).version : null;
      say(offered ? `The server offers version ${offered} now. The download page: https://${m.serverName}/download` : `The server answered ${r.status} for the update question: it does not offer the release yet.`);
    } catch { say(`https://${m.serverName} did not answer the update question from this computer.`); }
  }
}

async function backup(opts) {
  const m = machine(opts);
  const out = await mustRun(m, 'bash ~/tavio/code/deploy/backup.sh', 'The backup');
  const name = /backup written: \S*\/(20\d\d-\d\d-\d\d_\d{6})\b/.exec(out)?.[1];
  if (!name) fail(`The machine did not say where the backup is: ${lastLine(out)}`);
  const dest = path.join(CLOUD, 'backups', name);
  mkdirSync(dest, { recursive: true });
  for (const f of ['database.dump', 'media.tar.gz', 'settings.env']) {
    const r = await remote(m, `cat ~/tavio/backups/${name}/${f}`, { toFile: path.join(dest, f) });
    if (r.status !== 0) fail(`${f} could not be brought here: ${whyNot(m, r.stderr)}`);
    const want = (await mustRun(m, `sha256sum ~/tavio/backups/${name}/${f} | cut -d' ' -f1`, 'Checking the copy')).trim();
    if (createHash('sha256').update(readFileSync(path.join(dest, f))).digest('hex') !== want) fail(`${f} did not arrive whole. Run this again.`);
  }
  say(`The backup is on the machine and here: ${shown(dest)} (the database, the media folder, the settings with the master key).`);
  say('That folder holds secrets: keep it on this computer, or on a drive only you use.');
}

async function check(opts) {
  const m = machine(opts);
  const name = m.serverName ?? (await mustRun(m, "sed -n 's/^SERVER_NAME=//p' ~/tavio/.env | tail -n 1", 'Reading the server\'s name')).trim();
  say(`1. https://${name}/v1/health from this computer: ${(await httpsAnswers(name)) ? 'answers' : 'does NOT answer'}`);
  say('2. The three parts on the machine (each must say "running" or "Up"):');
  await remote(m, 'cd ~/tavio/code/deploy && sudo docker compose ps', { show: true });
  say('3. The server\'s last lines:');
  await remote(m, 'cd ~/tavio/code/deploy && sudo docker compose logs --tail 15 --no-log-prefix server', { show: true });
  say('And the key guard:');
  await remote(m, 'cd ~/tavio/code/deploy && sudo docker compose exec -T server takes-server guard check </dev/null', { show: true });
}

if (process.argv[1] && path.resolve(process.argv[1]) === here) try {
  const { command, rest, opts } = parse(process.argv.slice(2));
  const commands = { up: () => up(opts), release: () => release(opts, rest), backup: () => backup(opts), check: () => check(opts) };
  if (!command || !Object.hasOwn(commands, command)) fail(`usage: ${ME} up --host <the static IP> --ssh-key <the .pem file> | release <version> | backup | check`);
  await commands[command]();
} catch (e) {
  console.error(e instanceof Fail ? e.message : `unexpected error: ${e.message}`);
  process.exit(1);
}
