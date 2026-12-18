# Releases: the installer and app updates

The desktop app is installed with an NSIS installer and updates itself from the team server. No other host is
involved: the installer, its signature and the description of the newest release live in one folder on the team server
(`TAKES_RELEASES_DIR`), and the app fetches them from the server it is signed in to.

## How it works

- **Install.** The installer installs for the current Windows user only, so it needs no administrator rights. It
  refuses to put an older version over a newer one.
- **Checks.** A release build of the app asks its server for a newer version after each sign-in, at start-up when a
  saved sign-in is resumed, and every 6 hours after that:
  `GET <server>/v1/app/update/windows/x86_64/<its version>`. The server answers from
  `TAKES_RELEASES_DIR/latest.json`: `204` when nothing newer is published (or the folder is not set), otherwise the
  version, its download address (`<server>/v1/app/files/<installer>`) and its signature. A release whose installer
  is not in the folder yet is not offered.
- **Download and check.** The app downloads the installer in the background and checks its signature against the
  public key built into the app (`plugins.updater.pubkey` in `app/src-tauri/tauri.conf.json`). The signature must
  also name the version that was announced (`requireSignedVersion`), so nobody can pass an old installer off as a new
  one. A file that fails the check is dropped.
- **Restart.** The top bar then shows "A new version is ready." with a Restart button. Restart runs the installer
  with only a progress bar and the new version opens by itself. Until Restart is pressed nothing changes; if the app is
  closed instead, the next start finds the update again.
- All of this runs in the app's Rust core. The web view makes no network request; it only hears that an update is
  ready and asks for the restart.
- Debug builds never check, and neither does a build whose public key is still empty (the placeholder), local mode,
  or an app nobody is signed in to.

The two routes are public (no sign-in): an installer and its signature hold nothing secret, and an editor whose
session ended can still get a fixed version.

## Owner steps (once)

1. **Pick the real name** before the team's first install (see "The name" below).
2. **Make the updater key** on the computer that builds releases, from the repository root:

   ```
   node tools/release/release.mjs keygen
   ```

   It writes `dev-data/release/updater.key` (private) and `updater.key.pub` (public), puts the public key into
   `app/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) and prints it. Commit `tauri.conf.json`; never commit,
   send or paste the private key (`dev-data/` is git-ignored). To protect the key file with a password, set
   `TAKES_UPDATER_KEY_PASSWORD` in the shell before `keygen` and before every `build`.

   **Keep a copy of `updater.key` (and its password) somewhere safe**, for example in a password manager or on an
   offline drive. Installed apps trust only this key: without it no update can ever reach them, and every editor
   would have to install a build with a new key by hand. `keygen` refuses to replace an existing key.
3. **Give the server its releases folder.** The Compose setup in `deploy/` already sets
   `TAKES_RELEASES_DIR=/data/releases` and mounts the machine's `~/tavio/releases` there read-only (`deploy/setup.sh`
   makes the folder). Elsewhere, set `TAKES_RELEASES_DIR` to any folder the server can read.
   Check: `https://<server>/v1/app/update/windows/x86_64/0.0.0` answers `204 No Content` while nothing is published.
4. **Optional: a code-signing certificate** (see "Windows code signing").

## Cutting a release

On the build computer (Windows, with Rust and the app's `npm install` done), from the repository root:

1. Build it:

   ```
   node tools/release/release.mjs build 0.2.0 --notes "What changed"
   ```

   The version is three numbers and never lower than the current one. The tool sets it in `tauri.conf.json`, the
   workspace `Cargo.toml` and `app/package.json` (and its lock file), builds the NSIS installer with the updater
   signature (the private key goes to the build in its environment only) and writes `dist-release/0.2.0/`:
   `Tavio_Generator_0.2.0_x64-setup.exe` (the installer the build named after `productName`, the space made `_`), its
   `.sig` and `latest.json`. It prints the installer's size and SHA-256.
   `--server https://takes.example.com` (or `"server"` in `tools/release/release.config.json`) writes the full
   download address into `latest.json`; without it the server fills in its own address (`TAKES_PUBLIC_URL`).
   The same address is built into the app (`TAKES_DEFAULT_SERVER` at compile time): its sign-in page, "Join with an
   invite link" and "I have a reset link" start with it, and a person can still type another. Without it they
   start empty.
   The installer carries the Google Flow helper and the Chrome extension (`flow\helper\` and `flow\extension\`
   beside the app). The helper's folder is not in git: run `node flow/build.mjs` once before the first build, or the
   build stops and says so.
2. Try the installer on one computer first: install it over the previous version and start it.
3. Publish it into the server's releases folder:

   ```
   node tools/release/release.mjs publish 0.2.0 --to <releases folder>
   ```

   It copies the installer and `.sig` first and `latest.json` last, so the server never offers a release that is
   only half copied; older installers stay in the folder. It refuses a version lower than the one the folder offers
   unless `--force` is given (installed apps never go back anyway). When the server is the cloud machine
   (`docs/v2/LIGHTSAIL.md`), one command does both: `node tools/deploy/lightsail.mjs release 0.2.0` publishes into a
   local folder and sends the files to the machine's `~/tavio/releases` (installer and `.sig` before `latest.json`).
4. Commit the version change (`tauri.conf.json`, `Cargo.toml`, `Cargo.lock`, `app/package.json`,
   `app/package-lock.json`).

Signed-in apps pick the release up at their next start or sign-in, or within 6 hours.

## Trying an installer beside the real app

```
node tools/release/release.mjs build 2.0.0 --check
```

builds the same installer as another app, "Tavio Generator Check" (`com.tavio.generator.check`), into
`dist-release/check-2.0.0/`. It installs beside the real app, with its own install folder, data folder and saved
sign-in, and can be removed again (Windows Settings > Apps) without touching the real one. It is signed with a
throwaway key of its own (`dev-data/release/check`), never with the release key, and it is never published. The
version files the build writes are put back at the end, so nothing is left to commit. Add `--hidden` when a program
will look at the app (through the DevTools Protocol): its window is then never shown.

## How the team installs and updates

- **First install:** give each editor the installer (`dist-release/<version>/Tavio_Generator_<version>_x64-setup.exe`), or the
  link `https://<server>/v1/app/files/<that file name>` once it is published. They run it; no administrator rights are
  needed. Without a code-signing certificate Windows SmartScreen may say "Windows protected your PC": "More info", then
  "Run anyway". Then they join with their invite link as before.
- **Updates:** nothing to do. When "A new version is ready." shows in the top bar, press Restart when convenient; the
  app closes, a progress bar shows for a few seconds and the new version opens, still signed in.

## Windows code signing (optional)

The updater signature protects the update path on its own. A code-signing certificate also makes Windows name the
company as the publisher of the installer and the app instead of "Unknown publisher", and quiets SmartScreen over time.

1. Buy a code-signing certificate from a certificate authority and install it on the build computer in the current
   user's certificate store (Personal), or plug in its hardware token. The Windows SDK's `signtool` must be installed;
   the Tauri build finds it.
2. Put the certificate's SHA-1 thumbprint (40 hex digits) into `tools/release/release.config.json` as
   `windowsCertificateThumbprint` (or set `TAKES_SIGN_THUMBPRINT`). `windowsTimestampUrl` is DigiCert's public time
   stamp server by default; use your authority's if it gives one (`TAKES_SIGN_TIMESTAMP_URL`).
3. `build` then signs the app and the installer before the updater signature is made, and says "(code signed)".

## The icon

Everything a person sees comes from `app/src-tauri/icons` (icon A, "TAVIO"; `icon-drafts/use.mjs` puts another draft
there). The program file, the window, the Start menu entry and the taskbar take `icon.ico`. The installer file and
the uninstaller take the same file (`bundle.windows.nsis.installerIcon` and `uninstallerIcon` in `tauri.conf.json`).
The two pictures on the installer's own pages are `icons/installer-sidebar.bmp` and `icons/installer-header.bmp`;
after the icon changes, draw them again in the folder `app`:
`powershell -NoProfile -ExecutionPolicy Bypass -File src-tauri/icon-drafts/installer-pictures.ps1`.

## The name

The app is called "Tavio Generator" (the owner's choice, 2026-11-14, before the team's first install). The name is in
`app/src-tauri/tauri.conf.json` (`productName` and the window `title`) and `app/src/lib/appName.ts`; a test keeps them
equal. The installer's file name, its Start menu entry and install folder, the Downloads folder and the Credential
Manager entry that holds the sign-in follow `productName`; the app's data folder follows `identifier`
(`com.tavio.generator`). Keep both from now on: an installer under another name or identifier installs a second app
beside the first, and editors sign in again. The repository and the code keep the working name "Takes" (crates,
`takes-app.exe`, `takes-server`, `TAKES_*` settings).

## Hardening in place

- Release builds have no web inspector: Tauri's `devtools` feature is not enabled (debug builds keep it). Never add it
  to `app/src-tauri/Cargo.toml`.
- The content security policy allows only the app itself, its IPC, its `media` scheme and the loopback media server;
  it has no remote source. It was not changed for updates.
- The web view is granted only `process:allow-restart` for updates; the updater's own commands are not exposed to it.
- Updates are refused unless signed with the release key for exactly the announced version, and are never older than
  the running version. Release builds ask only an HTTPS server (a plain-http address, allowed for a development server
  on this computer, gets no update checks).
- The installer installs per user and refuses downgrades; updates install in passive mode.
