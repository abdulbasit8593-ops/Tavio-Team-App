// The sign-in screen, the join screen behind its link, and the reset screen for a forgotten password. The server's own
// sentence is shown under the form, and the password is cleared after every attempt. A pasted invite link is looked
// up: an invite with a name greets the person and asks only for a password (twice); without a name the form asks for
// it; a link that does not work says so. A pasted reset link is looked up the same way: the screen says whose
// password it sets, the person types a new one twice and is signed in.
//
// When the server offers it (asked of the server whose address or invite link is in the form), the sign-in and the
// join screen also have a Google button: the sign-in happens in the person's own browser, this screen waits and goes
// on by itself. A server without Google sign-in shows no Google button and everything is as before.
import { useEffect, useRef, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Divider } from '@astryxdesign/core/Divider';
import { Heading } from '@astryxdesign/core/Heading';
import { Spinner } from '@astryxdesign/core/Spinner';
import { VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
// the app's own icon, the one the program and the taskbar show (src-tauri/icons)
import appIcon from '../../src-tauri/icons/128x128.png';
import { APP_NAME } from '../lib/appName';
import { appInfo, googleCancel, signInWays } from '../lib/ipc';
import { inviteInfo } from '../lib/manage';
import type { InviteLookup } from '../lib/manage';
import { MIN_PASSWORD_CHARS, resetInfo } from '../lib/password';
import type { ResetLookup } from '../lib/password';
import { useSession } from '../state/session';

type Form = 'signin' | 'join' | 'reset';

/** A whole invite link (`<server>/invite/<token>`): only such a link is looked up. */
const INVITE_LINK = /^https?:\/\/[^\s/?#]+\/invite\/[A-Za-z0-9_-]+$/;
/** A whole reset link (`<server>/reset/<token>`): only such a link is looked up. */
const RESET_LINK = /^https?:\/\/[^\s/?#]+\/reset\/[A-Za-z0-9_-]+$/;
/** A whole server address (`https://team.example`): only such an address is asked which sign-in ways it offers. */
const SERVER_ADDRESS = /^https?:\/\/[^\s/?#]+\/?$/;
/** The pause after the last change of the link before it is looked up. */
const LOOKUP_DELAY_MS = 300;

/**
 * A link field that started with the team server's address (a build made for one server): a whole link pasted behind
 * that start is taken alone, so the field never holds two addresses.
 */
function oneLink(value: string): string {
  const last = Math.max(value.lastIndexOf('https://'), value.lastIndexOf('http://'));
  return last > 0 ? value.slice(last) : value;
}

// what a link says when the app core could not be asked: nothing, the form goes on without it
const NO_INVITE_ANSWER: InviteLookup = { kind: 'unknown' };
const NO_RESET_ANSWER: ResetLookup = { kind: 'unknown' };

/**
 * What a pasted link says about itself (who an invite is for, whose password a reset link sets), asked of its server
 * (no sign-in) a moment after the link stops changing. The answer belongs to the link it was asked for, so a newer
 * link never shows an older answer. `whole` is false while the link is not a whole link of that kind: nothing is asked.
 */
function useLookup<T>(link: string, whole: boolean, ask: (link: string) => Promise<T>, noAnswer: T): T | null {
  const [answer, setAnswer] = useState<{ link: string; lookup: T } | null>(null);
  const wanted = link.trim();
  useEffect(() => {
    if (!whole) return;
    let live = true;
    const timer = setTimeout(() => {
      ask(wanted).then(
        (lookup) => {
          if (live) setAnswer({ link: wanted, lookup });
        },
        () => {
          if (live) setAnswer({ link: wanted, lookup: noAnswer });
        },
      );
    }, LOOKUP_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [wanted, whole, ask, noAnswer]);
  return whole && answer?.link === wanted ? answer.lookup : null;
}

/**
 * Whether the server behind `place` (a server address, or an invite link) offers Google sign-in, asked a moment after
 * `place` stops changing. No answer is "no": the Google button then simply is not there.
 */
function useGoogleOffered(place: string, whole: boolean): boolean {
  const [answer, setAnswer] = useState<{ place: string; google: boolean } | null>(null);
  const wanted = place.trim();
  useEffect(() => {
    if (!whole) return;
    let live = true;
    const timer = setTimeout(() => {
      signInWays(wanted).then(
        (ways) => {
          if (live) setAnswer({ place: wanted, google: ways.google });
        },
        () => {
          if (live) setAnswer({ place: wanted, google: false });
        },
      );
    }, LOOKUP_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [wanted, whole]);
  return whole && answer?.place === wanted && answer.google;
}

/** Google's own mark, as its sign-in buttons carry it. The four colours are the mark's, not the app's. */
function GoogleMark() {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true">
      <path
        fill="#4285F4"
        d="M17.64 9.2045c0-.6381-.0573-1.2518-.1636-1.8409H9v3.4814h4.8436c-.2086 1.125-.8427 2.0782-1.7959 2.7164v2.2581h2.9087c1.7018-1.5668 2.6836-3.874 2.6836-6.615z"
      />
      <path
        fill="#34A853"
        d="M9 18c2.43 0 4.4673-.806 5.9564-2.1805l-2.9087-2.2581c-.8059.54-1.8368.859-3.0477.859-2.344 0-4.3282-1.5831-5.036-3.7104H.9574v2.3318C2.4382 15.9832 5.4818 18 9 18z"
      />
      <path
        fill="#FBBC05"
        d="M3.964 10.71c-.18-.54-.2823-1.1168-.2823-1.71s.1023-1.17.2823-1.71V4.9582H.9573A8.9965 8.9965 0 0 0 0 9c0 1.4523.3477 2.8268.9573 4.0418L3.964 10.71z"
      />
      <path
        fill="#EA4335"
        d="M9 3.5795c1.3214 0 2.5077.4541 3.4405 1.346l2.5813-2.5814C13.4632.8918 11.426 0 9 0 5.4818 0 2.4382 2.0168.9573 4.9582L3.964 7.29C4.6718 5.1627 6.656 3.5795 9 3.5795z"
      />
    </svg>
  );
}

const HEADING: Record<Form, [string, string]> = {
  signin: ['Sign in', 'With the account your team gave you'],
  join: ['Join your team', 'Paste the invite link a manager sent you'],
  reset: ['Set a new password', 'Paste the reset link a manager sent you'],
};

export function SignIn() {
  const [form, setForm] = useState<Form>('signin');
  const [server, setServer] = useState(() => useSession.getState().auth?.server ?? '');
  const [email, setEmail] = useState('');
  const [link, setLink] = useState('');
  const [resetLink, setResetLink] = useState('');
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  // what the Google way said: shown beside the Google button, not under the password
  const [googleProblem, setGoogleProblem] = useState<string | null>(null);
  // true while the person is signing in with Google in their browser
  const [waiting, setWaiting] = useState(false);
  const cancelled = useRef(false);
  const joining = form === 'join';
  const resetting = form === 'reset';
  // A build made for one team server: the two link fields start with that server's part of the link, so only the
  // rest is typed or the whole link is pasted. A build without it starts empty, as before.
  useEffect(() => {
    let live = true;
    appInfo().then(
      (info) => {
        const server = info.default_server?.replace(/\/+$/, '');
        if (!live || !server) return;
        setLink((now) => (now === '' ? `${server}/invite/` : now));
        setResetLink((now) => (now === '' ? `${server}/reset/` : now));
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  const invite = useLookup(link, joining && INVITE_LINK.test(link.trim()), inviteInfo, NO_INVITE_ANSWER);
  const found = invite?.kind === 'found' ? invite.invite : null;
  const named = found?.name ? found : null;
  const reset = useLookup(resetLink, resetting && RESET_LINK.test(resetLink.trim()), resetInfo, NO_RESET_ANSWER);
  const resetFor = reset?.kind === 'found' ? reset.reset : null;
  const google = useGoogleOffered(
    joining ? link : server,
    !resetting && (joining ? INVITE_LINK.test(link.trim()) : SERVER_ADDRESS.test(server.trim())),
  );

  const switchTo = (next: Form) => {
    setForm(next);
    setProblem(null);
    setGoogleProblem(null);
    setPassword('');
    setConfirm('');
  };

  const submit = async () => {
    setGoogleProblem(null);
    const needed = resetting
      ? [resetLink, password, confirm]
      : joining
        ? named
          ? [link, password, confirm]
          : [link, name, password]
        : [server, email, password];
    if (needed.some((v) => v.trim() === '')) {
      setProblem('Fill in every field.');
      return;
    }
    if ((resetting || (joining && named)) && password !== confirm) {
      setProblem('The two passwords are not the same.');
      setConfirm('');
      return;
    }
    setProblem(null);
    const pw = password;
    setPassword('');
    setConfirm('');
    const session = useSession.getState();
    // an invite with a name gives the account that name (the server keeps it); it is sent for older servers too
    const joinName = named ? (named.name ?? '') : name.trim();
    const said = resetting
      ? await session.resetPassword(resetLink.trim(), pw)
      : joining
        ? await session.join(link.trim(), joinName, pw)
        : await session.signIn(server.trim(), email.trim(), pw);
    if (said !== null) setProblem(said);
  };

  // The Google way: the browser opens, this screen waits. Joining needs no password; a name that was typed is sent
  // for an invite without one (with none, the account gets the name Google gives).
  const withGoogle = async () => {
    setProblem(null);
    setGoogleProblem(null);
    setPassword('');
    setConfirm('');
    cancelled.current = false;
    setWaiting(true);
    const session = useSession.getState();
    const said = joining
      ? await session.joinGoogle(link.trim(), named ? (named.name ?? '') : name.trim())
      : await session.signInGoogle(server.trim());
    setWaiting(false);
    // the person's own Cancel needs no sentence
    if (said !== null && !cancelled.current) setGoogleProblem(said);
  };
  const cancel = () => {
    cancelled.current = true;
    void googleCancel();
  };

  // the server's sentence about the link, until the link changes or the form is sent
  const shown =
    problem ??
    (joining && invite?.kind === 'refused' ? invite.message : resetting && reset?.kind === 'refused' ? reset.message : null);

  return (
    // In the middle of the window; in a window too low for the whole card (an error line and the Google button make
    // it taller) the screen scrolls from its top, so nothing is cut off.
    <VStack role="main" padding={6} height="100%" className="overflow-y-auto [scrollbar-color:var(--color-border-emphasized)_transparent] [scrollbar-width:thin]">
      <VStack gap={4} hAlign="center" width="100%" maxWidth={400} className="m-auto">
        <VStack gap={2} hAlign="center">
          <img src={appIcon} alt="" className="size-16" />
          <Text type="body" weight="bold" size="lg">
            {APP_NAME}
          </Text>
        </VStack>
        <Card padding={8} width="100%">
          {waiting ? (
            <VStack gap={5} hAlign="center">
              <Spinner size="xl" aria-label="Waiting for Google" />
              <VStack gap={1} hAlign="center">
                <Heading level={2} accessibilityLevel={1}>
                  Finish in your browser
                </Heading>
                <Text type="body" color="secondary" size="sm" justify="center">
                  Your browser opened Google's sign-in page. Sign in there and come back: this screen goes on by itself.
                </Text>
              </VStack>
              <Button label="Cancel" variant="ghost" onClick={cancel} />
            </VStack>
          ) : (
            <VStack gap={4} hAlign="stretch">
              <VStack gap={1} hAlign="center">
                <Heading level={2} accessibilityLevel={1}>
                  {HEADING[form][0]}
                </Heading>
                <Text type="body" color="secondary" size="sm">
                  {HEADING[form][1]}
                </Text>
              </VStack>
              {resetting ? (
                // its own key, like the join form: the link field takes the focus and a pasted link lands in it
                <VStack key="reset" gap={3}>
                  <TextInput
                    label="Reset link"
                    type="url"
                    value={resetLink}
                    onChange={(v) => {
                      setResetLink(oneLink(v));
                      setProblem(null);
                    }}
                    size="lg"
                    autoComplete="off"
                    hasAutoFocus
                  />
                  {resetFor ? (
                    <Banner
                      status="info"
                      title={`Hello, ${resetFor.name}`}
                      description={
                        resetFor.server_name
                          ? `Choose a new password for ${resetFor.email} on ${resetFor.server_name}.`
                          : `Choose a new password for ${resetFor.email}.`
                      }
                    />
                  ) : null}
                  <TextInput
                    label="New password"
                    description={`At least ${MIN_PASSWORD_CHARS} characters`}
                    type="password"
                    value={password}
                    onChange={setPassword}
                    size="lg"
                    autoComplete="new-password"
                  />
                  <TextInput
                    label="Type it again"
                    type="password"
                    value={confirm}
                    onChange={setConfirm}
                    onEnter={() => void submit()}
                    size="lg"
                    autoComplete="new-password"
                  />
                </VStack>
              ) : joining ? (
                // its own key: the join form is mounted new (not the sign-in form's fields with other labels), so the
                // link field takes the focus and a pasted link lands in it without a click
                <VStack key="join" gap={3}>
                  <TextInput
                    label="Invite link"
                    type="url"
                    value={link}
                    onChange={(v) => {
                      setLink(oneLink(v));
                      setProblem(null);
                      setGoogleProblem(null);
                    }}
                    size="lg"
                    autoComplete="off"
                    hasAutoFocus
                  />
                  {named ? (
                    <Banner
                      status="info"
                      title={`Welcome, ${named.name}`}
                      description={
                        named.server_name
                          ? `You join ${named.server_name} as ${named.email}.`
                          : `You join as ${named.email}.`
                      }
                    />
                  ) : (
                    <TextInput label="Your name" value={name} onChange={setName} size="lg" autoComplete="name" />
                  )}
                  <TextInput
                    label="Choose a password"
                    description={`At least ${MIN_PASSWORD_CHARS} characters`}
                    type="password"
                    value={password}
                    onChange={setPassword}
                    size="lg"
                    autoComplete="new-password"
                  />
                  {named ? (
                    <TextInput
                      label="Type it again"
                      type="password"
                      value={confirm}
                      onChange={setConfirm}
                      onEnter={() => void submit()}
                      size="lg"
                      autoComplete="new-password"
                    />
                  ) : null}
                </VStack>
              ) : (
                <VStack key="signin" gap={3}>
                  <TextInput
                    label="Server address"
                    type="url"
                    value={server}
                    onChange={(v) => {
                      setServer(v);
                      setGoogleProblem(null);
                    }}
                    size="lg"
                    autoComplete="url"
                  />
                  <TextInput
                    label="Email"
                    type="email"
                    value={email}
                    onChange={setEmail}
                    size="lg"
                    autoComplete="username"
                  />
                  <TextInput
                    label="Password"
                    type="password"
                    value={password}
                    onChange={setPassword}
                    onEnter={() => void submit()}
                    size="lg"
                    autoComplete="current-password"
                    status={shown ? { type: 'error', message: shown } : undefined}
                  />
                </VStack>
              )}
              {(joining || resetting) && shown ? (
                <Text type="supporting" color="secondary">
                  {shown}
                </Text>
              ) : null}
              <Button
                label={resetting ? 'Set the password' : joining ? 'Join' : 'Sign in'}
                variant="primary"
                size="lg"
                clickAction={submit}
              />
              {google ? (
                <>
                  <Divider label="or" />
                  {googleProblem ? (
                    <Banner
                      status="error"
                      title={joining ? 'You have not joined yet' : 'You are not signed in'}
                      description={googleProblem}
                    />
                  ) : null}
                  <Button
                    label={joining ? 'Join with Google' : 'Continue with Google'}
                    size="lg"
                    icon={<GoogleMark />}
                    onClick={() => void withGoogle()}
                  />
                  {joining && found && !googleProblem ? (
                    <Text type="supporting" color="secondary" justify="center">
                      {`Use the Google account of ${found.email}. You then need no password.`}
                    </Text>
                  ) : null}
                </>
              ) : null}
              {form === 'signin' ? (
                <VStack gap={1} hAlign="stretch">
                  <Button label="Join with an invite link" variant="ghost" onClick={() => switchTo('join')} />
                  <Button label="I have a reset link" variant="ghost" onClick={() => switchTo('reset')} />
                </VStack>
              ) : (
                <Button
                  label={joining ? 'I already have an account' : 'Back to sign in'}
                  variant="ghost"
                  onClick={() => switchTo('signin')}
                />
              )}
            </VStack>
          )}
        </Card>
      </VStack>
    </VStack>
  );
}
