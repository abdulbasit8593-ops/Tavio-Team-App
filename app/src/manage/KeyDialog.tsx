import { Dialog } from '@base-ui/react/dialog';
import { useRef, useState } from 'react';
import type { FormEvent, ReactNode, Ref } from 'react';
import { manageAddKey, manageReplaceKey, providerName, sentenceOf } from '../lib/manage';
import type { Key } from '../lib/manage';
import { useUi } from '../state/ui';
import { Choice } from './parts';

const NO_RATE = 'Enter the dollars per credit, for example 0.005.';

/**
 * The key field. The key is held only while the dialog is open: it is cleared the moment it is sent (whatever the
 * answer) and whenever the dialog closes, and it is never shown back (a password field, no autofill).
 */
function KeyField(props: { value: string; onChange(v: string): void; inputRef: Ref<HTMLInputElement> }) {
  return (
    <div className="auth-field">
      <label htmlFor="mgKeyText">Key</label>
      <input
        ref={props.inputRef}
        id="mgKeyText"
        type="password"
        value={props.value}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => props.onChange(e.target.value)}
      />
    </div>
  );
}

function KeyDialogFrame(props: { open: boolean; title: string; onClose(): void; children: ReactNode }) {
  return (
    <Dialog.Root open={props.open} onOpenChange={(o) => { if (!o) props.onClose(); }}>
      <Dialog.Portal>
        <Dialog.Backdrop className="dlg-back" />
        <Dialog.Popup className="dlg mg-dlg">
          <Dialog.Title className="dlg-title">{props.title}</Dialog.Title>
          {props.children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** The added key's result in one sentence for the toast: a key the provider refused is saved with its fault. */
function addedSentence(k: Key): string {
  return k.last_fault ? `The key was added, but it does not work: ${k.last_fault}.` : 'Key added.';
}

/**
 * Add key: provider (Revana or Kie), label, the key and, for Kie, the dollars per credit. The key goes to the app core
 * once and is not kept here; a refusal shows the server's sentence.
 */
export function AddKeyDialog(props: { open: boolean; providers: string[]; onClose(): void; onAdded(): void }) {
  const [provider, setProvider] = useState('revana');
  const [label, setLabel] = useState('');
  const [key, setKey] = useState('');
  const [rate, setRate] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const labelRef = useRef<HTMLInputElement>(null);
  const keyRef = useRef<HTMLInputElement>(null);
  const rateRef = useRef<HTMLInputElement>(null);
  const kie = provider === 'kie';

  function close() {
    setProvider('revana');
    setLabel('');
    setKey('');
    setRate('');
    setError(null);
    setBusy(false);
    props.onClose();
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const missing = label.trim() === '' ? labelRef : key.trim() === '' ? keyRef : kie && rate.trim() === '' ? rateRef : null;
    if (missing) {
      missing.current?.focus();
      return;
    }
    const perCredit = kie ? Number(rate.trim()) : null;
    if (perCredit !== null && !(Number.isFinite(perCredit) && perCredit > 0)) {
      setError(NO_RATE);
      rateRef.current?.focus();
      return;
    }
    // the key leaves this dialog here, once; the field is empty from now on, whatever the answer
    const text = key;
    setKey('');
    setBusy(true);
    setError(null);
    try {
      const added = await manageAddKey(provider, label.trim(), text, perCredit);
      useUi.getState().say(addedSentence(added));
      props.onAdded();
      close();
    } catch (err) {
      setError(sentenceOf(err, 'Could not add the key. Try again.'));
      setBusy(false);
      keyRef.current?.focus();
    }
  }

  const options = (props.providers.length > 0 ? props.providers : ['revana', 'kie']).map((p) => ({ value: p, label: providerName(p) }));
  return (
    <KeyDialogFrame open={props.open} title="Add key" onClose={close}>
      <form className="mg-form" onSubmit={(e) => void submit(e)} noValidate>
        <div className="auth-field">
          <span className="mg-label">Provider</span>
          <Choice label="Provider" options={options} value={provider} onChange={(p) => { setProvider(p); setError(null); }} />
        </div>
        <div className="auth-field">
          <label htmlFor="mgKeyLabel">Label</label>
          <input ref={labelRef} id="mgKeyLabel" type="text" maxLength={80} placeholder={`${providerName(provider)} main`} value={label} autoComplete="off" spellCheck={false} onChange={(e) => setLabel(e.target.value)} />
        </div>
        <KeyField value={key} onChange={setKey} inputRef={keyRef} />
        {kie ? (
          <div className="auth-field">
            <label htmlFor="mgKeyRate">Dollars per credit</label>
            <input ref={rateRef} id="mgKeyRate" type="text" inputMode="decimal" placeholder="0.005" value={rate} autoComplete="off" spellCheck={false} onChange={(e) => setRate(e.target.value)} />
            <small className="mg-hint">Dollars paid divided by credits received, for example $50 for 10,000 credits is 0.005.</small>
          </div>
        ) : null}
        {error ? <p className="np-err" role="alert">{error}</p> : null}
        <div className="dlg-foot">
          <button type="button" className="btn ghost" onClick={close}>Cancel</button>
          <button type="submit" className="btn accent" disabled={busy}>Add key</button>
        </div>
      </form>
    </KeyDialogFrame>
  );
}

/** Replace key: the key's new text, used by the server at once. Cleared the moment it is sent. */
export function ReplaceKeyDialog(props: { target: Key | null; onClose(): void; onReplaced(): void }) {
  const [key, setKey] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const keyRef = useRef<HTMLInputElement>(null);

  function close() {
    setKey('');
    setError(null);
    setBusy(false);
    props.onClose();
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    const target = props.target;
    if (busy || !target) return;
    if (key.trim() === '') {
      keyRef.current?.focus();
      return;
    }
    const text = key;
    setKey('');
    setBusy(true);
    setError(null);
    try {
      await manageReplaceKey(target.id, text);
      useUi.getState().say('Key replaced.');
      props.onReplaced();
      close();
    } catch (err) {
      setError(sentenceOf(err, 'Could not replace the key. Try again.'));
      setBusy(false);
      keyRef.current?.focus();
    }
  }

  return (
    <KeyDialogFrame open={props.target !== null} title={`Replace key for ${props.target?.label ?? ''}`} onClose={close}>
      <form className="mg-form" onSubmit={(e) => void submit(e)} noValidate>
        <p className="dlg-body">The new key is used at once.</p>
        <KeyField value={key} onChange={setKey} inputRef={keyRef} />
        {error ? <p className="np-err" role="alert">{error}</p> : null}
        <div className="dlg-foot">
          <button type="button" className="btn ghost" onClick={close}>Cancel</button>
          <button type="submit" className="btn accent" disabled={busy}>Replace key</button>
        </div>
      </form>
    </KeyDialogFrame>
  );
}
