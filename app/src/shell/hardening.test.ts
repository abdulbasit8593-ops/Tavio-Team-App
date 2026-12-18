// Guards that read the files: the settings that keep app updates signed, per-user and downgrade-proof.
import fs from 'node:fs';
import path from 'node:path';
import { expect, test } from 'vitest';

const tauriDir = path.resolve(__dirname, '..', '..', 'src-tauri');
const read = (...p: string[]) => fs.readFileSync(path.join(tauriDir, ...p), 'utf8');
const conf = () => JSON.parse(read('tauri.conf.json'));

test('tauri.conf.json keeps the update settings that make an update trustworthy', () => {
  const c = conf();
  expect(c.plugins.updater.requireSignedVersion).toBe(true);
  expect(c.plugins.updater.windows.installMode).toBe('passive');
  expect(c.bundle.windows.nsis.installMode).toBe('currentUser');
  expect(c.bundle.windows.allowDowngrades).toBe(false);
});

test('the committed config has no endpoint or insecure flag, and a plain build makes no updater files', () => {
  const u = conf().plugins.updater;
  expect(u.endpoints).toBeUndefined();
  expect(u.dangerousInsecureTransportProtocol).toBeUndefined();
  // the release tool turns updater files on for one build only, through --config
  expect(JSON.stringify(conf())).not.toContain('createUpdaterArtifacts');
});

test('the capability grants process:allow-restart and nothing more for the process and updater plugins', () => {
  const dir = path.join(tauriDir, 'capabilities');
  const files = fs.readdirSync(dir).filter((f) => f.endsWith('.json'));
  expect(files.length).toBeGreaterThan(0);
  const all: string[] = [];
  for (const f of files) {
    const cap = JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8'));
    for (const p of cap.permissions as Array<string | { identifier: string }>) all.push(typeof p === 'string' ? p : p.identifier);
  }
  expect(all.filter((p) => p.startsWith('process:') || p.startsWith('updater:'))).toEqual(['process:allow-restart']);
});

test('the devtools feature is absent from the app crate', () => {
  // comments may mention it; no dependency line may enable it
  const lines = read('Cargo.toml').split(/\r?\n/).filter((l) => !l.trim().startsWith('#'));
  expect(lines.join('\n')).not.toMatch(/devtools/i);
});
