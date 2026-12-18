// Programs a dev tool starts and stops by itself (team.mjs). A started program is kept as { pid, name, started }: a
// PID alone can be handed to another program later, a PID with its start time cannot. Nothing here ever stops a
// program by its name.
import { spawn, spawnSync } from 'node:child_process';
import { closeSync, fstatSync, mkdirSync, openSync, readFileSync } from 'node:fs';
import path from 'node:path';

/** The environment without any TAKES_* setting of the terminal: a started program gets only what it is given. */
export const cleanEnv = () => Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^TAKES_/i.test(k)));

/** Runs a program to its end, hidden. Its output is returned, not shown, unless `show`. */
export function run(file, args, { cwd, env = {}, show = false, input } = {}) {
  return spawnSync(file, args, { cwd, encoding: 'utf8', env: { ...cleanEnv(), ...env }, stdio: show ? 'inherit' : 'pipe', windowsHide: true, input });
}

/** The name and start time of each of `pids` that is running now (one PowerShell call). */
export function look(pids) {
  const found = new Map();
  if (!pids.length) return found;
  const r = run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
    `Get-Process -Id ${pids.join(',')} -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1} {2}' -f $_.Id, $_.StartTime.ToFileTimeUtc(), $_.ProcessName }`]);
  for (const line of (r.stdout ?? '').split(/\r?\n/)) {
    const [pid, started, ...name] = line.trim().split(' ');
    if (started) found.set(Number(pid), { pid: Number(pid), name: name.join(' '), started });
  }
  return found;
}

/** Those of `procs` that still run and are still the very programs that were started. Only these are ever stopped. */
export function alive(procs) {
  const list = procs.filter((p) => p && Number.isInteger(p.pid));
  const now = look(list.map((p) => p.pid));
  return list.filter((p) => now.get(p.pid)?.started === p.started && now.get(p.pid)?.name === p.name);
}

/** Starts a program that keeps running after the tool ends, with no window. Its output is added to `logFile`. */
export function launch(file, args, { cwd, env = {}, logFile }) {
  mkdirSync(path.dirname(logFile), { recursive: true });
  const fd = openSync(logFile, 'a');
  const from = fstatSync(fd).size;
  const child = spawn(file, args, { cwd, env: { ...cleanEnv(), ...env }, detached: true, windowsHide: true, stdio: ['ignore', fd, fd] });
  child.on('error', () => {});
  child.unref();
  closeSync(fd);
  const said = () => { try { return readFileSync(logFile).subarray(from).toString('utf8'); } catch { return ''; } };
  const proc = child.pid ? look([child.pid]).get(child.pid) : null;
  return { proc, said, gone: () => child.exitCode !== null || child.signalCode !== null };
}

/** Stops one started program: by its PID, and only while it is still that program. */
export function stopProc(proc) {
  if (alive([proc]).length !== 1) return false;
  run('taskkill', ['/PID', String(proc.pid), '/F']);
  return true;
}
