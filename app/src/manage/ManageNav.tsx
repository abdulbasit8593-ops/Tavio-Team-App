import { useNav } from '../state/nav';
import { Glyph } from './parts';

/** The top bar's Manage button. The shell shows it to managers and admins only. */
export function ManageButton({ on }: { on: boolean }) {
  return (
    <button
      type="button"
      className={on ? 'mg-top on' : 'mg-top'}
      aria-current={on ? 'page' : undefined}
      onClick={() => useNav.getState().showManage()}
    >
      <Glyph name="team" />
      <span>Manage</span>
    </button>
  );
}

/** "Projects / Manage" in the top bar while the Manage page is open: Projects leads back. */
export function ManageCrumbs() {
  return (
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
      <span className="here">Manage</span>
    </nav>
  );
}
