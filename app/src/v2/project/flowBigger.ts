// "Get in 4K": a finished item that was made with Google Flow can be fetched there again in a bigger size (a picture
// in 2K or 4K, a video in 1080p or 4K). The bigger file is saved in the project's folder on this laptop (beside the original when that is here); the
// original stays. One place for the tile's menu, the list's menu and the viewer's menu, so all three behave the same.
// Every failure is said in a toast, never thrown; two answers are a question or a notice of their own
// (`FlowBiggerAsk.tsx`): Google Flow asks credits for it, and Google Flow's limit for these downloads is reached.
import type { IconType } from '@astryxdesign/core/Icon';
import { create } from 'zustand';
import { biggerSizes, flowBigger, flowBiggerShow, sizeLabel, useFlow } from '../../lib/flow';
import type { BigSize } from '../../lib/flow';
import { useUi } from '../../state/ui';
import { FolderOpenIcon, GetBiggerIcon } from './icons';

/** What is asked or said after "Get in 4K". */
export type FlowQuestion =
  /** Google Flow asks credits for this size: nothing was spent; the person says yes or no. */
  | { kind: 'credits'; id: number; size: BigSize; credits: number | null }
  /** Google Flow's limit for these downloads is reached. `says`: Google Flow's own words, when it gave any. */
  | { kind: 'limit'; size: string; text: string; says: string | null };

export const useFlowAsk = create<{ ask: FlowQuestion | null }>(() => ({ ask: null }));

const say = useUi.getState().say;
const sentenceOf = (e: unknown, fallback: string) => (typeof e === 'string' && e !== '' ? e : fallback);

/** Opens Windows Explorer at the item's bigger file. */
export async function showBigger(id: number, size: string): Promise<void> {
  try {
    await flowBiggerShow(id, size);
  } catch (e) {
    console.error('showing the bigger file failed', e);
    say(sentenceOf(e, 'Could not open the folder.'));
    // the file may be gone: the menu offers "Get in ..." again
    void useFlow.getState().readItems();
  }
}

/**
 * Fetches the item from Google Flow in `size`. While it runs the tile says so. `allowCredits` is the person's yes to
 * the question "This uses N Google credits. Get it?": it is never sent without that.
 */
export async function getBigger(id: number, size: BigSize, allowCredits = false): Promise<void> {
  const label = sizeLabel(size);
  if (useFlow.getState().getting[id]) return say('This item is already being fetched from Google Flow.');
  // no toast at the start: the tile (and the viewer) say "Getting 4K from Google Flow" until it is there
  try {
    const got = await flowBigger(id, size, allowCredits);
    if (got.state === 'done') {
      say(`Saved as ${got.file}`, { label: 'Show in folder', run: () => void showBigger(id, size) });
    } else if (got.state === 'credits') {
      useFlowAsk.setState({ ask: { kind: 'credits', id, size, credits: got.credits } });
    } else {
      useFlowAsk.setState({ ask: { kind: 'limit', size: got.size, text: got.text, says: got.flow_says } });
    }
  } catch (e) {
    console.error('getting the bigger file failed', e);
    say(sentenceOf(e, `Could not get the ${label} file from Google Flow. Try again.`));
  } finally {
    void useFlow.getState().readItems();
  }
}

/**
 * The lines a menu shows for a finished item that was made with Google Flow, on this laptop or on another laptop of
 * the team (the team server passes on Google Flow's own name for it): "Get in 4K" (a picture
 * also "Get in 2K", a video "Get in 1080p"), or "Show the 4K file in folder" for a size that was fetched already.
 * Nothing for every other item. `made` is the item's own size as people read it ("1K", "720p").
 */
/** One line of a menu. */
export interface MenuLine {
  label: string;
  icon: IconType;
  isDisabled?: boolean;
  description?: string;
  onClick(): void;
}

export function biggerMenuItems(id: number, picture: boolean, made: string): MenuLine[] {
  const state = useFlow.getState();
  const have = state.items[id];
  if (have === undefined) return [];
  const busy = state.getting[id];
  return biggerSizes(picture, made).map((size): MenuLine => {
    const label = sizeLabel(size);
    if (have.includes(size)) return { label: `Show the ${label} file in folder`, icon: FolderOpenIcon, onClick: () => void showBigger(id, size) };
    return {
      label: `Get in ${label}`,
      icon: GetBiggerIcon,
      isDisabled: busy !== undefined,
      description: busy !== undefined ? `Getting ${sizeLabel(busy)} from Google Flow` : undefined,
      onClick: () => void getBigger(id, size),
    };
  });
}
