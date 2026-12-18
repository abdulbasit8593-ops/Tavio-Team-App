#!/usr/bin/env node
// Cuts a release of the desktop app: the updater signing key, the signed NSIS installer and the update description
// (latest.json) the team server hands to installed apps. Run from anywhere; paths are taken from this file's place.
// How-to and the owner's steps: docs/release.md.
//
//   node tools/release/release.mjs keygen
//   node tools/release/release.mjs build <version> [--server <https://...>] [--notes <text>] [--check [--hidden]]
//   node tools/release/release.mjs publish <version> --to <releases folder> [--force]
//
// build --check: the same installer under another name ("Tavio Generator Check", com.tavio.generator.check), to try
// an install beside the real app without touching it. It is signed with a throwaway key of its own
// (dev-data/release/check), written to dist-release/check-<version>/, and every file the build changes is put back.
// With --hidden its window is never shown: for a check by a program (through the DevTools Protocol) while a person
// uses the computer.
//
// The private key stays in dev-data/release (git-ignored) and reaches the build only through its environment;
// nothing here prints it. Optional key password: TAKES_UPDATER_KEY_PASSWORD (for keygen and every build).

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

// TAKES_RELEASE_ROOT replaces the repository folder (the tests run the tool on a temporary copy of its layout)
const ROOT = process.env.TAKES_RELEASE_ROOT
  ? path.resolve(process.env.TAKES_RELEASE_ROOT)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const APP = path.join(ROOT, 'app');
const CONF = path.join(APP, 'src-tauri', 'tauri.conf.json');
const CARGO = path.join(ROOT, 'Cargo.toml');
const PKG = path.join(APP, 'package.json');
const PKG_LOCK = path.join(APP, 'package-lock.json');
const KEY_DIR = path.join(ROOT, 'dev-data', 'release');
const KEY = path.join(KEY_DIR, 'updater.key');
const PUB = `${KEY}.pub`;
const OUT = path.join(ROOT, 'dist-release');
const CARGO_LOCK = path.join(ROOT, 'Cargo.lock');
// the check build (build --check): its other name, its own throwaway key, and where the files it changes wait
const CHECK = { product: 'Tavio Generator Check', identifier: 'com.tavio.generator.check' };
const CHECK_DIR = path.join(KEY_DIR, 'check');
const CHECK_KEY = path.join(CHECK_DIR, 'updater.key');
const CHECK_KEPT = path.join(CHECK_DIR, 'kept');
const CONFIG = path.join(ROOT, 'tools', 'release', 'release.config.json');
const TAURI = path.join(APP, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
const LATEST = 'latest.json';
/** Three plain numbers: the Windows installer's version cannot carry a pre-release tag. */
const VERSION_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
/** The installer's architecture tag (in its file name) as the updater names it. */
const ARCH = { x64: 'x86_64', x86: 'i686', arm64: 'aarch64' };

const USAGE = `Usage:
  node tools/release/release.mjs keygen
      Makes the updater signing key in dev-data/release (once) and puts its public key in tauri.conf.json.
  node tools/release/release.mjs build <version> [--server <https://...>] [--notes <text>] [--check [--hidden]]
      Sets <version> everywhere, builds the signed NSIS installer and writes dist-release/<version>/.
      --server (or "server" in release.config.json): the team server's address. The app's sign-in page
      starts with it, and latest.json gets the full download address.
      --check: builds "Tavio Generator Check" instead, an app of its own beside the real one, into
      dist-release/check-<version>/, and puts every changed file back. --hidden: its window is never shown.
  node tools/release/release.mjs publish <version> --to <releases folder> [--force]
      Copies dist-release/<version>/ into the team server's releases folder (TAKES_RELEASES_DIR).`;

class Refusal extends Error {}

/** Stops with one line that says what to do. */
function fail(message) {
  throw new Refusal(message);
}

const rel = (p) => path.relative(ROOT, p).split(path.sep).join('/');

function readJson(p) {
  try {
    return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, ''));
  } catch (e) {
    fail(`${rel(p)} cannot be read: ${e.message}`);
  }
}

/** Writes `text` (with \n line ends) keeping the line ends the file has now. */
function writeText(p, text) {
  const old = fs.existsSync(p) ? fs.readFileSync(p, 'utf8') : '';
  fs.writeFileSync(p, old.includes('\r\n') ? text.replace(/\r?\n/g, '\r\n') : text);
}

function writeJson(p, value) {
  writeText(p, `${JSON.stringify(value, null, 2)}\n`);
}

function compareVersions(a, b) {
  const pa = a.split('.').map(Number);
  const pb = b.split('.').map(Number);
  for (let i = 0; i < 3; i += 1) {
    if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) < (pb[i] ?? 0) ? -1 : 1;
  }
  return 0;
}

/** `--name value` options and the plain arguments. */
function parseArgs(argv) {
  const opts = {};
  const rest = [];
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--force') opts.force = true;
    else if (a === '--check') opts.check = true;
    else if (a === '--hidden') opts.hidden = true;
    else if (a.startsWith('--')) {
      const value = argv[i + 1];
      if (value === undefined || value.startsWith('--')) fail(`${a} needs a value`);
      opts[a.slice(2)] = value;
      i += 1;
    } else rest.push(a);
  }
  return { opts, rest };
}

/** tools/release/release.config.json; every value can be replaced by an environment variable. */
function releaseConfig() {
  const cfg = fs.existsSync(CONFIG) ? readJson(CONFIG) : {};
  const pick = (env, key, fallback = '') => (process.env[env] ?? cfg[key] ?? fallback).toString().trim();
  return {
    server: pick('TAKES_RELEASE_SERVER', 'server'),
    // a thumbprint copied from the Windows certificate dialog carries spaces and an invisible mark: hex digits only
    thumbprint: pick('TAKES_SIGN_THUMBPRINT', 'windowsCertificateThumbprint').replace(/[^0-9A-Fa-f]/g, ''),
    timestampUrl: pick('TAKES_SIGN_TIMESTAMP_URL', 'windowsTimestampUrl'),
    digest: pick('TAKES_SIGN_DIGEST', 'windowsDigestAlgorithm', 'sha256') || 'sha256',
  };
}

function needTauri() {
  if (!fs.existsSync(TAURI)) fail('the Tauri CLI is missing: run "npm install" in app/ first');
}

function updaterPubkey(conf) {
  return (conf.plugins?.updater?.pubkey ?? '').trim();
}

// ---------- keygen ----------

function keygen() {
  if (fs.existsSync(KEY)) {
    fail(
      `a key exists already (${rel(KEY)}). Apps installed from releases signed with it trust only its public key, ` +
        'so a new key would stop their updates. Keep it; delete it by hand only before the team installs anything.',
    );
  }
  needTauri();
  fs.mkdirSync(KEY_DIR, { recursive: true });
  const args = [TAURI, 'signer', 'generate', '--ci', '-w', KEY];
  const password = process.env.TAKES_UPDATER_KEY_PASSWORD;
  if (password) args.push('-p', password);
  // the signer's own output is not shown: it is not needed and should never be pasted anywhere
  const r = spawnSync(process.execPath, args, { cwd: APP, encoding: 'utf8', env: { ...process.env, CI: 'true' } });
  if (r.status !== 0 || !fs.existsSync(KEY) || !fs.existsSync(PUB)) {
    // the signer's last line is shown to say why, but never the key or its password if it happens to be in it
    let why = (r.stderr ?? '').trim().split('\n').pop();
    for (const secret of [fs.existsSync(KEY) ? fs.readFileSync(KEY, 'utf8').trim() : '', password ?? '']) {
      if (secret) why = why.split(secret).join('[hidden]');
    }
    fail(`the Tauri signer could not make the key${why ? `: ${why}` : ''}`);
  }
  const pub = fs.readFileSync(PUB, 'utf8').trim();
  const conf = readJson(CONF);
  const current = updaterPubkey(conf);
  console.log(`Made the updater key: ${rel(KEY)} (private, never commit or share it) and ${rel(PUB)}.`);
  if (current === '') {
    conf.plugins ??= {};
    conf.plugins.updater ??= {};
    conf.plugins.updater.pubkey = pub;
    writeJson(CONF, conf);
    console.log(`Put the public key into ${rel(CONF)} (plugins.updater.pubkey). Commit that file.`);
  } else if (current !== pub) {
    console.log(
      `${rel(CONF)} already holds another public key. If this new key is the one to use, paste this into ` +
        'plugins.updater.pubkey (installed apps keep trusting the old one until they get a build with the new one):',
    );
  }
  console.log(`Public key:\n${pub}`);
  console.log(
    'Keep a copy of the private key file (and its password, if you set TAKES_UPDATER_KEY_PASSWORD) somewhere safe: ' +
      'without it no update can ever reach the installed apps.',
  );
}

// ---------- build ----------

/** Sets the version in tauri.conf.json, the workspace Cargo.toml and app/package.json (+ its lock file). */
function setVersion(version) {
  const conf = readJson(CONF);
  conf.version = version;
  writeJson(CONF, conf);

  const cargo = fs.readFileSync(CARGO, 'utf8');
  const section = /(\[workspace\.package\][^[]*?\n\s*version\s*=\s*")[^"]*(")/;
  if (!section.test(cargo)) fail(`${rel(CARGO)} has no version in [workspace.package]`);
  fs.writeFileSync(CARGO, cargo.replace(section, `$1${version}$2`));

  const pkg = readJson(PKG);
  pkg.version = version;
  writeJson(PKG, pkg);
  if (fs.existsSync(PKG_LOCK)) {
    const lock = readJson(PKG_LOCK);
    lock.version = version;
    if (lock.packages?.['']) lock.packages[''].version = version;
    writeJson(PKG_LOCK, lock);
  }
}

function targetDir() {
  const t = process.env.CARGO_TARGET_DIR;
  if (!t) return path.join(ROOT, 'target');
  // cargo runs in app/src-tauri: a relative CARGO_TARGET_DIR is taken from there
  return path.isAbsolute(t) ? t : path.resolve(APP, 'src-tauri', t);
}

/** A name the server's files route accepts: letters, digits, `.`, `_` and `-` only. */
function safeName(name) {
  return name.replace(/[^A-Za-z0-9._-]/g, '_');
}

/**
 * The installer the build made among `files`: `<product>_<version>_<arch>-setup.exe`, as the Tauri bundler names it
 * (a space in the product name may come out as any other run of marks). Never an installer of another product name,
 * such as one left from before the app was renamed, nor of another version.
 */
function findInstaller(files, product, version) {
  const words = String(product).split(/[^A-Za-z0-9]+/).filter(Boolean);
  if (words.length === 0) return undefined;
  const re = new RegExp(`^${words.join('[^A-Za-z0-9]+')}_${version.replace(/\./g, '\\.')}_(x64|x86|arm64)-setup\\.exe$`);
  return files.find((f) => re.test(f));
}

function sha256(p) {
  return createHash('sha256').update(fs.readFileSync(p)).digest('hex');
}

/** The `takes` program (the command line, and the agent door Claude Code talks to) as cargo names it. */
const TAKES_EXE = process.platform === 'win32' ? 'takes.exe' : 'takes';

/**
 * Builds `takes` for the release and puts a copy where the installer build takes it from. The copy is in a folder of
 * its own: the app's build copies every bundled file into `target/release`, and cargo's own `takes` is already there
 * under that name. Returns the copy's path.
 */
function buildTakes() {
  console.log('Building takes (the program Claude Code talks to)...');
  // from app/src-tauri, like the app's own build, so a relative CARGO_TARGET_DIR means the same folder
  const r = spawnSync('cargo', ['build', '--release', '-p', 'takes-cli'], { cwd: path.join(APP, 'src-tauri'), stdio: 'inherit' });
  if (r.status !== 0) fail('building takes failed (see above)');
  const built = path.join(targetDir(), 'release', TAKES_EXE);
  if (!fs.existsSync(built)) fail(`the build made no ${rel(built)}`);
  const dir = path.join(targetDir(), 'release', 'takes-bundle');
  fs.mkdirSync(dir, { recursive: true });
  const copy = path.join(dir, TAKES_EXE);
  fs.copyFileSync(built, copy);
  return copy;
}

/**
 * The Google Flow helper and the app's Chrome extension, as the installer carries them: the folder `node
 * flow/build.mjs` makes (`flow/dist/tavio-flow-helper`, about 130 MB, most of it Playwright's driver) and
 * `flow/extension`. A release is not built without them: the helper's folder is not in git, so it must be built on
 * the release computer first (docs/v2/FLOW.md, "Build the package").
 */
function flowParts() {
  const helper = path.join(ROOT, 'flow', 'dist', 'tavio-flow-helper');
  const extension = path.join(ROOT, 'flow', 'extension');
  if (!fs.existsSync(path.join(helper, 'tavio-flow-helper.exe'))) {
    fail(`the Google Flow helper is not built yet: run "node flow/build.mjs" first (it makes ${rel(helper)}), then build the release again`);
  }
  if (!fs.existsSync(path.join(extension, 'manifest.json'))) fail(`the Chrome extension is missing: ${rel(extension)}`);
  // a folder is named with a slash at its end: all of it goes along
  return { helper: `${helper}${path.sep}`, extension: `${extension}${path.sep}` };
}

/**
 * The config merged over tauri.conf.json for one release build (the only place `createUpdaterArtifacts` is set).
 * With `takes` (the path `buildTakes` gives), the installer puts that program next to the app's own, where the
 * Connect Claude button looks for it. It is named here and not in tauri.conf.json because a bundled file must exist
 * whenever the app is compiled, also for a plain `cargo check`.
 */
function buildExtraConfig(cfg, takes, flow, check) {
  const extra = { bundle: { createUpdaterArtifacts: true } };
  // the check build: another name and identifier (its own install folder, Start menu entry, data folder and saved
  // sign-in), its window says so, and it trusts the throwaway key only
  if (check) {
    extra.productName = CHECK.product;
    extra.identifier = CHECK.identifier;
    if (check.windows) extra.app = { windows: check.windows.map((w) => ({ ...w, title: CHECK.product, ...(check.hidden ? { visible: false } : {}) })) };
    extra.plugins = { updater: { pubkey: check.pubkey } };
  }
  if (takes) extra.bundle.resources = { [takes]: TAKES_EXE };
  // Google Flow: the helper's folder and the Chrome extension go beside the app, where its core looks for them
  // (`<app folder>/flow/helper/tavio-flow-helper.exe`, `<app folder>/flow/extension/`: crates/app-core/src/flow.rs)
  if (flow) extra.bundle.resources = { ...extra.bundle.resources, [flow.helper]: 'flow/helper/', [flow.extension]: 'flow/extension/' };
  if (cfg.thumbprint) {
    extra.bundle.windows = { certificateThumbprint: cfg.thumbprint, digestAlgorithm: cfg.digest };
    if (cfg.timestampUrl) extra.bundle.windows.timestampUrl = cfg.timestampUrl;
  }
  return extra;
}

/** The arguments of `node tauri.js build`: the extra config goes in through `--config`, never into tauri.conf.json. */
function tauriBuildArgs(tauri, extraPath) {
  return [tauri, 'build', '--ci', '--bundles', 'nsis', '--config', extraPath];
}

/** The files a build writes the version into (Cargo.lock by cargo itself), with the name each is kept under. */
const VERSION_FILES = [[CONF, 'tauri.conf.json'], [CARGO, 'Cargo.toml'], [CARGO_LOCK, 'Cargo.lock'], [PKG, 'package.json'], [PKG_LOCK, 'package-lock.json']];

/** Before a check build: a copy of every file it will change, so they can be put back whatever happens. */
function keepFiles() {
  fs.mkdirSync(CHECK_KEPT, { recursive: true });
  for (const [file, name] of VERSION_FILES) if (fs.existsSync(file)) fs.copyFileSync(file, path.join(CHECK_KEPT, name));
}

/** Puts the kept files back (also at the next start, when a check build was cut off). True when there were any. */
function putBack() {
  if (!fs.existsSync(CHECK_KEPT)) return false;
  for (const [file, name] of VERSION_FILES) {
    const kept = path.join(CHECK_KEPT, name);
    if (fs.existsSync(kept)) fs.copyFileSync(kept, file);
  }
  fs.rmSync(CHECK_KEPT, { recursive: true, force: true });
  return true;
}

/** The check build's own throwaway key (made when missing). It is never the release key, and tauri.conf.json is
 *  not changed for it: its public key reaches the build through the extra config. */
function checkKey() {
  const pubFile = `${CHECK_KEY}.pub`;
  if (!fs.existsSync(CHECK_KEY) || !fs.existsSync(pubFile)) {
    fs.mkdirSync(CHECK_DIR, { recursive: true });
    for (const f of [CHECK_KEY, pubFile]) fs.rmSync(f, { force: true });
    // the signer's own output is not shown
    const r = spawnSync(process.execPath, [TAURI, 'signer', 'generate', '--ci', '-w', CHECK_KEY], { cwd: APP, encoding: 'utf8', env: { ...process.env, CI: 'true' }, windowsHide: true });
    if (r.status !== 0 || !fs.existsSync(CHECK_KEY) || !fs.existsSync(pubFile)) fail('the Tauri signer could not make the key of the check build');
  }
  return { key: fs.readFileSync(CHECK_KEY, 'utf8').trim(), pub: fs.readFileSync(pubFile, 'utf8').trim() };
}

function build(version, opts) {
  if (!VERSION_RE.test(version ?? '')) fail(`give the version as three numbers, for example: build 0.2.0`);
  needTauri();
  if (putBack()) console.log('A check build was cut off earlier: the files it had changed are put back.');
  if (opts.hidden && !opts.check) fail('--hidden is for a check build only: add --check');
  if (!opts.check) return buildNow(version, opts, null);
  keepFiles();
  try {
    return buildNow(version, opts, checkKey());
  } finally {
    putBack();
    console.log('The check build changed nothing for good: the version files are as they were.');
  }
}

function buildNow(version, opts, check) {
  if (!check && (!fs.existsSync(KEY) || !fs.existsSync(PUB))) fail('there is no updater key yet: run "node tools/release/release.mjs keygen" first');
  const pub = check ? check.pub : fs.readFileSync(PUB, 'utf8').trim();
  const conf = readJson(CONF);
  if (!check && updaterPubkey(conf) !== pub) {
    fail(`plugins.updater.pubkey in ${rel(CONF)} is not the public key of ${rel(KEY)}: put ${rel(PUB)}'s text there`);
  }
  if (compareVersions(version, conf.version ?? '0.0.0') < 0) {
    fail(`${version} is lower than the current version ${conf.version}: installed apps only ever move up`);
  }
  const cfg = releaseConfig();
  if (cfg.thumbprint && cfg.thumbprint.length !== 40) {
    fail('the certificate thumbprint must be the 40 hex digits of its SHA-1 thumbprint (windowsCertificateThumbprint)');
  }
  const server = (opts.server ?? cfg.server).trim().replace(/\/+$/, '');
  if (server && !/^https:\/\/[^/\s]+$/.test(server) && !/^http:\/\/(127\.0\.0\.1|localhost)(:\d+)?$/.test(server)) {
    fail(`--server must be the server's address, such as https://takes.example.com`);
  }

  setVersion(version);

  // built after the version is set, so `takes --version` says the release's own
  const takes = buildTakes();
  const flow = flowParts();
  // merged over tauri.conf.json for this build only: updater artifacts (the installer's .sig), the `takes` program
  // beside the app and, when a certificate is set up, Windows code signing
  const extra = buildExtraConfig(cfg, takes, flow, check ? { pubkey: pub, windows: conf.app?.windows, hidden: Boolean(opts.hidden) } : null);
  fs.mkdirSync(KEY_DIR, { recursive: true });
  const extraPath = path.join(KEY_DIR, `build-config-${process.pid}.json`);
  fs.writeFileSync(extraPath, JSON.stringify(extra, null, 2));
  const env = {
    ...process.env,
    CI: 'true',
    TAURI_SIGNING_PRIVATE_KEY: check ? check.key : fs.readFileSync(KEY, 'utf8').trim(),
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: check ? '' : (process.env.TAKES_UPDATER_KEY_PASSWORD ?? ''),
  };
  delete env.TAURI_SIGNING_PRIVATE_KEY_PATH;
  // the team server this installer is for: compiled into the app, whose sign-in page then starts with it
  // (crates/app-core/src/config.rs, `default_server`). Without a server address the app has none, as before.
  if (server) env.TAKES_DEFAULT_SERVER = server;
  else delete env.TAKES_DEFAULT_SERVER;
  console.log(`Building ${check ? `${CHECK.product} ` : ''}${version}${cfg.thumbprint ? ' (code signed)' : ' (not code signed: no certificate set up)'}...`);
  console.log(server ? `The sign-in page starts with the server address ${server}.` : 'No server address is set ("server" in tools/release/release.config.json or --server): the sign-in page starts empty.');
  let r;
  try {
    r = spawnSync(process.execPath, tauriBuildArgs(TAURI, extraPath), {
      cwd: APP,
      env,
      stdio: 'inherit',
    });
  } finally {
    fs.rmSync(extraPath, { force: true });
  }
  if (r.status !== 0) fail('the build failed (see above)');

  const nsis = path.join(targetDir(), 'release', 'bundle', 'nsis');
  // the installer of this app's name: one left there under another name (the app was renamed) is never taken
  const product = check ? CHECK.product : String(conf.productName ?? '').trim();
  const setup = fs.existsSync(nsis) ? findInstaller(fs.readdirSync(nsis), product, version) : undefined;
  if (!setup) fail(`no installer for ${product || 'the app'} ${version} in ${rel(nsis)}`);
  const sig = path.join(nsis, `${setup}.sig`);
  if (!fs.existsSync(sig)) fail(`the build made no signature (${rel(sig)}): is the updater key set?`);
  const archTag = /_(x64|x86|arm64)-setup\.exe$/.exec(setup)?.[1];
  if (!archTag) fail(`cannot tell the architecture of ${setup}`);

  const dir = path.join(OUT, check ? `check-${version}` : version);
  fs.mkdirSync(dir, { recursive: true });
  const name = safeName(setup);
  fs.copyFileSync(path.join(nsis, setup), path.join(dir, name));
  fs.copyFileSync(sig, path.join(dir, `${name}.sig`));
  const latest = {
    version,
    notes: opts.notes ?? '',
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: {
      [`windows-${ARCH[archTag]}`]: {
        // without a server address the team server fills in its own (TAKES_PUBLIC_URL)
        url: server ? `${server}/v1/app/files/${name}` : name,
        signature: fs.readFileSync(sig, 'utf8').trim(),
      },
    },
  };
  fs.writeFileSync(path.join(dir, LATEST), `${JSON.stringify(latest, null, 2)}\n`);
  const bytes = fs.statSync(path.join(dir, name)).size;
  console.log(`\n${check ? `The check build of ${version}` : `Release ${version}`} is in ${rel(dir)}:`);
  console.log(`  ${name}  ${(bytes / 1048576).toFixed(2)} MiB  sha256 ${sha256(path.join(dir, name))}`);
  console.log(`  ${name}.sig`);
  console.log(`  ${LATEST}  (download address: ${latest.platforms[Object.keys(latest.platforms)[0]].url})`);
  if (check) {
    console.log(`\nIt installs as "${CHECK.product}", beside the real app. It is not for the team and is never published.`);
    return;
  }
  console.log(`\nNext: node tools/release/release.mjs publish ${version} --to <the server's releases folder>`);
  console.log('Commit the version change (tauri.conf.json, Cargo.toml, Cargo.lock, app/package.json, app/package-lock.json).');
}

// ---------- publish ----------

function publish(version, opts) {
  if (!VERSION_RE.test(version ?? '')) fail('give the version as three numbers, for example: publish 0.2.0 --to <folder>');
  if (!opts.to) fail("say where the server's releases folder is: --to <folder>");
  const src = path.join(OUT, version);
  const latestPath = path.join(src, LATEST);
  if (!fs.existsSync(latestPath)) fail(`nothing is built for ${version}: run "node tools/release/release.mjs build ${version}" first`);
  const latest = readJson(latestPath);
  for (const p of Object.values(latest.platforms ?? {})) {
    const file = p.url.split('/').pop();
    if (!fs.existsSync(path.join(src, file))) fail(`${rel(src)} lacks ${file}, which ${LATEST} points at`);
  }
  const dest = path.resolve(opts.to);
  fs.mkdirSync(dest, { recursive: true });
  const live = path.join(dest, LATEST);
  if (fs.existsSync(live) && !opts.force) {
    const was = readJson(live).version;
    if (typeof was === 'string' && VERSION_RE.test(was) && compareVersions(version, was) < 0) {
      fail(`${dest} offers ${was}, which is newer than ${version}; add --force to offer ${version} anyway (installed apps never go back)`);
    }
  }
  const files = fs.readdirSync(src).filter((f) => f !== LATEST);
  for (const f of files) fs.copyFileSync(path.join(src, f), path.join(dest, f));
  // latest.json goes last and whole: the server never offers an installer that is not there yet
  const tmp = `${live}.tmp`;
  fs.copyFileSync(latestPath, tmp);
  fs.renameSync(tmp, live);
  console.log(`Published ${version} to ${dest} (${files.length + 1} files). Older installers there are kept.`);
  console.log('Signed-in apps get it at their next start or sign-in, or within 6 hours, then show "A new version is ready."');
}

// ---------- main ----------

function main(argv) {
  const [command, ...args] = argv;
  const { opts, rest } = parseArgs(args);
  switch (command) {
    case 'keygen':
      return keygen();
    case 'build':
      return build(rest[0], opts);
    case 'publish':
      return publish(rest[0], opts);
    default:
      console.log(USAGE);
      if (command && command !== 'help' && command !== '--help') process.exitCode = 1;
  }
}

/** Runs a command; a refusal is one line on stderr and exit code 1. */
function run(argv) {
  try {
    main(argv);
  } catch (e) {
    if (!(e instanceof Refusal)) throw e;
    console.error(`release: ${e.message}`);
    process.exitCode = 1;
  }
}

export { ARCH, CHECK, VERSION_RE, buildExtraConfig, buildTakes, compareVersions, findInstaller, main, parseArgs, run, safeName, tauriBuildArgs, Refusal };

// only when this file is started with node, not when a test imports it
/** True when node started this file: `import.meta.main`, else the same real file however its path is spelled. */
function startedDirectly() {
  if (typeof import.meta.main === 'boolean') return import.meta.main;
  if (!process.argv[1]) return false;
  try {
    const real = (p) => {
      const r = fs.realpathSync.native(p);
      return process.platform === 'win32' ? r.toLowerCase() : r;
    };
    return real(process.argv[1]) === real(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
}

if (startedDirectly()) run(process.argv.slice(2));
