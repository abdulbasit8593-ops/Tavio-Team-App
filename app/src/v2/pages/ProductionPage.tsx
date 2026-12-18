// Manage > Production. Every project of every editor, newest first and grouped under the day it was made, with who
// made it and what is in it. A click on a project opens the History page with that project's generations.
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Button } from '@astryxdesign/core/Button';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Sym } from '../../ui/Sym';
import { symIcon } from '../symIcon';
import folder from '@material-symbols/svg-400/rounded/folder.svg?raw';
import refresh from '@material-symbols/svg-400/rounded/refresh.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import type { AppInfo } from '../../lib/ipc';
import { sentenceOf } from '../../lib/manage';
import { manageProjects } from '../../lib/oversight';
import type { PersonRef, TeamProject } from '../../lib/oversight';
import { useNav } from '../nav';
import { FolderMenu } from '../project/SendToDrive';
import { named, textOf, useShownFilters } from '../shown';
import { useHistoryStart } from './HistoryPage';
import { dayName } from './ProjectsPage';
import { posterSrc } from './oversightBits';

// Google's icons, as icon components for the slots that size their icon themselves.
const RefreshIcon = symIcon(refresh);
const SearchIcon = symIcon(search);

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Newest first, grouped by the day each project was made. */
function byDay(list: TeamProject[]): { day: number; projects: TeamProject[] }[] {
  const groups = new Map<number, TeamProject[]>();
  for (const p of [...list].sort((a, b) => b.created_at - a.created_at)) {
    const day = startOfDay(p.created_at);
    const group = groups.get(day);
    if (group) group.push(p);
    else groups.set(day, [p]);
  }
  return [...groups].map(([day, projects]) => ({ day, projects }));
}

/** "42 made · 3 being made · 2 failed · 1 removed", only the parts that are not zero. */
function countText(p: TeamProject): string {
  const c = p.counts;
  const making = c.queued + c.running;
  const parts = [
    c.done > 0 ? `${c.done.toLocaleString('en-US')} made` : '',
    making > 0 ? `${making} being made` : '',
    c.failed > 0 ? `${c.failed} failed` : '',
    c.removed > 0 ? `${c.removed} removed` : '',
  ].filter((part) => part !== '');
  return parts.length === 0 ? 'Nothing made yet' : parts.join(' · ');
}

/** Up to four posters of the project; an empty project shows a quiet folder. */
function Cover({ info, p }: { info: AppInfo; p: TeamProject }) {
  const covers = p.covers.slice(0, 4);
  return (
    <AspectRatio ratio={16 / 9}>
      {covers.length === 0 ? (
        <VStack hAlign="center" vAlign="center" height="100%" className="bg-muted">
          <Sym svg={folder} size={24} className="text-secondary" />
        </VStack>
      ) : covers.length < 4 ? (
        <img src={posterSrc(info, covers[0])} alt="" className="size-full object-cover" />
      ) : (
        <Grid columns={2} gap={0.5} height="100%">
          {covers.map((hash, i) => (
            <img key={i} src={posterSrc(info, hash)} alt="" className="size-full min-h-0 object-cover" />
          ))}
        </Grid>
      )}
    </AspectRatio>
  );
}

function ProjectTile({ info, p, onOpen }: { info: AppInfo; p: TeamProject; onOpen: (p: TeamProject) => void }) {
  // The project's folder in the team's Google Drive, once a file of it was sent there.
  const folders = (p.drive ?? []).map((f) => ({ by_name: f.by_name, mine: false, link: f.link, anyone: f.anyone }));
  // The card fills its place in the row, so the cards of one row are one height, and the Drive row is at the foot of
  // its card whatever the height.
  return (
    <ClickableCard label={`See what was made in ${p.name}`} padding={0} height="100%" onClick={() => onOpen(p)}>
      <VStack gap={0} height="100%">
        <Cover info={info} p={p} />
        <StackItem size="fill">
          <VStack gap={2} padding={4} paddingBlockEnd={folders.length > 0 ? 2 : 4}>
            <Heading level={3} maxLines={2}>
              {p.name}
            </Heading>
            <HStack gap={2} vAlign="center">
              <Avatar name={p.owner.name} size="xsm" tooltip={false} />
              <Text type="supporting" color="secondary" maxLines={1}>
                {p.members.length > 1 ? `${p.owner.name} and ${p.members.length - 1} more` : p.owner.name}
              </Text>
            </HStack>
            <Text type="supporting" color="secondary">
              {countText(p)}
            </Text>
          </VStack>
        </StackItem>
        {folders.length > 0 ? (
          // the foot of the card: the project's full files are in the team's Drive; the menu opens the folder (for a
          // person its link opens for) and lets a manager say who can view it (the menu is its own click)
          <HStack gap={2} vAlign="center" paddingInline={4} paddingBlockEnd={3}>
            <FolderMenu project={p.id} folder={folders[0]} />
          </HStack>
        ) : null}
      </VStack>
    </ClickableCard>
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
            <Skeleton width="45%" height={16} index={i} />
            <Skeleton width="60%" height={16} index={i} />
          </VStack>
        ))}
      </Grid>
    </VStack>
  );
}

export function ProductionPage({ info }: { info: AppInfo }) {
  const [list, setList] = useState<TeamProject[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [person, setPerson] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const go = useNav((s) => s.go);

  const load = useCallback(async () => {
    try {
      setList((await manageProjects()).projects);
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not load the projects. Try again.'));
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  // everyone who made a project, by name
  const people = useMemo(() => {
    const seen = new Map<string, PersonRef>();
    for (const p of list ?? []) seen.set(p.owner.id, p.owner);
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }, [list]);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (list ?? []).filter((p) => (person === null || p.owner.id === person) && (q === '' || p.name.toLowerCase().includes(q)));
  }, [list, person, query]);
  const groups = useMemo(() => byDay(shown), [shown]);

  // An AI agent's "show me" sets the two filters: `person` (who made the projects) and `text` (words in a project's
  // name). The person waits in `asked` until the projects, and with them the people, have come.
  const [asked, setAsked] = useState<string | null>(null);
  useShownFilters('production', ({ filters }) => {
    setQuery(textOf(filters.text) ?? '');
    setPerson(null);
    setAsked(textOf(filters.person) ?? textOf(filters.owner));
  });
  useEffect(() => {
    if (asked === null || list === null) return;
    setPerson(named(people, asked)?.id ?? null);
    setAsked(null);
  }, [asked, list, people]);
  const filtered = person !== null || query.trim() !== '';

  const open = (p: TeamProject) => {
    useHistoryStart.getState().open({ id: p.id, name: p.name });
    go('history');
  };
  const clear = () => {
    setPerson(null);
    setQuery('');
  };
  const now = Date.now();

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <HStack gap={3} vAlign="center" wrap="wrap">
            <StackItem size="fill">
              <VStack gap={1}>
                <Heading level={1}>Production</Heading>
                <Text color="secondary">
                  {list === null || list.length === 0
                    ? 'Every project of every editor.'
                    : filtered
                      ? `${shown.length} of ${list.length} projects.${shown.length > 0 ? ' Click one to see every prompt, setting and picture in it.' : ''}`
                      : `${list.length === 1 ? '1 project' : `${list.length} projects`} of the whole team. Click one to see every prompt, setting and picture in it.`}
                </Text>
              </VStack>
            </StackItem>
            <Selector
              label="Person"
              isLabelHidden
              placeholder="Everyone"
              hasClear
              options={people.map((p) => ({ value: p.id, label: p.name }))}
              value={person}
              onChange={setPerson}
              width={200}
            />
            <TextInput
              label="Search projects"
              isLabelHidden
              placeholder="Search projects"
              value={query}
              onChange={setQuery}
              startIcon={SearchIcon}
              hasClear
              width={260}
            />
            <Button label="Read the projects again" tooltip="Read again" isIconOnly variant="ghost" icon={<Icon icon={RefreshIcon} />} clickAction={load} />
          </HStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {problem ? (
            <EmptyState
              title="Could not load the projects"
              description={problem}
              actions={<Button label="Try again" variant="primary" onClick={() => void load()} />}
            />
          ) : list === null ? (
            <LoadingTiles />
          ) : groups.length === 0 ? (
            filtered ? (
              <EmptyState
                title="No project matches"
                description="Try another person or other words."
                actions={<Button label="Show every project" onClick={clear} />}
              />
            ) : (
              <EmptyState
                title="No projects yet"
                description="When an editor makes a project in the app, it appears here. Invite the editors on the People page."
                actions={<Button label="Go to People" onClick={() => go('people')} />}
              />
            )
          ) : (
            <VStack gap={8}>
              {groups.map((g) => (
                <VStack key={g.day} gap={4}>
                  <Heading level={2}>{dayName(g.day, now)}</Heading>
                  <Grid columns={{ minWidth: 300, max: 6 }} gap={4}>
                    {g.projects.map((p) => (
                      <ProjectTile key={p.id} info={info} p={p} onOpen={open} />
                    ))}
                  </Grid>
                </VStack>
              ))}
            </VStack>
          )}
        </LayoutContent>
      }
    />
  );
}
