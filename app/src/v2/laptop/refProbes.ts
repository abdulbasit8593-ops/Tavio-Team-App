// A reference file the person's agent put into the app (docs/v2/MCP.md, "How the making tools reach the app").
// The app core copies the file into its own store, but it cannot read a video's or a sound file's length; the web
// view can. So for such a file the app core asks (`ref-probe-wanted`, with the file as the Make form knows it), and
// this module reads the length (and one frame of a video) exactly as the Make form does for a dropped file, and
// stores it with the file (`ref_set_probe`). The app core waits a few seconds for it before it tells the team server
// the file's facts; a file nobody can read counts as length 0, as it does in the Make form.
//
// It runs by itself: importing the file starts it (one line in AppRoot.tsx). It shows nothing and opens nothing.
import { probeMedia } from '../../composer/probe';
import { inTauri, listen } from '../../lib/invoke';
import { appInfo, refSetProbe } from '../../lib/ipc';
import type { RefFile } from '../../lib/ipc';
import { refUrl } from '../../lib/mediaUrl';

async function probe(file: RefFile): Promise<void> {
  try {
    const answer = await probeMedia(refUrl(await appInfo(), file), file.kind === 'audio' ? 'audio' : 'video');
    if (answer.width === 0 && answer.height === 0 && answer.duration_ms === 0) return; // unreadable: counts as 0
    await refSetProbe(file.id, answer.width, answer.height, answer.duration_ms, answer.thumb ? Array.from(answer.thumb) : null);
  } catch (e) {
    console.error('the length of a reference file could not be read', e);
  }
}

/** Starts the module once. Only inside the desktop app. */
let started = false;
export function startRefProbes(): void {
  if (started || !inTauri) return;
  started = true;
  void listen<RefFile>('ref-probe-wanted', (e) => void probe(e.payload));
}

startRefProbes();
