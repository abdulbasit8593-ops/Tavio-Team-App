import { create } from 'zustand';
import { onSessionChanged } from '../lib/events';
import { acceptInvite, authState, googleJoin, googleSignIn, presigninAnswer, signIn, signOut } from '../lib/ipc';
import type { AuthState } from '../lib/ipc';
import { setPasswordWithLink } from '../lib/password';
import { clearRows } from '../lib/rowCache';
import { useHistory } from './history';
import { useNav } from './nav';
import { useUi } from './ui';

interface SessionState {
  /** null until `load` has read it (and always in local mode, where nobody signs in). */
  auth: AuthState | null;
  /** Reads the session and starts following `session-changed`; rejects when the session cannot be read. */
  load(): Promise<void>;
  /** Resolves to the sentence to show under the form, or null when signed in. */
  signIn(server: string, email: string, password: string): Promise<string | null>;
  /** Resolves to the sentence to show under the form, or null when signed in. */
  join(link: string, name: string, password: string): Promise<string | null>;
  /** Signs in with Google in the person's browser. Resolves to the sentence to show, or null when signed in. */
  signInGoogle(server: string): Promise<string | null>;
  /** Joins with an invite link and Google. Resolves to the sentence to show, or null when signed in. */
  joinGoogle(link: string, name: string): Promise<string | null>;
  /** Sets a new password with a reset link. Resolves to the sentence to show, or null when signed in. */
  resetPassword(link: string, password: string): Promise<string | null>;
  /** A failure is said in the toast. */
  signOut(): Promise<void>;
  /** The answer to "Send N requests made before you signed in?"; a failure is said in the toast. */
  answer(send: boolean): Promise<void>;
}

/** The app's errors are sentences already; anything else is logged and replaced by `fallback`. */
function sentence(e: unknown, fallback: string): string {
  if (typeof e === 'string' && e.trim() !== '') return e;
  console.error(fallback, e);
  return fallback;
}

/** The pages and lists of the account that left: the next one starts from its own first screen. */
function resetAccountViews(): void {
  useNav.setState({ page: 'loading', projectId: null });
  useHistory.getState().reset();
  clearRows();
  useUi.setState({ running: 0, refPreview: null });
}

let listening = false;
// Counts session-changed events: a session read that started before one of them is older than it.
let events = 0;

export const useSession = create<SessionState>((set, get) => {
  /** Takes the new session; when the signed-in account ends or changes, its views are reset. */
  function apply(next: AuthState): void {
    const prev = get().auth;
    if (prev?.signed_in && (!next.signed_in || prev.user?.id !== next.user?.id)) resetAccountViews();
    set({ auth: next });
  }

  return {
    auth: null,

    async load() {
      if (!listening) {
        listening = true;
        onSessionChanged((next) => {
          events += 1;
          apply(next);
        }).catch((e) => {
          listening = false;
          console.error('listening for the session failed', e);
          useUi.getState().say('Could not follow the sign-in. Restart the app if it ends.');
        });
      }
      const seen = events;
      const read = await authState();
      // an event that came while reading is newer than what was read
      if (events === seen) apply(read);
    },

    async signIn(server, email, password) {
      try {
        apply(await signIn(server, email, password));
        return null;
      } catch (e) {
        return sentence(e, 'Could not sign in. Try again.');
      }
    },

    async join(link, name, password) {
      try {
        apply(await acceptInvite(link, name, password));
        return null;
      } catch (e) {
        return sentence(e, 'Could not join. Try again.');
      }
    },

    async signInGoogle(server) {
      try {
        apply(await googleSignIn(server));
        return null;
      } catch (e) {
        return sentence(e, 'Could not sign in with Google. Try again.');
      }
    },

    async joinGoogle(link, name) {
      try {
        apply(await googleJoin(link, name));
        return null;
      } catch (e) {
        return sentence(e, 'Could not join with Google. Try again.');
      }
    },

    async resetPassword(link, password) {
      try {
        apply(await setPasswordWithLink(link, password));
        return null;
      } catch (e) {
        return sentence(e, 'Could not set the password. Try again.');
      }
    },

    async signOut() {
      try {
        apply(await signOut());
      } catch (e) {
        useUi.getState().say(sentence(e, 'Could not sign out. Try again.'));
        // A sign-out that half failed may still have ended the session: show what is true now.
        try {
          apply(await authState());
        } catch (again) {
          console.error('auth_state failed', again);
        }
      }
    },

    async answer(send) {
      try {
        apply(await presigninAnswer(send));
      } catch (e) {
        useUi.getState().say(
          sentence(e, send ? 'Could not send those requests. Try again.' : 'Could not keep those requests here. Try again.'),
        );
      }
    },
  };
});
