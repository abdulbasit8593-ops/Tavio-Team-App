import { useEffect, useState } from 'react';
import { listProjects } from '../lib/ipc';
import type { ProjectCard } from '../lib/ipc';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { useUi } from '../state/ui';
import { Icon } from '../ui/Icon';
import { Opt, Pop } from '../ui/Pop';

const LIST_FAILED = 'Could not load your projects.';
const OPEN_FAILED = 'Could not open that project.';
const TROUBLE_TITLE = 'The server has a problem. Your requests are kept and sent when it is fixed.';
const OFFLINE_TITLE = 'No connection to the server. Your requests are kept and sent when it is back.';

/** Active and archived projects (the open one may be archived); the toast says when they cannot be read. */
async function loadProjects(): Promise<ProjectCard[] | null> {
  try {
    const [active, archived] = await Promise.all([listProjects(false), listProjects(true)]);
    return [...active, ...archived];
  } catch (e) {
    console.error('list_projects failed', e);
    useUi.getState().say(LIST_FAILED);
    return null;
  }
}

/** The top bar's middle and end on a project page: Projects / <project switcher>, Offline, and the generating pill. */
export function TopBar({ projectId }: { projectId: number }) {
  const running = useUi((s) => s.running);
  const offline = useSession((s) => s.auth?.mode === 'server' && !s.auth.online);
  const trouble = useSession((s) => s.auth?.mode === 'server' && s.auth.online && s.auth.link === 'trouble');
  const [projects, setProjects] = useState<ProjectCard[] | null>(null);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let live = true;
    void loadProjects().then((l) => { if (live && l) setProjects(l); });
    return () => { live = false; };
  }, [projectId]);

  // Counts change while videos are made: read them again each time the switcher opens.
  function onOpenChange(next: boolean) {
    setOpen(next);
    if (next) void loadProjects().then((l) => { if (l) setProjects(l); });
  }

  async function goTo(id: number) {
    setOpen(false);
    if (id === projectId) return;
    try {
      await useNav.getState().openProject(id);
    } catch (e) {
      console.error('project_open failed', e);
      useUi.getState().say(OPEN_FAILED);
    }
  }

  function allProjects() {
    setOpen(false);
    useNav.getState().showProjects();
  }

  const name = projects?.find((p) => p.id === projectId)?.name ?? '';
  const active = (projects ?? []).filter((p) => !p.archived).sort((a, b) => b.opened_at - a.opened_at);

  return (
    <>
      <nav className="crumbs" aria-label="Location">
        <a
          href="#projects"
          onClick={(e) => {
            e.preventDefault();
            useNav.getState().showProjects();
          }}
        >
          Projects
        </a>
        <span className="sep">/</span>
        <Pop
          label="Switch project"
          open={open}
          onOpenChange={onOpenChange}
          trigger={
            <button type="button" className={open ? 'cur open' : 'cur'} id="projSwitch">
              <span>{name}</span>
              <Icon name="chevDown" />
            </button>
          }
        >
          <h5>Switch project</h5>
          {active.map((p) => (
            <Opt key={p.id} on={p.id === projectId} end={<span className="cnt">{p.count}</span>} onSelect={() => void goTo(p.id)}>
              {p.name}
            </Opt>
          ))}
          <div className="pop-sep" />
          <Opt icon="folder" onSelect={allProjects}>All projects</Opt>
        </Pop>
      </nav>
      {trouble ? <span className="running offline" title={TROUBLE_TITLE}>Server trouble</span> : null}
      {offline ? <span className="running offline" title={OFFLINE_TITLE}>Offline</span> : null}
      {running > 0 ? (
        <span className="running">
          <span className="spin" />
          <span>{running} generating</span>
        </span>
      ) : null}
    </>
  );
}
