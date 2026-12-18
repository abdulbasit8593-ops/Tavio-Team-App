import { useEffect, useRef, useState } from 'react';
import type { Spend } from '../lib/manage';
import { SPEND_COLUMNS, usd } from '../lib/manage';

/** The few icons only the manager's screens use, drawn like `ui/Icon` (24 x 24, stroked). */
const GLYPHS = {
  team: '<circle cx="9" cy="8" r="3.2"/><path d="M3 19c.6-3.2 3-5 6-5s5.4 1.8 6 5"/><path d="M16 5.2a3 3 0 0 1 0 5.6M18 14.4c1.6.7 2.6 2.3 3 4.6"/>',
  refresh: '<path d="M20 11a8 8 0 0 0-14.3-4.9L4 8"/><path d="M4 3v5h5"/><path d="M4 13a8 8 0 0 0 14.3 4.9L20 16"/><path d="M20 21v-5h-5"/>',
  copy: '<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3"/>',
} as const;

export function Glyph({ name }: { name: keyof typeof GLYPHS }) {
  return <svg className="i" viewBox="0 0 24 24" aria-hidden="true" dangerouslySetInnerHTML={{ __html: GLYPHS[name] }} />;
}

/** The four spend figures in a row of small cards. */
export function SpendStrip({ spend, label }: { spend: Spend; label: string }) {
  return (
    <section className="mg-strip" aria-label={label}>
      {SPEND_COLUMNS.map((c) => (
        <div key={c.field} className="mg-stat">
          <small>{c.label}</small>
          <b>{usd(spend[c.field])}</b>
        </div>
      ))}
    </section>
  );
}

/** A row of choices that reads as one radio group (the `.seg` look). */
export function Choice(props: { label: string; options: ReadonlyArray<{ value: string; label: string }>; value: string; onChange(v: string): void }) {
  return (
    <div className="seg mg-choice" role="radiogroup" aria-label={props.label}>
      {props.options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={props.value === o.value}
          className={props.value === o.value ? 'on' : ''}
          onClick={() => props.onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** A one-line question inside a popover, with Cancel and the action. */
export function Confirm(props: { text: string; action: string; onConfirm(): void; onCancel(): void }) {
  const go = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    go.current?.focus();
  }, []);
  return (
    <div className="np mg-confirm">
      <p>{props.text}</p>
      <div className="np-foot">
        <button type="button" className="btn ghost" onClick={props.onCancel}>Cancel</button>
        <button type="button" className="btn accent" ref={go} onClick={props.onConfirm}>{props.action}</button>
      </div>
    </div>
  );
}

/** A person's name as it shows in Slack, inside a popover. A refusal is shown under the input. */
export function NameForm(props: { initial: string; onSubmit(name: string): Promise<void>; onCancel(): void }) {
  const [name, setName] = useState(props.initial);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  async function submit() {
    const trimmed = name.trim();
    if (trimmed === '') {
      input.current?.focus();
      return;
    }
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await props.onSubmit(trimmed);
    } catch (e) {
      setError(typeof e === 'string' ? e : 'Could not rename. Try again.');
      setBusy(false);
    }
  }

  return (
    <>
      <h5>Rename</h5>
      <div className="np mg-rename">
        <input
          ref={input}
          type="text"
          maxLength={80}
          aria-label="Name as it shows in Slack"
          placeholder="Name as it shows in Slack"
          value={name}
          spellCheck={false}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              void submit();
            }
          }}
        />
        {error ? <p className="np-err" role="alert">{error}</p> : null}
        <div className="np-foot">
          <button type="button" className="btn ghost" onClick={props.onCancel}>Cancel</button>
          <button type="button" className="btn accent" disabled={busy} onClick={() => void submit()}>Save</button>
        </div>
      </div>
    </>
  );
}

/** Puts `text` on the clipboard; false when neither the clipboard nor the copy command took it. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // an older web view or no clipboard permission: the copy command on a hidden text box
  }
  const box = document.createElement('textarea');
  box.value = text;
  box.setAttribute('readonly', '');
  box.style.position = 'fixed';
  box.style.opacity = '0';
  document.body.appendChild(box);
  box.select();
  let copied = false;
  try {
    copied = document.execCommand('copy');
  } catch {
    copied = false;
  }
  box.remove();
  return copied;
}
