// How files reach the Make form besides the Add buttons: dropped from Explorer onto the form, or pasted anywhere on
// the page. The rules and the sentences are the first composer's (composer/intake.ts).
import { useEffect, useRef, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { EXTENSIONS, pickAndTake, takePasted, takePaths, targetAt } from '../../composer/intake';
import type { Target } from '../../composer/intake';
import { inTauri } from '../../lib/invoke';
import type { AppInfo } from '../../lib/ipc';
import { useUi } from '../../state/ui';

/** The element under a point the web view reports in physical pixels. */
function elementAt(x: number, y: number): Element | null {
  const ratio = window.devicePixelRatio || 1;
  return document.elementFromPoint(x / ratio, y / ratio);
}

/**
 * Files dropped from Explorer onto the Make form (the element marked `data-make`) go to the slot under the pointer;
 * anywhere else on the form: where they fit. A drop elsewhere on the page is ignored. Files pasted anywhere on the
 * page are taken in; pasted text is left alone. Returns whether files are hovering over the form.
 */
export function useFileIntake(info: AppInfo): boolean {
  const [dropping, setDropping] = useState(false);
  const infoRef = useRef(info);
  infoRef.current = info;

  useEffect(() => {
    let dead = false;
    let stop: (() => void) | undefined;
    const over = (x: number, y: number) => elementAt(x, y)?.closest('[data-make]') != null;
    // A plain browser has no web view to ask: there only pasting works.
    if (inTauri) {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === 'leave') setDropping(false);
          else if (p.type === 'drop') {
            setDropping(false);
            const el = elementAt(p.position.x, p.position.y);
            if (el?.closest('[data-make]')) void takePaths(infoRef.current, p.paths, targetAt(el));
          } else setDropping(over(p.position.x, p.position.y));
        })
        .then(
          (un) => {
            if (dead) un();
            else stop = un;
          },
          (e) => {
            console.error('listening for dropped files failed', e);
            useUi.getState().say('Dropping files is not available.');
          },
        );
    }

    const onPaste = (e: ClipboardEvent) => {
      const files = Array.from(e.clipboardData?.files ?? []);
      if (files.length === 0) return;
      e.preventDefault();
      void takePasted(infoRef.current, files, 'auto');
    };
    document.addEventListener('paste', onPaste);
    return () => {
      dead = true;
      stop?.();
      document.removeEventListener('paste', onPaste);
    };
  }, []);

  return dropping;
}

/**
 * What a click on an Add button does: the file dialog, then the chosen files go in. A plain browser has no dialog, so
 * there the sample data answers with a sample file of that kind.
 */
export function addFromDisk(info: AppInfo, kind: 'image' | 'video' | 'audio', multiple: boolean, target: Target): Promise<void> {
  return inTauri ? pickAndTake(info, kind, multiple, target) : takePaths(info, [`sample-${kind}.${EXTENSIONS[kind][0]}`], target);
}
