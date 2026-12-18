import { useCallback } from 'react';
import { generate } from '../lib/ipc';
import type { RefFile } from '../lib/ipc';
import { sideOf, toRequest } from '../lib/manifest';
import type { Draft } from '../lib/manifest';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useLocks } from '../state/locks';
import { useUi } from '../state/ui';
import { openFormKey } from '../v2/tabs';
import { whenFilesAreIn } from './intake';

const SAVE_FAILED = 'That could not be saved. Try again.';

/** The entries of the form that say why a file was not taken. */
function refusedIn(d: Draft): RefFile[] {
  return [...d.refs, d.start, d.end, d.source].filter((f): f is RefFile => f !== null && f.state === 'refused');
}

/**
 * Generate from the composer as it is now. Every press starts its own call and never waits for another;
 * the prompt and the settings stay as they are. Files that are still on their way into the form are waited for
 * first, so the request never leaves without a file the form shows.
 */
export function useGenerate(projectId: number): () => Promise<void> {
  return useCallback(async () => {
    const tab = openFormKey();
    const refusedBefore = refusedIn(useComposer.getState().draft).length;
    await whenFilesAreIn();
    // the form is this project's: after a wait the store may hold another's
    if (openFormKey() !== tab) {
      useUi.getState().say('You went to another tab or project before the files were ready, so nothing was sent. Press Generate again where you want it.');
      return;
    }
    const { model, draft } = useComposer.getState();
    if (!model) return;
    // a file that was refused while Generate waited for it: the request would go without it, so it is not sent
    const refused = refusedIn(draft);
    if (refused.length > refusedBefore) {
      const last = refused[refused.length - 1];
      useUi.getState().say(`${last.name} was not added, so nothing was sent. ${last.why ?? ''}`.trim());
      return;
    }
    // the settings this person locked go out with their locked values, and a form that is off its locked model or
    // way of making is not sent (state/locks.ts)
    const side = sideOf(model.manifest);
    const r = toRequest(model, draft, projectId, useLocks.getState()[side], useLocks.getState().picks[side]);
    if ('problem' in r) {
      useUi.getState().say(r.problem);
      if (draft.prompt.trim() === '') document.getElementById('prompt')?.focus();
      return;
    }
    let made;
    try {
      made = await generate(r.req);
    } catch (e) {
      console.error('generate failed', e);
      useUi.getState().say(SAVE_FAILED);
      return;
    }
    if (made.problem) {
      useUi.getState().say(made.problem.message);
      return;
    }
    if (made.id === null) {
      useUi.getState().say(SAVE_FAILED);
      return;
    }
    // The gallery on the screen is another project's when the person went to another tab while the request was on
    // its way: the new item shows in its own project's gallery when that tab is opened again.
    if (useHistory.getState().projectId === projectId) {
      try {
        await useHistory.getState().showNew(made.id);
      } catch (e) {
        console.error('showing the new video failed', e);
        useUi.getState().say('Could not show the new video.');
      }
    }
    try {
      await useUi.getState().refreshRunning();
    } catch (e) {
      console.error('running_count failed', e);
      useUi.getState().say('Could not count the videos being made.');
    }
  }, [projectId]);
}
