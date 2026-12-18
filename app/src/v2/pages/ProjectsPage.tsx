// The Projects page. Three tabs: a person's own projects, the ones shared with them, and the ones they archived.
// Projects are listed newest first and grouped under the day they were made. A right click on a project offers what
// the top of its own page offers (open it, "Share with people", "Send to Drive") and, for a person's own project,
// "Archive": the project moves to the Archived tab, where nothing opens it by accident and "Put back" brings it
// back. Nothing in an archived project is deleted. Archiving is a person's own: it changes nothing for the others
// in a shared project.
import { useCallback, useEffect, useMemo, useState } from 'react';
import type { MouseEvent } from 'react';
import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { ContextMenu } from '@astryxdesign/core/ContextMenu';
import type { ContextMenuOption } from '@astryxdesign/core/ContextMenu';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { Section } from '@astryxdesign/core/Section';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Tab, TabList } from '@astryxdesign/core/TabList';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { onGensChanged, onProjectsChanged } from '../../lib/events';
import { useDrive } from '../../lib/drive';
import { listProjects, projectCreate, projectSetArchived } from '../../lib/ipc';
import type { AppInfo, ProjectCard } from '../../lib/ipc';
import { canManage } from '../../lib/manage';
import { mediaUrl } from '../../lib/mediaUrl';
import { useSession } from '../../state/session';
import { useFirstFocus } from '../firstFocus';
import { useNav } from '../nav';
import { AddIcon, ArchiveIcon, FolderIcon, FolderOpenIcon, NewTabIcon, PeopleIcon, SearchIcon, SendToDriveIcon, ShareIcon, UnarchiveIcon } from '../project/icons';
import { SendDialog } from '../project/SendToDrive';
import { ShareDialog } from '../project/ShareDialog';
import { openInNewTab } from '../tabs';

type Tab_ = 'mine' | 'shared' | 'archived';

const DAY = 86_400_000;
/** While items change, the cards are read again at most this often (ms). */
const READ_EVERY = 2000;

/** When the project was made. An older app core does not say, so the last time it was opened stands in. */
function madeAt(p: ProjectCard): number {
  return p.created_at ?? p.opened_at;
}

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** "Today", "Yesterday", else the date in words ("Friday 20 November"), with the year when it is not this year. */
export function dayName(day: number, now: number): string {
  const days = Math.round((startOfDay(now) - day) / DAY);
  if (days === 0) return 'Today';
  if (days === 1) return 'Yesterday';
  const sameYear = new Date(day).getFullYear() === new Date(now).getFullYear();
  return new Date(day).toLocaleDateString('en-GB', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: sameYear ? undefined : 'numeric',
  });
}

/** Newest first, grouped by the day each project was made. */
export function byDay(list: ProjectCard[]): { day: number; projects: ProjectCard[] }[] {
  const groups = new Map<number, ProjectCard[]>();
  for (const p of [...list].sort((a, b) => madeAt(b) - madeAt(a))) {
    const day = startOfDay(madeAt(p));
    const group = groups.get(day);
    if (group) group.push(p);
    else groups.set(day, [p]);
  }
  return [...groups].map(([day, projects]) => ({ day, projects }));
}

function countText(p: ProjectCard): string {
  const made = p.count === 0 ? 'Nothing made yet' : p.count === 1 ? '1 item' : `${p.count} items`;
  return p.running > 0 ? `${made} · ${p.running} being made` : made;
}

/** The app core names a cover by its poster's hash; sample data gives whole addresses. */
function coverUrl(info: AppInfo, cover: string): string {
  return cover.includes(':') ? cover : mediaUrl(info, 'poster', cover);
}

/** Up to four posters of the project; an empty project shows a quiet folder. */
function Cover({ p, info }: { p: ProjectCard; info: AppInfo }) {
  const covers = p.covers.slice(0, 4).map((c) => coverUrl(info, c));
  return (
    <AspectRatio ratio={16 / 9}>
      {covers.length === 0 ? (
        <VStack hAlign="center" vAlign="center" height="100%" className="bg-muted">
          <Icon icon={FolderIcon} size="lg" color="secondary" />
        </VStack>
      ) : covers.length < 4 ? (
        <img src={covers[0]} alt="" className="size-full object-cover" />
      ) : (
        <Grid columns={2} gap={0.5} height="100%">
          {covers.map((src, i) => (
            <img key={i} src={src} alt="" className="size-full min-h-0 object-cover" />
          ))}
        </Grid>
      )}
    </AspectRatio>
  );
}

/** What a right click on a project can ask the page to open. */
interface CardAsks {
  onOpen: (p: ProjectCard, inNewTab: boolean) => void;
  onShare: (p: ProjectCard) => void;
  onSend: (p: ProjectCard) => void;
  /** "Archive" was picked: the page asks first. */
  onArchive: (p: ProjectCard) => void;
  /** "Put back" of an archived project. */
  onPutBack: (p: ProjectCard) => void;
}

/**
 * A project's card. A click opens the project in this tab. Ctrl + click, a middle click, and "Open in a new tab" of
 * its right-click menu open it in a new tab, as a link does in a browser. With a team server the menu also has what
 * the top of the project's page has: "Share with people" (for its maker and for managers; "People in this project"
 * for everyone else) and "Send to Drive". A person's own project also has "Archive".
 *
 * An archived project's card opens nothing: its menu has "Put back" only, and a click says so.
 */
function ProjectTile({ p, info, canShare, canSend, onOpen, onShare, onSend, onArchive, onPutBack }: { p: ProjectCard; info: AppInfo; canShare: boolean; canSend: boolean } & CardAsks) {
  const items: ContextMenuOption[] = p.archived
    ? [{ label: 'Put back', icon: UnarchiveIcon, description: 'Into your projects', onClick: () => onPutBack(p) }]
    : [
        { label: 'Open', icon: FolderOpenIcon, onClick: () => onOpen(p, false) },
        { label: 'Open in a new tab', icon: NewTabIcon, onClick: () => onOpen(p, true) },
      ];
  if (info.mode === 'server' && !p.archived) {
    items.push(
      { type: 'divider' },
      canShare
        ? { label: 'Share with people', icon: ShareIcon, description: 'People on your team', onClick: () => onShare(p) }
        : { label: 'People in this project', icon: PeopleIcon, onClick: () => onShare(p) },
    );
    if (canSend) items.push({ label: 'Send to Drive', icon: SendToDriveIcon, description: "Your team's Google Drive", onClick: () => onSend(p) });
  }
  // a person's own project can be put away; nothing in it is deleted
  if (!p.archived && p.mine !== false) items.push({ type: 'divider' }, { label: 'Archive', icon: ArchiveIcon, onClick: () => onArchive(p) });
  return (
    <ContextMenu label={p.name} menuWidth={260} items={items}>
      <VStack
        height="100%"
        onMouseDown={(e: MouseEvent) => {
          if (e.button === 1) e.preventDefault();
        }}
        onAuxClick={(e: MouseEvent) => {
          if (e.button !== 1) return;
          e.preventDefault();
          onOpen(p, true);
        }}>
    <ClickableCard label={p.archived ? `${p.name}, archived` : `Open ${p.name}`} padding={0} height="100%" onClick={(e: MouseEvent) => onOpen(p, e.ctrlKey || e.metaKey)}>
      <Cover p={p} info={info} />
      <Section variant="transparent" padding={4}>
        <VStack gap={1}>
          <Heading level={3} maxLines={2}>
            {p.name}
          </Heading>
          <Text type="supporting" color="secondary">
            {p.archived ? `Archived · ${countText(p)}` : countText(p)}
          </Text>
          {p.mine === false && p.owner_name ? (
            <HStack gap={2} vAlign="center">
              <Avatar name={p.owner_name} size="xsm" />
              <Text type="supporting" color="secondary">{`Shared by ${p.owner_name}${p.access === 'view' ? ', to look at' : ''}`}</Text>
            </HStack>
          ) : p.mine !== false && (p.shared_with ?? 0) > 0 ? (
            <Text type="supporting" color="secondary">
              {p.shared_with === 1 ? 'Shared with 1 person' : `Shared with ${p.shared_with} people`}
            </Text>
          ) : null}
        </VStack>
      </Section>
    </ClickableCard>
      </VStack>
    </ContextMenu>
  );
}

/** The shape of the page while the projects load: tiles of the right size. */
function LoadingTiles() {
  return (
    <VStack gap={6}>
      <Skeleton width={120} height={24} />
      <Grid columns={{ minWidth: 300, max: 6 }} gap={4}>
        {[0, 1, 2, 3, 4, 5].map((i) => (
          <VStack key={i} gap={3}>
            <AspectRatio ratio={16 / 9}>
              <Skeleton index={i} />
            </AspectRatio>
            <Skeleton width="70%" height={20} index={i} />
            <Skeleton width="40%" height={16} index={i} />
          </VStack>
        ))}
      </Grid>
    </VStack>
  );
}

function NewProject({ onClose, onMade }: { onClose: () => void; onMade: (p: ProjectCard) => void }) {
  const [name, setName] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  // while the project is being made the dialog stays (a click beside it, Escape and its cross wait)
  const [busy, setBusy] = useState(false);
  const nameField = useFirstFocus();
  const close = () => {
    if (!busy) onClose();
  };
  const create = async () => {
    const trimmed = name.trim();
    if (trimmed === '') {
      setProblem('Give the project a name.');
      return;
    }
    setBusy(true);
    try {
      onMade(await projectCreate(trimmed));
    } catch (e) {
      setProblem(typeof e === 'string' ? e : 'Could not make the project. Try again.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : close())} purpose="info" width={440}>
      <Layout
        height="auto"
        header={<DialogHeader title="New project" subtitle="One project for one ad" onOpenChange={close} />}
        content={
          <LayoutContent>
            <TextInput
              label="Name"
              value={name}
              onChange={(v) => {
                setName(v);
                setProblem(null);
              }}
              onEnter={() => void create()}
              placeholder="For example: WK 46 Launch cuts"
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
              <Button label="Make the project" variant="primary" clickAction={create} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

export function ProjectsPage({ info }: { info: AppInfo }) {
  const [tab, setTab] = useState<Tab_>('mine');
  const [list, setList] = useState<ProjectCard[] | null>(null);
  // the projects this person archived; empty until they are read
  const [archived, setArchived] = useState<ProjectCard[]>([]);
  // the project "Archive" was picked for: the question is open while it is set
  const [archiving, setArchiving] = useState<ProjectCard | null>(null);
  const [archiveBusy, setArchiveBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState('');
  const [making, setMaking] = useState(false);
  // The project whose "Share with people" or "Send to Drive" was picked in its right-click menu.
  const [sharing, setSharing] = useState<ProjectCard | null>(null);
  const [sending, setSending] = useState<ProjectCard | null>(null);
  const manager = canManage(useSession((s) => s.auth));
  // "Send to Drive" is offered as at the top of a project: to a manager and the owner always (the window says what
  // is missing while the team's Drive is not connected), to everyone else once the team's Drive is set up.
  const driveSetUp = useDrive((s) => s.status?.set_up === true);
  useEffect(() => {
    if (info.mode === 'server' && useDrive.getState().status === null) void useDrive.getState().readStatus();
  }, [info.mode]);
  const showToast = useToast();
  const openProject = useNav((s) => s.openProject);

  useEffect(() => {
    let live = true;
    const read = () =>
      Promise.all([listProjects(false), listProjects(true)]).then(
        ([l, gone]) => {
          if (!live) return;
          setList(l);
          setArchived(gone);
          setFailed(false);
        },
        (e) => {
          if (!live) return;
          console.error('list_projects failed', e);
          setFailed(true);
        },
      );
    void read();
    // The team server changed the projects (another laptop, a share): read them again without blanking the page.
    // Items changing (one finished, its small picture arrived) change a card's count and cover: read again a moment
    // later, at most every two seconds.
    const stops: (() => void)[] = [];
    let timer: ReturnType<typeof setTimeout> | undefined;
    const soon = () => {
      if (timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        void read();
      }, READ_EVERY);
    };
    const keep = (un: () => void) => {
      if (live) stops.push(un);
      else un();
    };
    void onProjectsChanged(() => void read()).then(keep);
    void onGensChanged(soon).then(keep);
    return () => {
      live = false;
      clearTimeout(timer);
      for (const stop of stops) stop();
    };
  }, [attempt]);

  const mine = useMemo(() => (list ?? []).filter((p) => p.mine !== false), [list]);
  const shared = useMemo(() => (list ?? []).filter((p) => p.mine === false), [list]);
  const groups = useMemo(() => {
    const q = query.trim().toLowerCase();
    const inTab = tab === 'mine' ? mine : tab === 'shared' ? shared : archived;
    return byDay(q === '' ? inTab : inTab.filter((p) => p.name.toLowerCase().includes(q)));
  }, [tab, mine, shared, archived, query]);

  // Archive and Put back: the team server is told, then both lists are read again.
  const setArchivedOf = useCallback(
    async (p: ProjectCard, on: boolean) => {
      try {
        await projectSetArchived(p.id, on);
        showToast({
          body: on ? `${p.name} is archived. Nothing in it is deleted. It is under Archived.` : `${p.name} is back in your projects.`,
          uniqueID: 'project-archived',
        });
      } catch (e) {
        console.error('project_set_archived failed', e);
        showToast({
          body: typeof e === 'string' && e !== '' ? e : on ? 'Could not archive the project. Try again.' : 'Could not put the project back. Try again.',
          type: 'error',
          uniqueID: 'project-archived',
        });
      }
      setAttempt((n) => n + 1);
    },
    [showToast],
  );

  const open = (p: ProjectCard, inNewTab: boolean) => {
    // an archived project is not opened by a click: it is put back first
    if (p.archived) {
      showToast({ body: `${p.name} is archived. Right click it and choose Put back to open it again.`, uniqueID: 'project-open' });
      return;
    }
    (inNewTab ? openInNewTab(p.id, p.name) : openProject(p.id)).catch((e) => {
      console.error('project_open failed', e);
      showToast({ body: 'Could not open that project.', uniqueID: 'project-open' });
    });
  };
  const now = Date.now();

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6} paddingBlockEnd={0}>
          <VStack gap={4}>
            <HStack gap={4} vAlign="center">
              <StackItem size="fill">
                <Heading level={1}>Projects</Heading>
              </StackItem>
              <TextInput
                label="Search projects"
                isLabelHidden
                placeholder="Search projects"
                value={query}
                onChange={setQuery}
                startIcon={SearchIcon}
                hasClear
                width={280}
              />
              <Button
                label="New project"
                variant="primary"
                icon={<Icon icon={AddIcon} />}
                onClick={() => setMaking(true)}
              />
            </HStack>
            <TabList value={tab} onChange={(v) => setTab(v as Tab_)}>
              <Tab value="mine" label="My projects" endContent={list ? <Badge label={mine.length} /> : undefined} />
              <Tab
                value="shared"
                label="Shared with me"
                endContent={list ? <Badge label={shared.length} /> : undefined}
              />
              <Tab value="archived" label="Archived" endContent={list ? <Badge label={archived.length} /> : undefined} />
            </TabList>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {failed ? (
            <EmptyState
              title="Could not load the projects"
              description="The app could not read your projects. Nothing is lost."
              actions={<Button label="Try again" variant="primary" onClick={() => setAttempt((n) => n + 1)} />}
            />
          ) : list === null ? (
            <LoadingTiles />
          ) : groups.length === 0 ? (
            query.trim() !== '' ? (
              <EmptyState title="No project has that name" description="Try other words, or clear the search." />
            ) : tab === 'mine' ? (
              <EmptyState
                title="No projects yet"
                description="A project holds everything made for one ad."
                actions={<Button label="New project" variant="primary" onClick={() => setMaking(true)} />}
              />
            ) : tab === 'shared' ? (
              <EmptyState
                title="Nothing is shared with you yet"
                description="When another editor shares a project with you, it appears here."
              />
            ) : (
              <EmptyState
                title="Nothing is archived"
                description="Right click one of your projects and choose Archive to put it away. Nothing in it is deleted."
              />
            )
          ) : (
            <VStack gap={8}>
              {groups.map((g) => (
                <VStack key={g.day} gap={4}>
                  <Heading level={2}>{dayName(g.day, now)}</Heading>
                  <Grid columns={{ minWidth: 300, max: 6 }} gap={4}>
                    {g.projects.map((p) => (
                      <ProjectTile key={p.id} p={p} info={info} canShare={p.mine !== false || manager} canSend={manager || driveSetUp} onOpen={open} onShare={setSharing} onSend={setSending} onArchive={setArchiving} onPutBack={(x) => void setArchivedOf(x, false)} />
                    ))}
                  </Grid>
                </VStack>
              ))}
            </VStack>
          )}
          <AlertDialog
            isOpen={archiving !== null}
            onOpenChange={(isOpen) => (isOpen || archiveBusy ? undefined : setArchiving(null))}
            title="Archive this project?"
            description={`${archiving?.name ?? 'The project'} moves to the Archived tab. Nothing in it is deleted, and Put back brings it back.`}
            actionLabel="Archive"
            actionVariant="primary"
            cancelLabel="Cancel"
            isActionLoading={archiveBusy}
            onAction={() => {
              const p = archiving;
              if (!p || archiveBusy) return;
              setArchiveBusy(true);
              void setArchivedOf(p, true).finally(() => {
                setArchiveBusy(false);
                setArchiving(null);
              });
            }}
            width={480}
          />
          {sharing ? <ShareDialog projectId={sharing.id} onClose={() => setSharing(null)} /> : null}
          {/* the card as the list has it now: its folder in Drive may have been made since the menu was opened */}
          {sending ? <SendDialog card={list?.find((p) => p.id === sending.id) ?? sending} onClose={() => setSending(null)} /> : null}
          {making ? (
            <NewProject
              onClose={() => setMaking(false)}
              onMade={(p) => {
                setMaking(false);
                setList((l) => (l ? [p, ...l] : [p]));
                setTab('mine');
              }}
            />
          ) : null}
        </LayoutContent>
      }
    />
  );
}
