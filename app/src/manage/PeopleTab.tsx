import { useState } from 'react';
import { providerName, roleName, SPEND_COLUMNS, usd } from '../lib/manage';
import type { Key, OpenInvite, People, Person, PersonPatch } from '../lib/manage';
import { Icon } from '../ui/Icon';
import { Opt, Pop } from '../ui/Pop';
import { Confirm, NameForm, SpendStrip } from './parts';

type View = 'menu' | 'key' | 'rename' | 'switch';

/** A date like "Nov 21" (the year when it is not this one). */
function day(ms: number): string {
  const d = new Date(ms);
  const sameYear = d.getFullYear() === new Date().getFullYear();
  return d.toLocaleDateString('en-US', sameYear ? { month: 'short', day: 'numeric' } : { month: 'short', day: 'numeric', year: 'numeric' });
}

/** The row's menu: Change key (a list of keys and the team default), Rename, Switch off / Switch on. */
function PersonMenu(props: { person: Person; keys: Key[]; isMe: boolean; onPatch(patch: PersonPatch): Promise<void> }) {
  const { person, keys, isMe } = props;
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<View>('menu');

  function close() {
    setOpen(false);
    setView('menu');
  }

  function pickKey(id: string | null) {
    close();
    if (id !== person.key_id) void props.onPatch({ key_id: id });
  }

  const switching = person.disabled ? 'Switch on' : 'Switch off';
  return (
    <Pop
      label={`Menu for ${person.name}`}
      side="bottom-end"
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (!o) setView('menu');
      }}
      trigger={
        <button type="button" className={open ? 'ib2 open' : 'ib2'} aria-label={`More for ${person.name}`}>
          <Icon name="more" />
        </button>
      }
    >
      {view === 'key' ? (
        <>
          <h5>{`Key for ${person.name}`}</h5>
          <Opt on={person.key_id === null} onSelect={() => pickKey(null)}>Team default</Opt>
          {keys.map((k) => (
            <Opt key={k.id} on={person.key_id === k.id} end={<small>{k.enabled ? providerName(k.provider) : `${providerName(k.provider)}, off`}</small>} onSelect={() => pickKey(k.id)}>
              {k.label}
            </Opt>
          ))}
        </>
      ) : view === 'rename' ? (
        <NameForm
          initial={person.name}
          onSubmit={async (name) => {
            close();
            if (name !== person.name) await props.onPatch({ name });
          }}
          onCancel={close}
        />
      ) : view === 'switch' ? (
        <Confirm
          text={person.disabled
            ? `Switch on ${person.name}? They can sign in again.`
            : `Switch off ${person.name}? They cannot sign in until you switch them on.`}
          action={switching}
          onConfirm={() => {
            close();
            void props.onPatch({ disabled: !person.disabled });
          }}
          onCancel={close}
        />
      ) : (
        <>
          <Opt onSelect={() => setView('key')}>Change key</Opt>
          <Opt onSelect={() => setView('rename')}>Rename</Opt>
          {isMe ? null : <Opt onSelect={() => setView('switch')}>{switching}</Opt>}
        </>
      )}
    </Pop>
  );
}

/** Cancel invite, with its one-line question. */
function CancelInvite(props: { invite: OpenInvite; onCancel(): Promise<void> }) {
  const [open, setOpen] = useState(false);
  const who = props.invite.name ?? props.invite.email;
  return (
    <Pop
      label={`Cancel the invite for ${who}`}
      side="bottom-end"
      open={open}
      onOpenChange={setOpen}
      trigger={<button type="button" className="link">Cancel invite</button>}
    >
      <Confirm
        text={`Cancel the invite for ${who}? The link stops working.`}
        action="Cancel invite"
        onConfirm={() => {
          setOpen(false);
          void props.onCancel();
        }}
        onCancel={() => setOpen(false)}
      />
    </Pop>
  );
}

/** The team's spend, everyone with role, key, spend and status, and the open invites. */
export function PeopleTab(props: {
  people: People;
  keys: Key[];
  /** The signed-in person's id: they cannot switch themselves off. */
  me: string | null;
  onPatch(person: Person, patch: PersonPatch): Promise<void>;
  onCancelInvite(invite: OpenInvite): Promise<void>;
}) {
  const { people, invites, team } = props.people;
  return (
    <>
      <SpendStrip spend={team} label="Team spend" />
      {people.length === 0 ? (
        <div className="empty mg-empty">
          <b>No people yet.</b>
          <span>Press Invite person to add someone.</span>
        </div>
      ) : (
        <table className="mg-table mg-people">
          <thead>
            <tr>
              <th>Name</th>
              <th>Role</th>
              <th>Key</th>
              {SPEND_COLUMNS.map((c) => <th key={c.field} className="num">{c.label}</th>)}
              <th>Status</th>
              <th><span className="mg-sr">Actions</span></th>
            </tr>
          </thead>
          <tbody>
            {people.map((p) => (
              <tr key={p.id} className={p.disabled ? 'off' : undefined}>
                <td>
                  <span className="mg-who">
                    <b>{p.name}</b>
                    <small>{p.email}</small>
                  </span>
                </td>
                <td className="dim">{roleName(p.role)}</td>
                <td>{p.key_label ?? 'Team default'}</td>
                {SPEND_COLUMNS.map((c) => <td key={c.field} className="num">{usd(p[c.field])}</td>)}
                <td className={p.disabled ? 'dim' : undefined}>{p.disabled ? 'Switched off' : 'Active'}</td>
                <td className="act">
                  {p.role === 'admin' ? null : (
                    <PersonMenu person={p} keys={props.keys} isMe={p.id === props.me} onPatch={(patch) => props.onPatch(p, patch)} />
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <section className="mg-invites" aria-label="Open invites">
        <h2>Open invites</h2>
        {invites.length === 0 ? (
          <p className="mg-none">No open invites.</p>
        ) : (
          <table className="mg-table">
            <thead>
              <tr>
                <th>Name</th>
                <th>Email</th>
                <th>Role</th>
                <th>Expires</th>
                <th><span className="mg-sr">Actions</span></th>
              </tr>
            </thead>
            <tbody>
              {invites.map((i) => (
                <tr key={i.id}>
                  <td><b className="mg-name">{i.name ?? 'No name'}</b></td>
                  <td className="dim">{i.email}</td>
                  <td className="dim">{roleName(i.role)}</td>
                  <td className="dim">{day(i.expires_at)}</td>
                  <td className="act">
                    <CancelInvite invite={i} onCancel={() => props.onCancelInvite(i)} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
    </>
  );
}
