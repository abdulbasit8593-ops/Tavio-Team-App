// The app's frame: the left menu over the whole height of the window, and to its right the row of tabs with the page
// under it. Everyone gets the same frame; managers and the owner see one more group of pages, Manage. The left menu
// starts closed (icons only) every time the app starts; its button at the very top opens it, and it stays open until
// the button is pressed again.
import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import { AppShell } from '@astryxdesign/core/AppShell';
import { Badge } from '@astryxdesign/core/Badge';
import { Banner } from '@astryxdesign/core/Banner';
import { Divider } from '@astryxdesign/core/Divider';
import { SideNav, SideNavCollapseButton, SideNavItem, SideNavSection } from '@astryxdesign/core/SideNav';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import accountCircle from '@material-symbols/svg-400/rounded/account_circle.svg?raw';
import menuLines from '@material-symbols/svg-400/rounded/menu.svg?raw';
import type { AppInfo } from '../lib/ipc';
import { canManage } from '../lib/manage';
import { useSession } from '../state/session';
import { Sym } from '../ui/Sym';
import { MANAGE_PAGES, useNav } from './nav';
import { followNeeds, useNeeds } from './needs';
import { PageBoundary } from './PageBoundary';
import type { Page } from './nav';
import { PAGE } from './pages';
import { TabBar } from './TabBar';
import { useTabs } from './tabs';
import { CostsPage } from './pages/CostsPage';
import { HistoryPage } from './pages/HistoryPage';
import { KeysPage } from './pages/KeysPage';
import { LibraryPage } from './pages/LibraryPage';
import { ModelsPage } from './pages/ModelsPage';
import { NeedsPage } from './pages/NeedsPage';
import { PeoplePage } from './pages/PeoplePage';
import { ProductionPage } from './pages/ProductionPage';
import { ProjectsPage } from './pages/ProjectsPage';
import { SettingsPage } from './pages/SettingsPage';
import { followUiShow, useShown } from './shown';
import { ProjectPage } from './project/ProjectPage';
import { DeadlineLine, useDeadlineLine } from './updateDeadline';
import { DocsPage } from './pages/DocsPage';

export function Frame({ info }: { info: AppInfo }) {
  const page = useNav((s) => s.page);
  const projectId = useNav((s) => s.projectId);
  const go = useNav((s) => s.go);
  const auth = useSession((s) => s.auth);
  const manager = canManage(auth);
  // Only managers and the owner ever see a Manage page; anyone else lands on their projects.
  const shown: Page = MANAGE_PAGES.includes(page) && !manager ? 'projects' : page;

  // The icons of the menu are one step larger than a menu's own, so they are easy to see in the closed menu.
  const glyph = (svg: string, className?: string): ReactNode => <Sym svg={svg} size={20} className={className} />;
  // An open project is under Projects: the item stays marked, and a click on it goes back to the list.
  const isOn = (id: Page): boolean => shown === id || (id === 'projects' && shown === 'project');
  // The page that is open has the filled shape of its icon, in the accent colour.
  const mark = (id: Page): ReactNode => (isOn(id) ? glyph(PAGE[id].iconOn, 'text-(--tv-green)') : glyph(PAGE[id].icon));
  const item = (id: Page): ReactNode => (
    <SideNavItem key={id} label={PAGE[id].label} icon={mark(id)} isSelected={isOn(id)} onClick={() => go(id)} />
  );
  // The left menu is closed (icons only) at every start, whatever it was the last time: only its button opens it.
  const [isMenuClosed, setMenuClosed] = useState(true);
  const menu = useMemo(() => ({ isCollapsed: isMenuClosed, onCollapsedChange: setMenuClosed, hasButton: false }), [isMenuClosed]);
  // Each tab is its own place: a page is drawn again when another tab is opened, also when both show the same page.
  const tab = useTabs((s) => s.active);

  // What waits for this person's click is read and followed for as long as the frame is up, whichever page is open:
  // the bell counts it, and the Needs you page lists the same rows.
  const userId = useSession((s) => s.auth?.user?.id ?? null);
  useEffect(() => followNeeds(manager), [manager, userId]);
  const waiting = useNeeds(info.version).count;
  // The closed menu shows icons only, so there the count sits on the bell itself.
  const bell: ReactNode =
    isMenuClosed && waiting > 0 ? (
      <HStack className="relative">
        {mark('needs')}
        <StackItem className="absolute -top-2 -right-3">
          <Badge label={waiting > 99 ? '99+' : waiting} variant="error" />
        </StackItem>
      </HStack>
    ) : (
      mark('needs')
    );

  // An AI agent may ask the app to open a page ("show me"): follow that for as long as the frame is up.
  const agentShown = useShown((st) => st.shown);
  const dismissShown = useShown((st) => st.dismiss);
  // The line belongs to the page the agent opened, in the tab it opened it in: another tab that shows such a page, or
  // another project opened by hand, was not shown by the agent.
  const isAgentShown =
    agentShown !== null &&
    agentShown.page === shown &&
    agentShown.tab === tab &&
    (shown !== 'project' || agentShown.project === null || agentShown.project.id === projectId);
  // An update deadline is set and this app is older than it asks for.
  const updateLine = useDeadlineLine(info.version);
  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    void followUiShow().then((un) => {
      if (live) stop = un;
      else un();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, []);

  return (
    <AppShell
      contentPadding={0}
      sideNav={
        <SideNav
          collapsible={menu}
          resizable={{ defaultWidth: 248, minWidth: 208, maxWidth: 360 }}
          header={
            // The button that opens and closes the menu, where the app's name was: large, and always the first thing.
            <HStack paddingBlock={1}>
              <SideNavCollapseButton size="lg" label={isMenuClosed ? 'Open the menu' : 'Close the menu'}>
                <Sym svg={menuLines} size={24} />
              </SideNavCollapseButton>
            </HStack>
          }
          footer={
            <VStack gap={0}>
              <Divider />
              <SideNavSection title="Account" isHeaderHidden>
                {item('docs')}
                {item('settings')}
                <SideNavItem label={auth?.user?.name ?? 'This laptop'} icon={glyph(accountCircle)} onClick={() => go('settings')} />
              </SideNavSection>
            </VStack>
          }>
          <SideNavSection title="Work" isHeaderHidden>
            {item('projects')}
            {item('library')}
            <SideNavItem
              label={isMenuClosed && waiting > 0 ? `${PAGE.needs.label}: ${waiting}` : PAGE.needs.label}
              icon={bell}
              endContent={waiting > 0 ? <Badge label={waiting > 99 ? '99+' : waiting} variant="error" /> : undefined}
              isSelected={shown === 'needs'}
              onClick={() => go('needs')}
            />
          </SideNavSection>
          {manager ? <Divider /> : null}
          {manager ? (
            <SideNavSection title="Manage">
              {item('production')}
              {item('history')}
              {item('people')}
              {item('models')}
              {item('keys')}
              {item('costs')}
            </SideNavSection>
          ) : null}
        </SideNav>
      }>
      {/* The column to the right of the left menu, in the frame's tone: the row of tabs, and under it the page in its
          own darker tone with a round corner, so the open tab reads as the top of its page. */}
      <VStack gap={0} className="h-full min-h-0 w-full min-w-0 bg-body">
        <TabBar isManager={manager} />
        <VStack gap={0} className="min-h-0 flex-1 overflow-clip rounded-tl-lg border-t border-l border-border bg-surface">
          {/* The lines sit above the page, inside its box: "Update by ..." (it stays until the app has updated) and,
              under it, the agent's line. Both can show at once. */}
          {updateLine ? <DeadlineLine version={info.version} /> : null}
          {isAgentShown ? (
            <Banner
              status="info"
              container="section"
              title="Shown by your agent"
              description="Your AI agent opened this page for you."
              isDismissable
              onDismiss={dismissShown}
              collapsible={false}
            />
          ) : null}
          <StackItem size="fill" className="flex min-h-0 flex-col">
            {/* A page that breaks while it draws says so in its own area; the menu stays, and another page starts fresh. */}
            <PageBoundary key={`${tab}:${shown === 'project' ? `project-${projectId}` : shown}`}>
              {shown === 'projects' ? (
                <ProjectsPage info={info} />
              ) : shown === 'project' && projectId !== null ? (
                <ProjectPage key={projectId} info={info} projectId={projectId} />
              ) : shown === 'library' ? (
                <LibraryPage info={info} />
              ) : shown === 'keys' ? (
                <KeysPage />
              ) : shown === 'people' ? (
                <PeoplePage />
              ) : shown === 'models' ? (
                <ModelsPage />
              ) : shown === 'production' ? (
                <ProductionPage info={info} />
              ) : shown === 'history' ? (
                <HistoryPage info={info} />
              ) : shown === 'costs' ? (
                <CostsPage />
              ) : shown === 'settings' ? (
                <SettingsPage info={info} />
              ) : shown === 'docs' ? (
                <DocsPage />
              ) : shown === 'needs' ? (
                <NeedsPage info={info} />
              ) : null}
            </PageBoundary>
          </StackItem>
        </VStack>
      </VStack>
    </AppShell>
  );
}
