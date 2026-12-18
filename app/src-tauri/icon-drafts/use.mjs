// Puts one of the app icon drafts into app/src-tauri/icons. Run it in the folder `app`:
//
//   node src-tauri/icon-drafts/use.mjs a      TAVIO, tall letters (Anton), an orange line under it   <- installed now
//   node src-tauri/icon-drafts/use.mjs b      TAV over IO in two rows (Bungee)
//   node src-tauri/icon-drafts/use.mjs c      Google's "movie" icon on a green tile
//
// It runs `npx tauri icon` with the draft's 1024 px picture, which writes every file in `icons/`. A word cannot be
// read at 48 px and under, so for the drafts a and b the small sizes of the Windows icon file (16, 24, 32 and 48 px)
// and `32x32.png` are taken from the draft's second picture, `<draft>-small.png`: one big T in the same font.
// The pictures were drawn from the SVG files in this folder (letters are shapes: no font is needed to show them).
// After a change, build the app again: the icon is put into the program when it is built.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const app = path.resolve(here, '..', '..');
const icons = path.join(app, 'src-tauri', 'icons');
const draft = process.argv[2];
if (!['a', 'b', 'c'].includes(draft)) {
  console.error('Say which draft: a, b or c.');
  process.exit(1);
}

function tauriIcon(picture, out) {
  const r = spawnSync('npx', ['tauri', 'icon', picture, ...(out ? ['-o', out] : [])], { cwd: app, stdio: 'inherit', shell: true });
  if (r.status !== 0) {
    console.error('`npx tauri icon` failed.');
    process.exit(1);
  }
}

/** The pictures inside a Windows icon file: each with its size and its bytes. */
function layers(file) {
  const b = readFileSync(file);
  const n = b.readUInt16LE(4);
  const list = [];
  for (let i = 0; i < n; i++) {
    const e = 6 + i * 16;
    const size = b[e] === 0 ? 256 : b[e];
    list.push({ size, head: Buffer.from(b.subarray(e, e + 8)), data: b.subarray(b.readUInt32LE(e + 12), b.readUInt32LE(e + 12) + b.readUInt32LE(e + 8)) });
  }
  return list;
}

function writeIco(file, list) {
  const head = Buffer.alloc(6 + list.length * 16);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(list.length, 4);
  let at = head.length;
  list.forEach((l, i) => {
    const e = 6 + i * 16;
    l.head.copy(head, e);
    head.writeUInt32LE(l.data.length, e + 8);
    head.writeUInt32LE(at, e + 12);
    at += l.data.length;
  });
  writeFileSync(file, Buffer.concat([head, ...list.map((l) => l.data)]));
}

tauriIcon(`"${path.join(here, `${draft}.png`)}"`);
// the command also writes icons for phones, which this app does not have
for (const extra of ['android', 'ios']) rmSync(path.join(icons, extra), { recursive: true, force: true });

const small = path.join(here, `${draft}-small.png`);
if (existsSync(small)) {
  const tmp = mkdtempSync(path.join(tmpdir(), 'tavio-icon-'));
  tauriIcon(`"${small}"`, `"${tmp}"`);
  const big = layers(path.join(icons, 'icon.ico'));
  const little = layers(path.join(tmp, 'icon.ico'));
  const merged = big.map((l) => (l.size <= 48 ? (little.find((s) => s.size === l.size) ?? l) : l));
  writeIco(path.join(icons, 'icon.ico'), merged);
  copyFileSync(path.join(tmp, '32x32.png'), path.join(icons, '32x32.png'));
  rmSync(tmp, { recursive: true, force: true });
  console.log(`icon.ico: ${merged.map((l) => l.size).join(', ')} px; 48 px and under show the big T.`);
}
console.log(`Draft ${draft} is in src-tauri/icons. Build the app again to see it.`);
