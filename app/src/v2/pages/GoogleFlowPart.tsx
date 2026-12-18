// Settings > Google Flow. Every person has it: it is about their own laptop and their own Chrome, signed in to the
// company's Google account (one account for the whole team; a manager gives it out). Some models are made with Google Flow instead of an API; a small helper program, which the app starts
// hidden, does the work in the person's Chrome through the app's own Chrome extension.
//
// The part does not start anything by being looked at: the helper starts when the person presses "Open Google Flow
// settings" (or when a take needs it), because starting it opens a Google Flow window in Chrome.
import { clock } from '../../lib/format';
import { useCallback, useEffect, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Divider } from '@astryxdesign/core/Divider';
import { Heading } from '@astryxdesign/core/Heading';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { flowAct, flowExtensionFolder, flowOpen, flowSettings, flowSettingsSet, flowState } from '../../lib/flow';
import type { FlowRule, FlowSettings, FlowView } from '../../lib/flow';
import { listen } from '../../lib/invoke';
import { sentenceOf } from '../../lib/manage';

/** The steps to put the extension into Chrome, once per computer. `{folder}` is the folder shown under them. */
const STEPS: readonly string[] = [
  'Open Google Chrome.',
  'Click in the address bar, type chrome://extensions and press Enter.',
  'At the top right, switch "Developer mode" on.',
  'At the top left, click "Load unpacked".',
  'Pick the folder shown below and click "Select Folder".',
  '"Tavio Generator: Google Flow" is in the list now. Its switch must be on (blue).',
  'Click the puzzle piece beside the address bar, then the pin beside "Tavio Generator: Google Flow".',
  'A new Chrome window opens with Google Flow within a few seconds. This is the Flow window.',
  'If it shows Google Flow\'s public page, click "Create with Google Flow" there.',
  "Sign in to Google Flow with the company's Google account. Ask a manager for it.",
];

const RULE_NAME: Record<FlowRule['action'], string> = {
  wait: 'Wait for me',
  pause: 'Pause, then go on by itself',
  refresh: 'Reload the Flow window and go on',
};
const MINUTES = [5, 10, 15, 30, 60];

/** One rule: what the app does when Google Flow answers with a warning. */
function Rule({ title, rule, save }: { title: string; rule: FlowRule; save(next: FlowRule): Promise<void> }) {
  return (
    <HStack gap={3} vAlign="end" wrap="wrap">
      <Selector
        label={title}
        width={300}
        options={(['wait', 'pause', 'refresh'] as const).map((a) => ({ value: a, label: RULE_NAME[a] }))}
        value={rule.action}
        changeAction={(v) => save({ ...rule, action: v === 'pause' || v === 'refresh' ? v : 'wait' })}
      />
      {rule.action === 'pause' ? (
        <Selector
          label="For how long"
          width={150}
          options={MINUTES.map((m) => ({ value: String(m), label: `${m} minutes` }))}
          value={String(MINUTES.includes(rule.minutes) ? rule.minutes : 15)}
          changeAction={(v) => save({ ...rule, minutes: Number(v ?? 15) })}
        />
      ) : null}
    </HStack>
  );
}

/** A status line: a dot and one sentence. */
function Line({ ok, text }: { ok: boolean | null; text: string }) {
  return (
    <HStack gap={2} vAlign="center">
      <StatusDot variant={ok === null ? 'neutral' : ok ? 'success' : 'warning'} label={ok === null ? 'Not known yet' : ok ? 'Good' : 'Needs you'} />
      <Text>{text}</Text>
    </HStack>
  );
}

export function GoogleFlowPart() {
  const [view, setView] = useState<FlowView | null>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [rules, setRules] = useState<FlowSettings | null>(null);
  const showToast = useToast();

  // what is known now, without starting anything; a helper that already runs shows its state at once
  const read = useCallback(async () => {
    try {
      const now = await flowState(true);
      setView((before) => ({ ...now, extension_dir: before?.extension_dir, extension_problem: before?.extension_problem }));
      if (now.running) setIsOpen(true);
    } catch (e) {
      console.error('reading Google Flow failed', e);
    }
  }, []);
  useEffect(() => {
    void read();
    let stop: (() => void) | undefined;
    let gone = false;
    void listen('flow-changed', () => void read()).then((un) => (gone ? un() : (stop = un)));
    return () => {
      gone = true;
      stop?.();
    };
  }, [read]);

  // the person asked for the settings: the helper is started (hidden) and the extension's folder is made ready
  const open = async () => {
    try {
      const now = await flowOpen();
      setView(now);
      setIsOpen(true);
      if (now.running) setRules(await flowSettings());
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Google Flow could not be opened. Try again.'), type: 'error', uniqueID: 'flow' });
    }
  };
  // a helper that was running already: the folder and the rules are read once
  const running = view?.running === true;
  useEffect(() => {
    if (isOpen && running && view?.extension_dir === undefined && view?.extension_problem === undefined) void open();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, running]);

  const act = (action: 'resume' | 'pause' | 'wait' | 'show' | 'check', minutes?: number) => async () => {
    try {
      const did = await flowAct(action, minutes);
      if (action !== 'show') showToast({ body: did, uniqueID: 'flow' });
      await read();
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Google Flow did not answer. Try again.'), type: 'error', uniqueID: 'flow' });
    }
  };
  const saveRule = (name: 'flow49' | 'flow50') => async (next: FlowRule) => {
    try {
      setRules(await flowSettingsSet({ [name]: next }));
      showToast({ body: 'Saved.', uniqueID: 'flow-rule' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not save that. Try again.'), type: 'error', uniqueID: 'flow-rule' });
    }
  };
  const copyFolder = async () => {
    if (!view?.extension_dir) return;
    await navigator.clipboard.writeText(view.extension_dir);
    showToast({ body: 'The folder is copied.', uniqueID: 'flow-folder' });
  };
  const openFolder = async () => {
    try {
      await flowExtensionFolder();
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not open the folder.'), type: 'error', uniqueID: 'flow-folder' });
    }
  };

  if (view === null) return <Skeleton height={96} />;
  const intro = (
    <Text color="secondary">
      Some models are made with Google Flow instead of an API: in your own Google Chrome, signed in to the company's Google account. Everyone on the team uses that one account, so its daily limits and its
      pauses are shared by the whole team. A small helper program of this app does the work in Chrome. You set it up once on this laptop.
    </Text>
  );
  if (!isOpen) {
    return (
      <VStack gap={4}>
        {intro}
        {!view.installed ? (
          <Banner status="warning" title="A part of the app is missing" description="The Google Flow helper was not found beside the app. Installing the app again brings it back." collapsible={false} />
        ) : null}
        <HStack gap={3} vAlign="center" wrap="wrap">
          <Button label="Open Google Flow settings" variant="primary" isDisabled={!view.installed} clickAction={open} />
          <Text type="supporting" color="secondary">
            This starts the helper and opens a Google Flow window in Chrome.
          </Text>
        </HStack>
      </VStack>
    );
  }

  const st = view.status;
  const queue = st?.queue;
  const account = st?.account?.email ?? st?.account?.name ?? null;
  const until = queue?.until ? clock(Math.floor(new Date(queue.until).getTime() / 1000)) : null;
  return (
    <VStack gap={5}>
      {intro}
      <VStack gap={2} id="flow-status">
        <Line ok={view.running} text={view.running ? 'The helper is running.' : (view.problem ?? 'The helper is not running.')} />
        {view.running ? (
          <>
            <Line
              ok={st?.chrome_connected === true}
              text={st?.chrome_connected ? 'Chrome is connected.' : 'Chrome is not connected. Open Google Chrome. If the extension is not in Chrome yet, follow the steps below.'}
            />
            <Line
              ok={st?.signed_in ?? null}
              text={
                st?.signed_in === true
                  ? account
                    ? `Signed in to Google Flow as ${account}.`
                    : 'Signed in to Google Flow.'
                  : st?.signed_in === false
                    ? "Nobody is signed in to Google Flow. Sign in with the company's Google account in the Flow window. Ask a manager for it."
                    : 'Looking who is signed in to Google Flow.'
              }
            />
            <Line
              ok={queue?.paused ? false : true}
              text={
                queue?.paused
                  ? (queue.text ?? `The queue is paused${until ? ` until ${until}` : ''}.`)
                  : `The queue is running. ${queue?.queued ?? 0} waiting, ${queue?.running ?? 0} being made.`
              }
            />
          </>
        ) : null}
      </VStack>
      <HStack gap={2} wrap="wrap">
        {!view.running ? <Button label="Try again" variant="primary" clickAction={open} /> : null}
        {view.running && queue?.paused && (queue.actions ?? []).includes('resume') ? <Button label="Resume" variant="primary" clickAction={act('resume')} /> : null}
        {view.running && queue?.paused && queue.needs_you && (queue.actions ?? []).includes('pause') ? <Button label="Wait 15 minutes" clickAction={act('pause', 15)} /> : null}
        {view.running && st?.chrome_connected ? <Button label="Show the Flow window" clickAction={act('show')} /> : null}
        {view.running ? <Button label="Look again" variant="ghost" clickAction={act('check')} /> : null}
      </HStack>
      <Banner
        status="info"
        title="Chrome shows a yellow bar. That is normal."
        description={
          'The bar says "Tavio Generator: Google Flow started debugging this browser". Do not press Cancel on it. Keep the Flow window open: it can sit behind other windows, but do not minimize it. If Cancel was pressed, click the extension\'s button in Chrome and press Reconnect.'
        }
        collapsible={false}
      />
      <Divider />
      <VStack gap={3}>
        <VStack gap={1}>
          <Heading level={3}>Put the extension into Chrome</Heading>
          <Text type="supporting" color="secondary">
            You do this once on this computer. It takes about 2 minutes.
          </Text>
        </VStack>
        <VStack gap={1}>
          {STEPS.map((step, i) => (
            <Text key={step}>{`${i + 1}. ${step}`}</Text>
          ))}
        </VStack>
        {view.extension_dir ? (
          <VStack gap={2}>
            <Text type="supporting" color="secondary">
              The folder of the extension (keep it; Chrome loads the extension from it, and an update of this app keeps it up to date):
            </Text>
            <Card variant="muted" padding={3}>
              <Text type="code" wordBreak="break-all" id="flow-folder">
                {view.extension_dir}
              </Text>
            </Card>
            <HStack gap={2}>
              <Button label="Open the folder" size="sm" clickAction={openFolder} />
              <Button label="Copy the folder" size="sm" variant="ghost" clickAction={copyFolder} />
            </HStack>
          </VStack>
        ) : view.extension_problem ? (
          <Text color="secondary">{view.extension_problem}</Text>
        ) : null}
        <Text type="supporting" color="secondary">
          You never type a password into this app. Signing in, and any check Google asks for, is done by you in Chrome.
        </Text>
      </VStack>
      {rules ? (
        <>
          <Divider />
          <VStack gap={3}>
            <VStack gap={1}>
              <Heading level={3}>When Google Flow gives a warning</Heading>
              <Text type="supporting" color="secondary">
                Sometimes Google Flow answers with a warning instead of making. Your takes wait meanwhile; nothing is lost. The warning is for the company's account, so it can come from anyone's work.
              </Text>
            </VStack>
            <Rule title={'When it says "unusual activity"'} rule={rules.settings.flow49} save={saveRule('flow49')} />
            <Rule title={'When it says "too much traffic"'} rule={rules.settings.flow50} save={saveRule('flow50')} />
          </VStack>
        </>
      ) : null}
    </VStack>
  );
}
