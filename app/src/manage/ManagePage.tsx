import { useCallback, useEffect, useState } from 'react';
import {
  manageCancelInvite, manageKeys, managePatchKey, managePatchPerson, managePeople, manageRefreshBalance, sentenceOf,
} from '../lib/manage';
import type { Key, KeyPatch, Keys, OpenInvite, People, Person, PersonPatch } from '../lib/manage';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';
import { Icon } from '../ui/Icon';
import { InviteDialog } from './InviteDialog';
import { AddKeyDialog, ReplaceKeyDialog } from './KeyDialog';
import { KeysTab } from './KeysTab';
import { PeopleTab } from './PeopleTab';

type Tab = 'people' | 'keys';

/** A list as read from the server: not yet, read, or the sentence that says why it could not be. */
type Loaded<T> = { state: 'loading' } | { state: 'ready'; value: T } | { state: 'failed'; message: string };

const PEOPLE_FAILED = 'Could not load the people. Try again.';
const KEYS_FAILED = 'Could not load the keys. Try again.';

/**
 * The manager's page (managers and admins only; the shell never shows it to anyone else). People: the team's spend,
 * everyone's spend, key and status, and the open invites. Keys: the provider keys with their balance and spend.
 * Errors are the server's own sentences.
 */
export function ManagePage() {
  const [tab, setTab] = useState<Tab>('people');
  const [people, setPeople] = useState<Loaded<People>>({ state: 'loading' });
  const [keys, setKeys] = useState<Loaded<Keys>>({ state: 'loading' });
  const [inviting, setInviting] = useState(false);
  const [adding, setAdding] = useState(false);
  const [replacing, setReplacing] = useState<Key | null>(null);
  const me = useSession((s) => s.auth?.user?.id ?? null);
  const admin = useSession((s) => s.auth?.user?.role === 'admin');

  const loadPeople = useCallback(async () => {
    try {
      const value = await managePeople();
      setPeople({ state: 'ready', value });
    } catch (e) {
      setPeople({ state: 'failed', message: sentenceOf(e, PEOPLE_FAILED) });
    }
  }, []);

  const loadKeys = useCallback(async () => {
    try {
      const value = await manageKeys();
      setKeys({ state: 'ready', value });
    } catch (e) {
      setKeys({ state: 'failed', message: sentenceOf(e, KEYS_FAILED) });
    }
  }, []);

  // People need the keys too (Change key lists them); each tab reads its list again when it is shown.
  useEffect(() => {
    if (tab === 'people') void loadPeople();
    void loadKeys();
  }, [tab, loadPeople, loadKeys]);

  async function patchPerson(person: Person, patch: PersonPatch) {
    try {
      const changed = await managePatchPerson(person.id, patch);
      setPeople((l) => (l.state === 'ready'
        ? { state: 'ready', value: { ...l.value, people: l.value.people.map((p) => (p.id === changed.id ? changed : p)) } }
        : l));
    } catch (e) {
      useUi.getState().say(sentenceOf(e, 'Could not change that. Try again.'));
    }
  }

  async function cancelInvite(invite: OpenInvite) {
    try {
      await manageCancelInvite(invite.id);
    } catch (e) {
      useUi.getState().say(sentenceOf(e, 'Could not cancel that invite. Try again.'));
    }
    await loadPeople();
  }

  /** A change to one key can move the default: the whole list is read again. */
  async function patchKey(key: Key, patch: KeyPatch) {
    try {
      await managePatchKey(key.id, patch);
    } catch (e) {
      useUi.getState().say(sentenceOf(e, 'Could not change that key. Try again.'));
    }
    await loadKeys();
  }

  async function refreshBalance(key: Key) {
    try {
      const read = await manageRefreshBalance(key.id);
      setKeys((l) => (l.state === 'ready'
        ? { state: 'ready', value: { ...l.value, keys: l.value.keys.map((k) => (k.id === read.id ? read : k)) } }
        : l));
    } catch (e) {
      useUi.getState().say(sentenceOf(e, 'Could not read the balance. Try again.'));
    }
  }

  const shown = tab === 'people' ? people : keys;
  const keyList = keys.state === 'ready' ? keys.value.keys : [];

  return (
    <div className="mg">
      <div className="p-head">
        <h1>Manage</h1>
        <div className="seg slim" role="tablist" aria-label="Manage">
          {(['people', 'keys'] as const).map((t) => (
            <button key={t} type="button" role="tab" aria-selected={tab === t} className={tab === t ? 'on' : ''} onClick={() => setTab(t)}>
              {t === 'people' ? 'People' : 'Keys'}
            </button>
          ))}
        </div>
        <span className="grow" />
        {tab === 'people' ? (
          <button type="button" className="btn accent" onClick={() => setInviting(true)}>
            <Icon name="plus" />
            Invite person
          </button>
        ) : (
          <button type="button" className="btn accent" onClick={() => setAdding(true)}>
            <Icon name="plus" />
            Add key
          </button>
        )}
      </div>
      {shown.state === 'failed' ? (
        <div className="empty">
          <b>{shown.message}</b>
          <button type="button" className="link" onClick={() => void (tab === 'people' ? loadPeople() : loadKeys())}>Try again</button>
        </div>
      ) : shown.state === 'loading' ? null : tab === 'people' && people.state === 'ready' ? (
        <PeopleTab
          people={people.value}
          keys={keyList}
          me={me}
          onPatch={(p, patch) => patchPerson(p, patch)}
          onCancelInvite={(i) => cancelInvite(i)}
        />
      ) : tab === 'keys' && keys.state === 'ready' ? (
        <KeysTab
          keys={keys.value.keys}
          onPatch={(k, patch) => patchKey(k, patch)}
          onReplace={(k) => setReplacing(k)}
          onRefresh={(k) => refreshBalance(k)}
        />
      ) : null}
      <InviteDialog open={inviting} admin={admin} onClose={() => setInviting(false)} onInvited={() => void loadPeople()} />
      <AddKeyDialog
        open={adding}
        providers={keys.state === 'ready' ? keys.value.providers : ['revana', 'kie']}
        onClose={() => setAdding(false)}
        onAdded={() => void loadKeys()}
      />
      <ReplaceKeyDialog target={replacing} onClose={() => setReplacing(null)} onReplaced={() => void loadKeys()} />
    </div>
  );
}
