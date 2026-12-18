// The row of tabs, above the page and to the right of the left menu. A tab says its project's name, or its page's name, with the page's icon;
// a small turning mark shows while its project is making something. "+" opens a new tab on Projects, a tab's "x"
// closes it, and the keys are a browser's: Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab, and a middle click closes.
// With many tabs they get narrower, then the row scrolls.
import { useEffect, useRef, useState } from 'react';
import type { KeyboardEvent as ReactKeyboardEvent, MouseEvent, WheelEvent } from 'react';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import add from '@material-symbols/svg-400/rounded/add.svg?raw';
import closeX from '@material-symbols/svg-400/rounded/close.svg?raw';
import { onGensChanged, onProjectsChanged } from '../lib/events';
import { listProjects } from '../lib/ipc';
import { Sym } from '../ui/Sym';
import { MANAGE_PAGES } from './nav';
import { PAGE } from './pages';
import { useTabs } from './tabs';
import type { Tab } from './tabs';

/** While items change, the projects are read again at most this often (ms). */
const READ_EVERY = 1000;

interface ProjectNow {
  name: string;
  /** How many items of the project are being made. */
  running: number;
}

/** Every project's name and how many of its items are being made now, kept current while the row is shown. */
function useProjectsNow(): ReadonlyMap<number, ProjectNow> {
  const [now, setNow] = useState<ReadonlyMap<number, ProjectNow>>(() => new Map());
  useEffect(() => {
    let live = true;
    let last = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stops: (() => void)[] = [];
    const read = () => {
      last = Date.now();
      listProjects(false).then(
        (list) => {
          if (!live) return;
          setNow(new Map(list.map((p) => [p.id, { name: p.name, running: p.running }])));
          useTabs.getState().name(new Map(list.map((p) => [p.id, p.name])));
        },
        (e) => console.error('list_projects failed', e),
      );
    };
    // At once when nothing was read for a while, else when the wait is over: a new item's mark shows without a pause.
    const soon = () => {
      if (timer !== undefined) return;
      timer = setTimeout(
        () => {
          timer = undefined;
          read();
        },
        Math.max(0, last + READ_EVERY - Date.now()),
      );
    };
    const keep = (un: () => void) => {
      if (live) stops.push(un);
      else un();
    };
    read();
    void onProjectsChanged(soon).then(keep);
    void onGensChanged(soon).then(keep);
    return () => {
      live = false;
      clearTimeout(timer);
      for (const stop of stops) stop();
    };
  }, []);
  return now;
}

function TabItem(props: { tab: Tab; isOpen: boolean; name: string; isMaking: boolean }) {
  const { tab, isOpen, name, isMaking } = props;
  const show = () => useTabs.getState().show(tab.id);
  const close = () => useTabs.getState().close(tab.id);
  return (
    <HStack
      role="tab"
      aria-selected={isOpen}
      aria-label={name}
      tabIndex={isOpen ? 0 : -1}
      data-tab={tab.id}
      gap={2}
      vAlign="center"
      paddingInlineStart={3}
      paddingInlineEnd={1}
      // as wide as a tab likes to be while there is room; with many tabs they get narrower, down to a smallest width
      className={`h-9 w-60 min-w-32 shrink cursor-default rounded-t-md border-x border-t select-none ${
        isOpen ? 'border-border bg-surface text-primary' : 'border-transparent text-secondary hover:bg-overlay-hover hover:text-primary'
      }`}
      onClick={show}
      onKeyDown={(e: ReactKeyboardEvent) => {
        if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return;
        e.preventDefault();
        show();
      }}
      // A middle click closes the tab, as in a browser (and never starts the wheel's own scrolling).
      onMouseDown={(e: MouseEvent) => {
        if (e.button === 1) e.preventDefault();
      }}
      onAuxClick={(e: MouseEvent) => {
        if (e.button !== 1) return;
        e.preventDefault();
        close();
      }}>
      <Sym svg={isOpen ? PAGE[tab.page].iconOn : PAGE[tab.page].icon} size={18} />
      <StackItem size="fill" className="min-w-0">
        <Text type="label" color="inherit" maxLines={1} display="block">
          {name}
        </Text>
      </StackItem>
      {isMaking ? <Spinner size="sm" aria-label="Something is being made in this tab" /> : null}
      <IconButton
        label={`Close the tab ${name}`}
        variant="ghost"
        size="sm"
        icon={<Sym svg={closeX} size={16} />}
        onClick={(e: MouseEvent) => {
          e.stopPropagation();
          close();
        }}
      />
    </HStack>
  );
}

export function TabBar({ isManager }: { isManager: boolean }) {
  const tabs = useTabs((s) => s.tabs);
  const active = useTabs((s) => s.active);
  const projects = useProjectsNow();
  const strip = useRef<HTMLElement>(null);

  // The keys of a browser, wherever the focus is.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      const key = e.key.toLowerCase();
      const all = useTabs.getState();
      if (key === 'tab') {
        e.preventDefault();
        all.step(e.shiftKey ? -1 : 1);
      } else if (e.shiftKey || e.repeat) {
        return;
      } else if (key === 't') {
        e.preventDefault();
        all.add();
      } else if (key === 'w') {
        e.preventDefault();
        all.close();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, []);

  // The open tab is always in view, also in a row that scrolls.
  useEffect(() => {
    strip.current?.querySelector(`[data-tab="${active}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [active, tabs.length]);

  return (
    // The row lies one line over the page's top edge, so the open tab has no line under it and reads as the top of
    // its page. It starts a little to the right, clear of the page's round corner.
    <HStack gap={1} vAlign="end" paddingInlineStart={3} paddingInlineEnd={2} paddingBlockStart={1.5} aria-label="Tabs" role="group" className="relative z-10 -mb-px shrink-0">
      <HStack
        ref={strip}
        role="tablist"
        aria-label="Open tabs"
        gap={0.5}
        vAlign="end"
        className="min-w-0 shrink overflow-x-auto [scrollbar-width:none]"
        // the wheel moves a row that is wider than the window sideways
        onWheel={(e: WheelEvent<HTMLElement>) => {
          if (e.deltaY !== 0 && e.deltaX === 0) e.currentTarget.scrollLeft += e.deltaY;
        }}>
        {tabs.map((t) => {
          // a page only managers have is the Projects page for anyone else
          const page = MANAGE_PAGES.includes(t.page) && !isManager ? 'projects' : t.page;
          const project = page === 'project' && t.projectId !== null ? projects.get(t.projectId) : undefined;
          const name = page === 'project' ? (project?.name ?? t.projectName ?? PAGE.project.label) : PAGE[page].label;
          return (
            <TabItem
              key={t.id}
              tab={page === t.page ? t : { ...t, page }}
              isOpen={t.id === active}
              name={name}
              isMaking={(project?.running ?? 0) > 0}
            />
          );
        })}
      </HStack>
      <HStack vAlign="center" className="h-9 shrink-0">
        <IconButton label="New tab" tooltip="New tab (Ctrl + T)" variant="ghost" size="sm" icon={<Sym svg={add} size={18} />} onClick={() => useTabs.getState().add()} />
      </HStack>
    </HStack>
  );
}
