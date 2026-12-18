import { useEffect, useRef, useState } from 'react';
import type { Ref } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import type { AppInfo } from '../lib/ipc';
import { cellViews } from '../lib/manifest';
import { useComposer } from '../state/composer';
import { useUi } from '../state/ui';
import { Icon } from './Icon';
import { takePaths, takePasted, targetAt } from './intake';
import { ParamCells } from './ParamCells';
import { PromptBox } from './PromptBox';
import { RefsCard } from './RefsCard';
import { FramesCard, SourceCard } from './Slots';
import { useGenerate } from './useGenerate';

/** How long the composer glows after Reuse filled it (ms). */
const FLASH_MS = 200;

/**
 * Ctrl+Enter is ours anywhere on the project page except in another text field (the prompt is ours), inside an open
 * popover or dialog; the caller also skips it while text is being composed.
 */
function mayGenerate(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : null;
  if (!el) return true;
  if (el.closest('.pop, [role="dialog"]')) return false;
  if (el.id === 'prompt') return true;
  return !(el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
}

/** The element under a point the web view reports in physical pixels. */
function elementAt(x: number, y: number): Element | null {
  const ratio = window.devicePixelRatio || 1;
  return document.elementFromPoint(x / ratio, y / ratio);
}

/**
 * Files dropped from Explorer onto the composer go to the slot under the pointer (anywhere else on it: where they fit);
 * a drop elsewhere on the page is ignored. Files pasted anywhere on the page are taken in; pasted text is left alone.
 * Returns whether files are hovering over the composer.
 */
function useFileIntake(info: AppInfo): boolean {
  const [dropping, setDropping] = useState(false);
  const infoRef = useRef(info);
  infoRef.current = info;

  useEffect(() => {
    let dead = false;
    let stop: (() => void) | undefined;
    const over = (x: number, y: number) => elementAt(x, y)?.closest('#composer') != null;
    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === 'leave') setDropping(false);
          else if (p.type === 'drop') {
            setDropping(false);
            const el = elementAt(p.position.x, p.position.y);
            if (el?.closest('#composer')) void takePaths(infoRef.current, p.paths, targetAt(el));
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
    } catch (e) {
      // outside the app window (a plain browser, a test) there is no web view to ask
      console.error('listening for dropped files failed', e);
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

/** The composer: tabs, model card, switch, the reference cards, the prompt, the cells and Generate. */
export function Composer({ info, projectId, asideRef }: { info: AppInfo; projectId: number; asideRef?: Ref<HTMLElement> }) {
  const model = useComposer((s) => s.model);
  const draft = useComposer((s) => s.draft);
  const flash = useComposer((s) => s.flash);
  const loadError = useComposer((s) => s.loadError);
  const setTab = useComposer((s) => s.setTab);
  const setMode = useComposer((s) => s.setMode);
  const generate = useGenerate(projectId);
  const dropping = useFileIntake(info);

  // Ctrl+Enter (Cmd+Enter) generates wherever the focus is on the page, other than in another field or a menu.
  const run = useRef(generate);
  run.current = generate;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' || !(e.ctrlKey || e.metaKey) || e.repeat || e.isComposing) return;
      if (!mayGenerate(e.target)) return;
      e.preventDefault();
      void run.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const [flashing, setFlashing] = useState(false);
  const seen = useRef(flash);
  useEffect(() => {
    if (seen.current === flash) return;
    seen.current = flash;
    setFlashing(true);
    const t = setTimeout(() => setFlashing(false), FLASH_MS);
    return () => clearTimeout(t);
  }, [flash]);

  const edit = draft.tab === 'edit';
  const views = model ? cellViews(model, draft) : null;

  return (
    <aside
      ref={asideRef}
      id="composer"
      className={['composer panel', flashing ? 'flash' : '', dropping ? 'dropping' : ''].filter(Boolean).join(' ')}
      aria-label="Create a video"
    >
      {model && views ? (
        <>
          <div className="c-tabs">
            <button type="button" className={edit ? undefined : 'on'} onClick={() => setTab('create')}>Create video</button>
            <button type="button" className={edit ? 'on' : undefined} onClick={() => setTab('edit')}>Edit video</button>
          </div>
          <div className="c-body scroll">
            <div className="model">
              <div>
                <small>Model</small>
                <strong>{model.manifest.name}</strong>
              </div>
            </div>
            {!edit && (
              <div className="seg" id="modeSeg">
                <button type="button" className={draft.mode === 'refs' ? 'on' : undefined} onClick={() => setMode('refs')}>
                  <Icon name="refs" />
                  References
                </button>
                <button type="button" className={draft.mode === 'frames' ? 'on' : undefined} onClick={() => setMode('frames')}>
                  <Icon name="frames" />
                  Frames
                </button>
              </div>
            )}
            {edit && <SourceCard info={info} />}
            {(edit || draft.mode === 'refs') && <RefsCard info={info} />}
            {!edit && draft.mode === 'frames' && <FramesCard info={info} />}
            <PromptBox info={info} toggles={views.prompt} />
            <ParamCells cells={views.cells} more={views.more} moreText={views.moreText} />
          </div>
          <div className="c-foot">
            <button type="button" className="generate" id="genBtn" title="Ctrl + Enter" onClick={() => void generate()}>
              Generate
            </button>
          </div>
        </>
      ) : loadError ? (
        <div className="c-body">
          <p>The model could not be loaded.</p>
          <button type="button" className="btn" onClick={() => void useComposer.getState().init()}>Try again</button>
        </div>
      ) : null}
    </aside>
  );
}
