// Draws the app icon drafts as SVG files (a.svg, a-small.svg, b.svg, b-small.svg, c.svg). Every letter is turned into
// a shape here (opentype.js reads the font file and gives the outline), so the pictures need no font installed.
// It is kept to show how the drafts were made; it is not part of the app. To run it again, in an empty folder:
//   npm install opentype.js @fontsource/anton @fontsource/bungee @fontsource/bebas-neue   (MIT; the fonts OFL-1.1)
//   node draw.mjs <out folder> <app>/node_modules/@material-symbols/svg-400/rounded
// The files come out as icon-<name>.svg; each was then drawn as a 1024 px PNG with a see-through background.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
const require = createRequire(import.meta.url);
const opentype = require('opentype.js');

const out = process.argv[2];
const symbols = process.argv[3];
mkdirSync(out, { recursive: true });

const GREEN = '#199E70';
const ORANGE = '#CF6116';
const TILE = '#15191b';
const RIM = '#2c3337';
const INK = '#0b0d0e';
const S = 1024;

const font = (pkg, file) => {
  const b = readFileSync(require.resolve(`${pkg}/files/${file}`));
  return opentype.parse(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength));
};
const anton = font('@fontsource/anton', 'anton-latin-400-normal.woff');
const bungee = font('@fontsource/bungee', 'bungee-latin-400-normal.woff');
const bebas = font('@fontsource/bebas-neue', 'bebas-neue-latin-400-normal.woff');

/** The outline of `text`, stretched to fill the box exactly (letters as shapes). `gap` adds room between letters. */
function word(f, text, box, { gap = 0 } = {}) {
  const p = f.getPath(text, 0, 0, 1000, { letterSpacing: gap });
  const b = p.getBoundingBox();
  const sx = box.w / (b.x2 - b.x1);
  const sy = box.h / (b.y2 - b.y1);
  const X = (x) => (box.x + (x - b.x1) * sx).toFixed(1);
  const Y = (y) => (box.y + (y - b.y1) * sy).toFixed(1);
  let d = '';
  for (const c of p.commands) {
    if (c.type === 'M') d += `M${X(c.x)} ${Y(c.y)}`;
    else if (c.type === 'L') d += `L${X(c.x)} ${Y(c.y)}`;
    else if (c.type === 'Q') d += `Q${X(c.x1)} ${Y(c.y1)} ${X(c.x)} ${Y(c.y)}`;
    else if (c.type === 'C') d += `C${X(c.x1)} ${Y(c.y1)} ${X(c.x2)} ${Y(c.y2)} ${X(c.x)} ${Y(c.y)}`;
    else if (c.type === 'Z') d += 'Z';
  }
  return d;
}

const tile = (fill = TILE, rim = RIM) =>
  `<rect x="16" y="16" width="992" height="992" rx="212" fill="${fill}"/>` +
  (rim ? `<rect x="22" y="22" width="980" height="980" rx="206" fill="none" stroke="${rim}" stroke-width="12"/>` : '');
const svg = (body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${S} ${S}" width="${S}" height="${S}">${body}</svg>`;
const bar = (x, y, w, h, fill) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${h / 2}" fill="${fill}"/>`;

// (a) TAVIO in Anton, drawn tall: the word fills the tile, a short orange line under it like a timeline's playhead.
const a = svg(
  tile() +
    `<path d="${word(anton, 'TAVIO', { x: 128, y: 214, w: 768, h: 500 }, { gap: 0.02 })}" fill="${GREEN}"/>` +
    bar(128, 762, 768, 44, RIM) +
    bar(128, 762, 300, 44, ORANGE),
);
// (a) at 48 px and under: one big T in the same font, with the same line.
const aSmall = svg(
  tile() +
    `<path d="${word(anton, 'T', { x: 212, y: 140, w: 600, h: 590 })}" fill="${GREEN}"/>` +
    bar(212, 790, 600, 100, ORANGE),
);

// (b) TAVIO in Bungee, in two rows of the same width: TAV in green over IO in orange.
const b = svg(
  tile() +
    `<path d="${word(bungee, 'TAV', { x: 150, y: 176, w: 724, h: 300 })}" fill="${GREEN}"/>` +
    `<path d="${word(bungee, 'IO', { x: 150, y: 548, w: 724, h: 300 })}" fill="${ORANGE}"/>`,
);
const bSmall = svg(tile() + `<path d="${word(bungee, 'T', { x: 170, y: 170, w: 684, h: 684 })}" fill="${GREEN}"/>`);

// (c) Google's "movie" icon (the clapperboard) in the dark tone on a green tile, with an orange corner dot.
const glyph = (name) => {
  const raw = readFileSync(path.join(symbols, `${name}.svg`), 'utf8');
  return raw.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '');
};
const c = svg(
  tile(GREEN, null) +
    // the icon's own box is 960 wide from (0, -960): put it in the middle at 660 px
    `<g transform="translate(182 842) scale(0.6875)" fill="${INK}">${glyph('movie-fill')}</g>` +
    `<circle cx="800" cy="224" r="64" fill="${ORANGE}" stroke="${GREEN}" stroke-width="20"/>`,
);

// the same word in Bebas Neue, kept as a spare look for (a)
const a2 = svg(
  tile() +
    `<path d="${word(bebas, 'TAVIO', { x: 128, y: 214, w: 768, h: 500 }, { gap: 0.02 })}" fill="${GREEN}"/>` +
    bar(128, 762, 768, 44, RIM) +
    bar(128, 762, 300, 44, ORANGE),
);

for (const [name, text] of Object.entries({ 'a': a, 'a-small': aSmall, 'b': b, 'b-small': bSmall, 'c': c, 'a-bebas': a2 })) {
  writeFileSync(path.join(out, `icon-${name}.svg`), text);
  console.log('wrote', `icon-${name}.svg`, text.length);
}
