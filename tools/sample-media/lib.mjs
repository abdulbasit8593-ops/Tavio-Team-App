// Sample-media definitions: sizes, ffmpeg argument lists and the faststart check.

const SHAPES = [
  ...Array(6).fill([720, 1280]),
  ...Array(3).fill([1280, 720]),
  ...Array(2).fill([960, 960]),
  [720, 960],
  [960, 720],
  [1680, 720],
];
const SECONDS = [5, 6, 8, 10, 10, 12, 15, 5, 6, 8, 10, 10, 12, 15];
const SOURCES = ['testsrc2', 'mandelbrot', 'gradients'];

export const POSTERS_PER_SAMPLE = 43;

export const SAMPLES = SHAPES.map(([w, h], i) => ({
  name: `s${String(i + 1).padStart(2, '0')}`,
  w,
  h,
  seconds: SECONDS[i],
  source: SOURCES[i % SOURCES.length],
  hasAudio: i % 2 === 0, // odd-numbered samples (s01, s03, ...) carry a 440 Hz sine
}));

const even = (n) => Math.round(n / 2) * 2;

// Short side 360, the other side scaled and rounded to an even number.
export function previewSize(w, h) {
  const k = 360 / Math.min(w, h);
  return [even(w * k), even(h * k)];
}

// Long side 480, the other side scaled and rounded to an even number.
export function posterSize(w, h) {
  const k = 480 / Math.max(w, h);
  return [even(w * k), even(h * k)];
}

export function proxyArgs(s) {
  return [
    '-f', 'lavfi', '-i', `${s.source}=size=${s.w}x${s.h}:rate=30`,
    ...(s.hasAudio ? ['-f', 'lavfi', '-i', 'sine=frequency=440:sample_rate=48000'] : []),
    '-t', String(s.seconds),
    '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '23', '-pix_fmt', 'yuv420p', '-g', '30',
    ...(s.hasAudio ? ['-c:a', 'aac', '-b:a', '128k'] : []),
    '-movflags', '+faststart', '-y', `${s.name}_proxy.mp4`,
  ];
}

export function previewArgs(s) {
  const [pw, ph] = previewSize(s.w, s.h);
  return [
    '-i', `${s.name}_proxy.mp4`, '-an', '-vf', `scale=${pw}:${ph}`,
    '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '28', '-pix_fmt', 'yuv420p', '-g', '15',
    '-movflags', '+faststart', '-y', `${s.name}_preview.mp4`,
  ];
}

export function posterArgs(s) {
  const [qw, qh] = posterSize(s.w, s.h);
  return [
    '-i', `${s.name}_proxy.mp4`, '-vf', `fps=${POSTERS_PER_SAMPLE}/${s.seconds},scale=${qw}:${qh}`,
    '-c:v', 'libwebp', '-quality', '78', '-y', `${s.name}_p%03d.webp`,
  ];
}

// True when the top-level `moov` box comes before `mdat`.
export function faststart(buf) {
  let pos = 0;
  let moov = -1;
  let mdat = -1;
  while (pos + 8 <= buf.length) {
    let size = buf.readUInt32BE(pos);
    const type = buf.toString('latin1', pos + 4, pos + 8);
    if (size === 1) {
      if (pos + 16 > buf.length) break;
      size = Number(buf.readBigUInt64BE(pos + 8));
    } else if (size === 0) {
      size = buf.length - pos;
    }
    if (type === 'moov' && moov < 0) moov = pos;
    if (type === 'mdat' && mdat < 0) mdat = pos;
    if (moov >= 0 && mdat >= 0) break;
    if (size < 8) break;
    pos += size;
  }
  return moov >= 0 && mdat >= 0 && moov < mdat;
}
