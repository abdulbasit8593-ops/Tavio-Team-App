// The row of tabs at the top of the window, as in a browser. Each tab is its own place in the app: its own page and
// its own open project. Working in one tab never changes another.
//
// The Make form belongs to the PROJECT, not to the tab: every project shows its own last form (the side, the model,
// the way of making, the prompt, the references, the settings), whichever tab opens it, and also after the app was
// closed and opened again. A project that is opened for the first time starts with an empty prompt and no
// references, on the model and settings the person was working with. A tab that has no project yet has a form of its
// own until it opens one. (`keyOf` is the name a form is kept under.)
//
// How it is built: only the open tab's page is on the screen. `useNav` (nav.ts) is always the place of the open tab,
// so everything that moved "the app" before (the left menu, a page's own buttons, an AI agent's "show me") now moves
// the open tab. The stores a page reads are kept once per app, so the parts of them that belong to a tab are swapped
// when the person leaves one tab and enters another:
//
//   follows the tab     the page and the project (here), the project's gallery with its filter, the picked item
//                       and whether the viewer was open (state/history.ts and the project page), the project the
//                       app core counts as open (`project_open`)
//   follows the project the Make form (model, prompt, files, settings: the whole store of state/composer.ts)
//   shared by all tabs  who is signed in, the list of models the managers offer, the gallery's look (grid or list,
//                       tile size, group by day), the width of the viewer, the toasts, "Shown by your agent", and
//                       everything that is being made (it goes on in the app core whichever tab is open)
//
// The Make form is taken and put back whole, through the store's own `getState` and `setState`: every field that is
// not an action, never read inside. So whatever one form is made of follows the tab, also what is added to it later
// (the other side's form, Video or Picture, that the store puts aside in `parked` is one such field). The only things
// used of the store by name are public ones: `loaded`, `model`, `draft`, `flash`, the three fields that belong to the
// app and not to a form (`models`, `loaded`, `loadError`), and `init()`, `modelsChanged()` and `loadFrom()`.
import { create } from 'zustand';
import { projectOpen } from '../lib/ipc';
import type { Row } from '../lib/ipc';
import { loadPref } from '../lib/prefs';
import { useComposer } from '../state/composer';
import { swept } from '../state/incoming';
import type { FormFiles } from '../state/incoming';
import { useHistory } from '../state/history';
import type { FilterState } from '../state/history';
import { PAGES, useNav } from './nav';
import type { Page } from './nav';

export interface Tab {
  id: string;
  page: Page;
  /** The project this tab has open; it stays while the tab looks at another page (its "last project"). */
  projectId: number | null;
  /** The project's name as it was last read, so the tab can say it before the projects are read again. */
  projectName: string | null;
}

/** Where a new tab starts; nothing means the Projects page. */
export interface Place {
  page: Page;
  projectId: number | null;
  projectName?: string | null;
}

/** What the gallery of a tab's project showed when the tab was left. */
export interface TabView {
  projectId: number;
  filter: FilterState;
  selectedId: number | null;
  viewing: boolean;
}

interface TabsState {
  /** Whose tabs these are: the person's id, 'local' without a team server, null while nobody is signed in. */
  who: string | null;
  tabs: Tab[];
  /** The id of the open tab. */
  active: string;
  /** Takes the tabs of this person as they were left the last time (one tab on Projects when there are none). */
  start(who: string | null): void;
  /** A new tab, opened at once. */
  add(place?: Place): void;
  /** Closes a tab (the open one when none is named). Closing the last one leaves one fresh tab. */
  close(id?: string): void;
  /** Opens a tab that is already in the row. */
  show(id: string): void;
  /** The next (1) or the previous (-1) tab, around the ends. */
  step(by: 1 | -1): void;
  /** The projects' names as they are now: a tab keeps its project's name for the next start. */
  name(names: ReadonlyMap<number, string>): void;
}

/** The Make form as its store holds it: every field that is not an action. Opaque: it is never read inside. */
type Form = Record<string, unknown>;
type ComposerData = Partial<ReturnType<typeof useComposer.getState>>;

function formOf(state: object): Form {
  const out: Form = {};
  for (const [k, v] of Object.entries(state)) if (typeof v !== 'function') out[k] = v;
  return out;
}

/** The form before anything was read: the page that needs the Make form starts it (`startForm`). */
const BLANK: Form = formOf(useComposer.getInitialState());

/**
 * The fields of the store that belong to the app and not to one form: the list of models the managers offer, and
 * whether it was read. Every other field is the form's own (its model, what is typed, attached and set, the other
 * side's form that is put aside, the line a manager's change left).
 */
const APP_WIDE: readonly string[] = ['models', 'loaded', 'loadError'];

/** The names of a form's fields, two levels deep: a form kept from the last time is only put back into a form of the same build. */
function shapeOf(form: Form): string {
  const inner = (v: unknown) => (v !== null && typeof v === 'object' && !Array.isArray(v) ? Object.keys(v).sort() : []);
  return JSON.stringify(
    Object.keys(form)
      .sort()
      .map((k) => [k, inner(form[k])]),
  );
}
const SHAPE = shapeOf(BLANK);

/**
 * An item with nothing in it. Putting it "back into the form" (`loadFrom`, what "Use again" does) empties what was
 * typed and attached and keeps the model and its settings: that is how a new tab's form starts. Its size is one no
 * model has, and it names no model and no setting, so nothing in the form's settings moves.
 */
const NOTHING: Row = {
  id: 0,
  project_id: 0,
  created_at: 0,
  status: 0,
  progress: 0,
  mode: '',
  prompt: '',
  params_json: '{}',
  width: 0,
  height: 0,
  duration_ms: 0,
  resolution: 255,
  has_audio: false,
  downloaded: false,
  error_code: null,
  error_reason: null,
  poster: null,
  preview: null,
  proxy: null,
  model: '',
  download_path: null,
  refs: [],
};

/** The name a tab's Make form is kept under: its project's, so a project has one form in every tab. */
const keyOf = (tab: { id: string; projectId: number | null }): string => (tab.projectId !== null ? `p${tab.projectId}` : tab.id);
/** The forms of this many projects are kept for the next start: the ones used last. */
const KEEP_FORMS = 40;

// The form of each project (and of each tab without a project) that is not in the store now, by `keyOf`, the one
// used last at the end. The form that is in the store now is `openKey`'s.
const forms = new Map<string, Form>();
let openKey = '';
// What the gallery of each tab that is not open showed.
const views = new Map<string, TabView>();
// Whether the open project page has its viewer open (the page says so).
let viewing = false;

/**
 * Empties the open form, for a new tab: nothing typed, nothing attached, and nothing put aside for the other side
 * (videos, pictures). The model and its settings stay, so a new tab starts where the person was working. The form is
 * not marked.
 */
function emptyForm(): void {
  const flash = useComposer.getState().flash;
  // every field of the form back to how a form starts; the model stays, and the draft is emptied below, fitted to it
  const start: Form = {};
  for (const [k, v] of Object.entries(BLANK)) if (!APP_WIDE.includes(k) && k !== 'model' && k !== 'draft') start[k] = v;
  useComposer.setState(start as ComposerData);
  try {
    useComposer.getState().loadFrom(NOTHING);
  } catch (e) {
    console.error('emptying the Make form failed', e);
  }
  useComposer.setState({ flash });
}

// The form is being read or fitted (some milliseconds): a change of tab waits for it, so the answer never lands in
// another tab's form.
let busy: Promise<void> | null = null;
function during(work: Promise<unknown>): Promise<void> {
  const run: Promise<void> = work.then(
    () => undefined,
    (e) => console.error('the Make form could not be read', e),
  );
  const mine: Promise<void> = run.finally(() => {
    if (busy === mine) busy = null;
  });
  busy = mine;
  return mine;
}
function whenFree(run: () => void): void {
  if (busy) void busy.then(() => whenFree(run));
  else run();
}

/** Puts a kept form back. What the managers offer may have changed while it was not shown: the form follows. */
function putForm(form: Form): void {
  // the list of models is the app's, not a form's: the one that was read stays (a kept form carries none)
  const now = useComposer.getState();
  const app = now.loaded ? { models: now.models, loaded: true, loadError: now.loadError } : {};
  // every field: one the kept form does not have is as a form starts, never what the form before left in the store
  useComposer.setState({ ...BLANK, ...form, ...app } as ComposerData);
  // a file that was on its way in when the app was closed never arrives: its entry goes (`state/incoming.ts`)
  useComposer.getState().applyForm((files) => swept(files, useComposer.getState().models));
  if (useComposer.getState().loaded) void during(useComposer.getState().modelsChanged());
}

/** The id of the open tab. */
export function openTabId(): string {
  return useTabs.getState().active;
}

/** The name of the Make form that is shown now (a project's, or a tab's that has no project yet). */
export function openFormKey(): string {
  return openKey;
}

/** Keeps the form that is in the store under its own name, as the one used last. */
function keepOpen(): void {
  if (openKey === '') return;
  // A form that was never read keeps what was kept for it. A form with no model (the managers offer none) holds
  // nothing to keep.
  const open = useComposer.getState();
  if (!open.loaded) return;
  forms.delete(openKey);
  if (open.model !== null) forms.set(openKey, formOf(open));
  // only the forms used last are kept
  for (const old of forms.keys()) {
    if (forms.size <= KEEP_FORMS) break;
    forms.delete(old);
  }
}

/** Puts the form kept under `key` into the store; a project that has none yet starts with an empty form. */
function takeForm(key: string): void {
  openKey = key;
  const kept = forms.get(key);
  // a kept form with no model was left while the managers offered none: it starts as a new one does
  const form = kept && kept.model != null ? kept : undefined;
  const open = useComposer.getState();
  if (form) putForm(form);
  // a project's first form: the same model and settings, nothing typed and nothing attached
  else if (open.loaded && open.model !== null) emptyForm();
  // nothing was read yet: the page that needs the form reads it (`startForm`), and it starts empty then
  else useComposer.setState(BLANK as ComposerData);
}

/**
 * The open tab went to another project (or to its first one): the form that was shown is kept for its own project
 * and the new project's form is shown. Nothing happens while the tab stays with its project.
 */
function followProject(): void {
  whenFree(() => {
    const { tabs, active } = useTabs.getState();
    const tab = tabs.find((t) => t.id === active);
    if (!tab || keyOf(tab) === openKey) return;
    keepOpen();
    takeForm(keyOf(tab));
    keepSoon();
  });
}

/**
 * Changes the files of one Make form (named by `openFormKey` when the work began), whether it is the one shown now
 * or not, with a plain function of the form's own data (`state/incoming.ts`). A file that was being read while the
 * person went to another tab or project so lands in the form it was given to, and in no other.
 */
export function inTab(key: string, alter: (form: FormFiles) => FormFiles): void {
  if (openKey === key) {
    useComposer.getState().applyForm(alter);
    return;
  }
  const kept = forms.get(key);
  if (!kept) return;
  // the kept form is handed to the form's own function and taken back whole: it is still never read in here
  forms.set(key, { ...kept, ...alter(kept as unknown as FormFiles) });
  keepSoon();
}

/**
 * The page that shows the Make form, or puts something into it, calls this first. The form is read when it was not
 * yet. That only happens for a project (or a tab) that has no form kept, so it starts empty: the model and settings
 * of the last time, nothing typed and nothing attached.
 */
export function startForm(): Promise<void> {
  if (useComposer.getState().loaded) return busy ?? Promise.resolve();
  return (
    busy ??
    during(
      useComposer
        .getState()
        .init()
        .then(() => {
          const s = useComposer.getState();
          if (!s.loaded) return; // it could not be read: the form says so, with Try again
          if (s.model !== null) emptyForm();
        }),
    )
  );
}

/** The managers changed what is offered (`models-changed`): the open tab's form follows. */
export function followModels(): void {
  whenFree(() => {
    // a form that was never read (no project page was opened yet) is read when its page opens (`startForm`)
    if (!useComposer.getState().loaded) return;
    void during(useComposer.getState().modelsChanged());
  });
}

/** The project page says whether its viewer is open, so the tab can open it again. */
export function noteViewing(on: boolean): void {
  viewing = on;
}

/** What this tab's gallery showed when the tab was left, when it was this project's. */
export function keptView(projectId: number): TabView | null {
  const v = views.get(useTabs.getState().active);
  return v && v.projectId === projectId ? v : null;
}

let made = 0;
function newTab(place?: Place): Tab {
  made += 1;
  return {
    id: `t${Date.now().toString(36)}${made}`,
    page: place?.page ?? 'projects',
    projectId: place?.projectId ?? null,
    projectName: place?.projectName ?? null,
  };
}

/** The person leaves this tab: the form that is shown and the tab's gallery view are kept for when they come back. */
function leave(tab: Tab): void {
  keepOpen();
  const h = useHistory.getState();
  if (tab.page === 'project' && tab.projectId !== null && h.projectId === tab.projectId) {
    views.set(tab.id, { projectId: tab.projectId, filter: h.filter, selectedId: h.selectedId, viewing });
  } else {
    views.delete(tab.id);
  }
  viewing = false;
}

/** The person enters this tab: its project's form is shown, and the app (and the app core) is at its page and project. */
function enter(tab: Tab): void {
  takeForm(keyOf(tab));
  useNav.setState({ page: tab.page, projectId: tab.projectId });
  if (tab.page === 'project' && tab.projectId !== null) {
    void projectOpen(tab.projectId).catch((e) => console.error('project_open failed', e));
  }
}

// ---- kept for the next start (per person on this computer) ----

const KEEP_MS = 400;
let keepTimer: ReturnType<typeof setTimeout> | undefined;

function keepNow(): void {
  clearTimeout(keepTimer);
  keepTimer = undefined;
  const { who, tabs, active } = useTabs.getState();
  if (who === null) return;
  // every kept form and the one that is shown, without the list of models (that is the app's, read at every start)
  const slim = (form: Form): Form => ({ ...form, models: [] });
  const all = new Map(forms);
  const open = useComposer.getState();
  if (openKey !== '' && open.loaded && open.model !== null) {
    all.delete(openKey);
    all.set(openKey, formOf(open));
  }
  const kept: Record<string, Form> = {};
  for (const [key, form] of [...all].slice(-KEEP_FORMS)) kept[key] = slim(form);
  const write = (withForms: boolean) =>
    localStorage.setItem(`takes.tabs.${who}`, JSON.stringify({ v: 2, shape: SHAPE, active, tabs, forms: withForms ? kept : {} }));
  try {
    write(true);
  } catch {
    try {
      write(false); // no room for the forms: the tabs themselves are still kept
    } catch {
      // storage blocked or full: the tabs are simply not there the next time
    }
  }
}

function keepSoon(): void {
  if (keepTimer === undefined) keepTimer = setTimeout(keepNow, KEEP_MS);
}

interface Kept {
  tabs: Tab[];
  active: string;
  forms: Map<string, Form>;
}

/** The tabs of the last time when they have the right shape, else null; nothing in them is trusted. */
function readKept(who: string): Kept | null {
  const raw: unknown = loadPref<unknown>(`tabs.${who}`, null);
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  // the tabs of an older build (v 1) are taken; its forms were one for a tab and are not
  if ((r.v !== 1 && r.v !== 2) || !Array.isArray(r.tabs)) return null;
  const sameBuild = r.shape === SHAPE;
  const tabs: Tab[] = [];
  const kept = new Map<string, Form>();
  for (const item of r.tabs as unknown[]) {
    if (item === null || typeof item !== 'object') continue;
    const t = item as Record<string, unknown>;
    if (typeof t.id !== 'string' || t.id === '' || tabs.some((x) => x.id === t.id)) continue;
    const projectId = typeof t.projectId === 'number' && Number.isInteger(t.projectId) ? t.projectId : null;
    const known = typeof t.page === 'string' && (PAGES as readonly string[]).includes(t.page) ? (t.page as Page) : 'projects';
    const page: Page = known === 'project' && projectId === null ? 'projects' : known;
    tabs.push({ id: t.id, page, projectId, projectName: typeof t.projectName === 'string' ? t.projectName : null });
  }
  if (tabs.length === 0) return null;
  if (r.v === 2 && sameBuild && r.forms !== null && typeof r.forms === 'object' && !Array.isArray(r.forms)) {
    for (const [key, form] of Object.entries(r.forms as Record<string, unknown>)) {
      if (form !== null && typeof form === 'object' && !Array.isArray(form) && (form as Form).loaded === true) kept.set(key, form as Form);
    }
  }
  const active = typeof r.active === 'string' && tabs.some((t) => t.id === r.active) ? r.active : tabs[0].id;
  return { tabs, active, forms: kept };
}

const FIRST = newTab();

export const useTabs = create<TabsState>((set, get) => ({
  who: null,
  tabs: [FIRST],
  active: FIRST.id,

  start(who) {
    if (who === get().who) return;
    // What the person who was here had is kept under their own name; a form belongs to a person.
    keepNow();
    forms.clear();
    openKey = '';
    views.clear();
    viewing = false;
    useComposer.setState(BLANK as ComposerData);
    const kept = who === null ? null : readKept(who);
    if (kept) {
      for (const [id, form] of kept.forms) forms.set(id, form);
      set({ who, tabs: kept.tabs, active: kept.active });
      enter(kept.tabs.find((t) => t.id === kept.active)!);
      return;
    }
    const tab = newTab();
    set({ who, tabs: [tab], active: tab.id });
    enter(tab);
  },

  add(place) {
    whenFree(() => {
      const { tabs, active } = get();
      const from = tabs.find((t) => t.id === active);
      if (from) leave(from);
      const tab = newTab(place);
      set({ tabs: [...tabs, tab], active: tab.id });
      enter(tab);
      keepSoon();
    });
  },

  close(named) {
    whenFree(() => {
      const { tabs, active } = get();
      // the open tab as it is when this runs: two quick presses of Ctrl+W close two tabs
      const id = named ?? active;
      const at = tabs.findIndex((t) => t.id === id);
      if (at < 0) return;
      // the form that is shown stays with its project; a tab that never had a project takes its own form with it
      if (id === active) keepOpen();
      forms.delete(id);
      views.delete(id);
      if (tabs.length === 1) {
        const tab = newTab();
        viewing = false;
        set({ tabs: [tab], active: tab.id });
        enter(tab);
      } else {
        const rest = tabs.filter((t) => t.id !== id);
        if (id === active) {
          // as a browser does: the tab that was to its right, else the last one
          const to = rest[Math.min(at, rest.length - 1)];
          viewing = false;
          set({ tabs: rest, active: to.id });
          enter(to);
        } else {
          set({ tabs: rest });
        }
      }
      keepSoon();
    });
  },

  show(id) {
    whenFree(() => {
      const { tabs, active } = get();
      const to = tabs.find((t) => t.id === id);
      if (!to || id === active) return;
      const from = tabs.find((t) => t.id === active);
      if (from) leave(from);
      set({ active: id });
      enter(to);
      keepSoon();
    });
  },

  step(by) {
    whenFree(() => {
      const { tabs, active } = get();
      if (tabs.length < 2) return;
      const at = tabs.findIndex((t) => t.id === active);
      get().show(tabs[(at + by + tabs.length) % tabs.length].id);
    });
  },

  name(names) {
    const { tabs } = get();
    let changed = false;
    const next = tabs.map((t) => {
      const name = t.projectId === null ? undefined : names.get(t.projectId);
      if (name === undefined || name === t.projectName) return t;
      changed = true;
      return { ...t, projectName: name };
    });
    if (!changed) return;
    set({ tabs: next });
    keepSoon();
  },
}));

// The open tab goes where the app goes.
useNav.subscribe((s) => {
  const { tabs, active } = useTabs.getState();
  const tab = tabs.find((t) => t.id === active);
  if (!tab || (tab.page === s.page && tab.projectId === s.projectId)) return;
  // its gallery's kept view was for the page it was on
  views.delete(active);
  const projectName = tab.projectId === s.projectId ? tab.projectName : null;
  useTabs.setState({ tabs: tabs.map((t) => (t.id === active ? { ...t, page: s.page, projectId: s.projectId, projectName } : t)) });
  // another project: its own Make form
  if (tab.projectId !== s.projectId) followProject();
  keepSoon();
});

// What is typed and attached is kept for the next start a moment after it changes, and when the window closes.
useComposer.subscribe(keepSoon);
if (typeof window !== 'undefined') {
  window.addEventListener('pagehide', keepNow);
  window.addEventListener('beforeunload', keepNow);
}

/**
 * Remembers the open tab and the Make form that is shown; the answer says later whether both are still the same. For
 * work that takes a while and then puts something into the Make form (reading a file, saving an item first): what
 * was asked for in one tab or project never lands in the form of another.
 */
export function openTab(): () => boolean {
  const id = useTabs.getState().active;
  const key = openKey;
  return () => useTabs.getState().active === id && openKey === key;
}
/** What is said when the person went to another tab or project before the file was ready. */
export const MOVED_ON = 'You went to another tab or project before this was ready, so it was not added. Add it again where you want it.';

/** Opens a project in a new tab. Rejects, and makes no tab, when the project cannot be opened. */
export async function openInNewTab(projectId: number, projectName: string): Promise<void> {
  await projectOpen(projectId);
  useTabs.getState().add({ page: 'project', projectId, projectName });
}
