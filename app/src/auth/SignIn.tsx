import { useEffect, useRef, useState } from 'react';
import type { FormEvent, Ref } from 'react';
import { inviteInfo } from '../lib/manage';
import type { InviteLookup } from '../lib/manage';
import { useSession } from '../state/session';

type Form = 'signin' | 'join';

/** A whole invite link (`<server>/invite/<token>`): only such a link is looked up. */
const INVITE_LINK = /^https?:\/\/[^\s/?#]+\/invite\/[A-Za-z0-9_-]+$/;
/** The pause after the last change of the link before it is looked up. */
const LOOKUP_DELAY_MS = 300;
const NOT_THE_SAME = 'The two passwords are not the same.';

/** One labelled field of the panel. */
function Field(props: {
  id: string;
  label: string;
  type: 'text' | 'email' | 'password' | 'url';
  value: string;
  onChange(value: string): void;
  inputRef?: Ref<HTMLInputElement>;
  autoComplete: string;
}) {
  return (
    <div className="auth-field">
      <label htmlFor={props.id}>{props.label}</label>
      <input
        ref={props.inputRef}
        id={props.id}
        type={props.type}
        value={props.value}
        autoComplete={props.autoComplete}
        spellCheck={false}
        onChange={(e) => props.onChange(e.target.value)}
      />
    </div>
  );
}

/**
 * Who a pasted invite link is for, asked of its server (no sign-in) a moment after the link stops changing. The answer
 * belongs to the link it was asked for, so a newer link never shows an older answer.
 */
function useInvite(link: string, active: boolean): InviteLookup | null {
  const [answer, setAnswer] = useState<{ link: string; lookup: InviteLookup } | null>(null);
  const wanted = link.trim();
  const whole = active && INVITE_LINK.test(wanted);
  useEffect(() => {
    if (!whole) return;
    let live = true;
    const timer = setTimeout(() => {
      inviteInfo(wanted).then(
        (lookup) => { if (live) setAnswer({ link: wanted, lookup }); },
        // the app core could not be asked: nothing is said, the form asks for the name
        () => { if (live) setAnswer({ link: wanted, lookup: { kind: 'unknown' } }); },
      );
    }, LOOKUP_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [wanted, whole]);
  return whole && answer?.link === wanted ? answer.lookup : null;
}

/**
 * The sign-in screen, and the join screen behind its link. The server's sentence is shown under the form; the
 * password is cleared after every attempt. A pasted invite link is looked up: an invite with a name greets the person
 * and asks only for a password (twice); without a name the form asks for it; a link that does not work says so.
 */
export function SignIn() {
  const [form, setForm] = useState<Form>('signin');
  const [server, setServer] = useState(() => useSession.getState().auth?.server ?? '');
  const [email, setEmail] = useState('');
  const [link, setLink] = useState('');
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const refs = {
    server: useRef<HTMLInputElement>(null),
    email: useRef<HTMLInputElement>(null),
    link: useRef<HTMLInputElement>(null),
    name: useRef<HTMLInputElement>(null),
    password: useRef<HTMLInputElement>(null),
    confirm: useRef<HTMLInputElement>(null),
  };
  const invite = useInvite(link, form === 'join');
  const named = invite?.kind === 'found' && invite.invite.name ? invite.invite : null;

  function switchTo(next: Form) {
    setForm(next);
    setError(null);
    setPassword('');
    setConfirm('');
  }

  function changeLink(value: string) {
    setLink(value);
    setError(null);
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const fields =
      form === 'signin'
        ? ([[server, refs.server], [email, refs.email], [password, refs.password]] as const)
        : named
          ? ([[link, refs.link], [password, refs.password], [confirm, refs.confirm]] as const)
          : ([[link, refs.link], [name, refs.name], [password, refs.password]] as const);
    const empty = fields.find(([v]) => v.trim() === '');
    if (empty) {
      empty[1].current?.focus();
      return;
    }
    if (form === 'join' && named && password !== confirm) {
      setError(NOT_THE_SAME);
      setConfirm('');
      refs.confirm.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    const pw = password;
    setPassword('');
    setConfirm('');
    const session = useSession.getState();
    // an invite with a name gives the account that name (the server keeps it); it is sent for older servers too
    const joinName = named ? named.name ?? '' : name.trim();
    const said =
      form === 'signin' ? await session.signIn(server.trim(), email.trim(), pw) : await session.join(link.trim(), joinName, pw);
    setBusy(false);
    if (said !== null) {
      setError(said);
      refs.password.current?.focus();
    }
  }

  const joining = form === 'join';
  // the server's sentence about the link, until the link changes or the form is sent
  const shown = error ?? (joining && invite?.kind === 'refused' ? invite.message : null);
  return (
    <main className="auth">
      <form className="auth-panel panel" onSubmit={(e) => void submit(e)} noValidate>
        <h1>{joining ? 'Join your team' : 'Sign in'}</h1>
        {joining ? (
          <>
            <Field id="authLink" label="Invite link" type="url" value={link} onChange={changeLink} inputRef={refs.link} autoComplete="off" />
            {named ? (
              <div className="auth-welcome">
                <b>{`Welcome, ${named.name}`}</b>
                <span>{named.server_name ? `You join ${named.server_name} as ${named.email}.` : `You join as ${named.email}.`}</span>
              </div>
            ) : (
              <Field id="authName" label="Your name" type="text" value={name} onChange={setName} inputRef={refs.name} autoComplete="name" />
            )}
            <Field
              id="authNewPassword"
              label="Choose a password"
              type="password"
              value={password}
              onChange={setPassword}
              inputRef={refs.password}
              autoComplete="new-password"
            />
            {named ? (
              <Field
                id="authConfirmPassword"
                label="Type it again"
                type="password"
                value={confirm}
                onChange={setConfirm}
                inputRef={refs.confirm}
                autoComplete="new-password"
              />
            ) : null}
          </>
        ) : (
          <>
            <Field id="authServer" label="Server address" type="url" value={server} onChange={setServer} inputRef={refs.server} autoComplete="url" />
            <Field id="authEmail" label="Email" type="email" value={email} onChange={setEmail} inputRef={refs.email} autoComplete="username" />
            <Field
              id="authPassword"
              label="Password"
              type="password"
              value={password}
              onChange={setPassword}
              inputRef={refs.password}
              autoComplete="current-password"
            />
          </>
        )}
        <button type="submit" className="generate" disabled={busy}>{joining ? 'Join' : 'Sign in'}</button>
        {shown ? <p className="np-err" role="alert">{shown}</p> : null}
        <button type="button" className="link auth-switch" onClick={() => switchTo(joining ? 'signin' : 'join')}>
          {joining ? 'I already have an account' : 'Join with an invite link'}
        </button>
      </form>
    </main>
  );
}
