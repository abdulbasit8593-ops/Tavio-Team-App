import { useEffect, useState } from 'react';
import { appInfo } from './lib/ipc';
import type { AppInfo } from './lib/ipc';
import { APP_NAME } from './lib/appName';
import { Bench } from './bench/Bench';
import { PreSignIn } from './auth/PreSignIn';
import { SignIn } from './auth/SignIn';
import { Shell } from './shell/Shell';
import { useSession } from './state/session';
import { useUi } from './state/ui';
import { Toast } from './ui/Toast';

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const signedIn = useSession((s) => s.auth?.signed_in ?? false);
  useEffect(() => {
    let live = true;
    setFailed(false);
    appInfo()
      .then(async (i) => {
        // Server mode reads who is signed in before the first screen; local mode has nobody to sign in.
        if (i.mode === 'server' && !i.bench) await useSession.getState().load();
        return i;
      })
      .then(
        (i) => { if (live) setInfo(i); },
        (e) => {
          if (!live) return;
          console.error('app_info failed', e);
          setFailed(true);
          useUi.getState().say(`${APP_NAME} could not start. Try again.`);
        },
      );
    return () => { live = false; };
  }, [attempt]);
  if (failed) {
    return (
      <div id="app" className="is-projects">
        <main className="projects scroll">
          <div className="empty">
            <b>{`${APP_NAME} could not start.`}</b>
            <button type="button" className="link" onClick={() => setAttempt((n) => n + 1)}>Try again</button>
          </div>
        </main>
        <Toast />
      </div>
    );
  }
  if (!info) return null;
  if (info.bench) return <Bench info={info} />;
  if (info.mode === 'local') return <Shell info={info} />;
  // Server mode: the sign-in screen until someone is signed in. The session's end resets the pages (session store),
  // so the shell mounts again on its first screen and reads the projects of whoever signs in next.
  if (!signedIn) {
    return (
      <>
        <SignIn />
        <Toast />
      </>
    );
  }
  return (
    <>
      <Shell info={info} />
      <PreSignIn />
    </>
  );
}
