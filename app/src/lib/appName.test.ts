// The name a person sees, in every file that writes it (decision 7 of docs/plans/2026-11-14-manager-side.md).
import fs from 'node:fs';
import path from 'node:path';
import { expect, test } from 'vitest';
import { APP_NAME } from './appName';

const appDir = path.resolve(__dirname, '..', '..');
const read = (...p: string[]) => fs.readFileSync(path.join(appDir, ...p), 'utf8');
const conf = () => JSON.parse(read('src-tauri', 'tauri.conf.json'));

test('the app is called Tavio Generator wherever a person sees its name', () => {
  expect(APP_NAME).toBe('Tavio Generator');
  // the installer and its file name, the Start menu entry, the install folder, the Downloads folder and the
  // Credential Manager entry all follow productName
  expect(conf().productName).toBe(APP_NAME);
  expect(conf().app.windows.map((w: { title: string }) => w.title)).toEqual([APP_NAME]);
  expect(read('index.html')).toContain(`<title>${APP_NAME}</title>`);
  expect(read('src-tauri', 'Cargo.toml')).toMatch(new RegExp(`^description = "${APP_NAME}, `, 'm'));
});

test('the identifier is com.tavio.generator (set once, before the first install)', () => {
  expect(conf().identifier).toBe('com.tavio.generator');
});
