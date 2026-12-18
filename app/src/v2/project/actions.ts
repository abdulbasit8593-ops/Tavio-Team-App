// What the menu of a tile and the buttons of the viewer do: one place, so both behave the same. Download and Show in
// folder are in lib/videoActions; the rest is here. Every failure is said in a toast, never thrown.
import { create } from 'zustand';
import { takePaths } from '../../composer/intake';
import { linkOpens, openInDrive } from '../../lib/drive';
import { cancelGeneration, download, generate } from '../../lib/ipc';
import type { AppInfo, Row } from '../../lib/ipc';
import { generationRemove, generationRestore } from '../../lib/oversight';
import { heldCount } from '../../lib/manifest';
import { readSettings } from '../../lib/record';
import { cachedRow, loadRows } from '../../lib/rowCache';
import { isPictureSize, statusKind } from '../../lib/tileIndex';
import { fileOf } from '../../lib/videoActions';
import { useComposer } from '../../state/composer';
import { useHistory } from '../../state/history';
import { lockKept } from '../../state/locks';
import { useUi } from '../../state/ui';
import { MOVED_ON, openTab } from '../tabs';
import { FILE_GONE, fileIsOn } from './media';

const say = (sentence: string) => useUi.getState().say(sentence);

/** The whole record of an item: the one read before, else read now; undefined when it cannot be read. */
async function rowOf(id: number): Promise<Row | undefined> {
  const hit = cachedRow(id);
  if (hit) return hit;
  try {
    await loadRows([id]);
  } catch (e) {
    console.error('rows failed', e);
  }
  return cachedRow(id);
}

/**
 * Whether an item is a picture. Its size says so (1K to 4K are a picture's sizes); else its model does when it is one
 * of the models offered now; else a picture is an item that was asked for with no length, and has no length and
 * nothing to play.
 */
export function isPicture(row: Row): boolean {
  if (isPictureSize(row.resolution)) return true;
  const kind = useComposer.getState().models.find((m) => m.manifest.id === row.model)?.manifest.kind;
  if (kind !== undefined) return kind === 'image';
  return readSettings(row).duration === null && row.preview === null && row.proxy === null;
}

/** How many files the Make form holds now. */
const held = () => heldCount(useComposer.getState().draft);

/**
 * Puts a finished item into the Make form as a reference. The form takes files of this computer, so the item's own
 * file is used: the one already downloaded, else it is downloaded now. It then goes in as a chosen file does, with
 * the same limits and sentences. (The web view may show the app core's pictures and videos but not read their bytes.)
 */
/** True while the open project was shared with this person to look at only: it has no Make form to fill. */
export const useLookOnly = create<{ on: boolean }>(() => ({ on: false }));
const NO_FORM = 'You can only look at this project, so it has no Make form to use this in.';

export async function useAsReference(info: AppInfo, id: number): Promise<void> {
  if (useLookOnly.getState().on) return say(NO_FORM);
  // the form is this tab's: the item goes nowhere else when the person leaves the tab while its file is fetched
  const here = openTab();
  const row = await rowOf(id);
  if (!row) return say('Could not read that item.');
  if (statusKind(row.status) !== 'done') return say('Only a finished item can be used as a reference.');
  // The full file of an item is on the laptop that made it: another person's (or another laptop's) cannot be used here.
  const elsewhere = fileIsOn(row);
  if (elsewhere !== null) {
    // once it is in the team's Drive, the toast offers the way to it, to a person the link opens for
    const link = linkOpens(row.drive_open) ? row.drive_link : null;
    return link ? useUi.getState().say(elsewhere, { label: 'Open in Drive', run: () => void openInDrive(link) }) : say(elsewhere);
  }
  if (row.file_gone) return say(FILE_GONE);
  let path = row.downloaded ? row.download_path : null;
  let saved = false;
  if (!path) {
    try {
      path = await download(id);
      saved = true;
      void useHistory.getState().refresh([id]); // the tile's downloaded mark
    } catch (e) {
      console.error('download failed', e);
      return say(typeof e === 'string' && e !== '' ? e : 'Could not get the file of that item.');
    }
  }
  if (!here()) return say(MOVED_ON);
  const before = held();
  await takePaths(info, [path], 'auto');
  if (here() && held() > before) say(saved ? `Saved as ${fileOf(path)} and added to the references of the Make form.` : 'Added to the references of the Make form.');
}

const AGAIN_FAILED = 'Could not put that item back in the Make form.';

/** Puts the item's prompt, settings and references back into the Make form. */
export async function useAgain(id: number): Promise<void> {
  if (useLookOnly.getState().on) return say(NO_FORM);
  const here = openTab();
  const row = await rowOf(id);
  if (!row) return say(AGAIN_FAILED);
  if (!here()) return say(MOVED_ON);
  try {
    useComposer.getState().loadFrom(row);
    // a setting the person locked keeps its value, also against the item's own
    say(lockKept(row) ? 'The prompt and the references are back in the Make form. Your locked settings stayed as they are.' : 'The prompt, the settings and the references are back in the Make form.');
  } catch (e) {
    console.error('use again failed', e);
    say(AGAIN_FAILED);
  }
}

// Takes being sent again now: a second press while the first runs is ignored (it would make two new takes).
const retrying = new Set<number>();

/**
 * "Try again" on a take that failed: the same request is sent again as a new take, with the same model, way of
 * making, prompt, references and settings. The failed take stays where it is. The app core checks the request as it
 * checks every new one, so a model that is no longer offered or a reference that is not on this laptop is said in
 * one sentence and nothing is sent. A model that is made with Google Flow goes to Google Flow again: the team server
 * decides that for every new take.
 */
export async function tryAgain(id: number): Promise<void> {
  if (useLookOnly.getState().on) return say('You can only look at this project, so nothing can be made in it.');
  if (retrying.has(id)) return;
  const row = await rowOf(id);
  if (!row) return say('Could not read that item.');
  if (row.mine === false) return say(`Only ${row.made_by_name ?? 'the person who made it'} can try this take again.`);
  if (statusKind(row.status) !== 'failed') return say('Only a take that failed can be tried again.');
  // the settings as they were stored with the take, without the three entries that only describe it
  const params: Record<string, string | number | boolean> = {};
  try {
    const stored: unknown = JSON.parse(row.params_json);
    if (stored === null || typeof stored !== 'object' || Array.isArray(stored)) throw new Error('not an object');
    for (const [k, v] of Object.entries(stored)) {
      if (['v', 'model', 'mode'].includes(k)) continue;
      if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') params[k] = v;
    }
  } catch (e) {
    console.error('try again: the settings could not be read', e);
    return say('The settings of that take could not be read. Use the prompt and settings again, then press Generate.');
  }
  const refs = [...row.refs].sort((a, b) => a.ord - b.ord).map((u) => ({ role: u.role, ref_id: u.file.id }));
  retrying.add(id);
  try {
    const made = await generate({ project_id: row.project_id, model: row.model, mode: row.mode, prompt: row.prompt, params, refs });
    if (made.problem) return say(made.problem.message);
    if (made.id === null) return say('That could not be sent again. Try again.');
    say('Sent again as a new take. The failed one stays.');
    // the new take shows in its project's gallery (another project may be on the screen by now)
    if (useHistory.getState().projectId === row.project_id) await useHistory.getState().showNew(made.id);
    await useUi.getState().refreshRunning();
  } catch (e) {
    console.error('try again failed', e);
    say(typeof e === 'string' && e !== '' ? e : 'That could not be sent again. Try again.');
  } finally {
    retrying.delete(id);
  }
}

/** Puts text on the clipboard. A web view that refuses the clipboard to scripts still copies a selected text. */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch (e) {
    console.warn('the clipboard refused, copying a selection instead', e);
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.style.position = 'fixed'; // out of sight, still selectable
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  const done = document.execCommand('copy');
  area.remove();
  if (!done) throw new Error('copy refused');
}

export async function copyPrompt(id: number): Promise<void> {
  const row = await rowOf(id);
  try {
    if (!row) throw new Error('no row');
    await copyText(row.prompt);
    say('Prompt copied.');
  } catch (e) {
    console.error('copy failed', e);
    say('Could not copy the prompt.');
  }
}

/** The item "Remove from my gallery" was chosen for: the question is open while it is set (`RemoveAsk.tsx`). */
export const useRemoveAsk = create<{ id: number | null }>(() => ({ id: null }));

/** "Remove from my gallery" asks first; the answer Remove then takes the item out (`removeItem`). */
export function askRemove(id: number): void {
  // an item another person made in a shared project is theirs to remove: say so instead of asking
  void rowOf(id).then((row) => {
    if (row && row.mine === false) say(`Only ${row.made_by_name ?? 'the person who made it'} can remove this item.`);
    else useRemoveAsk.setState({ id });
  });
}

// Items being removed now: a second press while the first runs is ignored.
const removing = new Set<number>();

/**
 * Takes an item out of the person's own gallery. Nothing is erased: the team keeps the record, and managers still see
 * it in the history. The app core then has the gallery read again, so the tile leaves by itself.
 */
export async function removeItem(id: number): Promise<void> {
  if (removing.has(id)) return;
  // an item another person made in a shared project is theirs to remove
  const row = await rowOf(id);
  if (row && row.mine === false) return say(`Only ${row.made_by_name ?? 'the person who made it'} can remove this item.`);
  removing.add(id);
  try {
    await generationRemove(id);
    // the way back is one press away for a few seconds, and under Filter, "Removed by me", for good
    useUi.getState().say('Removed from your gallery. It is under Filter, "Removed by me".', { label: 'Put back', run: () => void restoreItem(id) });
  } catch (e) {
    console.error('remove failed', e);
    say(typeof e === 'string' && e !== '' ? e : 'Could not remove this item.');
  } finally {
    removing.delete(id);
  }
}

// Items being put back now: a second press while the first runs is ignored.
const restoring = new Set<number>();

/**
 * "Put back in my gallery": a removed item is an ordinary item again, in every window of the person and for the
 * other members of a shared project. The app core then has the gallery read again, so the tile leaves "Removed by
 * me" (and is back in the gallery) by itself.
 */
export async function restoreItem(id: number): Promise<void> {
  if (restoring.has(id)) return;
  restoring.add(id);
  try {
    await generationRestore(id);
    say('Back in your gallery.');
  } catch (e) {
    console.error('put back failed', e);
    say(typeof e === 'string' && e !== '' ? e : 'Could not put this item back.');
  } finally {
    restoring.delete(id);
  }
}

// Items being cancelled now: a second press while the first runs is ignored (it would come back refused).
const cancelling = new Set<number>();

/** Cancels an item that still waits; one that is already being made answers with the app core's own sentence. */
export async function cancelItem(id: number): Promise<void> {
  if (cancelling.has(id)) return;
  const row = await rowOf(id);
  if (row && row.mine === false) return say(`Only ${row.made_by_name ?? 'the person who made it'} can cancel this item.`);
  cancelling.add(id);
  try {
    await cancelGeneration(id);
  } catch (e) {
    console.error('cancel failed', e);
    say(typeof e === 'string' && e !== '' ? e : 'Could not cancel this item.');
  }
  try {
    await useHistory.getState().refresh([id]);
  } finally {
    cancelling.delete(id);
  }
}
