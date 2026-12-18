// Tests of tools/release/release.mjs (`node --test tools/release/release.test.mjs`).
//
// Nothing here runs `tauri build` or real signing. The tool is started as a child process with TAKES_RELEASE_ROOT
// pointing at a temporary copy of the repository layout it needs, and its `app/node_modules/@tauri-apps/cli/tauri.js`
// is a fake that records how it was called and writes a stand-in installer and signature. The real
// dev-data/release/updater.key is never touched: every key lives in a temp folder.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { buildExtraConfig, compareVersions, findInstaller, parseArgs, Refusal, safeName, tauriBuildArgs, VERSION_RE } from './release.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REAL_ROOT = path.resolve(HERE, '..', '..');
const SCRIPT = path.join(HERE, 'release.mjs');

const PRIVATE = 'FAKE-PRIVATE-KEY-DO-NOT-PRINT-0123456789';
const PUBLIC = 'FAKE-PUBLIC-KEY-abc';
const PASSWORD = 'pw-for-tests-only-4711';
const SIGNATURE = 'untrusted comment: test signature\nRUFAKE\ntrusted comment: timestamp:1\tfile:x\tversion:0.2.0\nQUJD';

/** A fake Tauri CLI: `signer generate` writes a key pair; `build` records its call and writes the installer. */
const FAKE_TAURI = `
const fs = require('node:fs');
const path = require('node:path');
const args = process.argv.slice(2);
const root = process.env.TAKES_RELEASE_ROOT;
if (args[0] === 'signer' && args[1] === 'generate') {
  const key = args[args.indexOf('-w') + 1];
  fs.writeFileSync(key, ${JSON.stringify(PRIVATE)});
  fs.writeFileSync(key + '.pub', ${JSON.stringify(PUBLIC + '\n')});
  // the real signer prints the key; the tool must never pass that on
  console.log('Your keypair was generated. Private: ' + ${JSON.stringify(PRIVATE)});
  console.error('Private: ' + ${JSON.stringify(PRIVATE)});
  process.exit(process.env.FAKE_SIGNER_FAIL ? 1 : 0);
}
if (args[0] === 'build') {
  const conf = JSON.parse(fs.readFileSync(path.join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8'));
  const cfgPath = args[args.indexOf('--config') + 1];
  const call = {
    args,
    cwd: process.cwd(),
    extra: JSON.parse(fs.readFileSync(cfgPath, 'utf8')),
    extraPath: cfgPath,
    hasKeyEnv: process.env.TAURI_SIGNING_PRIVATE_KEY === ${JSON.stringify(PRIVATE)},
    keyPathEnv: process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ?? null,
    password: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? null,
    confHadCreateUpdaterArtifacts: JSON.stringify(conf).includes('createUpdaterArtifacts'),
  };
  fs.appendFileSync(path.join(root, 'calls.jsonl'), JSON.stringify(call) + '\\n');
  if (process.env.FAKE_BUILD_FAIL) process.exit(1);
  const nsis = path.join(root, 'target', 'release', 'bundle', 'nsis');
  fs.mkdirSync(nsis, { recursive: true });
  // the real bundler names the installer <productName>_<version>_<arch>-setup.exe, a space in the name kept
  const name = conf.productName + '_' + conf.version + '_x64-setup.exe';
  fs.writeFileSync(path.join(nsis, name), 'INSTALLER ' + conf.version);
  if (!process.env.FAKE_BUILD_NO_SIG) fs.writeFileSync(path.join(nsis, name + '.sig'), ${JSON.stringify(SIGNATURE)} + '\\n');
  process.exit(0);
}
process.exit(2);
`;

const temps = [];
after(() => {
  for (const d of temps) fs.rmSync(d, { recursive: true, force: true });
});

/** A temporary repository layout; `crlf` writes tauri.conf.json with Windows line ends. */
function makeRoot({ crlf = false, pubkey = '', version = '0.1.0' } = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'takes-release-test-'));
  temps.push(root);
  const conf = { productName: 'Tavio Generator', version, plugins: { updater: { pubkey, requireSignedVersion: true } }, bundle: { active: true } };
  const confText = `${JSON.stringify(conf, null, 2)}\n`;
  const put = (rel, text) => {
    const p = path.join(root, ...rel.split('/'));
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, text);
  };
  put('app/src-tauri/tauri.conf.json', crlf ? confText.replace(/\n/g, '\r\n') : confText);
  put('Cargo.toml', `[workspace]\nmembers = ["a"]\n\n[workspace.package]\nversion = "${version}"\nedition = "2021"\n`);
  put('app/package.json', `${JSON.stringify({ name: 'app', version }, null, 2)}\n`);
  put('app/package-lock.json', `${JSON.stringify({ name: 'app', version, packages: { '': { name: 'app', version } } }, null, 2)}\n`);
  put('app/node_modules/@tauri-apps/cli/tauri.js', FAKE_TAURI);
  put('tools/release/release.config.json', JSON.stringify({ server: '', windowsCertificateThumbprint: '' }));
  return root;
}

function release(root, args, env = {}) {
  const e = { ...process.env, TAKES_RELEASE_ROOT: root, ...env };
  delete e.CARGO_TARGET_DIR;
  for (const k of ['TAKES_RELEASE_SERVER', 'TAKES_SIGN_THUMBPRINT', 'TAKES_SIGN_TIMESTAMP_URL', 'TAKES_SIGN_DIGEST', 'TAKES_UPDATER_KEY_PASSWORD']) {
    if (!(k in env)) delete e[k];
  }
  const r = spawnSync(process.execPath, [SCRIPT, ...args], { encoding: 'utf8', env: e });
  return { code: r.status, out: r.stdout, err: r.stderr, all: `${r.stdout}\n${r.stderr}` };
}

const json = (root, rel) => JSON.parse(fs.readFileSync(path.join(root, ...rel.split('/')), 'utf8'));
const calls = (root) => {
  const p = path.join(root, 'calls.jsonl');
  return fs.existsSync(p) ? fs.readFileSync(p, 'utf8').trim().split('\n').map((l) => JSON.parse(l)) : [];
};

/** A root with a key pair whose public half is in tauri.conf.json: ready to build. */
function readyRoot(opts = {}) {
  const root = makeRoot({ ...opts, pubkey: PUBLIC });
  const dir = path.join(root, 'dev-data', 'release');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'updater.key'), PRIVATE);
  fs.writeFileSync(path.join(dir, 'updater.key.pub'), `${PUBLIC}\n`);
  return root;
}

describe('the pure parts', () => {
  test('the version must be three plain numbers', () => {
    for (const ok of ['0.0.0', '0.1.0', '1.2.3', '10.20.30', '0.1.10']) assert.ok(VERSION_RE.test(ok), ok);
    for (const bad of ['', '1', '1.2', '1.2.3.4', '1.2.3-beta', '1.2.3+1', 'v1.2.3', '01.2.3', '1.02.3', '1.2.-3', ' 1.2.3', '1.2.3\n', 'a.b.c']) {
      assert.ok(!VERSION_RE.test(bad), JSON.stringify(bad));
    }
  });

  test('versions compare as numbers, not as text', () => {
    assert.equal(compareVersions('0.1.10', '0.1.9'), 1);
    assert.equal(compareVersions('0.1.9', '0.1.10'), -1);
    assert.equal(compareVersions('1.0.0', '0.99.99'), 1);
    assert.equal(compareVersions('0.2.0', '0.2.0'), 0);
    assert.equal(compareVersions('0.10.0', '0.9.9'), 1);
  });

  test('arguments: options with a value, --force alone, the rest plain', () => {
    assert.deepEqual(parseArgs(['0.2.0', '--to', 'D:/x y', '--force']), { opts: { to: 'D:/x y', force: true }, rest: ['0.2.0'] });
    assert.deepEqual(parseArgs(['--notes', 'a b', '1.0.0']), { opts: { notes: 'a b' }, rest: ['1.0.0'] });
    assert.throws(() => parseArgs(['--to']), Refusal);
    assert.throws(() => parseArgs(['--to', '--force']), Refusal);
  });

  test('an installer name is cut down to what the server accepts', () => {
    assert.equal(safeName('Tavio Generator_0.2.0_x64-setup.exe'), 'Tavio_Generator_0.2.0_x64-setup.exe');
    assert.equal(safeName('Tavio_Generator_0.2.0_x64-setup.exe'), 'Tavio_Generator_0.2.0_x64-setup.exe');
    assert.equal(safeName('My App_0.2.0_x64-setup.exe'), 'My_App_0.2.0_x64-setup.exe');
    assert.equal(safeName('../a b\\c:d.exe'), '.._a_b_c_d.exe');
  });

  test("the installer is the one named after the app and the version, never another product's or version's", () => {
    const files = [
      'Takes_0.2.0_x64-setup.exe', // the app's old name, left from an earlier build
      'Tavio Generator_0.1.9_x64-setup.exe',
      'Tavio Generator_0.2.0_x64-setup.exe',
      'Tavio Generator_0.2.0_x64-setup.exe.sig',
    ];
    assert.equal(findInstaller(files, 'Tavio Generator', '0.2.0'), 'Tavio Generator_0.2.0_x64-setup.exe');
    assert.equal(findInstaller(files, 'Tavio Generator', '0.1.9'), 'Tavio Generator_0.1.9_x64-setup.exe');
    assert.equal(findInstaller(files, 'Tavio Generator', '0.2.1'), undefined);
    assert.equal(findInstaller(['Tavio Generator_0.20.0_x64-setup.exe'], 'Tavio Generator', '0.2.0'), undefined);
    assert.equal(findInstaller(['Takes_0.2.0_x64-setup.exe'], 'Tavio Generator', '0.2.0'), undefined);
    // a bundler that writes the space as another mark is still read; another architecture tag too
    assert.equal(findInstaller(['Tavio-Generator_0.2.0_arm64-setup.exe'], 'Tavio Generator', '0.2.0'), 'Tavio-Generator_0.2.0_arm64-setup.exe');
    assert.equal(findInstaller(['Tavio Generator_0.2.0_x64-setup.exe'], '', '0.2.0'), undefined);
  });

  test('a plain build asks for updater files only through its own config, with no key in it', () => {
    assert.deepEqual(buildExtraConfig({ thumbprint: '', timestampUrl: '', digest: 'sha256' }), { bundle: { createUpdaterArtifacts: true } });
    const t = 'A'.repeat(40);
    assert.deepEqual(buildExtraConfig({ thumbprint: t, timestampUrl: 'http://ts.example', digest: 'sha384' }), {
      bundle: { createUpdaterArtifacts: true, windows: { certificateThumbprint: t, digestAlgorithm: 'sha384', timestampUrl: 'http://ts.example' } },
    });
    assert.equal(buildExtraConfig({ thumbprint: t, timestampUrl: '', digest: 'sha256' }).bundle.windows.timestampUrl, undefined);
  });

  test('the tauri arguments: nsis only, non-interactive, the extra config through --config', () => {
    assert.deepEqual(tauriBuildArgs('/t/tauri.js', '/tmp/x.json'), ['/t/tauri.js', 'build', '--ci', '--bundles', 'nsis', '--config', '/tmp/x.json']);
  });

  test('the repository keeps createUpdaterArtifacts out of tauri.conf.json (a plain tauri build needs no key)', () => {
    const text = fs.readFileSync(path.join(REAL_ROOT, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8');
    assert.ok(!text.includes('createUpdaterArtifacts'));
    assert.ok(!text.includes('certificateThumbprint'));
  });

  test('importing the tool runs nothing', () => {
    // a module-level main() would print the usage text or fail on the missing command
    const r = spawnSync(process.execPath, ['--input-type=module', '-e', `import ${JSON.stringify(`file:///${SCRIPT.replace(/\\/g, '/')}`)}; console.log('imported');`], {
      encoding: 'utf8',
      env: { ...process.env, TAKES_RELEASE_ROOT: makeRoot() },
    });
    assert.equal(r.stdout.trim(), 'imported');
    assert.equal(r.status, 0);
  });
});

describe('keygen', () => {
  test('makes the key, puts the public key into tauri.conf.json and never prints the private key', () => {
    const root = makeRoot();
    const r = release(root, ['keygen']);
    assert.equal(r.code, 0, r.all);
    assert.ok(fs.existsSync(path.join(root, 'dev-data', 'release', 'updater.key')));
    assert.equal(json(root, 'app/src-tauri/tauri.conf.json').plugins.updater.pubkey, PUBLIC);
    assert.ok(r.all.includes(PUBLIC));
    assert.ok(!r.all.includes(PRIVATE), 'the private key was printed');
  });

  test('refuses to overwrite a key, leaves it as it is and prints nothing secret', () => {
    const root = makeRoot();
    assert.equal(release(root, ['keygen']).code, 0);
    const keyFile = path.join(root, 'dev-data', 'release', 'updater.key');
    fs.writeFileSync(keyFile, 'MY-OWN-KEY-CONTENT');
    const confBefore = fs.readFileSync(path.join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8');
    const r = release(root, ['keygen']);
    assert.equal(r.code, 1);
    assert.match(r.err, /a key exists already/);
    assert.equal(fs.readFileSync(keyFile, 'utf8'), 'MY-OWN-KEY-CONTENT');
    assert.equal(fs.readFileSync(path.join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8'), confBefore);
    assert.ok(!r.all.includes('MY-OWN-KEY-CONTENT') && !r.all.includes(PRIVATE));
  });

  test('a public key already in tauri.conf.json is not replaced; the new one is only shown', () => {
    const root = makeRoot({ pubkey: 'THE-OLD-PUBLIC-KEY' });
    const r = release(root, ['keygen']);
    assert.equal(r.code, 0, r.all);
    assert.equal(json(root, 'app/src-tauri/tauri.conf.json').plugins.updater.pubkey, 'THE-OLD-PUBLIC-KEY');
    assert.match(r.out, /already holds another public key/);
    assert.ok(!r.all.includes(PRIVATE));
  });

  test('the key password is never printed, and a failing signer shows no key', () => {
    const root = makeRoot();
    const r = release(root, ['keygen'], { TAKES_UPDATER_KEY_PASSWORD: PASSWORD });
    assert.equal(r.code, 0, r.all);
    assert.ok(!r.all.includes(PASSWORD) && !r.all.includes(PRIVATE));
    const failing = makeRoot();
    const f = release(failing, ['keygen'], { FAKE_SIGNER_FAIL: '1' });
    assert.equal(f.code, 1);
    assert.ok(!f.all.includes(PRIVATE), f.all);
  });
});

describe('build', () => {
  test('refuses a bad version, a missing key, a key that does not match the app, a lower version and a bad server', () => {
    const noKey = makeRoot({ pubkey: PUBLIC });
    assert.match(release(noKey, ['build', '0.2.0']).err, /no updater key yet/);
    assert.equal(calls(noKey).length, 0);

    const root = readyRoot();
    for (const v of ['', '0.2', '0.2.0-beta', 'v0.2.0']) {
      const r = release(root, v ? ['build', v] : ['build']);
      assert.equal(r.code, 1, v);
      assert.match(r.err, /three numbers/);
    }
    const mismatch = readyRoot();
    const confPath = path.join(mismatch, 'app', 'src-tauri', 'tauri.conf.json');
    const conf = JSON.parse(fs.readFileSync(confPath, 'utf8'));
    conf.plugins.updater.pubkey = 'SOME-OTHER-KEY';
    fs.writeFileSync(confPath, JSON.stringify(conf));
    assert.match(release(mismatch, ['build', '0.2.0']).err, /is not the public key/);

    const higher = readyRoot({ version: '0.3.0' });
    assert.match(release(higher, ['build', '0.2.9']).err, /lower than the current version 0.3.0/);
    assert.equal(json(higher, 'app/src-tauri/tauri.conf.json').version, '0.3.0');

    for (const server of ['http://example.com', 'takes.example.com', 'https://a.example.com/path', 'ftp://x']) {
      const r = release(root, ['build', '0.2.0', '--server', server]);
      assert.equal(r.code, 1, server);
      assert.match(r.err, /--server must be/);
    }
    assert.equal(calls(root).length, 0, 'tauri must not run after a refusal');
    assert.equal(json(root, 'app/src-tauri/tauri.conf.json').version, '0.1.0', 'a refused build changes no version');
  });

  test('a certificate thumbprint that is not 40 hex digits stops the build', () => {
    const root = readyRoot();
    const r = release(root, ['build', '0.2.0'], { TAKES_SIGN_THUMBPRINT: 'ABCD' });
    assert.equal(r.code, 1);
    assert.match(r.err, /40 hex digits/);
    assert.equal(calls(root).length, 0);
  });

  test('passes createUpdaterArtifacts only through --config; tauri.conf.json stays as it is', () => {
    const root = readyRoot();
    const r = release(root, ['build', '0.2.0', '--notes', 'Fixes.']);
    assert.equal(r.code, 0, r.all);
    const [call] = calls(root);
    assert.deepEqual(call.args.slice(0, 6), ['build', '--ci', '--bundles', 'nsis', '--config', call.extraPath]);
    assert.equal(call.args.length, 6);
    assert.deepEqual(call.extra, { bundle: { createUpdaterArtifacts: true } });
    assert.equal(call.confHadCreateUpdaterArtifacts, false);
    assert.equal(path.basename(call.cwd), 'app');
    // the merged config is gone again, and the committed config never got the flag
    assert.ok(!fs.existsSync(call.extraPath));
    assert.ok(!fs.readFileSync(path.join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8').includes('createUpdaterArtifacts'));
  });

  test('the private key reaches the build through its environment only, never an argument or the output', () => {
    const root = readyRoot();
    const r = release(root, ['build', '0.2.0'], { TAKES_UPDATER_KEY_PASSWORD: PASSWORD, TAURI_SIGNING_PRIVATE_KEY_PATH: 'C:/other/key' });
    assert.equal(r.code, 0, r.all);
    const [call] = calls(root);
    assert.equal(call.hasKeyEnv, true);
    assert.equal(call.keyPathEnv, null, 'a key path from the caller must not override the key');
    assert.equal(call.password, PASSWORD);
    assert.ok(!JSON.stringify(call.args).includes(PRIVATE) && !JSON.stringify(call.args).includes(PASSWORD));
    assert.ok(!r.all.includes(PRIVATE) && !r.all.includes(PASSWORD));
  });

  test('a certificate adds code signing to the extra config, with a cleaned thumbprint', () => {
    const root = readyRoot();
    const raw = `${'ab12cd34ef'.repeat(4).replace(/(.{8})/g, '$1 ')}\u200e`;
    const r = release(root, ['build', '0.2.0'], { TAKES_SIGN_THUMBPRINT: raw, TAKES_SIGN_DIGEST: 'sha384', TAKES_SIGN_TIMESTAMP_URL: 'http://ts.example' });
    assert.equal(r.code, 0, r.all);
    const [call] = calls(root);
    assert.deepEqual(call.extra.bundle.windows, { certificateThumbprint: 'ab12cd34ef'.repeat(4), digestAlgorithm: 'sha384', timestampUrl: 'http://ts.example' });
    assert.equal(call.extra.bundle.createUpdaterArtifacts, true);
    assert.match(r.out, /\(code signed\)/);
  });

  test('sets the version in every file and writes the release folder and latest.json', () => {
    const root = readyRoot({ crlf: true });
    const r = release(root, ['build', '0.2.0', '--notes', 'Fixes and more.', '--server', 'https://takes.example.com/']);
    assert.equal(r.code, 0, r.all);
    assert.equal(json(root, 'app/src-tauri/tauri.conf.json').version, '0.2.0');
    assert.match(fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8'), /\[workspace\.package\]\nversion = "0\.2\.0"/);
    assert.equal(json(root, 'app/package.json').version, '0.2.0');
    assert.equal(json(root, 'app/package-lock.json').version, '0.2.0');
    assert.equal(json(root, 'app/package-lock.json').packages[''].version, '0.2.0');
    // tauri.conf.json had Windows line ends and keeps them
    const conf = fs.readFileSync(path.join(root, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8');
    assert.ok(conf.includes('\r\n') && !/[^\r]\n/.test(conf));

    const dir = path.join(root, 'dist-release', '0.2.0');
    assert.deepEqual(fs.readdirSync(dir).sort(), ['Tavio_Generator_0.2.0_x64-setup.exe', 'Tavio_Generator_0.2.0_x64-setup.exe.sig', 'latest.json']);
    const latest = JSON.parse(fs.readFileSync(path.join(dir, 'latest.json'), 'utf8'));
    assert.equal(latest.version, '0.2.0');
    assert.equal(latest.notes, 'Fixes and more.');
    assert.match(latest.pub_date, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
    assert.deepEqual(latest.platforms, {
      'windows-x86_64': { url: 'https://takes.example.com/v1/app/files/Tavio_Generator_0.2.0_x64-setup.exe', signature: SIGNATURE },
    });
  });

  test('without a server address the url is the bare installer name', () => {
    const root = readyRoot();
    assert.equal(release(root, ['build', '0.2.0']).code, 0);
    const latest = json(root, 'dist-release/0.2.0/latest.json');
    assert.equal(latest.platforms['windows-x86_64'].url, 'Tavio_Generator_0.2.0_x64-setup.exe');
    assert.equal(latest.notes, '');
  });

  test("an installer of the app's old name with the same version, left in the bundle folder, is never published", () => {
    const root = readyRoot();
    const nsis = path.join(root, 'target', 'release', 'bundle', 'nsis');
    fs.mkdirSync(nsis, { recursive: true });
    fs.writeFileSync(path.join(nsis, 'Takes_0.2.0_x64-setup.exe'), 'THE OLD APP');
    fs.writeFileSync(path.join(nsis, 'Takes_0.2.0_x64-setup.exe.sig'), 'OLD SIGNATURE\n');
    const r = release(root, ['build', '0.2.0']);
    assert.equal(r.code, 0, r.all);
    const dir = path.join(root, 'dist-release', '0.2.0');
    assert.deepEqual(fs.readdirSync(dir).sort(), ['Tavio_Generator_0.2.0_x64-setup.exe', 'Tavio_Generator_0.2.0_x64-setup.exe.sig', 'latest.json']);
    assert.equal(fs.readFileSync(path.join(dir, 'Tavio_Generator_0.2.0_x64-setup.exe'), 'utf8'), 'INSTALLER 0.2.0');
    assert.equal(json(root, 'dist-release/0.2.0/latest.json').platforms['windows-x86_64'].signature, SIGNATURE);
  });

  test('a failed build and a build without a signature say so and publish nothing', () => {
    const failing = readyRoot();
    const r = release(failing, ['build', '0.2.0'], { FAKE_BUILD_FAIL: '1' });
    assert.equal(r.code, 1);
    assert.match(r.err, /the build failed/);
    assert.ok(!fs.existsSync(path.join(failing, 'dist-release')));
    // the merged config is removed even when the build fails
    assert.ok(!fs.existsSync(calls(failing)[0].extraPath));

    const unsigned = readyRoot();
    const u = release(unsigned, ['build', '0.2.0'], { FAKE_BUILD_NO_SIG: '1' });
    assert.equal(u.code, 1);
    assert.match(u.err, /made no signature/);
    assert.ok(!fs.existsSync(path.join(unsigned, 'dist-release')));
  });
});

describe('publish', () => {
  /** A root with 0.1.5 and 0.2.0 built; returns it and the server's folder. */
  function built() {
    const root = readyRoot();
    assert.equal(release(root, ['build', '0.1.5', '--notes', 'old']).code, 0);
    assert.equal(release(root, ['build', '0.2.0', '--notes', 'new']).code, 0);
    return { root, to: path.join(root, 'server-releases') };
  }

  test('writes latest.json and copies the installer and its signature, keeping older installers', () => {
    const { root, to } = built();
    assert.equal(release(root, ['publish', '0.1.5', '--to', to]).code, 0);
    const r = release(root, ['publish', '0.2.0', '--to', to]);
    assert.equal(r.code, 0, r.all);
    assert.deepEqual(fs.readdirSync(to).sort(), [
      'Tavio_Generator_0.1.5_x64-setup.exe',
      'Tavio_Generator_0.1.5_x64-setup.exe.sig',
      'Tavio_Generator_0.2.0_x64-setup.exe',
      'Tavio_Generator_0.2.0_x64-setup.exe.sig',
      'latest.json',
    ]);
    assert.equal(fs.readFileSync(path.join(to, 'Tavio_Generator_0.2.0_x64-setup.exe'), 'utf8'), 'INSTALLER 0.2.0');
    assert.equal(fs.readFileSync(path.join(to, 'Tavio_Generator_0.2.0_x64-setup.exe.sig'), 'utf8').trim(), SIGNATURE);
    const latest = JSON.parse(fs.readFileSync(path.join(to, 'latest.json'), 'utf8'));
    assert.equal(latest.version, '0.2.0');
    assert.equal(latest.notes, 'new');
    assert.ok(latest.pub_date);
    assert.deepEqual(latest.platforms['windows-x86_64'], { url: 'Tavio_Generator_0.2.0_x64-setup.exe', signature: SIGNATURE });
    // the same text that was built, and no half-written file left behind
    assert.equal(fs.readFileSync(path.join(to, 'latest.json'), 'utf8'), fs.readFileSync(path.join(root, 'dist-release', '0.2.0', 'latest.json'), 'utf8'));
    assert.ok(!fs.existsSync(path.join(to, 'latest.json.tmp')));
  });

  test('refuses to put an older version over a newer one without --force', () => {
    const { root, to } = built();
    assert.equal(release(root, ['publish', '0.2.0', '--to', to]).code, 0);
    const before = fs.readFileSync(path.join(to, 'latest.json'), 'utf8');
    const r = release(root, ['publish', '0.1.5', '--to', to]);
    assert.equal(r.code, 1);
    assert.match(r.err, /offers 0\.2\.0, which is newer than 0\.1\.5; add --force/);
    assert.equal(fs.readFileSync(path.join(to, 'latest.json'), 'utf8'), before, 'latest.json must stay');
    assert.ok(!fs.existsSync(path.join(to, 'Tavio_Generator_0.1.5_x64-setup.exe')), 'nothing is copied on a refusal');
    // with --force it goes
    assert.equal(release(root, ['publish', '0.1.5', '--to', to, '--force']).code, 0);
    assert.equal(json(to, 'latest.json').version, '0.1.5');
  });

  test('compares versions as numbers: 0.1.10 over 0.1.9 is fine, 0.1.9 over 0.1.10 is refused', () => {
    const root = readyRoot();
    for (const v of ['0.1.9', '0.1.10']) assert.equal(release(root, ['build', v]).code, 0, v);
    const to = path.join(root, 'srv');
    assert.equal(release(root, ['publish', '0.1.9', '--to', to]).code, 0);
    assert.equal(release(root, ['publish', '0.1.10', '--to', to]).code, 0);
    assert.equal(release(root, ['publish', '0.1.9', '--to', to]).code, 1);
    assert.equal(json(to, 'latest.json').version, '0.1.10');
  });

  test('publishing the same version again is allowed (a rebuild under the same name)', () => {
    const { root, to } = built();
    assert.equal(release(root, ['publish', '0.2.0', '--to', to]).code, 0);
    assert.equal(release(root, ['publish', '0.2.0', '--to', to]).code, 0);
  });

  test('refuses a bad version, a missing --to, nothing built and a build that lacks its installer', () => {
    const { root, to } = built();
    assert.match(release(root, ['publish', '0.2', '--to', to]).err, /three numbers/);
    assert.match(release(root, ['publish', '0.2.0']).err, /--to <folder>/);
    assert.match(release(root, ['publish', '0.9.0', '--to', to]).err, /nothing is built for 0\.9\.0/);
    fs.rmSync(path.join(root, 'dist-release', '0.2.0', 'Tavio_Generator_0.2.0_x64-setup.exe'));
    const r = release(root, ['publish', '0.2.0', '--to', to]);
    assert.equal(r.code, 1);
    assert.match(r.err, /lacks Tavio_Generator_0\.2\.0_x64-setup\.exe/);
    assert.ok(!fs.existsSync(path.join(to, 'latest.json')));
  });

  test('a live latest.json that cannot be read is a refusal, not a crash', () => {
    const { root, to } = built();
    fs.mkdirSync(to, { recursive: true });
    fs.writeFileSync(path.join(to, 'latest.json'), '{broken');
    const r = release(root, ['publish', '0.2.0', '--to', to]);
    assert.equal(r.code, 1);
    assert.match(r.err, /^release: .*latest\.json cannot be read/);
    assert.ok(!r.err.includes('    at '), 'no stack trace');
  });

  test('prints the usage for no command and fails for an unknown one', () => {
    const root = makeRoot();
    const none = release(root, []);
    assert.equal(none.code, 0);
    assert.match(none.out, /Usage:/);
    const bad = release(root, ['frobnicate']);
    assert.equal(bad.code, 1);
    assert.match(bad.out, /Usage:/);
  });
});

describe('started directly', () => {
  test('runs when started through a differently spelled path (lower-case drive or folder case)', () => {
    const variants = [SCRIPT.replace(/^[A-Z]:/, (d) => d.toLowerCase()), path.join(path.dirname(SCRIPT).toUpperCase(), 'release.mjs'), SCRIPT.split(path.sep).join('/')];
    for (const v of variants) {
      if (!fs.existsSync(v)) continue; // a case-sensitive file system has no such spelling
      const r = spawnSync(process.execPath, [v, 'build', '0.2'], { encoding: 'utf8', env: { ...process.env, TAKES_RELEASE_ROOT: makeRoot() } });
      assert.equal(r.status, 1, `${v}: ${r.stdout}${r.stderr}`);
      assert.match(r.stderr, /three numbers/, v);
    }
  });

  test('a junction to the tools folder still runs the command', { skip: process.platform !== 'win32' }, () => {
    const holder = fs.mkdtempSync(path.join(os.tmpdir(), 'takes-release-junction-'));
    temps.push(holder);
    const link = path.join(holder, 'linked');
    fs.symlinkSync(HERE, link, 'junction');
    const r = spawnSync(process.execPath, [path.join(link, 'release.mjs'), 'build', '0.2'], { encoding: 'utf8', env: { ...process.env, TAKES_RELEASE_ROOT: makeRoot() } });
    assert.equal(r.status, 1, `${r.stdout}${r.stderr}`);
    assert.match(r.stderr, /three numbers/);
  });
});
