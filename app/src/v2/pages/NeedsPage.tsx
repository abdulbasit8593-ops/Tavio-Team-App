// Needs you: everything that waits for this person's click, the most urgent first. One row is one plain sentence
// with one main button, which does the thing or opens the place where it is done. The list itself is put together in
// `needs.ts` (the bell in the left menu counts the same rows).
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { List, ListItem } from '@astryxdesign/core/List';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { Sym } from '../../ui/Sym';
import checkCircle from '@material-symbols/svg-400/rounded/check_circle.svg?raw';
import cloud from '@material-symbols/svg-400/rounded/cloud.svg?raw';
import cloudUpload from '@material-symbols/svg-400/rounded/cloud_upload.svg?raw';
import computer from '@material-symbols/svg-400/rounded/computer.svg?raw';
import key from '@material-symbols/svg-400/rounded/key.svg?raw';
import memory from '@material-symbols/svg-400/rounded/memory.svg?raw';
import schedule from '@material-symbols/svg-400/rounded/schedule.svg?raw';
import update from '@material-symbols/svg-400/rounded/update.svg?raw';
import warning from '@material-symbols/svg-400/rounded/warning.svg?raw';
import movieEdit from '@material-symbols/svg-400/rounded/movie_edit.svg?raw';
import { driveSend, useDrive } from '../../lib/drive';
import { flowAct } from '../../lib/flow';
import type { AppInfo } from '../../lib/ipc';
import { sentenceOf } from '../../lib/manage';
import type { HistoryRow } from '../../lib/oversight';
import { useNav } from '../nav';
import { hideNeed, refreshNeeds, useNeeds } from '../needs';
import type { Need, NeedKind } from '../needs';
import { useDeadline } from '../updateDeadline';
import { GiveUpAsk } from './GiveUp';

/** One Google icon for each kind of row. */
const ICON: Record<NeedKind, string> = {
  update,
  'no-key': key,
  key,
  model: memory,
  drive: cloud,
  waiting: schedule,
  failed: warning,
  send: cloudUpload,
  stuck: computer,
  flow: movieEdit,
};

/**
 * The rows start at the page's left edge, under the heading, and are never wider than this (px): in a very wide window
 * a row's button stays near its sentence.
 */
const ROWS_WIDTH = 980;

/** What "Hide" says under the pointer, for the rows that have it. */
const HIDE_TIP: Partial<Record<NeedKind, string>> = {
  failed: 'Put this away until another take fails in this project',
  send: 'Put this away until this send changes',
};

export function NeedsPage({ info }: { info: AppInfo }) {
  const { rows, isReady, problem } = useNeeds(info.version);
  const go = useNav((s) => s.go);
  const openProject = useNav((s) => s.openProject);
  const update = useDeadline((s) => s.update);
  const isUpdating = useDeadline((s) => s.isUpdating);
  const showToast = useToast();
  // the take "Give up on it" was pressed for: the question is open while it is set
  const [givingUp, setGivingUp] = useState<HistoryRow | null>(null);

  // what the team server knows is read again each time the page opens
  useEffect(() => refreshNeeds(), []);

  const open = async (id: number) => {
    try {
      await openProject(id);
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not open the project. Try again.'), type: 'error', uniqueID: 'needs' });
    }
  };
  // what the send window's own button does: the send goes on from where it stopped
  const goOn = async (id: number) => {
    try {
      useDrive.getState().setSend(await driveSend(id));
      showToast({ body: 'The send goes on. The top of the project shows how far it is.', uniqueID: 'needs' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'The send could not start. Try again.'), type: 'error', uniqueID: 'needs' });
    }
  };

  // a button of a Google Flow row: the helper does it and says what it did
  const flowDo = async (action: 'resume' | 'pause' | 'show', minutes?: number) => {
    try {
      const did = await flowAct(action, minutes);
      if (action !== 'show') showToast({ body: did, uniqueID: 'needs' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Google Flow did not answer. Try again.'), type: 'error', uniqueID: 'needs' });
    }
  };

  /** The one main button of a row. */
  const button = (n: Need): ReactNode => {
    switch (n.kind) {
      case 'flow':
        // the buttons the helper offers now; "Show the Flow window" brings Chrome's Flow window to the front
        return (
          <HStack gap={2} vAlign="center">
            {n.flow?.canPause ? <Button label="Wait 15 minutes" variant="ghost" size="sm" tooltip="Pause for 15 minutes, then go on by itself" clickAction={() => flowDo('pause', 15)} /> : null}
            {n.flow?.canShow ? <Button label="Show the Flow window" variant={n.flow.canResume ? 'ghost' : 'primary'} size="sm" clickAction={() => flowDo('show')} /> : null}
            {n.flow?.canResume ? <Button label="Resume" variant="primary" size="sm" clickAction={() => flowDo('resume')} /> : null}
            {!n.flow?.canShow && !n.flow?.canResume ? <Button label="Open Settings" variant="primary" size="sm" onClick={() => go('settings')} /> : null}
          </HStack>
        );
      case 'update':
        return <Button label="Update now" variant="primary" size="sm" isLoading={isUpdating} clickAction={update} />;
      case 'no-key':
      case 'key':
        return <Button label="Open Keys" variant="primary" size="sm" onClick={() => go('keys')} />;
      case 'model':
        return <Button label="Open Models and APIs" variant="primary" size="sm" onClick={() => go('models')} />;
      case 'drive':
        return <Button label="Open Settings" variant="primary" size="sm" onClick={() => go('settings')} />;
      case 'send':
        return <Button label="Go on" variant="primary" size="sm" clickAction={() => goOn(n.project?.id ?? 0)} />;
      case 'stuck':
        return <Button label="Give up on it" variant="primary" size="sm" onClick={() => setGivingUp(n.take ?? null)} />;
      default:
        return <Button label="Open the project" variant="primary" size="sm" clickAction={() => open(n.project?.id ?? 0)} />;
    }
  };

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={1}>
            <Heading level={1}>Needs you</Heading>
            <Text color="secondary">Everything that waits for your click, the most urgent first.</Text>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          <VStack gap={4}>
          {!isReady ? (
            <VStack gap={3} maxWidth={ROWS_WIDTH}>
              {[0, 1, 2].map((i) => (
                <Skeleton key={i} height={56} index={i} />
              ))}
            </VStack>
          ) : rows.length === 0 ? (
            // in the middle of the page's width, as the other pages show theirs
            <EmptyState
              title="Nothing needs you right now."
              description="When something waits for your click, it is listed here and the bell in the menu counts it."
              icon={<Sym svg={checkCircle} size={24} className="text-secondary" />}
            />
          ) : (
            <VStack maxWidth={ROWS_WIDTH}>
            <List hasDividers edge="flush">
              {rows.map((n) => (
                <ListItem
                  key={n.id}
                  itemKey={n.id}
                  align="center"
                  startContent={<Sym svg={ICON[n.kind]} size={20} className={n.kind === 'failed' ? 'text-warning' : 'text-secondary'} />}
                  label={<Text weight="semibold">{n.text}</Text>}
                  description={
                    n.detail ? (
                      <Text type="supporting" color="secondary">
                        {n.detail}
                      </Text>
                    ) : undefined
                  }
                  endContent={
                    <HStack gap={2} vAlign="center">
                      {n.hide ? (
                        <Button label="Hide" variant="ghost" size="sm" tooltip={HIDE_TIP[n.kind]} onClick={() => (n.hide ? hideNeed(n.hide) : undefined)} />
                      ) : null}
                      {button(n)}
                    </HStack>
                  }
                />
              ))}
            </List>
            </VStack>
          )}
          {isReady && problem ? (
            <Text type="supporting" color="secondary">
              {`The team's part of this list could not be read just now (${problem.replace(/\.$/, '')}). It is read again every minute.`}
            </Text>
          ) : null}
          </VStack>
          <GiveUpAsk take={givingUp} onClose={() => setGivingUp(null)} onDone={refreshNeeds} />
        </LayoutContent>
      }
    />
  );
}
