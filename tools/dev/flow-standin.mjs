// node tools/dev/flow-standin.mjs --port 8612 --data <folder>      (the token comes in TAVIO_FLOW_TOKEN)
//
// A stand-in for the Google Flow helper, for trying the app's side without Google, Chrome or the extension. It speaks
// the helper's local API (docs/v2/FLOW.md) with the helper's own sentences, makes nothing, and touches no browser. The
// app starts it like the real helper: point TAKES_FLOW_HELPER at a small .cmd file that runs this script with node.
//
// The scene is the file <folder>/standin.json, read at every call, so it can be changed while the app runs:
//   {"scene": "ready" | "no_chrome" | "signed_out" | "flow49" | "flow50" | "fail" | "limit" | "credits",
//    "picture": "<a picture file>", "video": "<a video file>", "make_ms": 5000, "bigger_ms": 4000, "credits": 50}
// "ready": a take goes queued, preparing, generating, done; its result is a copy of `picture` (of `video` for a video
// take, when one is named). Any other scene but "fail", "limit" and "credits": a take waits with the helper's sentence
// for that scene. "fail": a take fails with one of Flow's refusals.
// "Get in 4K" (POST /api/takes/{id}/bigger): in "ready" the bigger file is there after `bigger_ms` (a copy of the
// take's own file). "limit": takes are made as in "ready", and a bigger file is refused with BIGGER_LIMIT and words as
// if Google Flow had said them. "credits": a bigger file is refused with BIGGER_COSTS_CREDITS (`credits`) until the
// request carries allow_credits.
// A take that names any Veo model answers model_used "Veo 3.1 - Lite [Lower Priority]", like the helper.
// The app's Resume sets the scene to "ready". Every call is written to <folder>/standin.log (never the token).
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const arg = (name) => {
  const i = process.argv.indexOf(name);
  return i < 0 ? undefined : process.argv[i + 1];
};
const port = Number(arg('--port') ?? 8612);
const data = arg('--data');
const token = process.env.TAVIO_FLOW_TOKEN ?? '';
if (!data || token.length < 16) process.exit(2);
mkdirSync(data, { recursive: true });
const sceneFile = path.join(data, 'standin.json');
const log = (line) => appendFileSync(path.join(data, 'standin.log'), `${new Date().toISOString()} ${line}\n`);

const TEXT = {
  no_chrome: ['NO_CHROME', 'Chrome is not connected. Open Google Chrome with the "Tavio Generator: Google Flow" extension switched on. It connects by itself within a few seconds.'],
  signed_out: ['SIGNED_OUT', "Sign in to Google Flow with the company's Google account, in the Chrome window Tavio Generator opened (flow.google.com). Ask a manager for the account. The work starts by itself after you sign in."],
  flow49: ['FLOW_49', 'Google Flow said "unusual activity" for the company\'s account, which the whole team shares. Look at the Flow window in Chrome. When it looks normal again, press Resume.'],
  flow50: ['FLOW_50', 'Google Flow said "too much traffic" for the company\'s account, which the whole team shares. Wait a little, then press Resume.'],
  paused: ['PAUSED_BY_YOU', 'The queue is paused. Press Resume to go on.'],
};

function scene() {
  try {
    return { scene: 'ready', make_ms: 5000, ...JSON.parse(readFileSync(sceneFile, 'utf8')) };
  } catch {
    return { scene: 'ready', make_ms: 5000 };
  }
}
const setScene = (name) => writeFileSync(sceneFile, JSON.stringify({ ...scene(), scene: name }));

const takes = new Map();
const VEO = 'Veo 3.1 - Lite [Lower Priority]';
/** The scenes in which work goes on as in "ready". */
const WORKING = ['ready', 'limit', 'credits'];
/** What Flow really makes a take with: any Veo name is the Lower Priority tier. */
const madeWith = (model) => (/veo/i.test(String(model ?? '')) ? VEO : model);
const label = (size) => (size.endsWith('k') ? size.toUpperCase() : size);
let settings = { flow49: { action: 'wait', minutes: 10 }, flow50: { action: 'wait', minutes: 15 }, slow_minutes: 0, stop_after_hits: 3, stop_window_minutes: 30, pro_fallback: true, max_in_flight: 25, pacing_seconds: 8, uploads_at_once: 5 };
const started = Date.now();

function status() {
  const s = scene();
  const open = [...takes.values()].filter((t) => !['done', 'failed', 'canceled'].includes(view(t).state));
  const waits = TEXT[s.scene];
  const paused = ['flow49', 'flow50', 'paused'].includes(s.scene);
  const signedIn = s.scene === 'no_chrome' ? null : s.scene !== 'signed_out';
  const queue = { paused, queued: open.length, running: 0, max_at_once: 25, seconds_between_takes: 8, actions: paused ? ['resume', 'pause', 'wait'] : ['pause', 'wait'] };
  if (paused) Object.assign(queue, { code: waits[0], text: waits[1], needs_you: s.scene !== 'flow50' || !s.until, until: s.until ?? null });
  return {
    ok: true, app: 'Tavio Flow helper (stand-in)', version: '0.0.0', port, uptime_s: Math.round((Date.now() - started) / 1000),
    ready: WORKING.includes(s.scene) || s.scene === 'fail',
    ...(waits ? { code: waits[0], text: waits[1] } : {}),
    chrome_connected: s.scene !== 'no_chrome',
    signed_in: signedIn,
    account: signedIn ? { email: 'company@example.com', name: 'The company', plan: 'stand-in', credits: 12345 } : null,
    queue,
  };
}

/** A take as the helper answers it now. Time only counts while the scene lets work go on. */
function view(t) {
  const s = scene();
  const base = { ok: true, id: t.id, client_id: t.client_id, project: t.project, kind: t.kind, model: madeWith(t.model), way: t.way, count: 1, created_at: t.created_at };
  if (t.state === 'canceled') return { ...base, state: 'canceled', note: null };
  if (t.state === 'failed') return { ...base, state: 'failed', error: t.error };
  if (t.state === 'done') {
    const credits = /veo/i.test(String(t.model ?? '')) ? { cost: 'credits', panel: 0 } : { cost: 'free' };
    return { ...base, state: 'done', model_used: madeWith(t.model), flow_project: t.flow_project, outputs: t.outputs, credits, ...(t.bigger ? { bigger: biggerView(t) } : {}) };
  }
  if (s.scene === 'fail') {
    t.state = 'failed';
    t.error = { code: 'FLOW_12', text: 'Flow saw a famous person in the prompt or a reference image. Change the prompt and try again.', kind: 'policy', next: 'rephrase', flow_code: 12, detail: 'stand-in' };
    return view(t);
  }
  if (!WORKING.includes(s.scene)) {
    const [code, text] = TEXT[s.scene] ?? TEXT.paused;
    t.last = Date.now();
    return { ...base, state: 'waiting', waiting: { code, text } };
  }
  const now = Date.now();
  t.worked += now - (t.last ?? now);
  t.last = now;
  const total = Math.max(1500, Number(s.make_ms) || 5000);
  if (t.worked < 600) return { ...base, state: 'queued', position: 1 };
  if (t.worked < 1400) return { ...base, state: 'preparing', step: 'Typing the prompt' };
  if (t.worked < total) return { ...base, state: 'generating', progress: Math.min(99, Math.round(((t.worked - 1400) / (total - 1400)) * 100)), step: 'Google Flow is making it' };
  // done: the result is a copy of the scene's picture (a video take: of its video), in the helper's own folder
  const from = t.kind === 'video' && s.video && existsSync(s.video) ? s.video : s.picture;
  if (!from || !existsSync(from)) {
    t.state = 'failed';
    t.error = { code: 'NO_OUTPUT', text: 'Google Flow finished without a result. Try again.', kind: 'flow_failed', next: 'retry_once' };
    return view(t);
  }
  const dir = path.join(data, 'projects', 'standin', 'media');
  mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${t.id}${path.extname(from)}`);
  copyFileSync(from, file);
  t.state = 'done';
  t.flow_project = '00000000-0000-4000-8000-000000000001';
  t.outputs = [{ media_id: uuidOf(t.id), path: file, kind: /\.mp4$/i.test(from) ? 'video' : 'image', size: t.size ?? '1k' }];
  return view(t);
}

/** A made-up id in the shape of Flow's own media ids. */
function uuidOf(id) {
  const hex = Buffer.from(String(id)).toString('hex').padEnd(32, '0').slice(0, 32);
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}

/** The bigger files of a take as the helper answers them: a job is "working" until its time is over. */
function biggerView(t) {
  const out = {};
  for (const [size, job] of Object.entries(t.bigger ?? {})) {
    if (job.state === 'working' && Date.now() >= job.until) {
      // the bigger file is a copy of the take's own file, in the helper's downloads folder
      const from = t.outputs?.[0]?.path;
      if (from && existsSync(from)) {
        const dir = path.join(data, 'downloads');
        mkdirSync(dir, { recursive: true });
        job.path = path.join(dir, `${t.id}_${label(size)}${path.extname(from)}`);
        copyFileSync(from, job.path);
        job.state = 'done';
      } else {
        job.state = 'failed';
        job.error = { code: 'DOWNLOAD_FAILED', text: "Google Flow's download menu did not hand over the file. Try again once.", kind: 'download', next: 'retry_once' };
      }
      delete job.step;
    }
    out[size] = { state: job.state, size, step: job.step, path: job.path, error: job.error };
  }
  return out;
}

/** POST /api/takes/{id}/bigger, as the helper answers it in the scene that is set. */
function bigger(t, body) {
  const s = scene();
  const size = String(body.size ?? '').toLowerCase();
  const sizes = t.kind === 'video' ? ['1080p', '4k'] : ['2k', '4k'];
  const noun = t.kind === 'video' ? 'video' : 'picture';
  if (!sizes.includes(size)) return [422, { ok: false, error: { code: 'SIZE', text: `size must be ${sizes.join(' or ')} for a ${noun}.`, kind: 'input', next: 'fix_input' } }];
  if (view(t).state !== 'done') return [409, { ok: false, error: { code: 'NOT_FINISHED', text: 'Only a finished take can be fetched in a bigger size.', kind: 'busy', next: 'wait_retry' } }];
  if (!WORKING.includes(s.scene)) {
    const [code, text] = TEXT[s.scene] ?? TEXT.paused;
    return [409, { ok: false, error: { code, text, kind: 'waiting', next: 'wait_retry' } }];
  }
  t.bigger ??= {};
  const have = t.bigger[size];
  if (have && (have.state === 'working' || (have.state === 'done' && existsSync(have.path)))) return [200, { ok: true, repeat: true, bigger: biggerView(t)[size] }];
  if (s.scene === 'limit') {
    t.bigger[size] = {
      state: 'failed',
      error: { code: 'BIGGER_LIMIT', text: `Google Flow's limit for ${label(size)} downloads is reached. Try again later.`, kind: 'quota', next: 'retry_later', flow_says: s.flow_says ?? "You've reached your usage limit. Please try again later." },
    };
  } else if (s.scene === 'credits' && !body.allow_credits) {
    const n = Number(s.credits ?? 50);
    t.bigger[size] = {
      state: 'failed',
      error: { code: 'BIGGER_COSTS_CREDITS', text: `Google Flow asks ${n} credits for the ${label(size)} ${noun}. Nothing was spent. Allow credits for it to get it.`, kind: 'paid_guard', next: 'set_allow_paid', credits: n, entry: `${label(size)} Upscaled · ${n} credits` },
    };
  } else {
    t.bigger[size] = { state: 'working', step: `Google Flow is making the ${label(size)} version`, until: Date.now() + Math.max(500, Number(s.bigger_ms) || 4000) };
  }
  return [200, { ok: true, repeat: false, bigger: biggerView(t)[size] }];
}

const send = (res, code, body) => {
  res.writeHead(code, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify(body));
};
const refuse = (res, code, name, text) => send(res, code, { ok: false, error: { code: name, text, kind: 'input', next: 'fix_input' } });

http
  .createServer((req, res) => {
    let raw = '';
    req.on('data', (c) => (raw += c));
    req.on('end', () => {
      const url = new URL(req.url, 'http://x');
      if (req.headers['x-flow-token'] !== token) return refuse(res, 401, 'NO_TOKEN', 'The token is missing or wrong.');
      if (req.headers.origin) return refuse(res, 403, 'ORIGIN', 'No web page can call the helper.');
      let body = {};
      try {
        body = raw ? JSON.parse(raw) : {};
      } catch {
        return refuse(res, 422, 'BAD_REQUEST', 'The request is not JSON.');
      }
      const p = url.pathname;
      if (!(req.method === 'GET' && (p === '/api/status' || p.startsWith('/api/takes/')))) log(`${req.method} ${p} ${req.method === 'GET' ? '' : JSON.stringify({ ...body, prompt: body.prompt ? '<prompt>' : undefined })}`);
      if (req.method === 'GET' && p === '/api/status') return send(res, 200, status());
      if (req.method === 'POST' && p === '/api/flow/check') return send(res, 200, status());
      if (req.method === 'POST' && p === '/api/flow/show') return send(res, 200, { ok: true, did: 'The Flow window is in front.' });
      if (req.method === 'GET' && p === '/api/settings') return send(res, 200, { ok: true, settings, limits: { max_in_flight: 25, minutes: 1440, actions: ['wait', 'pause', 'refresh'] } });
      if (req.method === 'PUT' && p === '/api/settings') {
        settings = { ...settings, ...body };
        return send(res, 200, { ok: true, settings, limits: { max_in_flight: 25, minutes: 1440, actions: ['wait', 'pause', 'refresh'] } });
      }
      if (req.method === 'POST' && p === '/api/queue/resume') {
        setScene('ready');
        return send(res, 200, { ok: true, did: 'The queue goes on.', queue: status().queue });
      }
      if (req.method === 'POST' && (p === '/api/queue/pause' || p === '/api/queue/wait')) {
        const minutes = p.endsWith('pause') ? Number(body.minutes ?? 15) : null;
        writeFileSync(sceneFile, JSON.stringify({ ...scene(), scene: minutes ? 'flow50' : 'paused', until: minutes ? new Date(Date.now() + minutes * 60000).toISOString() : null }));
        return send(res, 200, { ok: true, did: minutes ? `The queue is paused for ${minutes} minutes, then goes on by itself.` : 'The queue waits until you press Resume.', queue: status().queue });
      }
      if (req.method === 'POST' && p === '/api/takes') {
        if (!body.client_id) return refuse(res, 422, 'CLIENT_ID', 'The take has no id.');
        if (!body.project) return refuse(res, 422, 'PROJECT', 'The take names no project.');
        for (const r of body.references ?? []) if (!existsSync(r.path)) return refuse(res, 422, 'FILE_NOT_FOUND', 'A reference picture is not on this computer.');
        const known = [...takes.values()].find((t) => t.client_id === body.client_id);
        if (known) return send(res, 200, { ok: true, id: known.id, state: view(known).state, repeat: true });
        const id = `t${Date.now().toString(16)}${Math.floor(Math.random() * 65536).toString(16)}`;
        takes.set(id, { id, client_id: body.client_id, project: body.project, kind: body.kind, model: body.model, way: body.way ?? 'text', size: body.size, created_at: new Date().toISOString(), worked: 0, state: 'open' });
        return send(res, 200, { ok: true, id, state: 'queued', repeat: false });
      }
      if (req.method === 'GET' && p === '/api/takes') return send(res, 200, { ok: true, takes: [...takes.values()].map(view) });
      const one = /^\/api\/takes\/([^/]+)(\/cancel|\/bigger)?$/.exec(p);
      if (one) {
        let t = takes.get(one[1]);
        if (!t && one[2] === '/bigger' && body.flow_project && body.media_id && body.kind) {
          // a finished take the helper no longer knows (the stand-in forgets at a restart): known again from Flow's ids.
          // Its own file is the scene's picture.
          const s = scene();
          const from = body.kind === 'video' && s.video ? s.video : s.picture;
          t = { id: one[1], client_id: `restored-${one[1]}`, project: '', kind: body.kind, model: '', way: 'text', created_at: new Date().toISOString(), worked: 0, state: 'done', flow_project: body.flow_project, outputs: [{ media_id: body.media_id, path: from, kind: body.kind }] };
          takes.set(t.id, t);
        }
        if (!t) return refuse(res, 404, 'NO_SUCH_TAKE', 'The helper has no such take.');
        if (one[2] === '/bigger' && req.method === 'POST') {
          const [code, answer] = bigger(t, body);
          return send(res, code, answer);
        }
        if (one[2] === '/cancel' && req.method === 'POST') {
          if (['done', 'failed', 'canceled'].includes(t.state)) return refuse(res, 409, 'ALREADY_FINISHED', 'The take is already finished.');
          t.state = 'canceled';
          return send(res, 200, { ok: true, state: 'canceled', note: null });
        }
        return send(res, 200, view(t));
      }
      if (req.method === 'POST' && p === '/api/shutdown') {
        send(res, 200, { ok: true });
        return setTimeout(() => process.exit(0), 100);
      }
      return refuse(res, 404, 'NO_SUCH_ROUTE', `The stand-in has no route ${p}.`);
    });
  })
  .on('error', () => process.exit(3))
  .listen(port, '127.0.0.1');
