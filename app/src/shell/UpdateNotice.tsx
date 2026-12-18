import { useEffect, useState } from 'react';
import { onUpdateReady, relaunch, updateInstall, updateReady } from '../lib/updates';
import { useUi } from '../state/ui';

const NOT_INSTALLED = 'The new version could not be installed. Try again later.';

/** True inside the app; false in tests and a plain browser, where there is nothing to ask. */
function inApp(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** "A new version is ready." with a Restart button, in the top bar, once a newer app is downloaded and checked. */
export function UpdateNotice() {
  const [version, setVersion] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!inApp()) return;
    let live = true;
    let stop: (() => void) | null = null;
    onUpdateReady((v) => {
      if (live) setVersion(v);
    }).then(
      (s) => {
        if (live) stop = s;
        else s();
      },
      (e) => console.error('listening for updates failed', e),
    );
    // a version downloaded before this mounted (the event came earlier)
    updateReady().then(
      (v) => {
        if (live && v) setVersion(v);
      },
      (e) => console.error('update_ready failed', e),
    );
    return () => {
      live = false;
      stop?.();
    };
  }, []);

  if (!version) return null;

  async function restart() {
    setBusy(true);
    try {
      // on Windows the app closes inside this call and the installer opens the new version
      await updateInstall();
      await relaunch();
    } catch (e) {
      console.error('update install failed', e);
      useUi.getState().say(typeof e === 'string' && e.trim() !== '' ? e : NOT_INSTALLED);
      setBusy(false);
    }
  }

  return (
    <span className="running update" title={`Version ${version}`}>
      <span>A new version is ready.</span>
      <button type="button" className="link" disabled={busy} onClick={() => void restart()}>
        Restart
      </button>
    </span>
  );
}
