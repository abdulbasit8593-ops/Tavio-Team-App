// "Send to Drive" on a project, and "Open the Drive folder". The button is there for a project that has full files of
// this person on this laptop. A press says first how many files and how big, then the app core sends every full file
// of the project that this laptop has and the team's Google Drive does not, into the folder
// `Tavio Generator/<project name>` there. One line shows how far it is, and it can be stopped; it goes on by itself
// after a break in the connection and after the app was closed and opened. Nobody signs in to Google for this: the
// team's Drive is the company's one account, which the owner connected once in Settings. While it is not connected,
// the window says so and nothing is sent.
import { useEffect, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { ProgressBar } from '@astryxdesign/core/ProgressBar';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { drivePlan, driveSend, driveShare, driveShareOf, driveStop, filesWords, openInDrive, sendLine, sendPercent, sizeWords, useDrive, useLinkOpens } from '../../lib/drive';
import type { DriveFolder, DrivePlan } from '../../lib/drive';
import type { ProjectCard } from '../../lib/ipc';
import { canManage, sentenceOf } from '../../lib/manage';
import { useSession } from '../../state/session';
import { useUi } from '../../state/ui';
import { useNav } from '../nav';
import { FolderIcon, OpenOutsideIcon, SendToDriveIcon } from './icons';

/** The names as one list in a sentence: "a.mp4, b.mp4 and 3 more". */
function namesOf(names: string[]): string {
  const shown = names.slice(0, 4).join(', ');
  return names.length > 4 ? `${shown} and ${names.length - 4} more` : shown;
}

const SHARED = 'Anyone with the link can view the folder now.';
const NOT_SHARED = 'Only the company Google account can open the folder now.';

/**
 * The project's folder in the team's Drive, in the Send to Drive window. Managers and the owner have the switch
 * "Anyone with the link can view". The link, and the buttons that use it, are there only for a person it opens for:
 * the owner always, anyone else while the switch is on.
 */
function FolderPart({ projectId, folder }: { projectId: number; folder: DriveFolder }) {
  const showToast = useToast();
  const isManager = useSession((s) => canManage(s.auth));
  // what the person just switched, until the project comes again from the team server with the same
  const [switched, setSwitched] = useState<boolean | null>(null);
  useEffect(() => setSwitched(null), [folder.anyone]);
  const anyone = switched ?? folder.anyone;
  const opens = useLinkOpens(anyone);
  if (!isManager && !opens) return null;
  const copy = async () => {
    await navigator.clipboard.writeText(folder.link);
    showToast({ body: 'The link is copied.', uniqueID: 'drive-link' });
  };
  const share = async (next: boolean) => {
    setSwitched(next);
    try {
      const now = await driveShare(projectId, next);
      setSwitched(now);
      showToast({ body: now ? SHARED : NOT_SHARED, uniqueID: 'drive-share' });
    } catch (e) {
      setSwitched(null);
      showToast({ body: sentenceOf(e, 'Could not change who can view the folder. Try again.'), type: 'error', uniqueID: 'drive-share' });
    }
  };
  return (
    <VStack gap={3}>
      <Heading level={3}>The folder in your team's Drive</Heading>
      {opens ? (
        <>
          <Card variant="muted" padding={3}>
            <Text type="code" wordBreak="break-all">
              {folder.link}
            </Text>
          </Card>
          <HStack gap={2}>
            <Button label="Copy the link" size="sm" clickAction={copy} />
            <Button label="Open the Drive folder" size="sm" icon={<Icon icon={OpenOutsideIcon} />} clickAction={() => openInDrive(folder.link)} />
          </HStack>
        </>
      ) : null}
      {isManager ? (
        <>
          <Switch label="Anyone with the link can view" value={anyone} changeAction={share} />
          <Text type="supporting" color="secondary">
            With this on, anyone who has the link can look at the files of this project, and everyone on the team gets Open in Drive. With it off, only the company Google account
            can open them.
          </Text>
        </>
      ) : null}
    </VStack>
  );
}

/**
 * The window of "Send to Drive" for one project: what there is to send, the send itself and its line. Also opened
 * from a project's right-click menu on the Projects page.
 */
export function SendDialog({ card, onClose }: { card: ProjectCard; onClose(): void }) {
  const projectId = card.id;
  const go = useNav((s) => s.go);
  const isOwner = useSession((s) => s.auth?.user?.role === 'admin');
  const status = useDrive((s) => s.status);
  const send = useDrive((s) => s.sends[projectId] ?? null);
  const [plan, setPlan] = useState<DrivePlan | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const sending = send?.state === 'sending';
  const state = send?.state ?? 'none';

  useEffect(() => {
    void useDrive.getState().readStatus();
    void useDrive.getState().readSend(projectId);
  }, [projectId, state]);

  // What a press would send is read when the dialog opens, each time a send ends (it is then nothing, or what was
  // stopped or skipped) and each time a file of it arrives in Drive: one that was on its way when Stop was pressed
  // still arrives, and is then no longer one to send.
  const arrived = send?.done ?? 0;
  useEffect(() => {
    let live = true;
    drivePlan(projectId).then(
      (p) => {
        if (live) setPlan(p);
      },
      (e) => {
        if (live) setProblem(sentenceOf(e, 'Could not read what there is to send. Try again.'));
      },
    );
    return () => {
      live = false;
    };
  }, [projectId, state, arrived]);

  const start = async () => {
    setProblem(null);
    try {
      useDrive.getState().setSend(await driveSend(projectId));
    } catch (e) {
      setProblem(sentenceOf(e, 'The send could not start. Try again.'));
    }
  };
  const stop = async () => {
    try {
      useDrive.getState().setSend(await driveStop(projectId));
    } catch (e) {
      setProblem(sentenceOf(e, 'The send could not be stopped. Try again.'));
    }
  };

  const ready = status !== null && plan !== null;
  const connected = status?.connected === true;
  // what still has to go up; a file Drive already has whole is not counted, also when the team server has not been
  // told of it yet (`toTell`: a press finishes that, and sends nothing again)
  const toSend = plan?.files ?? 0;
  const toTell = plan?.to_tell ?? 0;
  const folder = card.drive?.[0] ?? null;

  let body;
  if (!ready) {
    body = (
      <VStack gap={3}>
        <Skeleton height={32} width="50%" />
        <Skeleton height={48} index={1} />
      </VStack>
    );
  } else if (!status.set_up) {
    body = (
      <Banner
        status="info"
        title="Google Drive is not set up for this team yet."
        description={isOwner ? 'The team server needs its Google settings first. After that you connect the company Google account once, in Settings.' : 'Ask the owner.'}
        collapsible={false}
      />
    );
  } else if (sending && send) {
    body = (
      <VStack gap={3}>
        {send.blocked ? (
          <Banner status="warning" title="Your team's Google Drive is not connected" description="Ask the owner. This send waits and goes on by itself when it is connected." collapsible={false} />
        ) : null}
        <ProgressBar label="Sending to your team's Drive" isLabelHidden value={sendPercent(send)} />
        <Text weight="semibold">{sendLine(send)}</Text>
        {send.blocked ? null : (
          <Text type="supporting" color="secondary">
            {send.note ?? (send.current ? `Now: ${send.current}` : 'Getting the folder ready.')}
          </Text>
        )}
        <Text type="supporting" color="secondary">
          You can close this and go on working. If the connection breaks or the app is closed, it goes on from where it was.
        </Text>
      </VStack>
    );
  } else if (!connected) {
    // nothing is sent while the team's Drive is not connected; only the owner can connect it
    body = (
      <Banner
        status="info"
        title="Your team's Google Drive is not connected yet."
        description={isOwner ? 'Connect it in Settings. It takes a minute, once.' : 'Ask the owner.'}
        collapsible={false}
        endContent={
          isOwner ? (
            <Button
              label="Open Settings"
              onClick={() => {
                onClose();
                go('settings');
              }}
            />
          ) : undefined
        }
      />
    );
  } else {
    const there = Math.max(plan.in_drive, send?.done ?? 0);
    body = (
      <VStack gap={3}>
        {state === 'failed' && send?.error ? <Banner status="error" title="The send stopped" description={send.error} collapsible={false} /> : null}
        {state === 'done' && send && send.total > 0 && toSend === 0 ? (
          // every file of the project that is in the Drive, not only what this last send took there
          <Banner status="success" title={`${filesWords(there)} ${there === 1 ? 'is' : 'are'} in your team's Google Drive`} collapsible={false} />
        ) : null}
        {toSend > 0 ? (
          <>
            <Heading level={2}>{`${filesWords(toSend)}, ${sizeWords(plan.bytes)}`}</Heading>
            <Text color="secondary">{`${toSend === 1 ? 'It goes' : 'They go'} from this laptop into the folder Tavio Generator / ${card.name} in your team's Google Drive.`}</Text>
            {state === 'stopped' ? <Text color="secondary">The last send was stopped. This one goes on from where it stopped.</Text> : null}
          </>
        ) : toTell > 0 ? (
          <Text color="secondary">
            {`${filesWords(toTell)} ${toTell === 1 ? 'is' : 'are'} in your team's Google Drive, but the last send ended before your team was told. Press Finish: nothing is sent again.`}
          </Text>
        ) : (
          <Text color="secondary">
            {plan.in_drive > 0
              ? "Every full file of yours in this project is in your team's Google Drive. There is nothing to send."
              : 'There is no full file of yours in this project on this laptop.'}
          </Text>
        )}
        {plan.in_drive > 0 && toSend > 0 ? (
          <Text type="supporting" color="secondary">{`${filesWords(plan.in_drive)} of this project ${plan.in_drive === 1 ? 'is' : 'are'} already in your team's Google Drive and ${plan.in_drive === 1 ? 'is' : 'are'} not sent again.`}</Text>
        ) : null}
        {plan.gone.length > 0 ? (
          <Banner
            status="warning"
            title={plan.gone.length === 1 ? '1 file was moved or deleted' : `${plan.gone.length} files were moved or deleted`}
            description={`${plan.gone.length === 1 ? 'It is' : 'They are'} no longer in the project's folder on this laptop and cannot be sent: ${namesOf(plan.gone)}.`}
            collapsible={false}
          />
        ) : null}
      </VStack>
    );
  }

  const canSend = ready && connected && !sending;
  return (
    // a click beside it closes it, also while files are being sent: the send goes on by itself
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : onClose())} purpose="info" width={560}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title="Send to Drive"
            subtitle="The full files of this project go into your team's Google Drive. (To give the project to a person on the team, use Share with people.)"
            onOpenChange={onClose}
          />
        }
        content={
          <LayoutContent>
            <VStack gap={5}>
              {body}
              {problem ? <Banner status="error" title="That did not work" description={problem} collapsible={false} /> : null}
              {ready && connected && folder ? <FolderPart projectId={projectId} folder={folder} /> : null}
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              {sending ? <Button label="Stop" clickAction={stop} /> : null}
              <Button label={sending || toSend + toTell === 0 || !connected ? 'Close' : 'Cancel'} onClick={onClose} />
              {canSend && toSend > 0 ? (
                <Button label={state === 'failed' || state === 'stopped' ? `Send ${filesWords(toSend)} again` : `Send ${filesWords(toSend)}`} variant="primary" clickAction={start} />
              ) : canSend && toTell > 0 ? (
                <Button label="Finish" variant="primary" clickAction={start} />
              ) : null}
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/**
 * "Open the Drive folder", for a person the folder's link opens for: the owner always, anyone else while anyone with
 * the link can view it. For everyone else the plain words "In Drive" and no link (`isQuiet`: nothing at all, where
 * the page says "In Drive" itself): the link would only show them Google's sign-in.
 */
export function FolderButton({ folders, isQuiet = false }: { folders: DriveFolder[]; isQuiet?: boolean }) {
  const folder = folders.length > 0 ? folders[0] : null;
  const opens = useLinkOpens(folder?.anyone);
  if (!folder) return null;
  if (!opens) {
    return isQuiet ? null : (
      <Text type="supporting" color="secondary" textWrap="nowrap">
        In Drive
      </Text>
    );
  }
  return (
    <Button
      label="Open the Drive folder"
      variant="ghost"
      icon={<Icon icon={FolderIcon} />}
      tooltip="The folder of this project in your team's Google Drive"
      clickAction={() => openInDrive(folder.link)}
    />
  );
}

/**
 * On a manager's page (Production): the words "In Drive" and the project's folder in the team's Drive as a small
 * menu: open it (when it opens for this person), and "Anyone with the link can view" on or off. `project` is the team
 * server's id of the project.
 */
export function FolderMenu({ project, folder }: { project: string; folder: DriveFolder }) {
  const showToast = useToast();
  const [switched, setSwitched] = useState<boolean | null>(null);
  useEffect(() => setSwitched(null), [folder.anyone]);
  const anyone = switched ?? folder.anyone;
  const opens = useLinkOpens(anyone);
  const share = async () => {
    try {
      const now = await driveShareOf(project, !anyone);
      setSwitched(now);
      showToast({ body: now ? SHARED : NOT_SHARED, uniqueID: 'drive-share' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not change who can view the folder. Try again.'), type: 'error', uniqueID: 'drive-share' });
    }
  };
  return (
    <>
      <Text type="supporting" color="secondary">
        {anyone ? 'In Drive · anyone with the link can view' : 'In Drive'}
      </Text>
      <DropdownMenu
        button={{ label: 'Drive folder', variant: 'ghost', size: 'sm', icon: <Icon icon={FolderIcon} /> }}
        items={[
          ...(opens ? [{ label: 'Open the Drive folder', onClick: () => void openInDrive(folder.link) }] : []),
          { label: anyone ? 'Stop letting anyone with the link view it' : 'Let anyone with the link view it', onClick: () => void share() },
        ]}
      />
    </>
  );
}

/** The Drive part of a project's header: the folder's button, the send's button, and its one line while it runs. */
export function DriveButtons({ card }: { card: ProjectCard }) {
  const status = useDrive((s) => s.status);
  const send = useDrive((s) => s.sends[card.id] ?? null);
  const isManager = useSession((s) => canManage(s.auth));
  const [plan, setPlan] = useState<DrivePlan | null>(null);
  const [open, setOpen] = useState(false);
  const state = send?.state ?? 'none';

  useEffect(() => {
    if (useDrive.getState().status === null) void useDrive.getState().readStatus();
    void useDrive.getState().readSend(card.id);
  }, [card.id]);

  // What there is to send changes when an item of the project is finished and when a send ends.
  useEffect(() => {
    let live = true;
    drivePlan(card.id).then(
      (p) => {
        if (live) setPlan(p);
      },
      () => {
        if (live) setPlan(null);
      },
    );
    return () => {
      live = false;
    };
  }, [card.id, card.count, card.running, state, send?.done]);

  const folders = card.drive ?? [];
  // For a project that has full files of this person on this laptop (sent already or not). A manager and the owner
  // have the button on every project, also while the team's Drive is not set up or not connected: the window then
  // says what is missing and where to connect it (the owner looked for this button and found only Share).
  const hasFiles = plan !== null && plan.files + plan.in_drive + plan.gone.length > 0;
  const offered = isManager || (status?.set_up === true && hasFiles);
  const sending = state === 'sending' && send !== null;

  return (
    <>
      <FolderButton folders={folders} />
      {sending ? (
        <HStack gap={1} vAlign="center">
          <Spinner size="sm" aria-label="Sending to Drive" />
          <StackItem>
            <Button
              label={sendLine(send)}
              variant="ghost"
              tooltip={send.note ?? "Sending to your team's Google Drive. Press to see more."}
              onClick={() => setOpen(true)}
            />
          </StackItem>
          <Button
            label="Stop"
            size="sm"
            tooltip="Stop sending. What is in the Drive stays there."
            clickAction={() => driveStop(card.id).then(
              (p) => useDrive.getState().setSend(p),
              (e) => useUi.getState().say(sentenceOf(e, 'The send could not be stopped. Try again.')),
            )}
          />
        </HStack>
      ) : offered ? (
        <Button
          label="Send to Drive"
          icon={<Icon icon={SendToDriveIcon} />}
          tooltip="Send the full files of this project to your team's Google Drive"
          onClick={() => setOpen(true)}
        />
      ) : null}
      {open ? <SendDialog card={card} onClose={() => setOpen(false)} /> : null}
    </>
  );
}
