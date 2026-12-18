// The owner's part of Settings, "Updates": the newest version the team server offers, and the update deadline
// ("everyone must be on this version or newer by a day and a time") with a way to set, change and clear it.
import { useEffect, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { DateTimeInput } from '@astryxdesign/core/DateTimeInput';
import type { ISODateTimeString } from '@astryxdesign/core/DateTimeInput';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { sentenceOf } from '../../lib/manage';
import { updateDeadlineClear, updateDeadlineManage, updateDeadlineSet } from '../../lib/updates';
import type { Deadline } from '../../lib/updates';
import { dayTime, useDeadline } from '../updateDeadline';

/** A moment as the date and time field writes it: this computer's own time, `2026-11-30T18:00`. */
function fieldValue(ms: number): ISODateTimeString {
  const at = new Date(ms);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}T${two(at.getHours())}:${two(at.getMinutes())}` as ISODateTimeString;
}

export function UpdatesPart() {
  const [state, setState] = useState<Deadline | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [when, setWhen] = useState<ISODateTimeString | undefined>(undefined);
  const showToast = useToast();
  // every part of this app that shows the deadline follows the owner's change at once
  const take = useDeadline((s) => s.take);

  useEffect(() => {
    let live = true;
    updateDeadlineManage().then(
      (read) => {
        if (!live) return;
        setState(read);
        if (read.deadline !== null) setWhen(fieldValue(read.deadline));
      },
      (e) => {
        if (live) setProblem(sentenceOf(e, 'Could not read the update deadline.'));
      },
    );
    return () => {
      live = false;
    };
  }, []);

  const changed = (next: Deadline, said: string) => {
    setState(next);
    take(next);
    showToast({ body: said, uniqueID: 'update-deadline' });
  };
  const save = async () => {
    if (!when) return;
    try {
      const next = await updateDeadlineSet(null, new Date(when).getTime());
      changed(next, `Set: everyone must be on version ${next.min_version} or newer by ${next.deadline === null ? 'then' : dayTime(next.deadline)}.`);
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not set the deadline.'), type: 'error', uniqueID: 'update-deadline' });
    }
  };
  const clear = async () => {
    try {
      changed(await updateDeadlineClear(), 'The deadline is cleared. Nobody is made to update.');
      setWhen(undefined);
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not clear the deadline.'), type: 'error', uniqueID: 'update-deadline' });
    }
  };

  if (problem) return <Text color="secondary">{problem}</Text>;
  if (!state) return <Skeleton height={96} />;
  const isSet = state.min_version !== null && state.deadline !== null;
  const hasPassed = state.deadline !== null && state.deadline <= state.now;
  // "Set by Olivia on Mon 30 Nov, 18:00", but "Set by Olivia today, 18:00"
  const setAt = state.set_at ? dayTime(state.set_at) : '';
  const who = state.set_by ? ` Set by ${state.set_by}${setAt === '' ? '' : setAt.startsWith('today') ? ` ${setAt}` : ` on ${setAt}`}.` : '';
  return (
    <VStack gap={4}>
      <Text>
        {state.newest
          ? `The newest version on the team server is ${state.newest}.`
          : 'The team server has no new version to offer yet, so there is nothing to set a deadline for.'}
      </Text>
      {isSet && state.deadline !== null ? (
        <Banner
          status={hasPassed ? 'warning' : 'info'}
          title={`Everyone must be on version ${state.min_version} or newer by ${dayTime(state.deadline)}.`}
          description={`${hasPassed ? 'That time has passed: the team server refuses older versions now.' : 'Until then every older app shows "Update by ..." and can update at once.'}${who}`}
          collapsible={false}
        />
      ) : (
        <Text color="secondary">No deadline is set. Everyone gets a new version at their next start, whenever that is.</Text>
      )}
      {state.newest || isSet ? (
        <HStack gap={2} vAlign="end" wrap="wrap">
          {state.newest ? (
            <StackItem size="fill">
              <DateTimeInput
                label={`Everyone on version ${state.newest} or newer by`}
                value={when}
                onChange={setWhen}
                min={fieldValue(Date.now())}
                hourFormat="24h"
              />
            </StackItem>
          ) : null}
          {state.newest ? (
            <Button label={isSet ? 'Change the deadline' : 'Set the deadline'} variant="primary" isDisabled={!when} clickAction={save} />
          ) : null}
          {isSet ? <Button label="Clear the deadline" clickAction={clear} /> : null}
        </HStack>
      ) : null}
      <Text type="supporting" color="secondary">
        When the time comes, an app that is still open on an older version says so, updates and restarts by itself, and
        the team server refuses older versions from then on. Clearing the deadline lets everyone work again.
      </Text>
    </VStack>
  );
}
