import { useEffect } from 'react';
import type { AppInfo } from '../lib/ipc';
import { APP_NAME } from '../lib/appName';
import { canManage } from '../lib/manage';
import { ManageButton, ManageCrumbs } from '../manage/ManageNav';
import { ManagePage } from '../manage/ManagePage';
import { useNav } from '../state/nav';
import { useSession } from '../state/session';
import { ProjectsPage } from '../projects/ProjectsPage';
import { Toast } from '../ui/Toast';
import { ProjectPage } from '../project/ProjectPage';
import { TopBar } from '../project/TopBar';
import { UpdateNotice } from './UpdateNotice';

export function Shell({ info }: { info: AppInfo }) {
  const navPage = useNav((s) => s.page);
  const projectId = useNav((s) => s.projectId);
  const showProjects = useNav((s) => s.showProjects);
  // Managers and admins only: anyone else never gets the Manage button or page (the projects show instead).
  const manager = useSession((s) => canManage(s.auth));
  const page = navPage === 'manage' && !manager ? 'projects' : navPage;
  const onProject = page === 'project' && projectId !== null;

  useEffect(() => {
    if (useNav.getState().page === 'loading') void useNav.getState().start();
  }, []);

  return (
    <div id="app" className={page === 'projects' || page === 'failed' || page === 'manage' ? 'is-projects' : undefined}>
      <header className="topbar">
        <button type="button" className="brand" aria-label={`${APP_NAME}, all projects`} onClick={showProjects}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect width="24" height="24" rx="7" style={{ fill: 'var(--accent)' }} />
            <path
              d="M9.2 7.4v9.2a.5.5 0 0 0 .76.43l7.5-4.6a.5.5 0 0 0 0-.86l-7.5-4.6a.5.5 0 0 0-.76.43z"
              style={{ fill: 'var(--on-accent)' }}
            />
          </svg>
          <span>{APP_NAME}</span>
        </button>
        {onProject ? <TopBar projectId={projectId} /> : page === 'manage' ? <ManageCrumbs /> : <span className="grow" />}
        {manager ? <ManageButton on={page === 'manage'} /> : null}
        <UpdateNotice />
      </header>
      {page === 'projects' ? (
        <main className="projects scroll">
          <ProjectsPage info={info} />
        </main>
      ) : page === 'failed' ? (
        <main className="projects scroll">
          <div className="empty">
            <b>Could not load your projects.</b>
            <button type="button" className="link" onClick={() => void useNav.getState().start()}>Try again</button>
          </div>
        </main>
      ) : page === 'manage' ? (
        <main className="projects scroll">
          <ManagePage />
        </main>
      ) : null}
      {onProject ? <ProjectPage info={info} projectId={projectId} /> : null}
      <Toast />
    </div>
  );
}
