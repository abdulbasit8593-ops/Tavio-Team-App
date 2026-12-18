// Build what the Tavio Generator app ships for Google Flow:
//
//   flow/dist/tavio-flow-helper/          the helper as a folder that needs NO Python on the person's computer
//       tavio-flow-helper.exe             a windowless program (no console window, ever)
//       _internal/                        Python 3.12, the engine, Playwright's own driver (node.exe + its package)
//   flow/dist/extension/                  the extension, unpacked ("Load unpacked" points here)
//   flow/dist/Tavio-Flow-Extension.zip    the same as a zip (also written to flow/Tavio-Flow-Extension.zip)
//
//   node flow/build.mjs            build everything
//   node flow/build.mjs --zip      only the extension's zip
//
// Needs Python 3.12 on the BUILD computer only (set PYTHON to its python.exe when it is not on the PATH).
// Nothing here opens a window: every program is started hidden.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const FLOW = dirname(fileURLToPath(import.meta.url));
const HELPER = join(FLOW, "helper");
const DIST = join(FLOW, "dist");
const WORK = join(FLOW, "build");
const NAME = "tavio-flow-helper";
// Tavio's own icon (the app's), so the helper does not show the packing tool's icon in Windows
const ICON = join(FLOW, "..", "app", "src-tauri", "icons", "icon.ico");
const win = process.platform === "win32";
const venvPy = join(HELPER, ".venv", win ? "Scripts/python.exe" : "bin/python");

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, { stdio: "inherit", windowsHide: true, ...opts });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`${cmd} ${args.slice(0, 3).join(" ")} ... ended with code ${r.status}`);
}

function basePython() {
  const tries = [process.env.PYTHON, join(process.env.LOCALAPPDATA || "", "Programs/Python/Python312/python.exe"), "python"];
  for (const p of tries) {
    if (!p) continue;
    const r = spawnSync(p, ["-c", "import sys; print('%d.%d' % sys.version_info[:2])"], { windowsHide: true, encoding: "utf8" });
    if (r.status === 0 && r.stdout.trim() === "3.12") return p;
  }
  throw new Error("Python 3.12 was not found. Install it, or set PYTHON to its python.exe.");
}

function folderSize(dir) {
  let bytes = 0, files = 0;
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) { const s = folderSize(p); bytes += s.bytes; files += s.files; }
    else { bytes += statSync(p).size; files += 1; }
  }
  return { bytes, files };
}

function zipExtension() {
  mkdirSync(DIST, { recursive: true });
  const py = existsSync(venvPy) ? venvPy : basePython();
  run(py, [join(FLOW, "zip_extension.py"), join(FLOW, "Tavio-Flow-Extension.zip")]);
  cpSync(join(FLOW, "Tavio-Flow-Extension.zip"), join(DIST, "Tavio-Flow-Extension.zip"));
  rmSync(join(DIST, "extension"), { recursive: true, force: true });
  cpSync(join(FLOW, "extension"), join(DIST, "extension"), { recursive: true });
}

if (process.argv.includes("--zip")) {
  zipExtension();
  process.exit(0);
}

// 1. the helper's own Python (flow/helper/.venv), with the pinned packages
if (!existsSync(venvPy)) run(basePython(), ["-m", "venv", join(HELPER, ".venv")]);
run(venvPy, ["-m", "pip", "install", "-q", "--disable-pip-version-check", "-r", join(HELPER, "requirements.txt"),
             "-r", join(HELPER, "requirements-build.txt")]);

// 2. the helper as one folder: windowless, Playwright's driver inside, the engine's page scripts as data
rmSync(join(DIST, NAME), { recursive: true, force: true });
run(venvPy, ["-m", "PyInstaller", "--noconfirm", "--clean", "--log-level", "WARN",
  "--onedir", "--noconsole", "--name", NAME, "--icon", ICON,
  "--distpath", DIST, "--workpath", join(WORK, "pyinstaller"), "--specpath", WORK,
  "--collect-all", "playwright",
  "--add-data", `${join(HELPER, "app", "engine", "js")}${win ? ";" : ":"}app/engine/js`,
  "--exclude-module", "tkinter", "--exclude-module", "pytest", "--exclude-module", "PyInstaller",
  join(HELPER, "tavio_flow_helper.py")], { cwd: HELPER });

// 3. the extension: unpacked and zipped
zipExtension();

const size = folderSize(join(DIST, NAME));
console.log(`\n${join(DIST, NAME)}: ${(size.bytes / 1048576).toFixed(1)} MB in ${size.files} files`);
console.log(`start line: ${NAME}.exe --port 8612 --data <folder> --token <secret>`);
