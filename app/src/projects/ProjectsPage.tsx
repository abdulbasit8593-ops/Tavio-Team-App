import { useEffect, useMemo, useRef, useState } from 'react';
import { onProjectsChanged } from '../lib/events';
import { listProjects, projectCreate, projectRename, projectSetArchived } from '../lib/ipc';
import type { AppInfo, ProjectCard } from '../lib/ipc';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';
import { Icon } from '../ui/Icon';
import { Opt, Pop } from '../ui/Pop';
import { NamePop } from './NamePop';
import { ProjectCardView } from './ProjectCardView';

type SortBy = 'opened' | 'name' | 'size';

const SORTS: ReadonlyArray<{ by: SortBy; label: string }> = [
  { by: 'opened', label: 'Last opened' },
  { by: 'name', label: 'Name' },
  { by: 'size', label: 'Most videos' },
];

export function sortProjects(list: ProjectCard[], by: SortBy): ProjectCard[] {
  const out = [...list];
  if (by === 'opened') out.sort((a, b) => b.opened_at - a.opened_at);
  else if (by === 'name') out.sort((a, b) => a.name.localeCompare(b.name));
  else out.sort((a, b) => b.count - a.count);
  return out;
}

export function ProjectsPage({ info }: { info: AppInfo }) {
  const [archived, setArchived] = useState(false);
  const [list, setList] = useState<ProjectCard[] | null>(null);
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<SortBy>('opened');
  const [sortOpen, setSortOpen] = useState(false);
  const [newOpen, setNewOpen] = useState(false);

  const [loadError, setLoadError] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    setList(null);
    setLoadError(false);
    listProjects(archived).then(
      (l) => { if (live) setList(l); },
      (e) => {
        if (!live) return;
        console.error('list_projects failed', e);
        setLoadError(true);
        useUi.getState().say('Could not load the projects.');
      },
    );
    return () => { live = false; };
  }, [archived, attempt]);

  // The server changed the projects (sync, another laptop): read the shown tab again without blanking it.
  const archivedRef = useRef(archived);
  useEffect(() => {
    archivedRef.current = archived;
  }, [archived]);
  useEffect(() => {
    let dead = false;
    let stop: (() => void) | undefined;
    onProjectsChanged(() => {
      const tab = archivedRef.current;
      listProjects(tab).then(
        (l) => {
          if (dead || archivedRef.current !== tab) return;
          setList(l);
          setLoadError(false);
        },
        (e) => {
          if (dead) return;
          console.error('list_projects failed', e);
          useUi.getState().say('Could not load the projects.');
        },
      );
    }).then(
      (un) => {
        if (dead) un();
        else stop = un;
      },
      (e) => {
        console.error('listening for project changes failed', e);
        useUi.getState().say('Could not follow changes to the projects.');
      },
    );
    return () => {
      dead = true;
      stop?.();
    };
  }, []);

  // Server mode: the editor's name and Sign out beside it.
  const who = useSession((s) => (s.auth?.mode === 'server' && s.auth.user ? s.auth.user.name || s.auth.user.email : null));

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const found = (list ?? []).filter((p) => q === '' || p.name.toLowerCase().includes(q));
    return sortProjects(found, sort);
  }, [list, query, sort]);

  const sortLabel = SORTS.find((s) => s.by === sort)!.label;
  const searching = query.trim() !== '';

  async function rename(id: number, name: string) {
    await projectRename(id, name);
    setList((l) => (l ?? []).map((p) => (p.id === id ? { ...p, name } : p)));
  }

  async function setProjectArchived(id: number, value: boolean) {
    try {
      await projectSetArchived(id, value);
    } catch (e) {
      console.error('project_set_archived failed', e);
      useUi.getState().say(value ? 'Could not archive that project.' : 'Could not restore that project.');
      return;
    }
    setList((l) => (l ?? []).filter((p) => p.id !== id));
    useUi.getState().say(value ? 'Archived. It is under Archived now.' : 'Restored to your active projects.');
  }

  function open(id: number) {
    useNav.getState().openProject(id).catch((e) => {
      console.error('project_open failed', e);
      useUi.getState().say('Could not open that project.');
    });
  }

  return (
    <>
      <div className="p-head">
        <h1>Projects</h1>
        <div className="seg slim">
          <button type="button" className={archived ? '' : 'on'} onClick={() => setArchived(false)}>Active</button>
          <button type="button" className={archived ? 'on' : ''} onClick={() => setArchived(true)}>Archived</button>
        </div>
        <span className="grow" />
        <label className="search" id="pSearchWrap">
          <Icon name="search" />
          <input
            id="pSearch"
            type="search"
            placeholder="Search projects"
            aria-label="Search projects"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <Pop
          label="Sort projects"
          side="bottom-end"
          open={sortOpen}
          onOpenChange={setSortOpen}
          trigger={
            <button type="button" className={sortOpen ? 'pill open' : 'pill'} id="pSort">
              <Icon name="sort" />
              {sortLabel}
            </button>
          }
        >
          <h5>Sort by</h5>
          {SORTS.map((s) => (
            <Opt key={s.by} on={sort === s.by} onSelect={() => { setSort(s.by); setSortOpen(false); }}>
              {s.label}
            </Opt>
          ))}
        </Pop>
        <Pop
          label="New project"
          side="bottom-end"
          open={newOpen}
          onOpenChange={setNewOpen}
          trigger={
            <button type="button" className="btn accent" id="pNew">
              <Icon name="plus" />
              New project
            </button>
          }
        >
          <NamePop
            title="New project"
            confirm="Create project"
            onSubmit={async (name) => {
              const created = await projectCreate(name);
              setNewOpen(false);
              await useNav.getState().openProject(created.id);
            }}
            onCancel={() => setNewOpen(false)}
          />
        </Pop>
        {who !== null ? (
          <span className="who">
            <span>{who}</span>
            <button type="button" className="link" onClick={() => void useSession.getState().signOut()}>Sign out</button>
          </span>
        ) : null}
      </div>
      <div className="p-grid">
        {loadError ? (
          <div className="empty" style={{ gridColumn: '1 / -1' }}>
            <b>Could not load the projects.</b>
            <button type="button" className="link" onClick={() => setAttempt((n) => n + 1)}>Try again</button>
          </div>
        ) : list === null ? null : shown.length > 0 ? (
          shown.map((card) => (
            <ProjectCardView
              key={card.id}
              info={info}
              card={card}
              onOpen={() => open(card.id)}
              onRename={(name) => rename(card.id, name)}
              onArchive={(value) => void setProjectArchived(card.id, value)}
            />
          ))
        ) : (
          <div className="empty" style={{ gridColumn: '1 / -1' }}>
            <b>{searching ? 'No project matches that search.' : archived ? 'Nothing archived.' : 'No projects yet.'}</b>
            {searching || archived ? null : <span>Press New project to start one.</span>}
          </div>
        )}
      </div>
    </>
  );
}
