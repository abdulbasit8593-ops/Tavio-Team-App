// Manage > Keys. The keys of each API, never shown again after they are typed in: only the last four characters.
// One API can have several keys; the team server spreads the load over the ones that are switched on.
import { useCallback, useEffect, useState } from 'react';
import { Badge } from '@astryxdesign/core/Badge';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Divider } from '@astryxdesign/core/Divider';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Switch } from '@astryxdesign/core/Switch';
import { pixel, proportional, Table, useTableStickyColumns } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { symIcon } from '../symIcon';
import add from '@material-symbols/svg-400/rounded/add.svg?raw';
import refresh from '@material-symbols/svg-400/rounded/refresh.svg?raw';
import { ago, clock } from '../../lib/format';
import {
  manageAddKey,
  manageFlowSwitch,
  manageKeys,
  managePatchKey,
  manageRefreshBalance,
  manageRemoveKey,
  manageReplaceKey,
  maskedKey,
  providerName,
  sentenceOf,
  SPEND_COLUMNS,
  usd,
} from '../../lib/manage';
import type { Key, KeyPatch, Keys } from '../../lib/manage';
import { manageModels } from '../../lib/manageModels';
import type { ManagedModel } from '../../lib/manageModels';
import { FlowOffAsk } from './FlowOffAsk';
import { useNav } from '../nav';
import { useSaving } from '../dialogs';
import { useFirstFocus } from '../firstFocus';
import { fitColumns, useRoom } from '../tableFit';
import type { FitColumn } from '../tableFit';

// Google's icons, as icon components for the slots that size their icon themselves.
const AddIcon = symIcon(add);
const RefreshIcon = symIcon(refresh);

/** A key as a table row: the Table wants rows it can index by any column name. */
type KeyRow = Key & Record<string, unknown>;

/** A key's fault as the team server notes it ("key refused", "no credit"), in plain words. */
function faultWords(fault: string): string {
  if (fault === 'key refused') return 'The API refused this key';
  if (fault === 'no credit') return 'No credit left on this key';
  return fault.charAt(0).toUpperCase() + fault.slice(1);
}

function AddKey({ providers, onClose, onDone }: { providers: string[]; onClose: () => void; onDone: () => void }) {
  const list = providers.length > 0 ? providers : ['revana', 'kie'];
  const [provider, setProvider] = useState(list[0]);
  const [label, setLabel] = useState('');
  const [key, setKey] = useState('');
  const [rate, setRate] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const kie = provider === 'kie';
  const showToast = useToast();
  const [saving, run] = useSaving();

  const add = async () => {
    if (label.trim() === '' || key.trim() === '') {
      setProblem('Give the key a label and paste the key.');
      return;
    }
    const perCredit = kie ? Number(rate) : null;
    if (kie && !(Number.isFinite(perCredit) && (perCredit ?? 0) > 0)) {
      setProblem('Enter the dollars per credit, for example 0.005.');
      return;
    }
    const text = key;
    setKey(''); // the key leaves this screen the moment it is sent
    try {
      const added = await manageAddKey(provider, label.trim(), text, perCredit);
      showToast({
        body:
          added.last_fault === 'key refused'
            ? `${added.label} is saved, but the API refused the key. Replace the key, or switch it off.`
            : added.last_fault
              ? `${added.label} is saved, but the API said: ${added.last_fault}`
              : `${added.label} is added.`,
        uniqueID: 'key-added',
      });
      onDone();
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not add the key. Try again.'));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())} width={480}>
      <Layout
        height="auto"
        header={<DialogHeader title="Add a key" subtitle="It is locked on the team server and never shown again" onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <VStack gap={4}>
              <Selector
                label="API"
                options={list.map((p) => ({ value: p, label: providerName(p) }))}
                value={provider}
                onChange={(v) => setProvider(v ?? list[0])}
              />
              <TextInput label="Label" value={label} onChange={setLabel} placeholder={`${providerName(provider)} main`} autoComplete="off" />
              <TextInput label="Key" type="password" value={key} onChange={setKey} autoComplete="off" />
              {kie ? (
                <TextInput
                  label="Dollars per credit"
                  description="Dollars paid divided by credits received. For example 50 dollars for 10,000 credits is 0.005."
                  value={rate}
                  onChange={setRate}
                  inputMode="decimal"
                />
              ) : null}
              {problem ? (
                <Text type="supporting" color="secondary">
                  {problem}
                </Text>
              ) : null}
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={onClose} />
              <Button label="Add the key" variant="primary" clickAction={run(add)} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

function ReplaceKey({ target, onClose, onDone }: { target: Key; onClose: () => void; onDone: () => void }) {
  const [key, setKey] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const keyField = useFirstFocus();
  const showToast = useToast();
  const [saving, run] = useSaving();
  const replace = async () => {
    if (key.trim() === '') {
      setProblem('Paste the new key.');
      return;
    }
    const text = key;
    setKey('');
    try {
      const now = await manageReplaceKey(target.id, text);
      showToast({
        body: now.last_fault === 'key refused' ? `The new key of ${target.label} is saved, but the API refused it.` : `The key of ${target.label} is replaced.`,
        uniqueID: 'key-replaced',
      });
      onDone();
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not replace the key. Try again.'));
    }
  };
  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())} width={480}>
      <Layout
        height="auto"
        header={<DialogHeader title="Replace the key" subtitle={`${target.label}: the old key stops being used at once`} onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <TextInput
              label="New key"
              type="password"
              value={key}
              onChange={setKey}
              onEnter={() => void replace()}
              autoComplete="off"
              status={problem ? { type: 'error', message: problem } : undefined}
              ref={keyField}
              hasAutoFocus
            />
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={onClose} />
              <Button label="Replace the key" variant="primary" clickAction={run(replace)} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/** Another name for a key. The key itself stays as it is. */
function RenameKey({ target, onClose, onDone }: { target: Key; onClose: () => void; onDone: () => void }) {
  const [label, setLabel] = useState(target.label);
  const [problem, setProblem] = useState<string | null>(null);
  const field = useFirstFocus();
  const showToast = useToast();
  const [saving, run] = useSaving();
  const rename = async () => {
    const name = label.trim();
    if (name === '') {
      setProblem('Give the key a name.');
      return;
    }
    if (name === target.label) {
      onClose();
      return;
    }
    try {
      await managePatchKey(target.id, { label: name });
      showToast({ body: `${target.label} is called ${name} now.`, uniqueID: 'key-renamed' });
      onDone();
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not rename the key. Try again.'));
    }
  };
  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())} width={480}>
      <Layout
        height="auto"
        header={<DialogHeader title="Rename the key" subtitle="Only the name changes" onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <TextInput
              label="Name"
              value={label}
              onChange={setLabel}
              onEnter={() => void rename()}
              autoComplete="off"
              status={problem ? { type: 'error', message: problem } : undefined}
              ref={field}
              hasAutoFocus
            />
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={onClose} />
              <Button label="Rename" variant="primary" clickAction={run(rename)} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/**
 * The question before a key is removed. Removing is for good: the team server erases the key. What was made with it
 * stays in Costs and History.
 */
function RemoveKey({ target, onClose, onDone }: { target: Key | null; onClose: () => void; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const showToast = useToast();
  const remove = async () => {
    if (!target || busy) return;
    setBusy(true);
    try {
      await manageRemoveKey(target.id);
      showToast({ body: `${target.label} is removed. The key is erased from the server.`, uniqueID: 'key-removed' });
    } catch (e) {
      showToast({ body: sentenceOf(e, `Could not remove ${target.label}. Try again.`), type: 'error', uniqueID: 'key-removed' });
    } finally {
      setBusy(false);
      onClose();
      onDone();
    }
  };
  const inUse = target?.in_flight ?? 0;
  return (
    <AlertDialog
      isOpen={target !== null}
      onOpenChange={(isOpen) => (isOpen || busy ? undefined : onClose())}
      title="Remove this key?"
      description={`${target?.label ?? 'The key'}: the key is erased from the server and cannot be used again. Its costs and history stay.${
        inUse > 0 ? ` ${inUse === 1 ? '1 take is' : `${inUse} takes are`} being made with it now and will fail.` : ''
      }`}
      actionLabel="Remove"
      cancelLabel="Keep the key"
      isActionLoading={busy}
      onAction={() => void remove()}
      width={480}
    />
  );
}

export function KeysPage() {
  const [keys, setKeys] = useState<Keys | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [replacing, setReplacing] = useState<Key | null>(null);
  const [renaming, setRenaming] = useState<Key | null>(null);
  const [removing, setRemoving] = useState<Key | null>(null);
  const showToast = useToast();
  const go = useNav((s) => s.go);
  // how wide the table may be, and its menu column kept in sight (tableFit.ts)
  const [roomRef, room] = useRoom();
  const stickyMenu = useTableStickyColumns<KeyRow>({ endKeys: ['id'] });

  const load = useCallback(async () => {
    try {
      setKeys(await manageKeys());
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not load the keys. Try again.'));
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  // while the key guard has a problem the page reads again by itself, so the line leaves when the guard is back
  const guardProblem = keys?.guard?.problem ?? null;
  const guardSince = keys?.guard?.since ?? null;
  useEffect(() => {
    if (guardProblem === null) return undefined;
    const timer = window.setInterval(() => void load(), 10_000);
    return () => window.clearInterval(timer);
  }, [guardProblem, load]);

  const change = async (k: Key, patch: KeyPatch) => {
    try {
      await managePatchKey(k.id, patch);
      await load();
    } catch (e) {
      showToast({ body: sentenceOf(e, `Could not change ${k.label}.`), type: 'error' });
    }
  };
  // Google Flow: a way of making without a key, switched on or off for the whole team
  const flow = keys?.flow ?? null;
  // the warning before Google Flow is switched off: the models that go back to the paid API, with their prices
  const [offAsk, setOffAsk] = useState<ManagedModel[] | null>(null);
  const askFlowOff = async () => {
    try {
      const got = await manageModels();
      setOffAsk(got.models.filter((m) => m.on_flow));
    } catch {
      // the list could not be read: the warning is shown without the names
      setOffAsk([]);
    }
  };
  const switchFlow = async (on: boolean) => {
    try {
      const now = await manageFlowSwitch(on);
      await load();
      showToast({
        body: now.enabled
          ? 'Google Flow is on. Choose the models that are made with it on Models and APIs.'
          : now.models > 0
            ? `Google Flow is off. The ${now.models === 1 ? 'model that was' : `${now.models} models that were`} set to it ${now.models === 1 ? 'is' : 'are'} made with ${now.models === 1 ? 'its' : 'their'} API again. Every take of ${now.models === 1 ? 'it' : 'them'} costs money now.`
            : 'Google Flow is off.',
        uniqueID: 'flow-switched',
      });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not switch Google Flow. Try again.'), type: 'error', uniqueID: 'flow-switched' });
      await load();
    }
  };
  const readBalance = async (k: Key) => {
    try {
      await manageRefreshBalance(k.id);
      await load();
    } catch (e) {
      showToast({ body: sentenceOf(e, `Could not read the balance of ${k.label}.`), type: 'error' });
    }
  };

  const allColumns: FitColumn<KeyRow>[] = [
    // The widths: every fixed column is as narrow as its header and its longest value, and the name of the key and
    // its status keep a least width. A name that is longer ends in three dots and shows whole under the pointer.
    // Counted to fit a window 1600 wide with the menu open. In a narrower window the columns that matter least give
    // way, in the turn `drop` says (the costs of all time first; the key, its status, its balance and the row's menu
    // never), and the row's menu stays at the right edge.
    { key: 'provider', header: 'API', min: 96, drop: 6, width: pixel(96), renderCell: (k) => providerName(k.provider) },
    {
      key: 'label',
      header: 'Key',
      min: 210,
      share: 3,
      width: proportional(3, { minWidth: 210 }),
      renderCell: (k) => (
        <VStack gap={0.5}>
          <HStack gap={2} vAlign="center">
            <Text weight="semibold" maxLines={1} display="block">
              {k.label}
            </Text>
            {k.is_default ? <Badge label="Default" /> : null}
          </HStack>
          <Text type="supporting" color="secondary">
            {maskedKey(k.key_last4)}
          </Text>
        </VStack>
      ),
    },
    {
      key: 'enabled',
      header: 'Status',
      min: 150,
      share: 2,
      width: proportional(2, { minWidth: 150 }),
      renderCell: (k) => (
        <HStack gap={2} vAlign="center">
          <StatusDot
            variant={!k.enabled ? 'neutral' : k.last_fault ? 'error' : 'success'}
            label={!k.enabled ? 'Off' : k.last_fault ? 'Fault' : 'On'}
          />
          <StackItem size="fill">
            <Text color={k.enabled ? undefined : 'secondary'}>{!k.enabled ? 'Off' : k.last_fault ? faultWords(k.last_fault) : 'On'}</Text>
          </StackItem>
        </HStack>
      ),
    },
    { key: 'in_flight', header: 'In use now', min: 112, drop: 4, width: pixel(112), align: 'end', renderCell: (k) => String(k.in_flight) },
    {
      key: 'balance_usd',
      header: 'Balance',
      min: 150,
      width: pixel(150),
      renderCell: (k) => (
        <HStack gap={2} vAlign="center">
          <VStack gap={0.5}>
            <Text textWrap="nowrap">
              {usd(k.balance_usd)}
            </Text>
            <Text type="supporting" color="secondary" textWrap="nowrap">
              {k.balance_at == null ? 'Not read yet' : ago(Math.floor(k.balance_at / 1000), Date.now())}
            </Text>
          </VStack>
          <Button
            label={`Read the balance of ${k.label} now`}
            isIconOnly
            variant="ghost"
            size="sm"
            icon={<Icon icon={RefreshIcon} />}
            clickAction={() => readBalance(k)}
          />
        </HStack>
      ),
    },
    { key: 'people', header: 'People', min: 80, drop: 3, width: pixel(80), align: 'end', renderCell: (k) => String(k.people) },
    // Today, this month and all time: the week sits on the Costs page.
    ...SPEND_COLUMNS.filter((c) => c.field !== 'spent_week_usd').map(
      (c): FitColumn<KeyRow> => ({
        key: c.field,
        header: c.label,
        min: c.field === 'spent_today_usd' ? 92 : 112,
        drop: c.field === 'spent_total_usd' ? 1 : c.field === 'spent_month_usd' ? 2 : 5,
        width: pixel(c.field === 'spent_today_usd' ? 92 : 112),
        align: 'end',
        renderCell: (k) => (
          <Text textWrap="nowrap">
            {usd(k[c.field])}
          </Text>
        ),
      }),
    ),
    {
      key: 'id',
      header: '',
      min: 64,
      width: pixel(64),
      align: 'end',
      renderCell: (k) => (
        <MoreMenu
          size="sm"
          label={`More for ${k.label}`}
          items={[
            ...(k.is_default || !k.enabled ? [] : [{ label: 'Make default', onClick: () => void change(k, { default: true }) }]),
            { label: 'Rename', onClick: () => setRenaming(k) },
            { label: 'Replace key', onClick: () => setReplacing(k) },
            { label: k.enabled ? 'Switch off' : 'Switch on', onClick: () => void change(k, { enabled: !k.enabled }) },
            { label: 'Remove', onClick: () => setRemoving(k) },
          ]}
        />
      ),
    },
  ];
  const columns = fitColumns(allColumns, room);

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <HStack gap={4} vAlign="center">
            <StackItem size="fill">
              <VStack gap={1}>
                <Heading level={1}>Keys</Heading>
                <Text color="secondary">
                  One API can have several keys. The load is spread over the keys that are switched on.
                </Text>
              </VStack>
            </StackItem>
            <Button label="Add key" variant="primary" icon={<Icon icon={AddIcon} />} onClick={() => setAdding(true)} />
          </HStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {problem ? (
            <EmptyState
              title="Could not load the keys"
              description={problem}
              actions={<Button label="Try again" variant="primary" onClick={() => void load()} />}
            />
          ) : keys === null ? (
            <VStack gap={3}>
              {[0, 1, 2].map((i) => (
                <Skeleton key={i} height={56} index={i} />
              ))}
            </VStack>
          ) : (
            <VStack gap={4}>
              {guardProblem ? (
                // every laptop's requests to an API go through the key guard: while it is not there, takes wait
                <Banner
                  status="warning"
                  title={guardProblem}
                  description={
                    guardSince
                      ? `A laptop first said so at ${clock(guardSince)}. No key is at fault: every request to an API goes through the key guard, so that no laptop ever holds a key.`
                      : 'Every request to an API goes through the key guard, so that no laptop ever holds a key.'
                  }
                  collapsible={false}
                />
              ) : null}
              {(keys.without_key ?? []).map((api) => (
                // an API whose last key was removed or switched off: said plainly, because every model of it stops
                <Banner
                  key={api}
                  status="warning"
                  title={`Nothing can be made with ${providerName(api)} now`}
                  description={`No key of ${providerName(api)} is switched on. Add a key or switch one on to make with it again.`}
                  collapsible={false}
                />
              ))}
              {/* measured, so the table knows how much room it has; the row's menu is pinned to the right edge */}
              <VStack ref={roomRef} className="tv-fit-table">
                <Table
                  data={keys.keys as KeyRow[]}
                  columns={columns}
                  idKey="id"
                  hasHover
                  plugins={{ sticky: stickyMenu }}
                  emptyState={<EmptyState title="No keys yet" description="Add the first key of an API to start making." isCompact />}
                />
              </VStack>
              {flow ? (
                <>
                  <Divider />
                  <VStack gap={3} maxWidth={860}>
                    <VStack gap={1}>
                      <Heading level={2}>Google Flow</Heading>
                      <Text color="secondary">
                        A way of making that needs no key. Some models (Omni 1.1 Flash, the Nano Banana models, Veo 3.1) can be made with Google Flow instead of an API. Veo 3.1 is always made as Veo 3.1 - Lite [Lower Priority] there.
                      </Text>
                    </VStack>
                    <Switch
                      label="The team can make with Google Flow"
                      description="Google Flow has no key and costs nothing in dollars: a cost of 0 is recorded. Each person makes in their own Chrome, signed in to the company's Google account. Everyone uses that one account, so its credits, its daily limits and its pauses are shared by the whole team."
                      value={flow.enabled}
                      // switching it off sends its models back to the paid API: asked first
                      changeAction={(isOn) => (isOn ? switchFlow(true) : askFlowOff())}
                    />
                    <HStack gap={3} vAlign="center" wrap="wrap">
                      <StatusDot variant={flow.enabled ? 'success' : 'neutral'} label={flow.enabled ? 'On' : 'Off'} />
                      <Text color="secondary">
                        {flow.enabled
                          ? `${flow.models === 0 ? 'No model is' : flow.models === 1 ? '1 model is' : `${flow.models} models are`} set to Google Flow. ${flow.in_hand === 0 ? 'Nothing is' : flow.in_hand === 1 ? '1 take is' : `${flow.in_hand} takes are`} being made with it now.`
                          : 'Off: every model is made with its API.'}
                      </Text>
                      <Button label="Choose the models" size="sm" onClick={() => go('models')} />
                    </HStack>
                    <Text type="supporting" color="secondary">
                      Each person sets it up once on their own laptop, under Settings, Google Flow: the Chrome extension and the sign-in to Google Flow with the company's Google account. Give them that account.
                    </Text>
                  </VStack>
                </>
              ) : null}
            </VStack>
          )}
          {offAsk ? (
            <FlowOffAsk
              models={offAsk}
              onKeep={() => setOffAsk(null)}
              onOff={() => {
                setOffAsk(null);
                void switchFlow(false);
              }}
            />
          ) : null}
          {adding ? (
            <AddKey
              providers={keys?.providers ?? []}
              onClose={() => setAdding(false)}
              onDone={() => {
                setAdding(false);
                void load();
              }}
            />
          ) : null}
          {renaming ? (
            <RenameKey
              target={renaming}
              onClose={() => setRenaming(null)}
              onDone={() => {
                setRenaming(null);
                void load();
              }}
            />
          ) : null}
          <RemoveKey target={removing} onClose={() => setRemoving(null)} onDone={() => void load()} />
          {replacing ? (
            <ReplaceKey
              target={replacing}
              onClose={() => setReplacing(null)}
              onDone={() => {
                setReplacing(null);
                void load();
              }}
            />
          ) : null}
        </LayoutContent>
      }
    />
  );
}
