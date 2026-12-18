// Usage: node tools/sample-media/make.mjs --out dev-data/samples
import { spawnSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { SAMPLES, proxyArgs, previewArgs, posterArgs, faststart } from './lib.mjs';

const i = process.argv.indexOf('--out');
if (i < 0 || !process.argv[i + 1]) {
  console.error('usage: node tools/sample-media/make.mjs --out <dir>');
  process.exit(2);
}
const out = resolve(process.argv[i + 1]);
mkdirSync(out, { recursive: true });

function ffmpeg(args) {
  const r = spawnSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-nostdin', ...args], { cwd: out, encoding: 'utf8' });
  if (r.error || r.status !== 0) {
    console.error(`ffmpeg failed: ${args.join(' ')}`);
    console.error(r.error ? String(r.error) : (r.stderr || '').split('\n').slice(-15).join('\n'));
    process.exit(1);
  }
}

const manifest = [];
let posterTotal = 0;
let bad = false;
for (const s of SAMPLES) {
  for (const f of readdirSync(out)) {
    if (f.startsWith(`${s.name}_p`) && f.endsWith('.webp')) rmSync(join(out, f)); // stale posters
  }
  ffmpeg(proxyArgs(s));
  ffmpeg(previewArgs(s));
  ffmpeg(posterArgs(s));
  for (const f of [`${s.name}_proxy.mp4`, `${s.name}_preview.mp4`]) {
    if (!faststart(readFileSync(join(out, f)))) {
      console.error(`not faststart: ${f}`);
      bad = true;
    }
  }
  const posters = readdirSync(out).filter((f) => f.startsWith(`${s.name}_p`) && f.endsWith('.webp')).sort();
  posterTotal += posters.length;
  manifest.push({
    name: s.name, w: s.w, h: s.h, duration_ms: s.seconds * 1000, has_audio: s.hasAudio,
    proxy: `${s.name}_proxy.mp4`, preview: `${s.name}_preview.mp4`, posters,
  });
}
writeFileSync(join(out, 'samples.json'), JSON.stringify(manifest, null, 2));
if (bad) process.exit(1);
console.log(`${manifest.length} samples, ${posterTotal} posters`);
