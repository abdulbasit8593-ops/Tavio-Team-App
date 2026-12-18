// What the preview's Download and Reuse buttons and the history's right-click menu do: one place, so both behave the same.
import { linkOpens, openInDrive } from './drive';
import { download, showInFolder } from './ipc';
import type { Row } from './ipc';
import { cachedRow, loadRows } from './rowCache';
import { isPictureSize, positionOf } from './tileIndex';
import { useComposer } from '../state/composer';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';

const REUSE_FAILED = 'Could not put this video back in the composer.';

/** The folder of a saved file's path. */
export function folderOf(path: string): string {
  const cut = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/'));
  return cut > 0 ? path.slice(0, cut) : path;
}

/** The name of a saved file: its path without the folders. */
export function fileOf(path: string): string {
  return path.slice(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1);
}

/** The sentence a refused command came back with, else `fallback`. */
function sentence(e: unknown, fallback: string): string {
  return typeof e === 'string' && e !== '' ? e : fallback;
}

/** "picture" for an item whose size says it is one (1K to 4K: its row, else its tile), else "video". */
function nounOf(id: number): string {
  const row = cachedRow(id);
  if (row) return isPictureSize(row.resolution) ? 'picture' : 'video';
  const index = useHistory.getState().index;
  const at = index ? positionOf(index, id) : -1;
  return index && at >= 0 && isPictureSize(index.resolution[at]) ? 'picture' : 'video';
}

// Videos being downloaded now: a second Download of the same one while it runs is ignored.
const busy = new Set<number>();

/** Opens Explorer at the video's downloaded file, selected; a failure is said in the toast. */
export async function revealDownload(id: number): Promise<void> {
  try {
    await showInFolder(id);
  } catch (e) {
    console.error('show in folder failed', e);
    useUi.getState().say(sentence(e, 'Could not open the folder.'));
  }
}

/**
 * Downloads the video: the toast names the saved file and offers Show in folder (the whole folder is in the viewer,
 * under "Saved to"); the tile is read again (its downloaded mark). A refusal shows the core's sentence.
 */
export async function downloadVideo(id: number): Promise<void> {
  if (busy.has(id)) return;
  busy.add(id);
  try {
    const path = await download(id);
    useUi.getState().say(`Saved as ${fileOf(path)}`, { label: 'Show in folder', run: () => void revealDownload(id) });
    await useHistory.getState().refresh([id]);
  } catch (e) {
    console.error('download failed', e);
    // another person's item (or one of another laptop) that is in the team's Drive: the toast offers the way to it,
    // to a person the link opens for
    const row = cachedRow(id);
    const link = row && !row.own_file && row.drive_link && linkOpens(row.drive_open) ? row.drive_link : null;
    useUi.getState().say(sentence(e, `Could not save this ${nounOf(id)}.`), link ? { label: 'Open in Drive', run: () => void openInDrive(link) } : undefined);
  } finally {
    busy.delete(id);
  }
}

/** Puts the row's prompt, settings and references back into the composer. */
export function reuseRow(row: Row): void {
  try {
    useComposer.getState().loadFrom(row);
    useUi.getState().say('Prompt and settings are back in the composer.');
  } catch (e) {
    console.error('reuse failed', e);
    useUi.getState().say(REUSE_FAILED);
  }
}

/** Reuse for any video of the history: its row is read first when it is not known yet. */
export async function reuseVideo(id: number): Promise<void> {
  let row = cachedRow(id);
  if (!row) {
    try {
      await loadRows([id]);
      row = cachedRow(id);
    } catch (e) {
      console.error('rows failed', e);
    }
  }
  if (row) reuseRow(row);
  else useUi.getState().say(REUSE_FAILED);
}
