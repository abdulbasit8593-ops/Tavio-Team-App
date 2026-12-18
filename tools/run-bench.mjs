// Runs the release app in bench mode on the development data, then prints one PASS or FAIL line per
// verdict (B1 to B8) of the picked transport from the newest report and exits with the app's exit code.
// Run from anywhere; paths are resolved from the repository root.
import { spawn } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const exe = join(root, 'target', 'release', 'takes-app.exe');
const results = join(root, 'bench', 'results');
// The app ends its own run; this is only a last resort if it never exits.
const KILL_AFTER_MS = 20 * 60 * 1000;
// B1 to B8: one PASS or FAIL line each.
const BUDGETS = 8;

if (!existsSync(exe)) {
  console.error(`FAIL no app at ${exe} (build it with: npm run tauri build -- --no-bundle)`);
  process.exit(1);
}

const startedAt = Date.now();
// `--data`: a build run out of `target` refuses to start without a data folder of its own (never the installed app's)
const child = spawn(exe, ['--bench', '--data', join(root, 'dev-data', 'bench-app'), '--db', join(root, 'dev-data', 'takes-dev.db'), '--media', join(root, 'dev-data', 'store')], { cwd: root, stdio: 'inherit' });
const killer = setTimeout(() => {
  console.error(`FAIL the app did not exit within ${KILL_AFTER_MS / 60000} minutes; killing it`);
  child.kill();
}, KILL_AFTER_MS);

const code = await new Promise((done) => {
  child.on('error', (e) => { console.error(`FAIL could not start the app: ${e.message}`); done(1); });
  child.on('exit', (c) => done(c ?? 1));
});
clearTimeout(killer);

const newest = existsSync(results)
  ? readdirSync(results)
      .filter((f) => f.endsWith('.json'))
      .map((f) => ({ f, t: statSync(join(results, f)).mtimeMs }))
      .sort((a, b) => b.t - a.t)[0]
  : undefined;
if (!newest || newest.t < startedAt - 1000) {
  console.error('FAIL the app wrote no report');
  process.exit(code === 0 ? 1 : code);
}

const report = JSON.parse(readFileSync(join(results, newest.f), 'utf8'));
console.log(`report ${join(results, newest.f)}, picked ${report.picked}`);
const verdicts = report.verdicts[report.picked];
for (const v of verdicts) console.log(`${v.pass ? 'PASS' : 'FAIL'} ${v.id} ${v.detail}`);
if (report.error) console.log(`ERROR ${report.error.split('\n')[0]}`);
if (verdicts.length !== BUDGETS) {
  console.error(`FAIL the report has ${verdicts.length} verdicts, not ${BUDGETS}`);
  process.exit(code === 0 ? 1 : code);
}
process.exit(code);
