import { readFileSync } from 'node:fs';
import path from 'node:path';

export const PG = {
  version: '17.9-1',
  url: 'https://get.enterprisedb.com/postgresql/postgresql-17.9-1-windows-x64-binaries.zip',
  bytes: 334313473,
  port: 54329,
  user: 'takes',
};

const w = path.win32;

export function paths(root) {
  const tools = w.join(root, 'dev-tools');
  const pgData = w.join(root, 'dev-data', 'pg');
  return {
    tools,
    zip: w.join(tools, `postgresql-${PG.version}-windows-x64-binaries.zip`),
    bin: w.join(tools, 'pgsql', 'bin'),
    data: w.join(pgData, 'data'),
    log: w.join(pgData, 'pg.log'),
    password: w.join(pgData, 'password.txt'),
    urlFile: w.join(pgData, 'url.txt'),
  };
}

export const adminUrl = (password) => `postgres://${PG.user}:${password}@127.0.0.1:${PG.port}/postgres`;

export const initdbArgs = (p) => ['-D', p.data, '-U', PG.user, '--pwfile', p.password,
  '--auth=scram-sha-256', '-E', 'UTF8', '--locale=C'];

export const startArgs = (p) => ['start', '-D', p.data, '-l', p.log, '-w', '-o', `-p ${PG.port} -c listen_addresses=127.0.0.1`];

export const stopArgs = (p) => ['stop', '-D', p.data, '-m', 'fast', '-w'];

// A throwaway test database: exactly takes_t_ and 16 lower-case hex digits. `clean` drops only these.
export const TEST_DB = /^takes_t_[0-9a-f]{16}$/;

// The admin URL from <root>/dev-data/pg/url.txt, or null before `init`. Code reads it here; it is never printed.
export function readAdminUrl(root) {
  try {
    return readFileSync(paths(root).urlFile, 'utf8').trim() || null;
  } catch (e) {
    if (e.code === 'ENOENT') return null;
    throw e;
  }
}
