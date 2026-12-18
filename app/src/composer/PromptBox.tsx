import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ChangeEvent, KeyboardEvent } from 'react';
import type { AppInfo } from '../lib/ipc';
import { atTrigger, highlight, insertMention } from '../lib/mentions';
import { tagged } from '../lib/manifest';
import type { CellView } from '../lib/manifest';
import { refStill } from '../lib/mediaUrl';
import { useComposer } from '../state/composer';
import { Icon } from './Icon';
import { Pop } from '../ui/Pop';

const MODIFIERS = ['Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'AltGraph'];

/**
 * The prompt card: the textarea over a mirror that paints the mentions, the foot row and the mention popup.
 * The popup opens from the Reference chip, or by itself when an `@` is typed (then the editor keeps typing in the textarea).
 */
export function PromptBox({ info, toggles }: { info: AppInfo; toggles: CellView[] }) {
  const model = useComposer((s) => s.model);
  const draft = useComposer((s) => s.draft);
  const setPrompt = useComposer((s) => s.setPrompt);
  const setParam = useComposer((s) => s.setParam);
  const mirror = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const caret = useRef<number | null>(null);
  const [openAs, setOpenAs] = useState<'typed' | 'chip' | null>(null);
  const [hi, setHi] = useState(0);

  // Frames use only the start and end frame: nothing can be mentioned there.
  const frames = draft.tab === 'create' && draft.mode === 'frames';
  const items = frames ? [] : tagged(draft);

  // After a mention went in, the caret goes behind it.
  useLayoutEffect(() => {
    if (caret.current === null || !area.current) return;
    area.current.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [draft.prompt]);

  const insert = (tag: string) => {
    const ta = area.current;
    if (!ta) return;
    const text = useComposer.getState().draft.prompt;
    const done = insertMention(text, ta.selectionStart ?? text.length, tag, openAs === 'typed');
    caret.current = done.caret;
    setPrompt(done.text);
    setOpenAs(null);
    ta.focus();
  };

  const onChange = (e: ChangeEvent<HTMLTextAreaElement>) => {
    setPrompt(e.target.value);
    if (atTrigger(e.target.value, e.target.selectionStart)) {
      setHi(0);
      setOpenAs('typed');
    } else if (openAs === 'typed') setOpenAs(null);
  };

  // While the list is open from typing: Up and Down move, Enter or Tab inserts, Escape or any other key closes.
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (openAs !== 'typed' || e.nativeEvent.isComposing || MODIFIERS.includes(e.key)) return;
    const plain = !(e.ctrlKey || e.metaKey || e.altKey);
    if (plain && items.length > 0 && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      setHi((h) => (h + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length);
    } else if (plain && items.length > 0 && (e.key === 'Enter' || e.key === 'Tab')) {
      e.preventDefault();
      insert(items[Math.min(hi, items.length - 1)].tag);
    } else {
      if (e.key === 'Escape') e.preventDefault();
      setOpenAs(null);
    }
  };

  const parts = useMemo(() => {
    const words = (model?.manifest.inputs ?? []).flatMap((i) => (i.mention ? [i.mention] : []));
    return highlight(draft.prompt, tagged(draft).map((t) => t.tag), words);
  }, [model, draft]);

  return (
    <div className="card prompt">
      <label htmlFor="prompt">Prompt</label>
      <div className="pwrap">
        <div className="mirror" id="mirror" ref={mirror} aria-hidden="true">
          {parts.map((p, i) =>
            p.kind === 'plain' ? (
              <span key={i}>{p.text}</span>
            ) : (
              <mark key={i} className={p.kind === 'bad' ? 'bad' : undefined}>{p.text}</mark>
            ),
          )}
          {'\n'}
        </div>
        <textarea
          id="prompt"
          ref={area}
          spellCheck={false}
          placeholder="Describe the shot. Type @ to use a reference."
          value={draft.prompt}
          onChange={onChange}
          onKeyDown={onKeyDown}
          onScroll={(e) => {
            if (mirror.current) mirror.current.scrollTop = e.currentTarget.scrollTop;
          }}
        />
      </div>
      <div className="pfoot">
        <Pop
          label="Use a reference"
          side="beside-composer"
          keepFocus={openAs === 'typed'}
          open={openAs !== null}
          onOpenChange={(o) => {
            setHi(0);
            setOpenAs(o ? 'chip' : null);
          }}
          trigger={
            <button type="button" className="chip" id="mentionBtn">
              <Icon name="at" />
              Reference
            </button>
          }
        >
          {frames ? (
            <p className="hint">Frames use only the start and end frame. Switch to References to mention files in the prompt.</p>
          ) : items.length === 0 ? (
            <p className="hint">Add a reference first, then mention it in the prompt.</p>
          ) : (
            <>
              <h5>Use a reference</h5>
              {items.map((t, i) => {
                const still = refStill(info, t.file);
                return (
                  <button
                    key={t.tag}
                    type="button"
                    className={openAs === 'typed' && i === hi ? 'opt on' : 'opt'}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => insert(t.tag)}
                  >
                    {still !== null ? (
                      <img className="mini" src={still} alt="" />
                    ) : (
                      <span className="mini aud">
                        <Icon name={t.role === 'audio' ? 'music' : 'film'} />
                      </span>
                    )}
                    {`@${t.tag}`}
                  </button>
                );
              })}
            </>
          )}
        </Pop>
        {toggles.map((c) => {
          const on = c.value === true;
          return (
            <button
              key={c.param.id}
              type="button"
              className={on ? 'chip' : 'chip off'}
              aria-pressed={on}
              onClick={() => setParam(c.param.id, !on)}
            >
              <Icon name={c.param.id === 'sound' ? (on ? 'sound' : 'mute') : on ? 'check' : 'x'} />
              {`${c.param.label} ${on ? 'on' : 'off'}`}
            </button>
          );
        })}
      </div>
    </div>
  );
}
