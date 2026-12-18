// The top of the project page: back to Projects, the project's name (its maker can rename it), who it is shared with
// (Share), and how many items are being made in it right now.
import { useEffect, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { HStack, StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Token } from '@astryxdesign/core/Token';
import { onGensChanged, onProjectsChanged } from '../../lib/events';
import { listProjects, projectRename } from '../../lib/ipc';
import type { ProjectCard } from '../../lib/ipc';
import { canManage } from '../../lib/manage';
import { statusKind } from '../../lib/tileIndex';
import { useHistory } from '../../state/history';
import { useSession } from '../../state/session';
import { useUi } from '../../state/ui';
import { useFirstFocus } from '../firstFocus';
import { useNav } from '../nav';
import { BackIcon, EditIcon, PeopleIcon, ShareIcon, ViewIcon } from './icons';
import { DriveButtons } from './SendToDrive';
import { ShareDialog } from './ShareDialog';

/** The project's card may be read again at most this often while items change (ms). */
const READ_EVERY = 2000;

const TROUBLE = 'The server has a problem. Your requests are kept and sent when it is fixed.';
const OFFLINE = 'No connection to the server. Your requests are kept and sent when it is back.';

/** The card of one project: among the active ones, else among the archived (an archived project can be open). */
async function readCard(id: number): Promise<ProjectCard | null> {
  const active = (await listProjects(false)).find((p) => p.id === id);
  return active ?? (await listProjects(true)).find((p) => p.id === id) ?? null;
}

function Rename({ card, onClose, onDone }: { card: ProjectCard; onClose: () => void; onDone: (name: string) => void }) {
  const [name, setName] = useState(card.name);
  const [problem, setProblem] = useState<string | null>(null);
  // while the name is being saved the dialog stays (a click beside it, Escape and its cross wait)
  const [busy, setBusy] = useState(false);
  const nameField = useFirstFocus();
  const close = () => {
    if (!busy) onClose();
  };
  const save = async () => {
    const trimmed = name.trim();
    if (trimmed === '') {
      setProblem('Give the project a name.');
      return;
    }
    if (trimmed === card.name) {
      onClose();
      return;
    }
    setBusy(true);
    try {
      await projectRename(card.id, trimmed);
      onDone(trimmed);
    } catch (e) {
      setProblem(typeof e === 'string' && e !== '' ? e : 'Could not rename the project. Try again.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : close())} purpose="info" width={440}>
      <Layout
        height="auto"
        header={<DialogHeader title="Rename the project" onOpenChange={close} />}
        content={
          <LayoutContent>
            <TextInput
              label="Name"
              value={name}
              onChange={(v) => {
                setName(v);
                setProblem(null);
              }}
              onEnter={() => void save()}
              status={problem ? { type: 'error', message: problem } : undefined}
              ref={nameField}
              hasAutoFocus
            />
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={close} />
              <Button label="Rename" variant="primary" clickAction={save} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

export function ProjectHeader({ projectId }: { projectId: number }) {
  const go = useNav((s) => s.go);
  const offline = useSession((s) => s.auth?.mode === 'server' && !s.auth.online);
  const trouble = useSession((s) => s.auth?.mode === 'server' && s.auth.online && s.auth.link === 'trouble');
  const server = useSession((s) => s.auth?.mode === 'server');
  const manager = canManage(useSession((s) => s.auth));
  const [card, setCard] = useState<ProjectCard | null>(null);
  const [failed, setFailed] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [sharing, setSharing] = useState(false);

  // The name and the count of items being made come from the project's card. It is read at the start, when the
  // projects change, (at most every two seconds) while items of this project change, and at once when an item starts
  // or stops being made.
  useEffect(() => {
    let live = true;
    let last = 0;
    let had = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let asked = 0;
    const stops: (() => void)[] = [];
    const read = () => {
      last = Date.now();
      asked += 1;
      const mine = asked;
      readCard(projectId).then(
        (c) => {
          // an older answer never lands after a newer one
          if (!live || mine !== asked) return;
          // The project was here and is gone: its maker took the share back. Nothing was erased.
          if (c === null && had) {
            useUi.getState().say('This project is no longer shared with you.');
            go('projects');
            return;
          }
          had = c !== null;
          setCard(c);
          setFailed(c === null);
        },
        (e) => {
          console.error('list_projects failed', e);
          if (live) setFailed(true);
        },
      );
    };
    const soon = () => {
      if (timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        read();
      }, Math.max(0, last + READ_EVERY - Date.now()));
    };
    const keep = (un: () => void) => {
      if (live) stops.push(un);
      else un();
    };
    read();
    void onProjectsChanged(soon).then(keep);
    void onGensChanged((c) => {
      if (c.project_id === projectId) soon();
    }).then(keep);
    // The gallery's own list knows at once when an item starts or stops being made: the card is read then without
    // the wait, so "1 item is being made" leaves together with the tile's own mark, not up to two seconds later.
    let waiting: number | null = null;
    stops.push(
      useHistory.subscribe((s) => {
        if (s.projectId !== projectId || s.index === null) return;
        let now = 0;
        for (let i = 0; i < s.index.count; i += 1) {
          const kind = statusKind(s.index.status[i]);
          if (kind === 'queued' || kind === 'running') now += 1;
        }
        const changed = waiting !== null && now !== waiting;
        waiting = now;
        if (!changed) return;
        clearTimeout(timer);
        timer = undefined;
        read();
      }),
    );
    return () => {
      live = false;
      clearTimeout(timer);
      for (const stop of stops) stop();
    };
  }, [projectId, go]);

  const running = card?.running ?? 0;
  const mine = card ? card.mine !== false : false;
  const sharedWith = card?.shared_with ?? 0;

  return (
    <LayoutHeader hasDivider padding={4}>
      <HStack gap={3} vAlign="center">
        {/* back to the list of projects: the arrow alone, its words are under the pointer */}
        <IconButton label="Back to Projects" tooltip="Back to Projects" variant="ghost" icon={<Icon icon={BackIcon} />} onClick={() => go('projects')} />
        {/* In a narrow window the name gives way (it is cut with dots; the tab says it whole), never the buttons. */}
        <StackItem size="fill" className="min-w-0">
          <HStack gap={2} vAlign="center">
            {card ? (
              <Heading level={1} maxLines={1}>
                {card.name}
              </Heading>
            ) : failed ? (
              <Heading level={1}>Project</Heading>
            ) : (
              <Skeleton width={260} height={28} />
            )}
            {card && card.mine !== false ? (
              <IconButton label="Rename the project" tooltip="Rename the project" variant="ghost" size="sm" icon={<Icon icon={EditIcon} />} onClick={() => setRenaming(true)} />
            ) : null}
            {card && !mine && card.owner_name ? (
              <Text color="secondary" textWrap="nowrap">{`Shared by ${card.owner_name}`}</Text>
            ) : null}
            {card && !mine && card.access === 'view' ? <Token label="Can view" icon={<Icon icon={ViewIcon} />} /> : null}
          </HStack>
        </StackItem>
        <HStack gap={3} vAlign="center" className="shrink-0">
        {card && server ? <DriveButtons card={card} /> : null}
        {card && server && (mine || manager) ? (
          <Button
            label={sharedWith > 0 ? `Shared with ${sharedWith}` : 'Share with people'}
            icon={<Icon icon={sharedWith > 0 ? PeopleIcon : ShareIcon} />}
            tooltip="Give people on your team this project. (For Google Drive, use Send to Drive.)"
            onClick={() => setSharing(true)}
          />
        ) : card && server && !mine ? (
          <Button label="People" variant="ghost" icon={<Icon icon={PeopleIcon} />} tooltip="Who has this project" onClick={() => setSharing(true)} />
        ) : null}
        {trouble || offline ? (
          <HStack gap={2} vAlign="center">
            <StatusDot variant="warning" label={offline ? 'Offline' : 'Server trouble'} tooltip={offline ? OFFLINE : TROUBLE} />
            <Text color="secondary" textWrap="nowrap">
              {offline ? 'Offline' : 'Server trouble'}
            </Text>
          </HStack>
        ) : null}
        {running > 0 ? (
          <HStack gap={2} vAlign="center">
            <Spinner size="sm" aria-label="Working" />
            <Text color="secondary" textWrap="nowrap">
              {running === 1 ? '1 item is being made' : `${running} items are being made`}
            </Text>
          </HStack>
        ) : null}
        </HStack>
      </HStack>
      {renaming && card ? (
        <Rename
          card={card}
          onClose={() => setRenaming(false)}
          onDone={(name) => {
            setRenaming(false);
            setCard({ ...card, name });
          }}
        />
      ) : null}
      {sharing && card ? <ShareDialog projectId={card.id} onClose={() => setSharing(false)} /> : null}
    </LayoutHeader>
  );
}
