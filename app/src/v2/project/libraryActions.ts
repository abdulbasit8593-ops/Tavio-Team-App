// "Save to the library" and "Take out of the library", for a tile's menu, the viewer's More menu and the Library page:
// one place, so all three behave the same. Both ask first (`LibraryAsk.tsx` shows the questions these open). Every
// failure is said in a toast, never thrown.
import { LibraryAddIcon, LibraryRemoveIcon } from './icons';
import { create } from 'zustand';
import { librarySave, libraryRemove, useLibraryMarks } from '../../lib/library';
import type { LibraryTarget } from '../../lib/library';
import { canManage } from '../../lib/manage';
import { cachedRow, loadRows } from '../../lib/rowCache';
import { statusKind } from '../../lib/tileIndex';
import { useSession } from '../../state/session';
import { useUi } from '../../state/ui';

const say = (sentence: string) => useUi.getState().say(sentence);
const sentenceOf = (e: unknown, fallback: string) => (typeof e === 'string' && e !== '' ? e : fallback);

/** The question that is open: save a take (or give its clip a new name), or take a clip out. */
export interface LibraryQuestion {
  kind: 'save' | 'rename' | 'remove';
  target: LibraryTarget;
  /** The name the clip has now (rename), or '' for a new save. */
  name: string;
  /** "picture" or "video": the word the sentences use. */
  noun: 'picture' | 'video';
  /** Called once the change is saved. */
  done?: () => void;
}

export const useLibraryAsk = create<{ ask: LibraryQuestion | null }>(() => ({ ask: null }));

function close(): void {
  useLibraryAsk.setState({ ask: null });
}

/** "Save to the library" on one of the app's own items: asks for a short name first. */
export async function askSaveToLibrary(id: number): Promise<void> {
  let row = cachedRow(id);
  if (!row) {
    try {
      await loadRows([id]);
    } catch (e) {
      console.error('rows failed', e);
    }
    row = cachedRow(id);
  }
  if (!row) return say('Could not read that item.');
  if (statusKind(row.status) !== 'done') return say('Only a finished item can be saved to the library.');
  // an item another person made is theirs to save; managers and the owner may save any
  if (row.mine === false && !canManage(useSession.getState().auth)) {
    return say(`Only ${row.made_by_name ?? 'the person who made it'} or a manager can save this to the library.`);
  }
  const noun = row.resolution >= 10 && row.resolution <= 29 ? 'picture' : 'video';
  useLibraryAsk.setState({ ask: { kind: 'save', target: { id }, name: '', noun } });
}

/** "Take out of the library" on one of the app's own items. */
export function askTakeOut(id: number): void {
  const row = cachedRow(id);
  if (row && row.mine === false && !canManage(useSession.getState().auth)) {
    return say(`Only ${row.made_by_name ?? 'the person who made it'} or a manager can take this out of the library.`);
  }
  const noun = row && row.resolution >= 10 && row.resolution <= 29 ? 'picture' : 'video';
  useLibraryAsk.setState({ ask: { kind: 'remove', target: { id }, name: useLibraryMarks.getState().marks.get(id) ?? '', noun } });
}

/** Opens a question from the Library page (a clip there is named by its own id). */
export function askAbout(question: LibraryQuestion): void {
  useLibraryAsk.setState({ ask: question });
}

/** The answer Save: the take goes into the library (or its clip gets the new name). Resolves to true when it did. */
export async function saveToLibrary(q: LibraryQuestion, name: string): Promise<boolean> {
  try {
    await librarySave(q.target, name.trim());
    void useLibraryMarks.getState().load();
    say(q.kind === 'rename' ? 'The new name is saved.' : 'Saved to the library. Everyone on the team can find it there now.');
    q.done?.();
    close();
    return true;
  } catch (e) {
    console.error('library_save failed', e);
    say(sentenceOf(e, 'Could not save this to the library. Try again.'));
    return false;
  }
}

/** The answer "Take it out": the clip leaves everyone's Library. Nothing is erased. */
export async function takeOut(q: LibraryQuestion): Promise<void> {
  close();
  try {
    await libraryRemove(q.target);
    void useLibraryMarks.getState().load();
    say(`Taken out of the library. Nothing is erased: the ${q.noun} stays in its project.`);
    q.done?.();
  } catch (e) {
    console.error('library_remove failed', e);
    say(sentenceOf(e, 'Could not take this out of the library. Try again.'));
  }
}

/**
 * The line a menu shows for one of the app's own items: "Save to the library", or "Take out of the library" when it is
 * in it. Null when there is no team server (the library lives there).
 */
export function libraryMenuItem(mode: 'local' | 'server', id: number, done: boolean) {
  if (mode !== 'server') return null;
  if (useLibraryMarks.getState().marks.has(id)) {
    return { label: 'Take out of the library', icon: LibraryRemoveIcon, onClick: () => askTakeOut(id) };
  }
  return {
    label: 'Save to the library',
    icon: LibraryAddIcon,
    isDisabled: !done,
    description: done ? undefined : 'When it is finished',
    onClick: () => void askSaveToLibrary(id),
  };
}
