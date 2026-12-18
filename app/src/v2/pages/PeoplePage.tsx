// Manage > People. Everyone on the team with their role, the key their work runs on and what they made and spent;
// the invites that are still open; and the Invite button. A person's menu has "Send a reset link" for a forgotten
// password: it gives a message to send, as an invite does, and an open reset link shows on the person's row.
import { useCallback, useEffect, useState } from 'react';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { Link } from '@astryxdesign/core/Link';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { pixel, proportional, Table, useTableStickyColumns } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { symIcon } from '../symIcon';
import personAdd from '@material-symbols/svg-400/rounded/person_add.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import { ago } from '../../lib/format';
import {
  manageCancelInvite,
  manageInvite,
  manageKeys,
  managePatchPerson,
  managePeople,
  roleName,
  sentenceOf,
  signInName,
  usd,
} from '../../lib/manage';
import type { InviteMade, Key, OpenInvite, People, Person, PersonPatch } from '../../lib/manage';
import { leftWords, manageCancelResetLink, manageResetLink, untilWords } from '../../lib/password';
import type { ResetMade } from '../../lib/password';
import { useSession } from '../../state/session';
import { useSaving } from '../dialogs';
import { useFirstFocus } from '../firstFocus';
import { fitColumns, useRoom } from '../tableFit';
import type { FitColumn } from '../tableFit';
import { named, textOf, useShownFilters } from '../shown';

// Google's icons, as icon components for the slots that size their icon themselves.
const PersonAddIcon = symIcon(personAdd);
const SearchIcon = symIcon(search);

type PersonRow = Person & Record<string, unknown>;
type InviteRow = OpenInvite & Record<string, unknown>;

const TEAM_KEY = 'team';

function Invite({ canInviteManagers, onClose, onDone }: { canInviteManagers: boolean; onClose: () => void; onDone: () => void }) {
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [role, setRole] = useState('editor');
  const [problem, setProblem] = useState<string | null>(null);
  const [made, setMade] = useState<InviteMade | null>(null);
  const showToast = useToast();
  const nameField = useFirstFocus();
  const [saving, run] = useSaving();

  const send = async () => {
    if (name.trim() === '' || email.trim() === '') {
      setProblem('Enter the name and the email address.');
      return;
    }
    try {
      setMade(await manageInvite(name.trim(), email.trim(), role));
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not make the invite. Try again.'));
    }
  };
  const copy = async () => {
    if (!made) return;
    await navigator.clipboard.writeText(made.message);
    showToast({ body: 'The message is copied. Paste it into Slack.', uniqueID: 'invite-copied' });
  };

  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : made ? onDone() : onClose())} width={520}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title={made ? 'The invite is ready' : 'Invite a person'}
            subtitle={made ? 'Send this message. The link works once, for 7 days.' : 'They get a link with the download'}
            onOpenChange={made ? onDone : onClose}
          />
        }
        content={
          <LayoutContent>
            {made ? (
              <TextArea label="Message to send" value={made.message} onChange={() => {}} isReadOnly rows={6} />
            ) : (
              <VStack gap={4}>
                <TextInput label="Name" description="As Slack shows it" value={name} onChange={setName} ref={nameField} hasAutoFocus />
                <TextInput label="Email" type="email" value={email} onChange={setEmail} />
                <Selector
                  label="Role"
                  options={[
                    { value: 'editor', label: 'Editor' },
                    ...(canInviteManagers ? [{ value: 'manager', label: 'Manager' }] : []),
                  ]}
                  value={role}
                  onChange={(v) => setRole(v ?? 'editor')}
                />
                {problem ? (
                  <Text type="supporting" color="secondary">
                    {problem}
                  </Text>
                ) : null}
              </VStack>
            )}
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              {made ? (
                <>
                  <Button label="Done" onClick={onDone} />
                  <Button label="Copy the message" variant="primary" clickAction={copy} />
                </>
              ) : (
                <>
                  <Button label="Cancel" onClick={onClose} />
                  <Button label="Make the invite" variant="primary" clickAction={run(send)} />
                </>
              )}
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/**
 * A reset link for a person who forgot their password, or has none because they sign in with Google. First what the
 * link does, then, once it is made, the message to send: the link is shown this once and kept nowhere in the app.
 */
function ResetLink({ person, onClose, onDone }: { person: Person; onClose: () => void; onDone: () => void }) {
  const [made, setMade] = useState<ResetMade | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const showToast = useToast();
  const [saving, run] = useSaving();

  const make = async () => {
    try {
      setMade(await manageResetLink(person.id));
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not make the reset link. Try again.'));
    }
  };
  const copy = async () => {
    if (!made) return;
    await navigator.clipboard.writeText(made.message);
    showToast({ body: `The message is copied. Send it to ${person.name}.`, uniqueID: 'reset-copied' });
  };

  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : made ? onDone() : onClose())} width={520}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title={made ? 'The reset link is ready' : 'Send a reset link'}
            subtitle={made ? 'Send this message. The link works once, within 24 hours.' : `For ${person.name}: with it they choose a new password`}
            onOpenChange={made ? onDone : onClose}
          />
        }
        content={
          <LayoutContent>
            {made ? (
              <TextArea label="Message to send" value={made.message} onChange={() => {}} isReadOnly rows={7} />
            ) : (
              <VStack gap={3}>
                <Text>
                  {`For when ${person.name} forgot their password, or has none because they sign in with Google. They paste the link on the sign-in screen, choose a new password and are signed in.`}
                </Text>
                <Text color="secondary">
                  {`The link works once, within 24 hours. When it is used, ${person.name} is signed out on their other computers, and Claude is disconnected for them until they press Connect Claude again.`}
                </Text>
                {person.reset_link ? (
                  <Text color="secondary">{`The reset link that is open now, until ${untilWords(person.reset_link.expires_at)}, stops working.`}</Text>
                ) : null}
                {problem ? (
                  <Text type="supporting" color="secondary">
                    {problem}
                  </Text>
                ) : null}
              </VStack>
            )}
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              {made ? (
                <>
                  <Button label="Done" onClick={onDone} />
                  <Button label="Copy the message" variant="primary" clickAction={copy} />
                </>
              ) : (
                <>
                  <Button label="Cancel" onClick={onClose} />
                  <Button label="Make the link" variant="primary" clickAction={run(make)} />
                </>
              )}
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/** Which key a person's work runs on: the team default, or one key of their own. */
function ChangeKey({ person, keys, onClose, onDone }: { person: Person; keys: Key[]; onClose: () => void; onDone: (patch: PersonPatch) => Promise<void> }) {
  const [value, setValue] = useState(person.key_id ?? TEAM_KEY);
  const [saving, run] = useSaving();
  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())} width={440}>
      <Layout
        height="auto"
        header={<DialogHeader title="Change the key" subtitle={`The work of ${person.name} runs on this key first`} onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <Selector
              label="Key"
              options={[
                { value: TEAM_KEY, label: 'The team default' },
                ...keys.filter((k) => k.enabled).map((k) => ({ value: k.id, label: k.label })),
              ]}
              value={value}
              onChange={(v) => setValue(v ?? TEAM_KEY)}
            />
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={onClose} />
              <Button label="Save" variant="primary" clickAction={run(() => onDone({ key_id: value === TEAM_KEY ? null : value }))} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

export function PeoplePage() {
  const [people, setPeople] = useState<People | null>(null);
  const [keys, setKeys] = useState<Key[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [inviting, setInviting] = useState(false);
  const [keyFor, setKeyFor] = useState<Person | null>(null);
  const [resetFor, setResetFor] = useState<Person | null>(null);
  const me = useSession((s) => s.auth?.user?.id ?? null);
  const admin = useSession((s) => s.auth?.user?.role === 'admin');
  const showToast = useToast();

  // The search narrows the table by name or email. An AI agent's "show me" fills it: `text` as it is, and `person`
  // (an id, an email or a name) as that person's name once the people have come, so the filter is in plain sight.
  const [query, setQuery] = useState('');
  const [asked, setAsked] = useState<string | null>(null);
  useShownFilters('people', ({ filters }) => {
    setQuery(textOf(filters.text) ?? '');
    setAsked(textOf(filters.person));
  });
  useEffect(() => {
    if (asked === null || people === null) return;
    setQuery(named(people.people, asked)?.name ?? asked);
    setAsked(null);
  }, [asked, people]);
  const words = query.trim().toLowerCase();
  const listed = (people?.people ?? []).filter((p) => words === '' || p.name.toLowerCase().includes(words) || p.email.toLowerCase().includes(words));

  // how wide the table may be, and its menu column kept in sight (tableFit.ts)
  const [roomRef, room] = useRoom();
  const stickyMenu = useTableStickyColumns<PersonRow>({ endKeys: ['id'] });

  const load = useCallback(async () => {
    try {
      setPeople(await managePeople());
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not load the people. Try again.'));
    }
    // the keys only fill the Change key list; the page works without them
    manageKeys().then((k) => setKeys(k.keys), () => {});
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  // Read again every 20 seconds and when the window comes to the front: a person who joined with their invite, and
  // what was made and spent, show without leaving the page.
  useEffect(() => {
    const again = () => void load();
    const timer = window.setInterval(again, 20_000);
    window.addEventListener('focus', again);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', again);
    };
  }, [load]);

  const change = async (p: Person, patch: PersonPatch, said?: string) => {
    try {
      await managePatchPerson(p.id, patch);
      await load();
      if (said) showToast({ body: said, uniqueID: 'person-changed' });
    } catch (e) {
      showToast({ body: sentenceOf(e, `Could not change ${p.name}.`), type: 'error' });
    }
  };
  const cancelInvite = async (i: OpenInvite) => {
    try {
      await manageCancelInvite(i.id);
      showToast({ body: `The invite of ${i.name ?? i.email} no longer works.`, uniqueID: 'invite-taken-back' });
      await load();
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not take the invite back.'), type: 'error' });
    }
  };

  // A manager makes and takes back reset links of editors; the owner of anyone (the person's menu). Nobody makes
  // one for themselves here (Settings has "Change the password"), or for a person who is switched off.
  const mayReset = (p: Person) => admin || p.role === 'editor';
  // What the team server lets this person do on a row, so the menu offers nothing it would refuse:
  // - the owner's row: only the owner changes it, and only its key (an owner is never switched off or given another
  //   role here);
  // - a role is changed by the owner only, between editor and manager;
  // - nobody switches themselves off.
  const mayChangeKey = (p: Person) => p.role !== 'admin' || admin;
  const maySwitch = (p: Person) => p.role !== 'admin' && p.id !== me;
  const mayChangeRole = (p: Person) => admin && p.role !== 'admin';
  const menuOf = (p: Person) => [
    ...(mayChangeKey(p) ? [{ label: 'Change key', onClick: () => setKeyFor(p) }] : []),
    ...(mayChangeRole(p)
      ? [
          p.role === 'editor'
            ? { label: 'Make a manager', onClick: () => void change(p, { role: 'manager' }, `${p.name} is a manager now.`) }
            : { label: 'Make an editor', onClick: () => void change(p, { role: 'editor' }, `${p.name} is an editor now.`) },
        ]
      : []),
    ...(p.id !== me && !p.disabled && mayReset(p) ? [{ label: 'Send a reset link', onClick: () => setResetFor(p) }] : []),
    ...(p.reset_link && mayReset(p) ? [{ label: 'Take the reset link back', onClick: () => void cancelReset(p) }] : []),
    ...(maySwitch(p)
      ? [
          p.disabled
            ? { label: 'Switch on', onClick: () => void change(p, { disabled: false }, `${p.name} is switched on and can sign in again.`) }
            : { label: 'Switch off', onClick: () => void change(p, { disabled: true }, `${p.name} is switched off and signed out.`) },
        ]
      : []),
  ];
  const cancelReset = async (p: Person) => {
    if (!p.reset_link) return;
    try {
      await manageCancelResetLink(p.reset_link.id);
      showToast({ body: `The reset link of ${p.name} no longer works.`, uniqueID: 'reset-taken-back' });
      await load();
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not take the reset link back.'), type: 'error' });
    }
  };

  const money = (v: number) => (
    <Text textWrap="nowrap">
      {usd(v)}
    </Text>
  );
  // The widths: the fixed columns are as narrow as their header and their longest value, and the person and the key
  // never get narrower than a name and an address need. So no name or address is ever broken in its middle: one
  // that is longer than its column ends in three dots and shows whole under the pointer. Counted to fit a window
  // 1600 wide with the menu open (1,288 for the table). In a narrower window the columns that matter least give way,
  // in the turn `drop` says (how a person signs in first, the person, the status and the row's menu never), so that
  // nothing important needs sideways scrolling; the row's menu stays at the right edge whatever happens.
  const allColumns: FitColumn<PersonRow>[] = [
    {
      key: 'name',
      header: 'Person',
      min: 216,
      share: 3,
      width: proportional(3, { minWidth: 216 }),
      renderCell: (p) => (
        <HStack gap={3} vAlign="center">
          <Avatar name={p.name} size="sm" />
          <StackItem size="fill">
            <VStack gap={0.5}>
              <Text weight="semibold" maxLines={1} display="block">
                {p.id === me ? `${p.name} (you)` : p.name}
              </Text>
              <Text type="supporting" color="secondary" maxLines={1} display="block">
                {p.email}
              </Text>
              {p.reset_link ? (
                // short, for the narrow column: how long the link still works; the row's menu takes it back
                <Text type="supporting" color="secondary" maxLines={1} display="block">{`Reset link open, ${leftWords(p.reset_link.expires_at, Date.now())}`}</Text>
              ) : null}
            </VStack>
          </StackItem>
        </HStack>
      ),
    },
    { key: 'role', header: 'Role', min: 92, width: pixel(92), renderCell: (p) => roleName(p.role) },
    { key: 'signs_in_with', header: 'Signs in with', min: 150, drop: 1, width: pixel(150), renderCell: (p) => signInName(p.signs_in_with) || '-' },
    {
      key: 'disabled',
      header: 'Status',
      min: 96,
      width: pixel(96),
      renderCell: (p) => (
        <HStack gap={2} vAlign="center">
          <StatusDot variant={p.disabled ? 'neutral' : 'success'} label={p.disabled ? 'Switched off' : 'Active'} />
          <Text color={p.disabled ? 'secondary' : undefined}>{p.disabled ? 'Off' : 'Active'}</Text>
        </HStack>
      ),
    },
    {
      key: 'key_label',
      header: 'Key',
      min: 116,
      share: 2,
      drop: 6,
      width: proportional(2, { minWidth: 116 }),
      renderCell: (p) => (
        <Text maxLines={1} display="block">
          {p.key_label ?? 'Team default'}
        </Text>
      ),
    },
    { key: 'videos_today', header: 'Made today', min: 116, drop: 4, width: pixel(116), align: 'end', renderCell: (p) => String(p.videos_today) },
    { key: 'videos_total', header: 'Made in all', min: 108, drop: 2, width: pixel(108), align: 'end', renderCell: (p) => p.videos_total.toLocaleString('en-US') },
    {
      key: 'last_active_at',
      header: 'Last active',
      min: 120,
      drop: 5,
      width: pixel(120),
      renderCell: (p) => <Text textWrap="nowrap">{p.last_active_at == null ? 'Never' : ago(Math.floor(p.last_active_at / 1000), Date.now())}</Text>,
    },
    { key: 'spent_today_usd', header: 'Today', min: 92, drop: 7, width: pixel(92), align: 'end', renderCell: (p) => money(p.spent_today_usd) },
    { key: 'spent_month_usd', header: 'This month', min: 110, drop: 3, width: pixel(110), align: 'end', renderCell: (p) => money(p.spent_month_usd) },
    {
      key: 'id',
      header: '',
      min: 64,
      width: pixel(64),
      align: 'end',
      renderCell: (p) => {
        // no menu where there is nothing this person may do (a manager on the owner's row)
        const items = menuOf(p);
        return items.length > 0 ? <MoreMenu size="sm" label={`More for ${p.name}`} items={items} /> : null;
      },
    },
  ];
  const columns = fitColumns(allColumns, room);
  const inviteColumns: TableColumn<InviteRow>[] = [
    {
      key: 'name',
      header: 'Invited',
      width: proportional(2, { minWidth: 160 }),
      renderCell: (i) => (
        <Text maxLines={1} display="block">
          {i.name ?? i.email}
        </Text>
      ),
    },
    {
      key: 'email',
      header: 'Email',
      width: proportional(3, { minWidth: 220 }),
      // a join with Google under another address was refused: the manager sees which, and can make a new invite for it
      renderCell: (i) =>
        i.wrong_google ? (
          <VStack gap={0.5}>
            <Text maxLines={1} display="block">
              {i.email}
            </Text>
            <Text type="supporting" color="secondary">
              {`Someone tried to join with another Google address: ${i.wrong_google}`}
            </Text>
          </VStack>
        ) : (
          <Text maxLines={1} display="block">
            {i.email}
          </Text>
        ),
    },
    { key: 'role', header: 'Role', width: pixel(110), renderCell: (i) => roleName(i.role) },
    { key: 'expires_at', header: 'Works until', width: pixel(160), renderCell: (i) => new Date(i.expires_at).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' }) },
    { key: 'id', header: '', width: pixel(150), align: 'end', renderCell: (i) => <Button label="Take back" size="sm" variant="ghost" clickAction={() => cancelInvite(i)} /> },
  ];

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <HStack gap={4} vAlign="center">
            <StackItem size="fill">
              <VStack gap={1}>
                <Heading level={1}>People</Heading>
                <Text color="secondary">
                  {people
                    ? `The team spent ${usd(people.team.spent_today_usd)} today and ${usd(people.team.spent_month_usd)} this month.`
                    : 'Everyone on the team.'}
                </Text>
              </VStack>
            </StackItem>
            <TextInput
              label="Search people"
              isLabelHidden
              placeholder="Search people"
              value={query}
              onChange={setQuery}
              startIcon={SearchIcon}
              hasClear
              width={240}
            />
            <Button label="Invite" variant="primary" icon={<Icon icon={PersonAddIcon} />} onClick={() => setInviting(true)} />
          </HStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {problem ? (
            <EmptyState
              title="Could not load the people"
              description={problem}
              actions={<Button label="Try again" variant="primary" onClick={() => void load()} />}
            />
          ) : people === null ? (
            <VStack gap={3}>
              {[0, 1, 2, 3].map((i) => (
                <Skeleton key={i} height={56} index={i} />
              ))}
            </VStack>
          ) : (
            <VStack gap={8}>
              {words !== '' ? (
                <HStack gap={3} vAlign="center">
                  <Text color="secondary">
                    {`${listed.length} of ${people.people.length} people match "${query.trim()}".`}
                  </Text>
                  <Link onClick={() => setQuery('')}>Show everyone</Link>
                </HStack>
              ) : null}
              {/* measured, so the table knows how much room it has; the row's menu is pinned to the right edge */}
              <VStack ref={roomRef} className="tv-fit-table">
                <Table
                  data={listed as PersonRow[]}
                  columns={columns}
                  idKey="id"
                  hasHover
                  plugins={{ sticky: stickyMenu }}
                  emptyState={<EmptyState isCompact title="Nobody matches" description="Try another name or email." actions={<Button label="Show everyone" onClick={() => setQuery('')} />} />}
                />
              </VStack>
              {people.invites.length > 0 ? (
                <VStack gap={4}>
                  <HStack gap={2} vAlign="center">
                    <Heading level={2}>Open invites</Heading>
                    <Badge label={people.invites.length} />
                  </HStack>
                  <Table data={people.invites as InviteRow[]} columns={inviteColumns} idKey="id" />
                </VStack>
              ) : null}
            </VStack>
          )}
          {inviting ? (
            <Invite
              canInviteManagers={admin}
              onClose={() => setInviting(false)}
              onDone={() => {
                setInviting(false);
                void load();
              }}
            />
          ) : null}
          {resetFor ? (
            <ResetLink
              person={resetFor}
              onClose={() => setResetFor(null)}
              onDone={() => {
                setResetFor(null);
                void load();
              }}
            />
          ) : null}
          {keyFor ? (
            <ChangeKey
              person={keyFor}
              keys={keys}
              onClose={() => setKeyFor(null)}
              onDone={async (patch) => {
                const p = keyFor;
                setKeyFor(null);
                await change(p, patch);
              }}
            />
          ) : null}
        </LayoutContent>
      }
    />
  );
}
