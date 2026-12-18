// Library. The team's b-roll library: every clip and picture someone saved for the whole team, the newest first, on
// the same fast wall as a project's gallery (it plays under the pointer), with a search box and filters. A click opens
// a clip beside the wall: what it is, who made it and who saved it, and the ways to use it. Everyone on the team sees
// the library. The list comes from the team server a page at a time; a clip's pictures and videos are fetched the
// first time they are shown and kept on this computer.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { ContextMenu } from '@astryxdesign/core/ContextMenu';
import type { ContextMenuOption } from '@astryxdesign/core/ContextMenu';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Layout, LayoutContent, LayoutHeader, LayoutPanel } from '@astryxdesign/core/Layout';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { Banner } from '@astryxdesign/core/Banner';
import { Link } from '@astryxdesign/core/Link';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Sym } from '../../ui/Sym';
import { symIcon } from '../symIcon';
import bookmarkRemove from '@material-symbols/svg-400/rounded/bookmark_remove.svg?raw';
import close from '@material-symbols/svg-400/rounded/close.svg?raw';
import contentCopy from '@material-symbols/svg-400/rounded/content_copy.svg?raw';
import download from '@material-symbols/svg-400/rounded/download.svg?raw';
import edit from '@material-symbols/svg-400/rounded/edit.svg?raw';
import folderOpen from '@material-symbols/svg-400/rounded/folder_open.svg?raw';
import image from '@material-symbols/svg-400/rounded/image.svg?raw';
import movie from '@material-symbols/svg-400/rounded/movie.svg?raw';
import openInFull from '@material-symbols/svg-400/rounded/open_in_full.svg?raw';
import refresh from '@material-symbols/svg-400/rounded/refresh.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import { takePaths } from '../../composer/intake';
import { clock } from '../../lib/format';
import { rows, showInFolder } from '../../lib/ipc';
import type { AppInfo } from '../../lib/ipc';
import { linkOpens, openInDrive, useLinkOpens } from '../../lib/drive';
import { clipInDrive, clipOnLaptop, clipWhere, clipsIndex, libraryDownload, libraryList, libraryShowInFolder, onLibraryChanged } from '../../lib/library';
import type { LibraryClip, LibraryModel, LibraryQuery } from '../../lib/library';
import { heldCount } from '../../lib/manifest';
import { resolutionLabel } from '../../lib/tileIndex';
import { fileOf } from '../../lib/videoActions';
import { useComposer } from '../../state/composer';
import { useUi } from '../../state/ui';
import { autoCols } from '../../state/view';
import { dayLabel } from '../../wall/useWall';
import { useNav } from '../nav';
import { MOVED_ON, openTab, startForm } from '../tabs';
import { copyText } from '../project/actions';
import { LibraryAsk } from '../project/LibraryAsk';
import { askAbout } from '../project/libraryActions';
import { mediaSrc } from '../project/media';
import { Player } from '../project/Player';
import { ToastBridge } from '../project/ToastBridge';
import { Wall } from '../project/Wall';
import { named, textOf, useShownFilters } from '../shown';
import '../project/project.css';

// Google's icons, as icon components for the slots that size their icon themselves.
const CloseIcon = symIcon(close);
const CopyIcon = symIcon(contentCopy);
const DownloadIcon = symIcon(download);
const EditIcon = symIcon(edit);
const FolderOpenIcon = symIcon(folderOpen);
const ImageIcon = symIcon(image);
const LargeIcon = symIcon(openInFull);
const RefreshIcon = symIcon(refresh);
const SearchIcon = symIcon(search);
const TakeOutIcon = symIcon(bookmarkRemove);

/** Clips asked for in one page. */
const PAGE = 120;
/** The most clips one read brings (the server's limit): what is read again when the library changes. */
const PAGE_MAX = 500;
/** The narrowest a column of the wall may get (px), as in a project's gallery. */
const MIN_COL = 96;
/** The search is sent this long after the last key (ms). */
const SEARCH_PAUSE = 250;
/** After a page that would not load, the next one is not asked for this long (ms). */
const RETRY_AFTER = 5000;
/** The width of the panel that shows one clip (px). */
const VIEWER_WIDTH = 400;

type Kind = 'all' | 'video' | 'picture';

/** What an item was made from, by the mode it was sent with. */
const MADE_FROM: Record<string, string> = { text: 'A prompt only', refs: 'A prompt and references', frames: 'A start frame', edit: 'Another video' };

const say = (sentence: string, action?: { label: string; run(): void }) => useUi.getState().say(sentence, action);
const sentenceOf = (e: unknown, fallback: string) => (typeof e === 'string' && e !== '' ? e : fallback);

/** What is on the wall: the clips read so far for one choice of filters. */
interface Shown {
  /** The filters the clips were read with (also the wall's identity: another choice starts at the top). */
  key: string;
  clips: LibraryClip[];
  total: number;
  next: string | null;
}

function moment(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${dayLabel(s, Date.now(), -new Date().getTimezoneOffset())}, ${clock(s)}`;
}

/** The name a clip goes by: its own, else what it is. */
function titleOf(clip: LibraryClip): string {
  return clip.name !== '' ? clip.name : clip.kind === 'picture' ? 'Picture' : 'Video';
}

/** A clip's settings as people read them, from what was sent to make it. */
function settingsOf(clip: LibraryClip): { label: string; value: string }[] {
  const p = clip.params;
  const picture = clip.kind === 'picture';
  const out: { label: string; value: string }[] = [
    { label: 'Type', value: picture ? 'Picture' : 'Video' },
    { label: 'Model', value: clip.model_name },
  ];
  if (MADE_FROM[clip.mode]) out.push({ label: 'Made from', value: MADE_FROM[clip.mode] });
  const size = typeof p.resolution === 'string' && p.resolution !== '' ? p.resolution : resolutionLabel(clip.resolution);
  if (size) out.push({ label: picture ? 'Size' : 'Quality', value: size });
  if (!picture) {
    const seconds = typeof p.duration === 'number' && p.duration > 0 ? p.duration : clip.duration_ms > 0 ? Math.round(clip.duration_ms / 100) / 10 : null;
    if (p.duration === 'auto' && seconds === null) out.push({ label: 'Length', value: 'Auto' });
    else if (seconds !== null) out.push({ label: 'Length', value: `${seconds} seconds` });
  }
  if (typeof p.aspect_ratio === 'string' && p.aspect_ratio !== '') out.push({ label: 'Shape', value: p.aspect_ratio.toLowerCase() === 'auto' ? 'Auto' : p.aspect_ratio });
  if (!picture && typeof p.sound === 'boolean') out.push({ label: 'Sound', value: p.sound ? 'On' : 'Off' });
  return out;
}

/** How many files the Make form holds now. */
const held = () => heldCount(useComposer.getState().draft);

// Clips being saved to this computer now: a second press while the first runs is ignored.
const saving = new Set<string>();

/** Saves a clip's own file to this computer; the toast says where and offers Show in folder. Null when it failed. */
async function fetchClip(clip: LibraryClip): Promise<string | null> {
  if (saving.has(clip.id)) return null;
  saving.add(clip.id);
  try {
    return await libraryDownload(clip);
  } catch (e) {
    console.error('library_download failed', e);
    say(sentenceOf(e, `Could not save this ${clip.kind}.`));
    return null;
  } finally {
    saving.delete(clip.id);
  }
}

/** "The file is on <name>'s laptop." for a clip whose full file is not on this laptop; null otherwise. */
function fileElsewhere(clip: LibraryClip): string | null {
  const where = clipOnLaptop(clip);
  return where === null ? null : `The file is ${where.charAt(0).toLowerCase()}${where.slice(1)}.`;
}

/**
 * Says where a clip's full file is (`elsewhere`); once it is in the team's Drive, the toast offers the way to it, to
 * a person the link opens for.
 */
function sayElsewhere(clip: LibraryClip, elsewhere: string): void {
  const link = linkOpens(clip.file?.drive_open) ? clipInDrive(clip) : null;
  say(elsewhere, link ? { label: 'Open in Drive', run: () => void openInDrive(link) } : undefined);
}

async function downloadClip(clip: LibraryClip): Promise<void> {
  // the full file of a clip is on the laptop that made it: there is nothing on the team server to download
  const elsewhere = fileElsewhere(clip);
  if (elsewhere !== null) return sayElsewhere(clip, elsewhere);
  const path = await fetchClip(clip);
  if (path === null) return;
  say(`Saved as ${fileOf(path)}`, {
    label: 'Show in folder',
    run: () => void libraryShowInFolder(clip.id).catch((e) => say(sentenceOf(e, 'Could not open the folder.'))),
  });
}

/**
 * Puts a clip into the Make form as a reference. The form takes files of this computer, so the clip's own file is
 * saved first (as Use as a reference does in a project). Every project has its own Make form: the clip goes into
 * the form of the project this tab had open last, and the toast offers the way back to it. A tab that has had no
 * project yet has no form to put it in.
 */
async function useClipAsReference(info: AppInfo, clip: LibraryClip): Promise<void> {
  const here = openTab();
  if (useNav.getState().projectId === null) return say('Open a project in this tab first. The clip then goes into that project\'s Make form.');
  await startForm();
  if (useComposer.getState().model === null) return say('There is no Make form to put this in yet: no model is switched on for you.');
  const elsewhere = fileElsewhere(clip);
  if (elsewhere !== null) return sayElsewhere(clip, elsewhere);
  // a clip this laptop made is used from its own file in the project's folder
  const own = clip.local_id != null ? ((await rows([clip.local_id]).catch(() => []))[0]?.download_path ?? null) : null;
  const path = own ?? (await fetchClip(clip));
  if (path === null) return;
  if (!here()) return say(MOVED_ON);
  const before = held();
  await takePaths(info, [path], 'auto');
  if (!here() || held() <= before) return;
  const last = useNav.getState().projectId;
  say(
    'Added to the references of the Make form of the project this tab had open last.',
    last === null
      ? undefined
      : { label: 'Open the last project', run: () => void useNav.getState().openProject(last).catch((e) => say(sentenceOf(e, 'Could not open that project.'))) },
  );
}

async function copyPromptOf(clip: LibraryClip): Promise<void> {
  try {
    await copyText(clip.prompt);
    say('Prompt copied.');
  } catch (e) {
    console.error('copy failed', e);
    say('Could not copy the prompt.');
  }
}

/** A picture or a video shown large, over the page. */
interface Big {
  src: string;
  alt: string;
  type: 'image' | 'video';
}

/** The panel for one clip: the clip itself, what can be done with it, and everything that is known about it. */
function ClipViewer(props: { info: AppInfo; clip: LibraryClip; onClose(): void; onBig(big: Big): void; onChanged(): void }) {
  const { info, clip, onClose, onBig, onChanged } = props;
  const picture = clip.kind === 'picture';
  const aspect = clip.width > 0 && clip.height > 0 ? clip.width / clip.height : 9 / 16;
  const poster = clip.poster ? mediaSrc(info, 'poster', clip.poster) : null;
  // A clip this laptop made is played (or shown whole) from its own file; an older clip from the copy on the team
  // server; another person's clip is its still picture, with where the full file is.
  const own = clip.own_file ? `${info.scheme_base}/${clip.own_file}` : null;
  const elsewhere = clipOnLaptop(clip);
  // Its maker sent the full file to the team's Google Drive: the words say so, and "Open in Drive" is there for a
  // person the link opens for.
  const inDrive = clipInDrive(clip);
  const driveOpens = useLinkOpens(clip.file?.drive_open);
  const where = elsewhere !== null && inDrive && !clip.mine ? "In your team's Google Drive" : `${elsewhere ?? 'On this laptop'}${inDrive ? " · In your team's Google Drive" : ''}`;
  const proxy = clip.proxy ? mediaSrc(info, 'proxy', clip.proxy) : picture ? null : own;
  // A picture's own file to look at: the clip keeps that name under `preview`. The small picture stands in without it.
  const whole = picture ? (clip.preview ? mediaSrc(info, 'picture', clip.preview) : (own ?? poster)) : null;
  const large: Big | null = picture ? (whole ? { src: whole, alt: titleOf(clip), type: 'image' } : null) : proxy ? { src: proxy, alt: titleOf(clip), type: 'video' } : null;
  const noun = picture ? 'picture' : 'video';

  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader hasDivider padding={3}>
          <HStack gap={2} vAlign="center">
            <StackItem size="fill">
              <Heading level={2} maxLines={2}>
                {titleOf(clip)}
              </Heading>
            </StackItem>
            <IconButton label="Close" size="sm" variant="ghost" icon={<Icon icon={CloseIcon} />} onClick={onClose} />
          </HStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent label="Selected clip" padding={4} className="pj-thin">
          <VStack gap={5}>
            {/* The buttons come first: under a tall clip they would be out of sight until the panel is scrolled. */}
            <HStack gap={2} wrap="wrap" vAlign="center">
              {clip.own_file && clip.local_id != null ? (
                // made on this laptop: the file is already in its project's folder
                <Button
                  label="Show in folder"
                  variant="primary"
                  icon={<Icon icon={FolderOpenIcon} />}
                  clickAction={() => showInFolder(clip.local_id as number).catch((e) => say(sentenceOf(e, 'Could not open the folder.')))}
                />
              ) : (
                <Button label="Download" variant="primary" icon={<Icon icon={DownloadIcon} />} clickAction={() => downloadClip(clip)} />
              )}
              <Button label="Use as a reference" icon={<Icon icon={ImageIcon} />} clickAction={() => useClipAsReference(info, clip)} />
              <MoreMenu
                label="More for this clip"
                items={[
                  { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPromptOf(clip) },
                  ...(large ? [{ label: 'View large', icon: LargeIcon, onClick: () => onBig(large) }] : []),
                  ...(clip.can_remove
                    ? [
                        {
                          label: 'Change the name',
                          icon: EditIcon,
                          onClick: () => askAbout({ kind: 'rename', target: { generation: clip.id }, name: clip.name, noun, done: onChanged }),
                        },
                      ]
                    : []),
                ]}
              />
            </HStack>
            {clip.can_remove ? (
              <HStack gap={2} vAlign="center">
                <Button
                  label="Take out of the library"
                  size="sm"
                  icon={<Icon icon={TakeOutIcon} />}
                  onClick={() => askAbout({ kind: 'remove', target: { generation: clip.id }, name: clip.name, noun, done: onChanged })}
                />
              </HStack>
            ) : null}

            {elsewhere !== null ? (
              <Banner
                status="info"
                title={inDrive ? where : elsewhere}
                description={
                  inDrive
                    ? `This is its ${picture ? 'small' : 'still'} picture. The full ${picture ? 'picture' : 'video'} is on the laptop that made it, and in your team's Google Drive.`
                    : picture
                      ? 'This is its small picture. The full picture is on the laptop that made it.'
                      : 'This is its still picture. The full video is on the laptop that made it.'
                }
                collapsible={false}
                endContent={inDrive && driveOpens ? <Button label="Open in Drive" clickAction={() => openInDrive(inDrive)} /> : undefined}
              />
            ) : null}
            {!picture && elsewhere !== null && poster ? (
              <img src={poster} alt="The still picture of this clip" className="max-h-[70vh] w-full rounded-md bg-muted object-contain" />
            ) : picture ? (
              whole ? (
                <Link label="View large" onClick={() => (large ? onBig(large) : undefined)}>
                  <img src={whole} alt="" className="max-h-[70vh] w-full rounded-md bg-muted object-contain" />
                </Link>
              ) : (
                <Text color="secondary">This picture is not on this computer yet.</Text>
              )
            ) : (
              <Player key={clip.id} src={proxy} poster={poster} seconds={clip.duration_ms / 1000} aspect={aspect} />
            )}

            <VStack gap={2}>
              <HStack gap={2} vAlign="center">
                <StackItem size="fill">
                  <Heading level={3}>Prompt</Heading>
                </StackItem>
                <IconButton label="Copy the prompt" size="sm" variant="ghost" icon={<Icon icon={CopyIcon} />} onClick={() => void copyPromptOf(clip)} />
              </HStack>
              <Text as="p" display="block" className="whitespace-pre-wrap break-words">
                {clip.prompt}
              </Text>
            </VStack>

            <VStack gap={2}>
              <Heading level={3}>About this clip</Heading>
              <MetadataList label={{ position: 'start', width: 112 }}>
                <MetadataListItem label="Made by">{clip.mine ? `${clip.made_by.name} (you)` : clip.made_by.name}</MetadataListItem>
                <MetadataListItem label="Made">{moment(clip.made_at)}</MetadataListItem>
                <MetadataListItem label="Saved by">{clip.saved_by.name}</MetadataListItem>
                <MetadataListItem label="Saved">{moment(clip.saved_at)}</MetadataListItem>
                {clip.own_file || elsewhere !== null ? <MetadataListItem label="Full file">{where}</MetadataListItem> : null}
                {settingsOf(clip).map((s) => (
                  <MetadataListItem key={s.label} label={s.label}>
                    {s.value}
                  </MetadataListItem>
                ))}
              </MetadataList>
            </VStack>
          </VStack>
        </LayoutContent>
      }
    />
  );
}

/** The shape of the wall while the first page loads: tiles of the size the real ones will have. */
function Loading({ cols }: { cols: number }) {
  return (
    <Grid columns={cols} gap={1}>
      {Array.from({ length: cols * 2 }, (_, i) => (
        <AspectRatio key={i} ratio={9 / 16}>
          <Skeleton radius={1} index={i} />
        </AspectRatio>
      ))}
    </Grid>
  );
}

export function LibraryPage({ info }: { info: AppInfo }) {
  const [typed, setTyped] = useState('');
  const [words, setWords] = useState('');
  const [kind, setKind] = useState<Kind>('all');
  const [model, setModel] = useState<string | null>(null);
  const [models, setModels] = useState<LibraryModel[]>([]);

  const [shown, setShown] = useState<Shown | null>(null);
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [moreBusy, setMoreBusy] = useState(false);

  const [selected, setSelected] = useState<number | null>(null);
  const [big, setBig] = useState<Big | null>(null);
  const [menuN, setMenuN] = useState<number | null>(null);
  const [feedW, setFeedW] = useState(0);
  const feedRef = useRef<HTMLElement>(null);
  const go = useNav((s) => s.go);

  // The models and this tab's Make form: "Use as a reference" puts a clip into that form.
  useEffect(() => {
    void startForm();
  }, []);

  // An AI agent's "show me" sets the filters: `text` (words in a name, a prompt or a maker's name), `kind` (video or
  // picture) and `model` (its id or name). A showing starts from a plain page, so only what the agent named is set.
  useShownFilters('library', (s) => {
    const f = s.filters;
    const text = textOf(f.text) ?? '';
    const k = (textOf(f.kind) ?? '').toLowerCase();
    setTyped(text);
    setWords(text);
    setKind(k.startsWith('video') ? 'video' : k.startsWith('picture') || k.startsWith('image') ? 'picture' : 'all');
    setModel(textOf(f.model));
  });
  // A model an agent named by its name becomes its id once the list of models is here, so the filter shows it.
  useEffect(() => {
    if (model === null || models.length === 0 || models.some((m) => m.id === model)) return;
    const hit = named(models, model);
    if (hit) setModel(hit.id);
  }, [model, models]);

  // the search waits until the typing stops
  useEffect(() => {
    const timer = setTimeout(() => setWords(typed.trim()), SEARCH_PAUSE);
    return () => clearTimeout(timer);
  }, [typed]);

  const query = useMemo<LibraryQuery>(
    () => ({ q: words === '' ? undefined : words, kind: kind === 'all' ? undefined : kind, model: model ?? undefined }),
    [words, kind, model],
  );
  const key = JSON.stringify(query);

  // The first page of a choice of filters.
  useEffect(() => {
    let live = true;
    setReading(true);
    libraryList({ ...query, limit: PAGE }).then(
      (page) => {
        if (!live) return;
        setShown({ key, clips: page.rows, total: page.total, next: page.next });
        setModels(page.models);
        setProblem(null);
        setReading(false);
      },
      (e) => {
        if (!live) return;
        console.error('library_list failed', e);
        setProblem(sentenceOf(e, 'Could not load the library. Try again.'));
        setReading(false);
      },
    );
    return () => {
      live = false;
    };
    // `key` is `query` as text
  }, [query, key, attempt]);

  // what is on the wall now, for answers that come back later
  const shownRef = useRef(shown);
  shownRef.current = shown;
  const queryRef = useRef({ query, key });
  queryRef.current = { query, key };

  // The library changed (someone saved, renamed or took out a clip): what is on the wall is read again in place, as
  // many clips as were there, so the wall keeps its place.
  const again = useCallback(() => {
    const { query: q, key: k } = queryRef.current;
    const have = shownRef.current;
    const limit = Math.max(PAGE, Math.min(PAGE_MAX, have && have.key === k ? have.clips.length : PAGE));
    libraryList({ ...q, limit }).then(
      (page) => {
        if (queryRef.current.key !== k) return;
        setShown({ key: k, clips: page.rows, total: page.total, next: page.next });
        setModels(page.models);
        setProblem(null);
      },
      (e) => console.error('library_list failed', e),
    );
  }, []);
  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    void onLibraryChanged(again).then((un) => {
      if (live) stop = un;
      else un();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [again]);

  // The next page, asked for when the scroll comes near the end of the wall.
  const loadingMore = useRef(false);
  const failedAt = useRef(0);
  const more = useCallback(() => {
    const have = shownRef.current;
    if (!have || have.next === null || loadingMore.current || Date.now() - failedAt.current < RETRY_AFTER) return;
    loadingMore.current = true;
    setMoreBusy(true);
    const k = have.key;
    libraryList({ ...(JSON.parse(k) as LibraryQuery), before: have.next, limit: PAGE })
      .then(
        (page) => {
          setShown((s) => {
            // the filters changed, or the wall was read again, while this page was on its way
            if (!s || s.key !== k || s.next !== have.next) return s;
            const known = new Set(s.clips.map((c) => c.n));
            return { key: k, clips: [...s.clips, ...page.rows.filter((c) => !known.has(c.n))], total: page.total, next: page.next };
          });
        },
        (e) => {
          console.error('library_list failed', e);
          failedAt.current = Date.now();
          say(sentenceOf(e, 'Could not load more of the library. Try again.'));
        },
      )
      .finally(() => {
        loadingMore.current = false;
        setMoreBusy(false);
      });
  }, []);

  useLayoutEffect(() => {
    const el = feedRef.current;
    if (!el) return;
    const measure = () => setFeedW(el.getBoundingClientRect().width);
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const clips = shown?.clips ?? null;
  const index = useMemo(() => (clips ? clipsIndex(clips) : null), [clips]);
  const byN = useMemo(() => new Map((clips ?? []).map((c) => [c.n, c])), [clips]);
  const byNRef = useRef(byN);
  byNRef.current = byN;
  // what plays under the pointer: an older clip's hover clip, or the own file of a clip this laptop made
  const previewOf = useCallback((n: number) => {
    const c = byNRef.current.get(n);
    return c?.preview ?? c?.own_file ?? null;
  }, []);
  // what the small mark on a tile says: where the full file of a clip is that is not on this laptop
  const whereOf = useCallback((n: number) => {
    const c = byNRef.current.get(n);
    return c ? clipWhere(c) : null;
  }, []);
  const clip = selected !== null ? (byN.get(selected) ?? null) : null;

  // Escape closes the open clip (not while a dialog, a menu or the large view has the keys).
  useEffect(() => {
    if (selected === null) return;
    const onKey = (e: KeyboardEvent) => {
      const el = e.target instanceof HTMLElement ? e.target : null;
      if (e.key !== 'Escape' || el?.closest('dialog, [popover], [role="dialog"], [role="menu"], [role="listbox"]')) return;
      setSelected(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selected]);

  // A right-click on a tile (an element with `data-id`) opens the menu for it; anywhere else no menu opens (the
  // browser's own is switched off: `browserGuard.ts`).
  const onMenu = useCallback((e: MouseEvent<HTMLElement>) => {
    const hit = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-id]') : null;
    const n = hit ? Number(hit.dataset.id) : NaN;
    if (Number.isInteger(n)) setMenuN(n);
    else e.stopPropagation();
  }, []);
  const menuClip = menuN !== null ? byN.get(menuN) : undefined;
  const menu: ContextMenuOption[] = menuClip
    ? [
        menuClip.own_file && menuClip.local_id != null
          ? { label: 'Show in folder', icon: FolderOpenIcon, onClick: () => void showInFolder(menuClip.local_id as number).catch((e) => say(sentenceOf(e, 'Could not open the folder.'))) }
          : { label: 'Download', icon: DownloadIcon, onClick: () => void downloadClip(menuClip) },
        { label: 'Use as a reference', icon: ImageIcon, onClick: () => void useClipAsReference(info, menuClip) },
        { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPromptOf(menuClip) },
        ...(menuClip.can_remove
          ? ([
              { type: 'divider' },
              {
                label: 'Take out of the library',
                icon: TakeOutIcon,
                variant: 'destructive',
                onClick: () =>
                  askAbout({ kind: 'remove', target: { generation: menuClip.id }, name: menuClip.name, noun: menuClip.kind === 'picture' ? 'picture' : 'video', done: again }),
              },
            ] as ContextMenuOption[])
          : []),
      ]
    : [];

  const filtered = words !== '' || kind !== 'all' || model !== null;
  const clear = () => {
    setTyped('');
    setWords('');
    setKind('all');
    setModel(null);
  };
  const cols = Math.max(2, Math.min(autoCols(feedW), Math.floor(feedW / MIN_COL)));
  const total = shown?.total ?? 0;
  // the wall shows another choice of filters than the boxes say while the new one is on its way
  const waiting = reading && shown !== null && shown.key !== key;

  let body;
  if (problem !== null && shown === null) {
    body = (
      <Center height="100%">
        <EmptyState
          title="Could not load the library"
          description={problem}
          actions={<Button label="Try again" variant="primary" onClick={() => setAttempt((n) => n + 1)} />}
        />
      </Center>
    );
  } else if (index === null || shown === null) {
    body = (
      <VStack>
        <Loading cols={cols} />
      </VStack>
    );
  } else if (index.count === 0) {
    body = (
      <Center height="100%">
        {filtered ? (
          <EmptyState
            title="Nothing in the library matches"
            description="Try other words, or clear the filters to see everything the team saved."
            actions={<Button label="Clear the filters" onClick={clear} />}
          />
        ) : (
          <EmptyState
            icon={<Sym svg={movie} size={24} className="text-secondary" />}
            title="Nothing is in the library yet"
            description="Open a finished video or picture in one of your projects, choose More, then Save to the library. Everyone on the team will find it here."
            actions={<Button label="Go to Projects" onClick={() => go('projects')} />}
          />
        )}
      </Center>
    );
  } else {
    body = (
      <ContextMenu label="Clip" menuWidth={260} items={menu}>
        <VStack height="100%" onContextMenu={onMenu}>
          <Wall
            info={info}
            index={index}
            rev={0}
            listKey={shown.key}
            cols={cols}
            split={false}
            selectedId={clip ? clip.n : null}
            onSelect={setSelected}
            previewOf={previewOf}
            whereOf={whereOf}
            onNearEnd={more}
          />
        </VStack>
      </ContextMenu>
    );
  }

  return (
    <>
      <Layout
        header={
          <LayoutHeader hasDivider padding={6}>
            <VStack gap={4}>
              <HStack gap={3} vAlign="center">
                <StackItem size="fill">
                  <VStack gap={1}>
                    <Heading level={1}>Library</Heading>
                    <Text color="secondary">
                      The clips and pictures the team saved to use again, the newest first. Point at one to play it, click it to see who made it and to use it.
                    </Text>
                  </VStack>
                </StackItem>
                <Button
                  label="Read the library again"
                  tooltip="Read again"
                  isIconOnly
                  variant="ghost"
                  icon={<Icon icon={RefreshIcon} />}
                  onClick={() => setAttempt((n) => n + 1)}
                />
              </HStack>
              <HStack gap={3} vAlign="center" wrap="wrap">
                <TextInput
                  label="Search the library"
                  isLabelHidden
                  placeholder="Search names, prompts and people"
                  value={typed}
                  onChange={setTyped}
                  startIcon={SearchIcon}
                  hasClear
                  width={320}
                />
                <SegmentedControl label="Videos or pictures" value={kind} onChange={(v) => setKind(v === 'video' || v === 'picture' ? v : 'all')}>
                  <SegmentedControlItem value="all" label="All" />
                  <SegmentedControlItem value="video" label="Videos" />
                  <SegmentedControlItem value="picture" label="Pictures" />
                </SegmentedControl>
                <Selector
                  label="Model"
                  isLabelHidden
                  placeholder="Any model"
                  hasClear
                  options={models.map((m) => ({ value: m.id, label: m.name }))}
                  value={model}
                  onChange={setModel}
                  width={200}
                />
                <StackItem size="fill">
                  <HStack gap={2} vAlign="center" hAlign="end">
                    {waiting || moreBusy ? <Spinner size="sm" aria-label="Reading the library" /> : null}
                    <Text color="secondary" textWrap="nowrap">
                      {shown === null
                        ? ''
                        : filtered
                          ? `${total.toLocaleString('en-US')} ${total === 1 ? 'match' : 'matches'}`
                          : `${total.toLocaleString('en-US')} in the library`}
                    </Text>
                    {filtered ? <Link onClick={clear}>Clear the filters</Link> : null}
                  </HStack>
                </StackItem>
              </HStack>
            </VStack>
          </LayoutHeader>
        }
        content={
          <LayoutContent padding={0} isScrollable={false}>
            <Layout
              height="fill"
              content={
                <LayoutContent role="main" label="The library" padding={0} isScrollable={false}>
                  <VStack height="100%" padding={3}>
                    {/* One cell that its content fills: the wall scrolls inside it, and the menu of a tile floats free. */}
                    <VStack ref={feedRef} height="100%" className="relative grid min-h-0 grid-cols-1 grid-rows-1 overflow-hidden">
                      {body}
                    </VStack>
                  </VStack>
                </LayoutContent>
              }
              end={
                clip ? (
                  <LayoutPanel width={VIEWER_WIDTH} hasDivider padding={0} isScrollable={false} label="Selected clip">
                    <ClipViewer key={clip.id} info={info} clip={clip} onClose={() => setSelected(null)} onBig={setBig} onChanged={again} />
                  </LayoutPanel>
                ) : undefined
              }
            />
          </LayoutContent>
        }
      />
      <ToastBridge />
      <LibraryAsk />
      {big ? (
        <Lightbox
          isOpen
          hasZoom
          hasAutoPlay
          media={{ src: big.src, alt: big.alt, type: big.type }}
          onOpenChange={(open) => {
            if (!open) setBig(null);
          }}
        />
      ) : null}
    </>
  );
}
