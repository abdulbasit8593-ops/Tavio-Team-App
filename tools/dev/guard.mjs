// The key guard on this computer, for development: the same guard/worker.js that runs on Cloudflare, served over
// http on 127.0.0.1 (bodies are streamed both ways), with ALLOW_LOCAL=1 so it may pass requests on to the stand-in.
//   GUARD_KEY=<base64 of 32 bytes> node tools/dev/guard.mjs [--port 8786]
// The secret comes from the environment only, never from the command line, and is never printed. ALLOWED_HOSTS is
// passed through when it is set. stack.mjs and try.mjs start and stop it with the rest of their stack, each with a
// secret of its own for its guard and its server (below: what they use). Nothing here ever calls Cloudflare.
import { randomBytes } from 'node:crypto';
import http from 'node:http';
import path from 'node:path';
import { Readable } from 'node:stream';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(import.meta.url);

/** This file, for a tool that starts the guard as a program of its own: `node <GUARD_SCRIPT> --port <n>`, with
 *  GUARD_KEY in the environment. */
export const GUARD_SCRIPT = here;

/** A new secret for a stack's guard and its server: base64 of 32 random bytes. */
export const newGuardKey = () => randomBytes(32).toString('base64');

/** The two settings that tell a team server where its guard is and what the two share. */
export const guardSettings = (url, key) => ({ TAKES_GUARD_URL: url, TAKES_GUARD_KEY: key });

/** True when a guard answers on `url`. */
export async function guardAnswers(url) {
  try { return (await fetch(`${url}/health`, { signal: AbortSignal.timeout(1500) })).ok; } catch { return false; }
}

async function serve(port) {
  const { default: worker } = await import('../../guard/worker.js');
  const env = { GUARD_KEY: process.env.GUARD_KEY ?? '', ALLOWED_HOSTS: process.env.ALLOWED_HOSTS ?? '', ALLOW_LOCAL: '1' };
  if (!env.GUARD_KEY) {
    console.error('GUARD_KEY is not set (base64 of 32 bytes, in the environment)');
    process.exit(2);
  }
  const server = http.createServer(async (req, res) => {
    try {
      const headers = new Headers();
      for (let i = 0; i < req.rawHeaders.length; i += 2) headers.append(req.rawHeaders[i], req.rawHeaders[i + 1]);
      const bodied = req.method !== 'GET' && req.method !== 'HEAD';
      const request = new Request(`http://${req.headers.host ?? `127.0.0.1:${port}`}${req.url}`, {
        method: req.method, headers, ...(bodied ? { body: Readable.toWeb(req), duplex: 'half' } : {}),
      });
      const answer = await worker.fetch(request, env);
      res.writeHead(answer.status, [...answer.headers].flat());
      if (!answer.body) {
        res.end();
        return;
      }
      const out = Readable.fromWeb(answer.body);
      out.on('error', () => res.destroy());
      res.on('close', () => out.destroy());
      out.pipe(res);
    } catch {
      // nothing of the request is repeated
      if (!res.headersSent) res.writeHead(500, { 'content-type': 'text/plain' });
      res.end();
    }
  });
  server.on('error', (e) => {
    console.error(`the key guard could not listen on 127.0.0.1:${port}: ${e.code ?? e.message}`);
    process.exit(1);
  });
  server.listen(port, '127.0.0.1', () => console.log(`key guard on http://127.0.0.1:${port} (local: plain http to this computer is allowed)`));
}

if (process.argv[1] && path.resolve(process.argv[1]) === here) {
  const at = process.argv.indexOf('--port');
  const port = at > 0 ? Number(process.argv[at + 1]) : 8786;
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    console.error('usage: GUARD_KEY=<base64 of 32 bytes> node tools/dev/guard.mjs [--port 8786]');
    process.exit(2);
  }
  await serve(port);
}
