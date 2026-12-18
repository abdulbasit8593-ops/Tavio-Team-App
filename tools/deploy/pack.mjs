#!/usr/bin/env node
// Packs what the team server's build needs into one archive, to copy to the server machine (the code is in no
// remote repository). The page for the owner is docs/v2/LIGHTSAIL.md; the technical reference is deploy/README.md.
//
//   node tools/deploy/pack.mjs            writes dist-deploy/tavio-server-<version>-<commit>.tar.gz and says what it is
//   node tools/deploy/pack.mjs --list     the same, and lists every file in it with its size
//
// What goes in: the workspace's Cargo.toml and Cargo.lock, the source of every crate (no tests), the desktop app's
// Cargo.toml alone (cargo reads every member's manifest; the app itself is never built there), and the folder deploy.
// What never goes in: dev-data, target, node_modules, the web view, the docs, the tools, pictures, and any file git
// does not know. Every file is taken from the last commit, byte for byte as git stores it (so with LF line ends,
// whatever this computer's checkout has): a change that is not committed is not in the archive, and the tool says so.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const here = fileURLToPath(import.meta.url);
const ROOT = path.resolve(path.dirname(here), '..', '..');
export const OUT_DIR = path.join(ROOT, 'dist-deploy');

/** What is packed: these files and folders of the last commit ... */
const WANTED = ['Cargo.toml', 'Cargo.lock', 'crates', 'app/src-tauri/Cargo.toml', 'deploy'];
/** ... without the crates' tests ... */
const LEFT_OUT = /^crates\/[^/]+\/tests\//;
/** ... and nothing but text of these kinds (a picture, a key file or a database would stop the pack). */
const KINDS = /\.(rs|toml|lock|sql|json|md|yml|sh)$|^deploy\/(Caddyfile|Dockerfile|Dockerfile\.dockerignore|\.env\.example)$/;
const MAX_FILE = 2 * 1024 * 1024;
/** The desktop app's manifest needs a library file to exist; this one line stands in for the app's code. */
const PLACEHOLDER = { path: 'app/src-tauri/src/lib.rs', text: '// Placeholder from tools/deploy/pack.mjs: the desktop app is not in this archive and is never built on the server.\n' };

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };

function git(args, { input, buffer = false } = {}) {
  const r = spawnSync('git', args, { cwd: ROOT, input: input === undefined ? undefined : Buffer.from(input), ...(buffer ? {} : { encoding: 'utf8' }), maxBuffer: 256 * 1024 * 1024, windowsHide: true });
  if (r.error || r.status !== 0) fail(`git ${args[0]} failed: ${String(r.stderr ?? r.error?.message ?? '').trim().split(/\r?\n/).pop()}`);
  return r.stdout;
}

/** One file as a tar entry (the ustar format, which GNU tar on the server reads). */
function tarEntry(name, data, mode, mtime) {
  const head = Buffer.alloc(512);
  let prefix = '';
  let base = name;
  if (Buffer.byteLength(name) > 100) {
    // the first cut at a "/" that leaves a name of at most 100 bytes and a folder part of at most 155
    let at = -1;
    for (let i = name.indexOf('/'); i !== -1; i = name.indexOf('/', i + 1)) {
      if (Buffer.byteLength(name.slice(i + 1)) <= 100 && Buffer.byteLength(name.slice(0, i)) <= 155) { at = i; break; }
    }
    if (at === -1) fail(`a path is too long for the archive: ${name}`);
    prefix = name.slice(0, at);
    base = name.slice(at + 1);
  }
  const octal = (n, len) => n.toString(8).padStart(len - 1, '0') + '\0';
  head.write(base, 0, 100);
  head.write(octal(mode, 8), 100);
  head.write(octal(0, 8), 108);
  head.write(octal(0, 8), 116);
  head.write(octal(data.length, 12), 124);
  head.write(octal(mtime, 12), 136);
  head.write('        ', 148);
  head.write('0', 156);
  head.write('ustar\0', 257);
  head.write('00', 263);
  head.write(prefix, 345, 155);
  let sum = 0;
  for (const b of head) sum += b;
  head.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
  const pad = Buffer.alloc((512 - (data.length % 512)) % 512);
  return [head, data, pad];
}

/** Makes the archive. Returns where it is and what is in it. */
export function pack() {
  const commit = git(['rev-parse', 'HEAD']).trim();
  const version = /^\s*version\s*=\s*"([^"]+)"/m.exec(git(['show', 'HEAD:Cargo.toml']))?.[1] ?? fail('the version was not found in Cargo.toml');
  // every wanted file of the last commit: mode, blob and path
  const rows = git(['ls-tree', '-r', '-z', 'HEAD', '--', ...WANTED]).split('\0').filter(Boolean).map((row) => {
    const [meta, file] = row.split('\t');
    const [mode, type, blob] = meta.split(' ');
    return { mode, type, blob, file };
  }).filter((r) => r.type === 'blob' && !LEFT_OUT.test(r.file));
  for (const need of ['Cargo.toml', 'Cargo.lock', 'crates/server/Cargo.toml', 'app/src-tauri/Cargo.toml', 'deploy/setup.sh', 'deploy/docker-compose.yml']) {
    if (!rows.some((r) => r.file === need)) fail(`${need} is not in the last commit, so the archive would not build`);
  }
  const odd = rows.filter((r) => !KINDS.test(r.file));
  if (odd.length) fail(`these files are not source text and are not packed; take them out of the folders or name their kind in pack.mjs:\n  ${odd.map((r) => r.file).join('\n  ')}`);

  // the files' bytes, straight from git's store (no line-end change)
  const all = git(['cat-file', '--batch'], { input: rows.map((r) => `${r.blob}\n`).join(''), buffer: true });
  const mtime = Math.floor(Date.now() / 1000);
  const parts = [];
  const files = [];
  let at = 0;
  for (const r of rows) {
    const lineEnd = all.indexOf(0x0a, at);
    const size = Number(all.subarray(at, lineEnd).toString('latin1').split(' ')[2]);
    if (!Number.isInteger(size)) fail(`git did not hand out ${r.file}`);
    const data = all.subarray(lineEnd + 1, lineEnd + 1 + size);
    at = lineEnd + 1 + size + 1;
    if (size > MAX_FILE) fail(`${r.file} is ${size} bytes: too large to be source text`);
    parts.push(...tarEntry(r.file, data, r.mode === '100755' ? 0o755 : 0o644, mtime));
    files.push({ file: r.file, bytes: size });
  }
  const stand = Buffer.from(PLACEHOLDER.text);
  parts.push(...tarEntry(PLACEHOLDER.path, stand, 0o644, mtime));
  files.push({ file: PLACEHOLDER.path, bytes: stand.length });
  const info = Buffer.from(`version ${version}\ncommit ${commit}\npacked ${new Date(mtime * 1000).toISOString()}\n`);
  parts.push(...tarEntry('deploy/PACKED', info, 0o644, mtime));
  files.push({ file: 'deploy/PACKED', bytes: info.length });
  parts.push(Buffer.alloc(1024));

  const archive = gzipSync(Buffer.concat(parts), { level: 9 });
  mkdirSync(OUT_DIR, { recursive: true });
  const out = path.join(OUT_DIR, `tavio-server-${version}-${commit.slice(0, 7)}.tar.gz`);
  writeFileSync(out, archive);

  // what is changed on this computer and not committed, inside the packed folders: it is NOT in the archive
  const dirty = git(['status', '--porcelain', '--', ...WANTED]).split(/\r?\n/).map((l) => l.slice(3).trim()).filter((f) => f && !LEFT_OUT.test(f));
  return { out, version, commit, files, bytes: archive.length, sha256: createHash('sha256').update(archive).digest('hex'), dirty };
}

if (process.argv[1] && path.resolve(process.argv[1]) === here) {
  try {
    const extra = process.argv.slice(2).filter((a) => a !== '--list');
    if (extra.length) fail('usage: node tools/deploy/pack.mjs [--list]');
    const p = pack();
    if (process.argv.includes('--list')) for (const f of p.files) console.log(`${String(f.bytes).padStart(8)}  ${f.file}`);
    const plain = p.files.reduce((n, f) => n + f.bytes, 0);
    console.log(`${p.files.length} files, ${(plain / 1048576).toFixed(2)} MiB of text, packed to ${(p.bytes / 1024).toFixed(0)} KiB`);
    console.log(`version ${p.version}, commit ${p.commit.slice(0, 7)}, SHA-256 ${p.sha256}`);
    console.log(path.relative(process.cwd(), p.out) || p.out);
    if (p.dirty.length) console.log(`\nNOT in the archive, because not committed yet:\n  ${p.dirty.join('\n  ')}\nCommit first, then pack again.`);
  } catch (e) {
    console.error(e instanceof Fail ? e.message : `unexpected error: ${e.message}`);
    process.exit(1);
  }
}
