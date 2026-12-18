import { Dialog } from '@base-ui/react/dialog';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { manageInvite, roleName, sentenceOf } from '../lib/manage';
import type { InviteMade } from '../lib/manage';
import { useUi } from '../state/ui';
import { Choice, copyText, Glyph } from './parts';

/**
 * Invite person: the name exactly as it shows in Slack, the email and the role (Admin only for admins). The server's
 * answer is a message for Slack, shown in a box with Copy, and the two links.
 */
export function InviteDialog(props: { open: boolean; admin: boolean; onClose(): void; onInvited(): void }) {
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [role, setRole] = useState('editor');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [made, setMade] = useState<InviteMade | null>(null);
  const [copied, setCopied] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);
  const emailRef = useRef<HTMLInputElement>(null);

  function reset() {
    setName('');
    setEmail('');
    setRole('editor');
    setError(null);
    setBusy(false);
    setMade(null);
    setCopied(false);
  }

  function close() {
    reset();
    props.onClose();
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const missing = name.trim() === '' ? nameRef : email.trim() === '' ? emailRef : null;
    if (missing) {
      missing.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const answer = await manageInvite(name.trim(), email.trim(), role);
      setMade(answer);
      props.onInvited();
    } catch (err) {
      setError(sentenceOf(err, 'Could not make the invite. Try again.'));
    } finally {
      setBusy(false);
    }
  }

  async function copy() {
    if (!made) return;
    if (await copyText(made.message)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } else {
      useUi.getState().say('Could not copy. Select the message and copy it.');
    }
  }

  const roles = [
    { value: 'editor', label: roleName('editor') },
    { value: 'manager', label: roleName('manager') },
    ...(props.admin ? [{ value: 'admin', label: roleName('admin') }] : []),
  ];

  return (
    <Dialog.Root open={props.open} onOpenChange={(o) => { if (!o) close(); }}>
      <Dialog.Portal>
        <Dialog.Backdrop className="dlg-back" />
        <Dialog.Popup className="dlg mg-dlg">
          <Dialog.Title className="dlg-title">Invite person</Dialog.Title>
          {made ? (
            <>
              <p className="dlg-body">Paste this into Slack for them:</p>
              <div className="mg-msg" aria-label="Message for Slack">{made.message}</div>
              <dl className="mg-links">
                <dt>Invite link</dt>
                <dd>{made.invite_url}</dd>
                <dt>Download link</dt>
                <dd>{made.download_url}</dd>
              </dl>
              <div className="dlg-foot">
                <button type="button" className="btn ghost" onClick={() => void copy()}>
                  <Glyph name="copy" />
                  {copied ? 'Copied' : 'Copy'}
                </button>
                <button type="button" className="btn accent" onClick={close}>Done</button>
              </div>
            </>
          ) : (
            <form className="mg-form" onSubmit={(e) => void submit(e)} noValidate>
              <div className="auth-field">
                <label htmlFor="mgInviteName">Name</label>
                <input ref={nameRef} id="mgInviteName" type="text" maxLength={80} value={name} autoComplete="off" spellCheck={false} onChange={(e) => setName(e.target.value)} />
                <small className="mg-hint">Exactly as it shows in Slack.</small>
              </div>
              <div className="auth-field">
                <label htmlFor="mgInviteEmail">Email</label>
                <input ref={emailRef} id="mgInviteEmail" type="email" value={email} autoComplete="off" spellCheck={false} onChange={(e) => setEmail(e.target.value)} />
              </div>
              <div className="auth-field">
                <span className="mg-label">Role</span>
                <Choice label="Role" options={roles} value={role} onChange={setRole} />
              </div>
              {error ? <p className="np-err" role="alert">{error}</p> : null}
              <div className="dlg-foot">
                <button type="button" className="btn ghost" onClick={close}>Cancel</button>
                <button type="submit" className="btn accent" disabled={busy}>Create invite</button>
              </div>
            </form>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
