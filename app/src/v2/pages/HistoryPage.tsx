// Manage > History. Every generation ever sent, newest first, one row each: who asked, in which project, with which
// model through which API and key, the prompt, the settings, the reference pictures, how it ended and what it cost.
// Failed and removed ones stay in it. A click on a row opens a side panel with everything.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Badge } from '@astryxdesign/core/Badge';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Drawer, DrawerHeader } from '@astryxdesign/core/Drawer';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { Link } from '@astryxdesign/core/Link';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Switch } from '@astryxdesign/core/Switch';
import { pixel, proportional, Table } from '@astryxdesign/core/Table';
import type { TablePlugin } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { Sym } from '../../ui/Sym';
import { symIcon } from '../symIcon';
import block from '@material-symbols/svg-400/rounded/block.svg?raw';
import computer from '@material-symbols/svg-400/rounded/computer.svg?raw';
import musicNote from '@material-symbols/svg-400/rounded/music_note.svg?raw';
import refresh from '@material-symbols/svg-400/rounded/refresh.svg?raw';
import schedule from '@material-symbols/svg-400/rounded/schedule.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import warning from '@material-symbols/svg-400/rounded/warning.svg?raw';
import { create } from 'zustand';
import { clock } from '../../lib/format';
import type { AppInfo } from '../../lib/ipc';
import { managePeople, providerName, sentenceOf } from '../../lib/manage';
import { manageModels } from '../../lib/manageModels';
import type { ManagedModel } from '../../lib/manageModels';
import { openInDrive, useLinkOpens } from '../../lib/drive';
import { historyInDrive, historyOnLaptop, howLong, manageHistory, manageProjects } from '../../lib/oversight';
import type { HistoryQuery, HistoryRef, HistoryRow } from '../../lib/oversight';
import { useSession } from '../../state/session';
import { useNav } from '../nav';
import { fitColumns, useRoom } from '../tableFit';
import type { FitColumn } from '../tableFit';
import { flagOf, named, textOf, useShownFilters } from '../shown';
import { GiveUpAsk } from './GiveUp';
import { pictureSrc, posterSrc, refSrc, shortDay, videoSrc, Who } from './oversightBits';

// Google's icons, as icon components for the slots that size their icon themselves.
const RefreshIcon = symIcon(refresh);
const SearchIcon = symIcon(search);

interface Choice {
  id: string;
  name: string;
  /** A person's email and a project's short id: an AI agent may name them so. */
  email?: string;
  short?: string;
}

/** The states an AI agent's "show me" may name (`state`), as the State filter has them. */
const SHOWN_STATE: Record<string, string> = {
  done: 'done',
  finished: 'done',
  active: 'active',
  queued: 'active',
  running: 'active',
  'being made': 'active',
  failed: 'failed',
  fail: 'failed',
  cancelled: 'cancelled',
  canceled: 'cancelled',
};

/** What the History page starts with when another page opens it: Production opens it on one project. */
export const useHistoryStart = create<{ project: Choice | null; open(project: Choice): void }>((set) => ({
  project: null,
  open(project) {
    set({ project });
  },
}));

/** A row of the table: the Table wants rows it can index by any column name. */
type Row = HistoryRow & Record<string, unknown>;

type Tone = 'success' | 'warning' | 'error' | 'accent' | 'neutral';

const STATES: ReadonlyArray<{ value: string; label: string }> = [
  { value: 'done', label: 'Done' },
  { value: 'active', label: 'Being made' },
  { value: 'failed', label: 'Failed' },
  { value: 'cancelled', label: 'Cancelled' },
];

/**
 * Why a generation failed, in plain words. The server keeps a short code and a reason word (`content_policy`,
 * `real_person`), never a sentence; only a request it refused by its own rules carries one.
 */
function failWords(r: HistoryRow): string {
  const reason = r.error_reason ?? '';
  const said = reason.replace(/_/g, ' ');
  switch (r.error_code) {
    case 'content_policy':
      if (reason === 'real_person') return 'Refused: a reference looks like a real person';
      return reason !== '' && reason !== 'content_policy' ? `Refused by the API's content rules (${said})` : "Refused by the API's content rules";
    case 'timeout':
      return 'It took too long and was stopped';
    case 'over_ceiling':
      return 'The API would have charged more than was set aside';
    case 'over_limit':
      return 'A higher price would have passed a spending limit';
    case 'unreadable':
    case 'bad_output':
      return 'The API sent a result that could not be read';
    case 'invalid_input':
      return 'The API did not accept this request';
    case 'provider_error':
    case 'internal':
      return 'The API failed';
    case 'provider_busy':
      return 'The API was too busy to make it';
    case 'submit_unknown':
      return 'It could not be told whether the API took the request, so it was not sent again';
    case 'laptop_gone':
      return 'The laptop that was making it did not come back';
    default:
      return said !== '' ? said : 'The API gave no reason.';
  }
}

/** How a generation stands, in words: the state, and one more line when there is something to add. */
function stateWords(r: HistoryRow): { label: string; tone: Tone; detail: string | null } {
  switch (r.state) {
    case 'done':
      return { label: 'Done', tone: 'success', detail: null };
    case 'failed':
      return { label: 'Failed', tone: 'error', detail: failWords(r) };
    case 'cancelled':
      return { label: 'Cancelled', tone: 'neutral', detail: null };
    case 'queued':
      return { label: 'Being made', tone: 'accent', detail: 'Waiting to start' };
    case 'running':
      return { label: 'Being made', tone: 'accent', detail: r.progress > 0 ? `${Math.min(r.progress, 99)}% so far` : null };
    case 'submitting':
      return { label: 'Being made', tone: 'accent', detail: 'Being sent to the API' };
    case 'downloading':
    case 'processing':
      return { label: 'Being made', tone: 'accent', detail: 'Almost ready' };
    default:
      return { label: 'Not known', tone: 'neutral', detail: null };
  }
}

/** Dollars of one generation: cents, and a third digit when the price needs it (`$0.42`, `$0.045`). */
function cost(v: number | null): string {
  if (v === null) return '—';
  return `$${v.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 3 })}`;
}

function moment(ms: number, now: number): string {
  return `${shortDay(ms, now)}, ${clock(Math.floor(ms / 1000))}`;
}

/** The name the managers gave a model; its id when the list of models is not read (yet). */
function modelName(models: ManagedModel[], id: string): string {
  return models.find((m) => m.id === id)?.label ?? id;
}

/** The API and the key a generation went through: "Kie · Kie main". */
function apiAndKey(r: HistoryRow): string {
  if (r.provider === null) return 'Not sent to an API yet';
  return r.account ? `${providerName(r.provider)} · ${r.account}` : providerName(r.provider);
}

const MODES: Record<string, string> = { text: 'From text', refs: 'With references', frames: 'From a start frame', edit: 'Edit of a video' };
/** A take made from frames that had an end frame too (the Make form's "Start and end frame"). */
const hasEndFrame = (r: HistoryRow): boolean => r.mode === 'frames' && r.refs.some((ref) => ref.role === 'end');

const ROLES: Record<string, string> = {
  start: 'Start frame',
  end: 'End frame',
  image: 'Reference picture',
  video: 'Reference video',
  audio: 'Reference sound',
  source: 'Source video',
};

/** A setting's value as people read it. */
function valueText(id: string, v: unknown, unit: string | null | undefined): string {
  if (v === 'auto') return 'Auto';
  if (typeof v === 'boolean') return v ? 'On' : 'Off';
  if (typeof v === 'number') return `${v}${unit ?? (id === 'duration' ? 's' : '')}`;
  return String(v);
}

/** Every setting of a generation with its name, in the model's own order; what the app adds for itself is left out. */
function settingsOf(r: HistoryRow, models: ManagedModel[]): { label: string; value: string }[] {
  const defs = models.find((m) => m.id === r.model)?.manifest.params ?? [];
  const known = defs.filter((p) => r.params[p.id] !== undefined).map((p) => ({ label: p.label, value: valueText(p.id, r.params[p.id], p.unit) }));
  const rest = Object.keys(r.params)
    .filter((k) => !['v', 'model', 'mode'].includes(k) && !defs.some((p) => p.id === k))
    .map((k) => ({ label: k.charAt(0).toUpperCase() + k.slice(1).replace(/_/g, ' '), value: valueText(k, r.params[k], null) }));
  return [...known, ...rest];
}

/** The settings in a few words: "10s · 9:16 · 480p · sound". */
function fewWords(r: HistoryRow): string {
  const p = r.params;
  const parts: string[] = [];
  if (r.mode === 'frames') parts.push(hasEndFrame(r) ? 'start and end frame' : 'start frame');
  if (r.mode === 'edit') parts.push('edit');
  if (p.duration !== undefined) parts.push(p.duration === 'auto' ? 'auto length' : `${String(p.duration)}s`);
  if (typeof p.aspect_ratio === 'string' && p.aspect_ratio !== 'auto') parts.push(p.aspect_ratio);
  if (p.resolution !== undefined) parts.push(String(p.resolution));
  if (typeof p.sound === 'boolean') parts.push(p.sound ? 'sound' : 'no sound');
  return parts.join(' · ');
}

/** The small picture of a row; a quiet box while there is none. */
function Poster({ info, row }: { info: AppInfo; row: HistoryRow }) {
  if (row.poster) return <img src={posterSrc(info, row.poster)} alt="" loading="lazy" className="size-12 rounded-md object-cover" />;
  return (
    <VStack hAlign="center" vAlign="center" className="size-12 rounded-md bg-muted">
      <Sym svg={row.state === 'failed' ? warning : row.state === 'cancelled' ? block : schedule} size={20} className="text-secondary" />
    </VStack>
  );
}

/** The references of a row as small pictures: up to three, or the first two and how many more. */
function RefThumbs({ info, refs }: { info: AppInfo; refs: HistoryRef[] }) {
  if (refs.length === 0) return null;
  const shown = refs.length > 3 ? refs.slice(0, 2) : refs;
  return (
    <HStack gap={1} vAlign="center">
      {shown.map((ref, i) => {
        const src = refSrc(info, ref);
        // the place in the list is part of the key: one file can be attached twice
        return src ? (
          <img key={`${i}-${ref.ref_id}`} src={src} alt={ref.name} loading="lazy" className="size-7 rounded-sm object-cover" />
        ) : (
          <VStack key={`${i}-${ref.ref_id}`} hAlign="center" vAlign="center" className="size-7 rounded-sm bg-muted">
            <Sym svg={musicNote} size={16} className="text-secondary" />
          </VStack>
        );
      })}
      {refs.length > shown.length ? (
        <Text type="supporting" color="secondary" textWrap="nowrap">
          {`+${refs.length - shown.length}`}
        </Text>
      ) : null}
    </HStack>
  );
}

/** Everything about one generation, in the side panel. */
function Details({ info, row, models, now, onGiveUp }: { info: AppInfo; row: HistoryRow; models: ManagedModel[]; now: number; onGiveUp(row: HistoryRow): void }) {
  const [zoom, setZoom] = useState<number | null>(null);
  const me = useSession((s) => s.auth?.user?.id ?? null);
  // A take made on a laptop: the team server has its small picture only, and says whose laptop the full file is on.
  const onLaptop = historyOnLaptop(row, me);
  // Its maker sent the full file to the team's Google Drive: "In Drive", and the way to open it for a person the
  // link opens for (the owner, or everyone once anyone with the link can view the project's folder).
  const inDrive = historyInDrive(row);
  const driveOpens = useLinkOpens(row.file?.drive_open);
  const state = stateWords(row);
  const video = row.proxy ? videoSrc(info, row.proxy) : null;
  // A picture model's result is a picture: its row keeps the picture to look at under `preview`, and has no video.
  const isPicture = models.find((m) => m.id === row.model)?.kind === 'image';
  const picture = isPicture && row.preview ? pictureSrc(info, row.preview) : null;
  const still = picture ?? (row.poster ? posterSrc(info, row.poster) : null);
  const pictures = row.refs
    .map((ref) => ({ ref, src: refSrc(info, ref) }))
    .filter((p): p is { ref: HistoryRef; src: string } => p.src !== null);
  const sounds = row.refs.filter((ref) => ref.kind === 'audio');

  return (
    <VStack gap={6}>
      {video ? (
        <video
          src={video}
          poster={row.poster ? posterSrc(info, row.poster) : undefined}
          controls
          className="max-h-96 w-full rounded-md bg-muted object-contain"
        />
      ) : still ? (
        <img src={still} alt="What was made" className="max-h-96 w-full rounded-md bg-muted object-contain" />
      ) : null}
      {onLaptop !== null ? (
        <HStack gap={2} vAlign="center">
          <Sym svg={computer} size={20} className="text-secondary" />
          <StackItem size="fill">
            <VStack gap={1}>
              <Text weight="semibold">{inDrive ? `${onLaptop} · In Drive` : onLaptop}</Text>
              <Text type="supporting" color="secondary">
                {inDrive
                  ? `This is its ${isPicture ? 'small' : 'still'} picture. The full ${isPicture ? 'picture' : 'video'} is on that laptop and in your team's Google Drive.`
                  : isPicture
                    ? 'This is its small picture. The full picture is on the laptop that made it.'
                    : 'This is its still picture. The full video is on the laptop that made it.'}
              </Text>
              {inDrive && driveOpens ? (
                <HStack>
                  <Button label="Open in Drive" size="sm" clickAction={() => openInDrive(inDrive)} />
                </HStack>
              ) : null}
            </VStack>
          </StackItem>
        </HStack>
      ) : row.waiting ? (
        <Text color="secondary">{`Waiting for ${row.user.id === me ? 'your' : `${row.user.name}'s`} laptop. It goes on when the app is open there.`}</Text>
      ) : null}
      {row.stuck ? (
        // the laptop that makes it has been silent for long: a manager may give up on the take
        <Banner
          status="warning"
          title={`${row.user.id === me ? 'Your' : `${row.user.name}'s`} laptop has not answered for ${howLong(now - (row.silent_since ?? row.created_at))}.`}
          description="If it does not come back, you can give up on this take."
          collapsible={false}
          endContent={<Button label="Give up on it" size="sm" onClick={() => onGiveUp(row)} />}
        />
      ) : null}

      <VStack gap={2}>
        <HStack gap={2} vAlign="center" wrap="wrap">
          <StatusDot variant={state.tone} label={state.label} />
          <Text weight="semibold">{state.label}</Text>
          {row.removed_at !== null ? <Badge label="Removed by the editor" variant="orange" /> : null}
        </HStack>
        {state.detail ? <Text color="secondary">{state.detail}</Text> : null}
        {row.error_detail ? (
          <Card variant="muted" padding={3}>
            <VStack gap={1}>
              <Text type="supporting" color="secondary">
                {row.error_code === 'laptop_gone' ? 'What happened' : 'What the API said'}
              </Text>
              <Text type="code" wordBreak="break-word">
                {row.error_detail}
              </Text>
            </VStack>
          </Card>
        ) : null}
        {row.removed_at !== null ? (
          <Text type="supporting" color="secondary">
            {`The editor removed it from their own lists on ${moment(row.removed_at, now)}. The record stays here.`}
          </Text>
        ) : null}
      </VStack>

      <VStack gap={2}>
        <Heading level={3}>Prompt</Heading>
        <StackItem className="whitespace-pre-wrap">
          <Text>{row.prompt}</Text>
        </StackItem>
      </VStack>

      <VStack gap={2}>
        <Heading level={3}>Settings</Heading>
        <MetadataList label={{ position: 'start', width: 140 }}>
          <MetadataListItem label="How">{hasEndFrame(row) ? 'From a start and an end frame' : (MODES[row.mode] ?? row.mode)}</MetadataListItem>
          {settingsOf(row, models).map((s) => (
            <MetadataListItem key={s.label} label={s.label}>
              {s.value}
            </MetadataListItem>
          ))}
          {row.width > 0 && row.height > 0 ? <MetadataListItem label="Picture size">{`${row.width} × ${row.height}`}</MetadataListItem> : null}
          {onLaptop !== null ? <MetadataListItem label="Full file">{inDrive ? `${onLaptop} · In Drive` : onLaptop}</MetadataListItem> : null}
        </MetadataList>
      </VStack>

      <VStack gap={2}>
        <Heading level={3}>{row.refs.length === 0 ? 'References' : `References (${row.refs.length})`}</Heading>
        {row.refs.length === 0 ? (
          <Text color="secondary">Nothing was attached: this was made from the prompt alone.</Text>
        ) : (
          <Grid columns={2} gap={3}>
            {pictures.map((p, i) => (
              <VStack key={`picture-${i}-${p.ref.ref_id}`} gap={1}>
                <Link label={`Look at ${p.ref.name} large`} onClick={() => setZoom(i)}>
                  <img src={p.src} alt={p.ref.name} loading="lazy" className="max-h-80 w-full rounded-md bg-muted object-contain" />
                </Link>
                <Text weight="semibold">{ROLES[p.ref.role] ?? p.ref.role}</Text>
                <Text type="supporting" color="secondary" maxLines={1}>
                  {p.ref.name}
                </Text>
              </VStack>
            ))}
            {sounds.map((ref, i) => (
              <HStack key={`sound-${i}-${ref.ref_id}`} gap={2} vAlign="center">
                <Sym svg={musicNote} size={20} className="text-secondary" />
                <VStack gap={0.5}>
                  <Text weight="semibold">{ROLES[ref.role] ?? ref.role}</Text>
                  <Text type="supporting" color="secondary" maxLines={1}>
                    {ref.name}
                  </Text>
                </VStack>
              </HStack>
            ))}
          </Grid>
        )}
      </VStack>

      <VStack gap={2}>
        <Heading level={3}>Who, where and what it cost</Heading>
        <MetadataList label={{ position: 'start', width: 140 }}>
          <MetadataListItem label="Asked by">
            <Who name={row.user.name} agent={row.actor === 'agent'} />
          </MetadataListItem>
          <MetadataListItem label="Project">{row.project.name}</MetadataListItem>
          <MetadataListItem label="Model">{modelName(models, row.model)}</MetadataListItem>
          <MetadataListItem label="API">{row.provider === null ? 'Not sent to an API yet' : providerName(row.provider)}</MetadataListItem>
          <MetadataListItem label="Key">{row.account ?? '—'}</MetadataListItem>
          <MetadataListItem label="Cost">{row.cost_usd === null ? 'Nothing was charged' : cost(row.cost_usd)}</MetadataListItem>
          <MetadataListItem label="Sent">{moment(row.created_at, now)}</MetadataListItem>
          <MetadataListItem label="Finished">{row.finished_at === null ? 'Not yet' : moment(row.finished_at, now)}</MetadataListItem>
          {row.duration_ms > 0 ? <MetadataListItem label="Length">{`${Math.round(row.duration_ms / 1000)} seconds`}</MetadataListItem> : null}
          <MetadataListItem label="Number">{row.short}</MetadataListItem>
        </MetadataList>
      </VStack>

      <Lightbox
        isOpen={zoom !== null}
        onOpenChange={(isOpen) => (isOpen ? undefined : setZoom(null))}
        media={pictures.map((p) => ({ src: p.src, alt: p.ref.name, caption: `${ROLES[p.ref.role] ?? p.ref.role}: ${p.ref.name}` }))}
        index={zoom ?? 0}
        onIndexChange={setZoom}
        hasZoom
      />
    </VStack>
  );
}

/** The shape of the table while the first page loads. */
function LoadingRows() {
  return (
    <VStack gap={3}>
      {[0, 1, 2, 3, 4, 5, 6, 7].map((i) => (
        <HStack key={i} gap={4} vAlign="center">
          <Skeleton width={48} height={48} index={i} />
          <Skeleton width={160} height={36} index={i} />
          <StackItem size="fill">
            <Skeleton height={36} index={i} />
          </StackItem>
          <Skeleton width={120} height={36} index={i} />
          <Skeleton width={80} height={36} index={i} />
        </HStack>
      ))}
    </VStack>
  );
}

export function HistoryPage({ info }: { info: AppInfo }) {
  // read once when the page opens; Production may have left a project here
  const [project, setProject] = useState<string | null>(() => useHistoryStart.getState().project?.id ?? null);
  const [started] = useState<Choice | null>(() => useHistoryStart.getState().project);
  const [person, setPerson] = useState<string | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const [state, setState] = useState<string | null>(null);
  const [showRemoved, setShowRemoved] = useState(true);
  const [typed, setTyped] = useState('');
  const [words, setWords] = useState('');

  const [rows, setRows] = useState<HistoryRow[] | null>(null);
  const [total, setTotal] = useState(0);
  const [next, setNext] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  const [people, setPeople] = useState<Choice[]>([]);
  const [projects, setProjects] = useState<Choice[]>([]);
  const [models, setModels] = useState<ManagedModel[]>([]);

  const [detail, setDetail] = useState<HistoryRow | null>(null);
  const [isDetailOpen, setIsDetailOpen] = useState(false);
  // the take "Give up on it" was pressed for: the question is open while it is set
  const [givingUp, setGivingUp] = useState<HistoryRow | null>(null);
  const content = useRef<HTMLDivElement>(null);
  // how wide the table may be (tableFit.ts)
  const [roomRef, room] = useRoom();
  const showToast = useToast();
  const go = useNav((s) => s.go);

  // the next visit from the menu starts with every project again
  useEffect(() => {
    useHistoryStart.setState({ project: null });
  }, []);

  // the lists behind the filters; the page works without them
  useEffect(() => {
    managePeople().then((p) => setPeople(p.people.map((x) => ({ id: x.id, name: x.name, email: x.email }))), () => {});
    manageProjects().then((p) => setProjects(p.projects.map((x) => ({ id: x.id, name: x.name, short: x.short }))), () => {});
    manageModels().then((m) => setModels(m.models), () => {});
  }, []);

  // An AI agent's "show me" sets the filters: `person`, `project`, `model`, `state`, `text` (words in the prompt) and
  // `show_removed`. A showing starts from a plain page, so only what the agent named is set. What it named by name
  // waits in `toPlace` until the list behind that filter has come; a name the page does not know sets nothing.
  const [toPlace, setToPlace] = useState<{ person?: string; project?: string; model?: string } | null>(null);
  useShownFilters('history', (shown) => {
    const f = shown.filters;
    const text = textOf(f.text) ?? '';
    setPerson(null);
    setProject(null);
    setModel(null);
    setState(SHOWN_STATE[(textOf(f.state) ?? '').toLowerCase()] ?? null);
    setShowRemoved(flagOf(f.show_removed) ?? true);
    setTyped(text);
    setWords(text);
    const names: { person?: string; project?: string; model?: string } = {};
    const person = textOf(f.person);
    const project = textOf(f.project) ?? shown.project?.server_id ?? null;
    const model = textOf(f.model);
    if (person !== null) names.person = person;
    if (project !== null) names.project = project;
    if (model !== null) names.model = model;
    setToPlace(Object.keys(names).length > 0 ? names : null);
  });
  useEffect(() => {
    if (toPlace === null) return;
    const left = { ...toPlace };
    if (left.person !== undefined && people.length > 0) {
      setPerson(named(people, left.person)?.id ?? null);
      delete left.person;
    }
    if (left.project !== undefined && projects.length > 0) {
      setProject(named(projects, left.project)?.id ?? null);
      delete left.project;
    }
    if (left.model !== undefined && models.length > 0) {
      setModel(named(models.map((m) => ({ id: m.id, name: m.label })), left.model)?.id ?? null);
      delete left.model;
    }
    const open = Object.keys(left).length;
    if (open < Object.keys(toPlace).length) setToPlace(open > 0 ? left : null);
  }, [toPlace, people, projects, models]);

  // the search waits until the typing stops
  useEffect(() => {
    const timer = setTimeout(() => setWords(typed.trim()), 300);
    return () => clearTimeout(timer);
  }, [typed]);

  const query = useMemo<HistoryQuery>(
    () => ({
      project: project ?? undefined,
      user: person ?? undefined,
      model: model ?? undefined,
      state: state ?? undefined,
      removed: showRemoved ? undefined : false,
      q: words === '' ? undefined : words,
    }),
    [project, person, model, state, showRemoved, words],
  );

  useEffect(() => {
    let live = true;
    setReading(true);
    manageHistory(query).then(
      (page) => {
        if (!live) return;
        setRows(page.rows);
        setTotal(page.total);
        setNext(page.next);
        setProblem(null);
        setReading(false);
        // a new choice of filters starts at its first row
        content.current?.scrollTo({ top: 0 });
      },
      (e) => {
        if (!live) return;
        setProblem(sentenceOf(e, 'Could not load the history. Try again.'));
        setReading(false);
      },
    );
    return () => {
      live = false;
    };
  }, [query, attempt]);

  // the filters as they are now, for an answer that comes back after they changed
  const asked = useRef(query);
  asked.current = query;

  const more = async () => {
    if (next === null) return;
    try {
      const page = await manageHistory({ ...query, before: next });
      // the filters changed while this page was on its way: it belongs to a list that is gone
      if (asked.current !== query) return;
      setRows((have) => [...(have ?? []), ...page.rows]);
      setTotal(page.total);
      setNext(page.next);
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not load more. Try again.'), type: 'error', uniqueID: 'history-more' });
    }
  };

  const show = useCallback((row: HistoryRow) => {
    setDetail(row);
    setIsDetailOpen(true);
  }, []);
  // the whole row opens the side panel; the prompt in it is the same door for the keyboard
  const rowClick = useMemo<TablePlugin<Row>>(
    () => ({
      rowModel: 'flat',
      transformBodyRow: (props, item) => ({
        ...props,
        htmlProps: {
          ...props.htmlProps,
          className: [props.htmlProps.className, 'cursor-pointer'].filter(Boolean).join(' '),
          onClick: () => show(item),
        },
      }),
    }),
    [show],
  );

  const filtered = project !== null || person !== null || model !== null || state !== null || !showRemoved || words !== '';
  const clear = () => {
    setProject(null);
    setPerson(null);
    setModel(null);
    setState(null);
    setShowRemoved(true);
    setTyped('');
    setWords('');
  };
  // the project Production opened the page on is offered even before the list of projects has come
  const projectChoices = started && !projects.some((p) => p.id === started.id) ? [started, ...projects] : projects;
  const now = Date.now();

  // The widths are counted for a window 1440 wide: the fixed columns take what they need, and the person and the
  // prompt share the rest, one part to two. In a narrower window the columns that matter least give way, in the turn
  // `drop` says: the references first, then the small picture, then the model. A click on the row still shows all of
  // it in the side panel.
  const allColumns: FitColumn<Row>[] = [
    { key: 'poster', header: '', min: 84, drop: 2, width: pixel(84), renderCell: (r) => <Poster info={info} row={r} /> },
    {
      key: 'user',
      header: 'Who and project',
      min: 180,
      share: 1,
      width: proportional(1, { minWidth: 180 }),
      renderCell: (r) => (
        <HStack gap={3} vAlign="center">
          <Avatar name={r.user.name} size="sm" tooltip={false} />
          {/* the name and the project take the room that is left: a long one ends in three dots, never cut mid-letter */}
          <StackItem size="fill">
            <VStack gap={0.5}>
              <Text weight="semibold" maxLines={1} display="block">
                {r.user.name}
              </Text>
              <Text type="supporting" color="secondary" maxLines={1} display="block">
                {r.project.name}
              </Text>
              {r.actor === 'agent' ? (
                <HStack>
                  <Badge label="AI agent" variant="purple" />
                </HStack>
              ) : null}
            </VStack>
          </StackItem>
        </HStack>
      ),
    },
    {
      key: 'model',
      header: 'Model and API',
      min: 176,
      drop: 3,
      width: pixel(176),
      renderCell: (r) => (
        <VStack gap={0.5}>
          <Text maxLines={1}>{modelName(models, r.model)}</Text>
          {/* the API and the key's name are read whole: on a second line when they are long */}
          <Text type="supporting" color="secondary" maxLines={2}>
            {apiAndKey(r)}
          </Text>
        </VStack>
      ),
    },
    {
      key: 'prompt',
      header: 'Prompt and settings',
      min: 260,
      share: 2,
      width: proportional(2, { minWidth: 260 }),
      renderCell: (r) => (
        <VStack gap={1}>
          <Link color="primary" weight="normal" maxLines={2} onClick={() => show(r)}>
            {r.prompt}
          </Link>
          <Text type="supporting" color="secondary" maxLines={1}>
            {fewWords(r)}
          </Text>
        </VStack>
      ),
    },
    { key: 'refs', header: 'References', min: 124, drop: 1, width: pixel(124), renderCell: (r) => <RefThumbs info={info} refs={r.refs} /> },
    {
      key: 'state',
      header: 'State',
      min: 186,
      width: pixel(186),
      renderCell: (r) => {
        const s = stateWords(r);
        return (
          <VStack gap={0.5} hAlign="start">
            <HStack gap={2} vAlign="center">
              <StatusDot variant={s.tone} label={s.label} />
              <Text textWrap="nowrap">{s.label}</Text>
            </HStack>
            {s.detail ? (
              <Text type="supporting" color="secondary" maxLines={2}>
                {s.detail}
              </Text>
            ) : null}
            {r.removed_at !== null ? <Badge label="Removed by the editor" variant="orange" /> : null}
          </VStack>
        );
      },
    },
    {
      key: 'cost_usd',
      header: 'Cost',
      min: 80,
      drop: 4,
      width: pixel(80),
      align: 'end',
      renderCell: (r) => (
        // no tabular numbers for money: in this font they put a gap on each side of the point ("$0 . 45")
        <Text textWrap="nowrap" color={r.cost_usd === null ? 'secondary' : undefined}>
          {cost(r.cost_usd)}
        </Text>
      ),
    },
    {
      key: 'created_at',
      header: 'When',
      min: 104,
      width: pixel(104),
      renderCell: (r) => (
        <VStack gap={0.5}>
          <Text textWrap="nowrap">{clock(Math.floor(r.created_at / 1000))}</Text>
          <Text type="supporting" color="secondary" textWrap="nowrap">
            {shortDay(r.created_at, now)}
          </Text>
        </VStack>
      ),
    },
  ];
  const columns = fitColumns(allColumns, room);

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={4}>
            <HStack gap={3} vAlign="center">
              <StackItem size="fill">
                <VStack gap={1}>
                  <Heading level={1}>History</Heading>
                  <Text color="secondary">
                    Every generation ever sent, also the failed and the removed ones. Nothing is erased. Click a row to see everything about it.
                  </Text>
                </VStack>
              </StackItem>
              <Button
                label="Read the history again"
                tooltip="Read again"
                isIconOnly
                variant="ghost"
                icon={<Icon icon={RefreshIcon} />}
                onClick={() => setAttempt((n) => n + 1)}
              />
            </HStack>
            <HStack gap={3} vAlign="center" wrap="wrap">
              <TextInput
                label="Search the prompts"
                isLabelHidden
                placeholder="Search the prompts"
                value={typed}
                onChange={setTyped}
                startIcon={SearchIcon}
                hasClear
                width={230}
              />
              <Selector
                label="Person"
                isLabelHidden
                placeholder="Person"
                hasClear
                options={people.map((p) => ({ value: p.id, label: p.name }))}
                value={person}
                onChange={setPerson}
                width={160}
              />
              <Selector
                label="Project"
                isLabelHidden
                placeholder="Project"
                hasClear
                hasSearch
                options={projectChoices.map((p) => ({ value: p.id, label: p.name }))}
                value={project}
                onChange={setProject}
                width={220}
              />
              <Selector
                label="Model"
                isLabelHidden
                placeholder="Model"
                hasClear
                options={models.map((m) => ({ value: m.id, label: m.label }))}
                value={model}
                onChange={setModel}
                width={160}
              />
              <Selector
                label="State"
                isLabelHidden
                placeholder="State"
                hasClear
                options={STATES.map((s) => ({ value: s.value, label: s.label }))}
                value={state}
                onChange={setState}
                width={140}
              />
              <Switch label="Show removed" value={showRemoved} onChange={setShowRemoved} />
            </HStack>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent ref={content} role="main" padding={6}>
          {problem ? (
            <EmptyState
              title="Could not load the history"
              description={problem}
              actions={<Button label="Try again" variant="primary" onClick={() => setAttempt((n) => n + 1)} />}
            />
          ) : rows === null ? (
            <LoadingRows />
          ) : rows.length === 0 ? (
            filtered ? (
              <EmptyState
                title="Nothing matches these filters"
                description="Take a filter away, or search for other words."
                actions={<Button label="Clear the filters" onClick={clear} />}
              />
            ) : (
              <EmptyState
                title="Nothing has been sent yet"
                description="When someone makes a picture or a video in the app, it is recorded here and it stays, also when it fails or is removed. Check that the team has a model to make with."
                actions={<Button label="Go to Models and APIs" onClick={() => go('models')} />}
              />
            )
          ) : (
            <VStack gap={6}>
              <HStack gap={3} vAlign="center">
                <Text color="secondary">
                  {filtered
                    ? `${total.toLocaleString('en-US')} ${total === 1 ? 'generation matches' : 'generations match'} these filters.`
                    : `${total.toLocaleString('en-US')} ${total === 1 ? 'generation' : 'generations'} in all, the newest first.`}
                </Text>
                {filtered ? <Link onClick={clear}>Clear the filters</Link> : null}
                {reading ? <Spinner size="sm" aria-label="Reading the history" /> : null}
              </HStack>
              {/* measured, so the table knows how much room it has */}
              <VStack ref={roomRef}>
                <Table data={rows as Row[]} columns={columns} idKey="id" hasHover plugins={{ rowClick }} />
              </VStack>
              <VStack gap={2} hAlign="center">
                {next !== null ? <Button label="Load more" clickAction={more} /> : null}
                <Text type="supporting" color="secondary">
                  {next !== null
                    ? `${rows.length.toLocaleString('en-US')} of ${total.toLocaleString('en-US')} are shown.`
                    : `That is all: ${total.toLocaleString('en-US')} in the history${filtered ? ' with these filters' : ''}.`}
                </Text>
              </VStack>
            </VStack>
          )}
          <Drawer isOpen={isDetailOpen} onOpenChange={setIsDetailOpen} label="Everything about this generation" width={540}>
            {detail ? (
              <Layout
                header={
                  <DrawerHeader
                    title={`${modelName(models, detail.model)}, by ${detail.user.name}`}
                    subtitle={`${detail.project.name} · ${moment(detail.created_at, now)}`}
                    onOpenChange={setIsDetailOpen}
                  />
                }
                content={
                  <LayoutContent>
                    <Details key={detail.id} info={info} row={detail} models={models} now={now} onGiveUp={setGivingUp} />
                  </LayoutContent>
                }
              />
            ) : null}
          </Drawer>
          <GiveUpAsk
            take={givingUp}
            onClose={() => setGivingUp(null)}
            onDone={() => {
              // the row is failed now: the panel closes and the list is read again
              setIsDetailOpen(false);
              setAttempt((n) => n + 1);
            }}
          />
        </LayoutContent>
      }
    />
  );
}
