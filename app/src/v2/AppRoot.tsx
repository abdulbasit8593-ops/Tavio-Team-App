// Starts the app: reads what kind of app this is and who is signed in, then shows the frame.
import { useEffect, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Bench } from '../bench/Bench';
import { appInfo } from '../lib/ipc';
import type { AppInfo } from '../lib/ipc';
import { useSession } from '../state/session';
import { Frame } from './Frame';
import { SignIn } from './SignIn';
import { onModelsChanged } from '../lib/events';
import { followModels, useTabs } from './tabs';
import { followDeadline, UpdatePage, useDeadlinePassed } from './updateDeadline';
import './laptop/posters'; // making on the laptop: draws the small picture of a video this laptop made
import './laptop/refProbes'; // the person's agent added a video or sound reference: reads its length

export function AppRoot() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const signedIn = useSession((s) => s.auth?.signed_in ?? false);
  const userId = useSession((s) => s.auth?.user?.id ?? null);

  useEffect(() => {
    let live = true;
    setFailed(false);
    appInfo()
      .then(async (i) => {
        // A team server knows who is signed in before the first screen; the local mode has nobody to sign in.
        if (i.mode === 'server' && !i.bench) await useSession.getState().load();
        return i;
      })
      .then(
        (i) => {
          if (live) setInfo(i);
        },
        (e) => {
          if (!live) return;
          console.error('app_info failed', e);
          setFailed(true);
        },
      );
    return () => {
      live = false;
    };
  }, [attempt]);

  // The tabs belong to a person on this computer: the ones they left the last time are there again. Another person
  // signs in, or nobody: theirs are taken (one tab on Projects when there are none).
  const who = info && !info.bench ? (info.mode === 'server' ? (signedIn ? userId : null) : 'local') : null;
  const tabsOf = useTabs((s) => s.who);
  useEffect(() => {
    useTabs.getState().start(who);
  }, [who]);

  // What the managers offer changed (`models-changed`): the Make form follows, whichever page is open. This used to
  // be heard by the project page alone, so a change made on Models and APIs while no project page was shown was
  // missed, and the form went on saying "No model is switched on yet" until the pages were loaded again.
  useEffect(() => {
    if (who === null) return undefined;
    let live = true;
    let stop: (() => void) | undefined;
    void onModelsChanged(followModels).then((un) => {
      if (live) stop = un;
      else un();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [who]);

  // While someone is signed in on a team server, the app keeps asking for the update deadline.
  const follows = info?.mode === 'server' && !info.bench && signedIn;
  useEffect(() => (follows ? followDeadline() : undefined), [follows, userId]);
  const mustUpdate = useDeadlinePassed(info?.version ?? '') && follows;

  if (failed) {
    return (
      <Center height="100%">
        <EmptyState
          title="The app could not start"
          description="Nothing is lost. Try again, and restart the app if it happens twice."
          actions={<Button label="Try again" variant="primary" onClick={() => setAttempt((n) => n + 1)} />}
        />
      </Center>
    );
  }
  if (!info) return null;
  if (info.bench) return <Bench info={info} />;
  if (info.mode === 'server' && !signedIn) return <SignIn />;
  // The update deadline has passed and this app is older: nothing else is shown until it has updated.
  if (mustUpdate) return <UpdatePage info={info} />;
  // one moment, until this person's tabs are read
  if (tabsOf !== who) return null;
  return <Frame info={info} />;
}
