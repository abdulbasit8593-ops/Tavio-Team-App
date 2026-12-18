// The update that cannot be put off. The owner says "everyone must be on version X or newer by a moment". Until then
// an app on an older version shows one line that does not go away (`DeadlineLine`, in the frame's banner place); once
// the moment has passed the whole app is covered by one page (`UpdatePage`) that gets the new version, installs it and
// restarts by itself. The server refuses the older version from that moment on, so nothing is lost by not going on.
import { clock } from '../lib/format';
import { useEffect, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Center } from '@astryxdesign/core/Center';
import { Heading } from '@astryxdesign/core/Heading';
import { ProgressBar } from '@astryxdesign/core/ProgressBar';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { create } from 'zustand';
import type { AppInfo } from '../lib/ipc';
import { sentenceOf } from '../lib/manage';
import { isOlder, onUpdateProgress, relaunch, updateDeadline, updateDeadlineClear, updateNow } from '../lib/updates';
import type { Deadline, UpdateProgress } from '../lib/updates';
import { useSession } from '../state/session';

/** How often an open app asks the server for the deadline: a new one shows within this time, without a restart. */
const READ_EVERY = 30_000;
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

interface DeadlineState {
  /** What the server said last; null until the first answer. */
  read: Deadline | null;
  /** The server's clock minus this computer's when `read` came: the countdown is right on a wrong clock too. */
  skew: number;
  /** The update is being fetched or installed. */
  isUpdating: boolean;
  progress: UpdateProgress | null;
  /** Why the update stopped, in one sentence. */
  problem: string | null;
  /** Takes an answer of the server (a read, or the owner's own change). */
  take(read: Deadline): void;
  refresh(): Promise<void>;
  /** Gets the new version when it is not here yet, then installs it; the app closes and opens again. */
  update(): Promise<void>;
}

export const useDeadline = create<DeadlineState>((set, get) => ({
  read: null,
  skew: 0,
  isUpdating: false,
  progress: null,
  problem: null,
  take(read) {
    const before = get().read;
    // another deadline (or none): what stopped an update under the old one is not said any more
    const isAnother = before !== null && (before.deadline !== read.deadline || before.min_version !== read.min_version);
    set({ read, skew: read.now - Date.now(), ...(isAnother ? { problem: null } : {}) });
  },
  async refresh() {
    try {
      get().take(await updateDeadline());
    } catch {
      // no answer (offline, or signed out meanwhile): what was read last stands
    }
  },
  async update() {
    if (get().isUpdating) return;
    set({ isUpdating: true, problem: null, progress: { step: 'checking', done: 0, total: null } });
    try {
      await updateNow();
      // on Windows the installer has closed the app by now; elsewhere the app restarts itself
      await relaunch();
    } catch (e) {
      set({ problem: sentenceOf(e, 'The new version could not be installed. Try again.') });
    } finally {
      set({ isUpdating: false, progress: null });
    }
  },
}));

/** Reads the deadline now and every half minute, and follows the update's progress. Returns the function that stops. */
export function followDeadline(): () => void {
  void useDeadline.getState().refresh();
  const timer = window.setInterval(() => void useDeadline.getState().refresh(), READ_EVERY);
  let stop: (() => void) | undefined;
  let live = true;
  void onUpdateProgress((progress) => {
    if (useDeadline.getState().isUpdating) useDeadline.setState({ progress });
  }).then((un) => {
    if (live) stop = un;
    else un();
  });
  return () => {
    live = false;
    window.clearInterval(timer);
    stop?.();
  };
}

/** Whether the app on `version` must update, by when, and the milliseconds left (0 or less: the deadline has passed). */
export function useStanding(version: string): { needed: boolean; deadline: number | null; left: number | null; min: string | null } {
  const read = useDeadline((s) => s.read);
  const skew = useDeadline((s) => s.skew);
  const min = read?.min_version ?? null;
  const deadline = min !== null && read?.deadline != null && isOlder(version, min) ? read.deadline : null;
  const [now, setNow] = useState(() => Date.now());
  const left = deadline === null ? null : deadline - (now + skew);
  // every second in the last hour (the countdown, and the page that covers the app on time), else three times a minute
  const isClose = left !== null && left <= HOUR + MINUTE;
  useEffect(() => {
    if (deadline === null) return undefined;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), isClose ? 1000 : 20_000);
    return () => window.clearInterval(timer);
  }, [deadline, isClose]);
  return { needed: deadline !== null, deadline, left, min };
}

/**
 * A moment as "Mon 30 Nov, 6:00 PM", or "today, 6:00 PM". The time of day is written one way in the whole app, the
 * way of `clock` (lib/format.ts).
 */
export function dayTime(ms: number): string {
  const at = new Date(ms);
  const time = clock(Math.floor(ms / 1000));
  if (at.toDateString() === new Date().toDateString()) return `today, ${time}`;
  return `${at.toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })}, ${time}`;
}

/** "Update by Mon 30 Nov, 6:00 PM." and, in the last hour, how long is left. */
function lineWords(deadline: number, left: number): string {
  if (left > HOUR) return `Update by ${dayTime(deadline)}.`;
  const seconds = Math.max(0, Math.ceil(left / 1000));
  if (seconds > 5 * 60) return `Update by ${dayTime(deadline)}: ${Math.ceil(seconds / 60)} minutes left.`;
  return `Update by ${dayTime(deadline)}: ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')} left.`;
}

/** What the update is doing, in a sentence. */
function stepWords(progress: UpdateProgress | null): string {
  switch (progress?.step) {
    case 'downloading':
      return progress.total ? `Getting the new version: ${Math.min(100, Math.round((progress.done / progress.total) * 100))}%` : 'Getting the new version.';
    case 'saving':
      return 'Finishing what is being saved.';
    case 'installing':
      return 'Installing. The app closes and opens again.';
    default:
      return 'Looking for the new version on the team server.';
  }
}

/** The line that does not go away while this app is on an older version than the deadline asks for. */
export function DeadlineLine({ version }: { version: string }) {
  const { needed, deadline, left } = useStanding(version);
  const isUpdating = useDeadline((s) => s.isUpdating);
  const progress = useDeadline((s) => s.progress);
  const problem = useDeadline((s) => s.problem);
  const update = useDeadline((s) => s.update);
  if (!needed || deadline === null || left === null) return null;
  return (
    <Banner
      status="warning"
      container="section"
      title={`${lineWords(deadline, left)} Your work is saved.`}
      description={isUpdating ? stepWords(progress) : (problem ?? undefined)}
      collapsible={false}
      endContent={<Button label="Restart and update now" size="sm" variant="primary" isLoading={isUpdating} clickAction={update} />}
    />
  );
}

/** Whether the line shows now (the frame gives it room only then). */
export function useDeadlineLine(version: string): boolean {
  return useStanding(version).needed;
}

/** Whether the deadline has passed for this app: the page below then covers everything. */
export function useDeadlinePassed(version: string): boolean {
  const { needed, left } = useStanding(version);
  return needed && left !== null && left <= 0;
}

/**
 * The page that covers the app once the deadline has passed: it says so, gets the new version when it is not here
 * yet (showing how far it is), lets what is being saved finish, installs and restarts, all by itself. When it cannot,
 * it stays, says what is wrong in one sentence and offers "Try again".
 */
export function UpdatePage({ info }: { info: AppInfo }) {
  const { min } = useStanding(info.version);
  const isUpdating = useDeadline((s) => s.isUpdating);
  const progress = useDeadline((s) => s.progress);
  const problem = useDeadline((s) => s.problem);
  const update = useDeadline((s) => s.update);
  const take = useDeadline((s) => s.take);
  const isOwner = useSession((s) => s.auth?.user?.role === 'admin');
  const signOut = useSession((s) => s.signOut);
  const [clearProblem, setClearProblem] = useState<string | null>(null);

  // It starts by itself, once: nobody has to press anything.
  useEffect(() => {
    void update();
  }, [update]);

  const clear = async () => {
    setClearProblem(null);
    try {
      take(await updateDeadlineClear());
    } catch (e) {
      setClearProblem(sentenceOf(e, 'Could not clear the deadline. Try again.'));
    }
  };

  const downloading = progress?.step === 'downloading' && progress.total ? progress : null;
  return (
    <Center height="100%" padding={6}>
      <Card padding={8} width={560} maxWidth="100%">
        <VStack gap={5}>
          <VStack gap={2}>
            <Heading level={1}>This version is too old to go on</Heading>
            <Text color="secondary">
              {`The app restarts to update${min ? ` to version ${min}` : ''}. Your work is saved, and what you were sending goes out after the update.`}
            </Text>
          </VStack>
          {problem && !isUpdating ? (
            <Banner
              status="error"
              title="The update did not start"
              description={problem}
              collapsible={false}
              endContent={<Button label="Try again" variant="primary" size="sm" clickAction={update} />}
            />
          ) : (
            <VStack gap={2}>
              <ProgressBar
                label={stepWords(progress)}
                isLabelHidden
                isIndeterminate={downloading === null}
                value={downloading ? downloading.done : 0}
                max={downloading?.total ?? 100}
              />
              <Text type="supporting" color="secondary">
                {stepWords(progress)}
              </Text>
            </VStack>
          )}
          <VStack gap={2}>
            {isOwner ? (
              <Text type="supporting" color="secondary">
                You are the owner: clearing the deadline lets everyone go on working on this version.
              </Text>
            ) : null}
            {clearProblem ? (
              <Text type="supporting" color="secondary">
                {clearProblem}
              </Text>
            ) : null}
            <HStack gap={2}>
              {isOwner ? <Button label="Clear the deadline" size="sm" clickAction={clear} /> : null}
              <Button label="Sign out" size="sm" variant="ghost" clickAction={signOut} />
            </HStack>
          </VStack>
        </VStack>
      </Card>
    </Center>
  );
}
