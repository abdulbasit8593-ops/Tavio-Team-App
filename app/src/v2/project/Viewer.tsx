// The panel for one item of the gallery. The video or the picture has the whole height of the panel, in its true
// shape and never cut, so there is as much of it to see as the window allows. What can be done with it stands under
// it, always in sight. Everything that was entered to make it (the prompt, the references, the settings, who and
// when) is behind the one button "Details" at the top: a press lays it over the picture, another press takes it away.
import { useEffect, useRef, useState } from 'react';
import type { ReactNode, Ref } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { ProgressBar } from '@astryxdesign/core/ProgressBar';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { ToggleButton } from '@astryxdesign/core/ToggleButton';
import { linkOpens, openInDrive } from '../../lib/drive';
import { flowAct, sizeLabel, useFlow } from '../../lib/flow';
import { clock } from '../../lib/format';
import type { AppInfo, RefUse, Row } from '../../lib/ipc';
import { highlight, mentionKind } from '../../lib/mentions';
import { failText, moreTags, readSettings, refName } from '../../lib/record';
import { cachedRow, loadRows } from '../../lib/rowCache';
import { STATUS, isPictureSize, positionOf, resolutionLabel, statusKind } from '../../lib/tileIndex';
import { downloadVideo, revealDownload } from '../../lib/videoActions';
import { useComposer } from '../../state/composer';
import { useHistory } from '../../state/history';
import { useSession } from '../../state/session';
import { useUi } from '../../state/ui';
import { dayLabel } from '../../wall/useWall';
import { useLibraryMarks } from '../../lib/library';
import { askRemove, cancelItem, copyPrompt, isPicture, restoreItem, tryAgain, useAgain, useAsReference } from './actions';
import { AgainIcon, CloseIcon, CopyIcon, DeleteIcon, DetailsIcon, DownloadIcon, FolderOpenIcon, LargeIcon, OpenOutsideIcon, PictureIcon, PutBackIcon, RetryIcon } from './icons';
import { biggerMenuItems } from './flowBigger';
import { libraryMenuItem } from './libraryActions';
import { FILE_GONE, IN_TEAM_DRIVE, fileWhere, mediaSrc, onLaptop, ownSrc } from './media';
import { Player } from './Player';
import { bigOf } from './References';
import { RefTile } from './RefTile';
import type { PlayerHandle } from './Player';

/** A picture or a video to show large, over the page. */
export interface Big {
  src: string;
  alt: string;
  type: 'image' | 'video';
}

const LOAD_FAILED = 'Could not load this item.';
/** What an item was made from, by the mode it was sent with. */
const MADE_FROM: Record<string, string> = { text: 'A prompt only', refs: 'A prompt and references', frames: 'A start frame', edit: 'Another video' };
const DEFAULT_WORDS = ['Image', 'Video', 'Audio'];
const MENTIONABLE = ['image', 'video', 'audio'];

/** The prompt with each @ mention marked: one that names a reference, and one that names none. */
function Prompt({ row, words, wordOf }: { row: Row; words: string[]; wordOf(role: string): string | null | undefined }) {
  // the names the prompt may use, in the model's own words; a kind the model does not name has none
  const tags = row.refs.filter((u) => MENTIONABLE.includes(u.role) && wordOf(u.role) !== null).map((u) => refName(u, wordOf(u.role)).slice(1));
  return (
    <Text as="p" display="block" className="whitespace-pre-wrap break-words">
      {highlight(row.prompt, tags, words.length > 0 ? words : DEFAULT_WORDS).map((p, i) =>
        p.kind === 'plain' ? p.text : <mark key={i} className={p.kind === 'bad' ? 'pj-mention is-bad' : `pj-mention is-${mentionKind(p.text)}`}>{p.text}</mark>,
      )}
    </Text>
  );
}

/**
 * One reference of the item, in its true shape: a click shows it large (the whole picture, or the video playing,
 * when its file is on this laptop; else its small picture), and the pointer on it opens its card. A sound clip has
 * nothing to show large.
 */
function Reference({ info, use, word, onBig }: { info: AppInfo; use: RefUse; word: string | null | undefined; onBig(big: Big): void }) {
  const name = refName(use, word);
  const big = bigOf(info, use.file, name);
  return <RefTile info={info} file={use.file} name={name} onOpen={big ? () => onBig(big) : undefined} card="above" />;
}

export function Viewer(props: { info: AppInfo; playerRef: Ref<PlayerHandle>; onClose(): void; onBig(big: Big): void }) {
  const { info, playerRef, onClose, onBig } = props;
  const selectedId = useHistory((s) => s.selectedId);
  const index = useHistory((s) => s.index);
  const rev = useHistory((s) => s.rev);
  const models = useComposer((s) => s.models);
  // With a team server and no connection to it, a request that waits says why.
  const offline = useSession((s) => s.auth?.mode === 'server' && !s.auth.online);
  // The items of this computer that are in the team's library, by id (the name each is saved under).
  const libraryMarks = useLibraryMarks((s) => s.marks);
  const [loaded, setLoaded] = useState<{ id: number; row: Row | null } | null>(null);
  // A picture's own file that would not load: its small poster is shown in its place.
  const [missing, setMissing] = useState<string | null>(null);
  // Whether the details lie over the picture (the button "Details" at the top).
  const [details, setDetails] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  // The row of the selected item. A merge drops the rows it touched from the cache, so an item that finishes while
  // it is selected is read again here and the progress turns into the player.
  useEffect(() => {
    if (selectedId === null) return;
    const id = selectedId;
    let live = true;
    const hit = cachedRow(id);
    if (hit) setLoaded((l) => (l && l.id === id && l.row === hit ? l : { id, row: hit }));
    loadRows([id]).then(
      () => {
        if (live) setLoaded({ id, row: cachedRow(id) ?? null });
      },
      (e) => {
        console.error('rows failed', e);
        if (!live) return;
        setLoaded((l) => (l && l.id === id && l.row ? l : { id, row: null }));
        useUi.getState().say(LOAD_FAILED);
      },
    );
    return () => {
      live = false;
    };
  }, [selectedId, rev]);

  // Another item's details start at their top.
  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [selectedId, details]);

  const ready = loaded !== null && selectedId !== null && loaded.id === selectedId;
  const row = ready ? loaded.row : null;
  // why this laptop's take waits for Google Flow, in its helper's own words
  const flowWait = useFlow((s) => (row ? s.waits[row.id] : undefined));
  // made with Google Flow (here or on another laptop of the team): its bigger files that are here, and the size being fetched now ("Get in 4K")
  const flowBig = useFlow((s) => (row ? s.items[row.id] : undefined));
  const flowGetting = useFlow((s) => (row ? s.getting[row.id] : undefined));
  // Google Flow's queue is paused and can be started again by the person (after a warning of Flow's, or their own pause)
  const flowCanResume = useFlow((s) => s.view?.status?.queue?.paused === true && (s.view.status.queue.actions ?? []).includes('resume'));
  const resumeFlow = async () => {
    try {
      useUi.getState().say(await flowAct('resume'));
    } catch (e) {
      useUi.getState().say(typeof e === 'string' && e !== '' ? e : 'Google Flow did not answer. Try again.');
    }
    await useFlow.getState().read();
  };
  const kind = row ? statusKind(row.status) : null;
  const picture = row ? isPicture(row) : false;
  const pos = index !== null && selectedId !== null ? positionOf(index, selectedId) : -1;
  const aspect = pos >= 0 && index !== null && index.aspect[pos] > 0 ? index.aspect[pos] : row && row.width > 0 && row.height > 0 ? row.width / row.height : 9 / 16;

  // The parts of the panel: a note above the picture (only when there is something to say), the picture or video
  // itself, the details that can lie over it, and the buttons under it.
  let notes: ReactNode = null;
  let media: ReactNode;
  let about: ReactNode = null;
  let actions: ReactNode = null;
  if (selectedId === null) {
    media = <EmptyState title="Nothing selected" description="Pick an item in the gallery to see it here." />;
  } else if (!ready) {
    media = <Skeleton />;
  } else if (!row || kind === null) {
    media = <EmptyState title={LOAD_FAILED} description="Pick it again in the gallery. Nothing is lost." />;
  } else {
    const made = models.find((m) => m.manifest.id === row.model)?.manifest;
    // The model's own word for a kind of reference in the prompt; null: it names none; unknown for a model no longer offered.
    const wordOf = (role: string): string | null | undefined => (made ? (made.inputs.find((i) => i.role === role)?.mention ?? null) : undefined);
    const s = readSettings(row);
    const fail = kind === 'failed' ? failText(row) : null;
    const done = row.status === STATUS.done;
    const poster = row.poster ? mediaSrc(info, 'poster', row.poster) : null;
    // Where the full file is. An item this laptop made plays from its own file in the project's folder; an older
    // item from the copy the team server made; another person's item (or one of another laptop) is a still picture.
    const mine = ownSrc(info, row);
    const elsewhere = onLaptop(row);
    const gone = Boolean(row.file_gone);
    // The copy in the team's Google Drive, once its maker sent it there. "Open in Drive" is offered only to a person
    // the link opens for (the owner, or everyone once anyone with the link can view the project's folder).
    const inDrive = done && Boolean(row.drive_link);
    const driveLink = inDrive && linkOpens(row.drive_open) && row.drive_link ? row.drive_link : null;
    const proxy = row.proxy ? mediaSrc(info, 'proxy', row.proxy) : picture ? null : mine;
    const progress = pos >= 0 && index !== null ? index.progress[pos] : row.progress;
    const again = { label: 'Use the prompt and settings again', icon: AgainIcon, onClick: () => void useAgain(row.id) };
    const failTitle = !fail ? '' : fail.short === 'Cancelled' || fail.short === 'Failed' ? fail.short : `Failed: ${fail.short.toLowerCase()}`;
    // A picture's own file to look at: its row keeps that hash under `preview`. The small poster stands in without it.
    const own = !picture ? null : isPictureSize(row.resolution) && row.preview ? mediaSrc(info, 'picture', row.preview) : mine;
    const whole = own !== null && own !== missing ? own : poster;
    const large: Big | null = picture ? (whole ? { src: whole, alt: 'The picture', type: 'image' } : null) : proxy ? { src: proxy, alt: 'The video', type: 'video' } : null;

    notes =
      (done && elsewhere !== null) || row.removed || (done && flowGetting) ? (
      <VStack gap={3} padding={3}>
        {done && flowGetting ? (
          // "Get in 4K" runs: said above the picture until the file is saved
          <Banner
            status="info"
            title={`Getting ${sizeLabel(flowGetting)} from Google Flow`}
            description="It is saved in the project's folder on this laptop when it is ready. The original stays as it is."
            collapsible={false}
          />
        ) : null}
        {/* Where the full file is, above the picture: always in sight. */}
        {done && elsewhere !== null ? (
          <Banner
            status="info"
            title={inDrive ? IN_TEAM_DRIVE : elsewhere}
            description={
              inDrive
                ? `This is its ${picture ? 'small' : 'still'} picture. The full ${picture ? 'picture' : 'video'} is on the laptop that made it, and in your team's Google Drive.`
                : picture
                  ? 'This is its small picture. The full picture is on the laptop that made it.'
                  : 'This is its still picture. The full video is on the laptop that made it.'
            }
            collapsible={false}
            endContent={driveLink ? <Button label="Open in Drive" icon={<Icon icon={OpenOutsideIcon} />} clickAction={() => openInDrive(driveLink)} /> : undefined}
          />
        ) : null}
        {row.removed ? (
          // An item of "Removed by me": it says so, and the way back is the first button.
          <Banner
            status="info"
            title="You removed this from your gallery"
            description="Nothing is erased. Put it back and it is an ordinary item again."
            collapsible={false}
          />
        ) : null}
      </VStack>
      ) : null;

    media =
        done && picture ? (
          whole ? (
            <button type="button" className="pj-stage is-picture is-full" aria-label="View large" onClick={() => (large ? onBig(large) : undefined)}>
              {poster ? <img className="pj-stage-amb" alt="" src={poster} /> : null}
              <img className="pj-stage-picture" alt="" src={whole} onError={() => setMissing(own)} />
            </button>
          ) : (
            <Text color="secondary">This picture is not on this computer yet.</Text>
          )
        ) : done && proxy === null && elsewhere !== null && poster ? (
          // Another person's video: its still picture. The video itself is on the laptop that made it.
          <button type="button" className="pj-stage is-picture is-full" aria-label="View the still picture large" onClick={() => onBig({ src: poster, alt: 'The still picture', type: 'image' })}>
            <img className="pj-stage-amb" alt="" src={poster} />
            <img className="pj-stage-picture" alt="" src={poster} />
          </button>
        ) : done ? (
          <Player key={row.id} ref={playerRef} src={proxy} poster={poster} seconds={row.duration_ms / 1000} aspect={aspect} isFull note={gone ? FILE_GONE : (elsewhere ?? undefined)} />
        ) : fail ? (
          <VStack padding={4} width="100%">
            <Banner status="error" title={failTitle} description={fail.long} collapsible={false} />
          </VStack>
        ) : (
          <Card variant="muted" padding={6}>
            <VStack gap={4} hAlign="center">
              {kind === 'queued' || flowWait ? (
                <Spinner size="lg" label={flowWait ? 'Waiting for Google Flow' : 'Waiting to start'} />
              ) : (
                <ProgressBar label="Being made" value={progress} hasValueLabel />
              )}
              <Text color="secondary" justify="center">
                {row.waiting
                  ? row.mine === false
                    ? `Waiting for ${row.made_by_name ?? 'its maker'}'s laptop. It goes on when the app is open there.`
                    : 'Waiting for the laptop it was sent from. It goes on when the app is open there.'
                  : (flowWait?.text ??
                    (kind === 'queued' && offline
                      ? 'No connection to the team server. It is sent when the connection is back.'
                      : 'You can send the next prompt while this one is being made.'))}
              </Text>
            </VStack>
          </Card>
        );

    actions = (
        <HStack gap={2} wrap="wrap" vAlign="center">
          {row.removed ? (
            <>
              <Button label="Put back in my gallery" variant="primary" icon={<Icon icon={PutBackIcon} />} clickAction={() => restoreItem(row.id)} />
              <MoreMenu
                label="More for this item"
                items={[
                  again,
                  { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPrompt(row.id) },
                  ...(large ? [{ label: 'View large', icon: LargeIcon, onClick: () => onBig(large) }] : []),
                ]}
              />
            </>
          ) : done ? (
            <>
              {row.own_file ? (
                // made on this laptop: the file is already in the project's folder
                <Button label="Show in folder" variant="primary" icon={<Icon icon={FolderOpenIcon} />} clickAction={() => revealDownload(row.id)} />
              ) : (
                <Button label="Download" variant="primary" icon={<Icon icon={DownloadIcon} />} clickAction={() => downloadVideo(row.id)} />
              )}
              <Button label="Use as a reference" icon={<Icon icon={PictureIcon} />} clickAction={() => useAsReference(info, row.id)} />
              <MoreMenu
                label="More for this item"
                items={[
                  again,
                  { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPrompt(row.id) },
                  ...(driveLink ? [{ label: 'Open in Drive', icon: OpenOutsideIcon, onClick: () => void openInDrive(driveLink) }] : []),
                  ...(row.downloaded && !row.own_file ? [{ label: 'Show in folder', icon: FolderOpenIcon, onClick: () => void revealDownload(row.id) }] : []),
                  // made with Google Flow: "Get in 4K" (or its 4K file, once it is here)
                  ...biggerMenuItems(row.id, picture, resolutionLabel(row.resolution)),
                  ...(large ? [{ label: 'View large', icon: LargeIcon, onClick: () => onBig(large) }] : []),
                  ...[libraryMenuItem(info.mode, row.id, true)].flatMap((item) => (item ? [item] : [])),
                  ...(info.mode === 'server' && row.mine !== false ? [{ label: 'Remove from my gallery', icon: DeleteIcon, onClick: () => askRemove(row.id) }] : []),
                ]}
              />
            </>
          ) : (
            <>
              {/* Google Flow's queue is paused and its sentence says "press Resume": the button is here too */}
              {flowWait && kind !== 'failed' && flowCanResume && row.mine !== false ? <Button label="Resume" variant="primary" clickAction={resumeFlow} /> : null}
              {/* a take that failed: the same request again, as a new take */}
              {kind === 'failed' && row.mine !== false ? <Button label="Try again" variant="primary" icon={<Icon icon={RetryIcon} />} clickAction={() => tryAgain(row.id)} /> : null}
              <Button label={again.label} icon={<Icon icon={AgainIcon} />} onClick={again.onClick} />
              {/* a take that was cancelled or failed a moment ago may still be listed as waiting for Google Flow: it has no Cancel */}
              {(kind === 'queued' || (flowWait && kind !== 'failed')) && row.mine !== false ? <Button label="Cancel" icon={<Icon icon={CloseIcon} />} clickAction={() => cancelItem(row.id)} /> : null}
            </>
          )}
        </HStack>
    );

    about = (
      <VStack gap={5}>
        <VStack gap={2}>
          <HStack gap={2} vAlign="center">
            <StackItem size="fill">
              <Heading level={3}>Prompt</Heading>
            </StackItem>
            <IconButton label="Copy the prompt" size="sm" variant="ghost" icon={<Icon icon={CopyIcon} />} onClick={() => void copyPrompt(row.id)} />
          </HStack>
          <Prompt row={row} words={(made?.inputs ?? []).flatMap((i) => (i.mention ? [i.mention] : []))} wordOf={wordOf} />
        </VStack>

        {row.refs.length > 0 ? (
          <VStack gap={2}>
            <Heading level={3}>References</Heading>
            <HStack gap={3} wrap="wrap" vAlign="start">
              {row.refs.map((u) => (
                <Reference key={`${u.role}${u.ord}`} info={info} use={u} word={wordOf(u.role)} onBig={onBig} />
              ))}
            </HStack>
          </VStack>
        ) : null}

        <VStack gap={2}>
          <Heading level={3}>Settings</Heading>
          <MetadataList label={{ position: 'start', width: 112 }}>
            {row.mine === false && row.made_by_name ? <MetadataListItem label="Made by">{row.made_by_name}</MetadataListItem> : null}
            <MetadataListItem label="Type">{picture ? 'Picture' : 'Video'}</MetadataListItem>
            {/* Only a model that is offered now has a name to show; its stored id is never shown. */}
            <MetadataListItem label="Model">{made?.name ?? 'No longer offered'}</MetadataListItem>
            {MADE_FROM[s.mode] ? <MetadataListItem label="Made from">{MADE_FROM[s.mode]}</MetadataListItem> : null}
            {s.resolution ? <MetadataListItem label={picture ? 'Size' : 'Quality'}>{s.resolution}</MetadataListItem> : null}
            {!picture && s.duration !== null ? <MetadataListItem label="Length">{s.duration === 'auto' ? 'Auto' : `${s.duration} seconds`}</MetadataListItem> : null}
            {s.aspect_ratio ? <MetadataListItem label="Shape">{s.aspect_ratio.toLowerCase() === 'auto' ? 'Auto' : s.aspect_ratio}</MetadataListItem> : null}
            {s.sound !== null ? <MetadataListItem label="Sound">{s.sound ? 'On' : 'Off'}</MetadataListItem> : null}
            {moreTags(row, made?.params ?? []).map((t) => (
              <MetadataListItem key={t} label={t}>
                On
              </MetadataListItem>
            ))}
            <MetadataListItem label="Made">{`${dayLabel(row.created_at, Date.now(), -new Date().getTimezoneOffset())}, ${clock(row.created_at)}`}</MetadataListItem>
            {done && fileWhere(row) !== null ? <MetadataListItem label="Full file">{fileWhere(row)}</MetadataListItem> : null}
            {row.downloaded && row.download_path ? <MetadataListItem label="Saved to">{row.download_path}</MetadataListItem> : null}
            {done && flowBig && flowBig.length > 0 ? (
              <MetadataListItem label="Bigger file">{`${flowBig.map(sizeLabel).join(' and ')}, from Google Flow, in the project's folder`}</MetadataListItem>
            ) : null}
            {libraryMarks.has(row.id) ? (
              <MetadataListItem label="Library">{libraryMarks.get(row.id) ? `In the team's library as "${libraryMarks.get(row.id)}"` : "In the team's library"}</MetadataListItem>
            ) : null}
            {/* the old team archive (switched off): only an item that is in it says so */}
            {done && row.archived ? <MetadataListItem label="Team archive">In the team's Drive archive</MetadataListItem> : null}
          </MetadataList>
        </VStack>
      </VStack>
    );
  }

  const open = details && about !== null;
  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader hasDivider padding={3}>
          <HStack gap={2} vAlign="center">
            <StackItem size="fill">
              <Heading level={2}>{row ? (picture ? 'Picture' : 'Video') : 'Item'}</Heading>
            </StackItem>
            {/* the prompt, the references, the settings, who and when: over the picture at one press, away at the next */}
            {about !== null ? (
              <ToggleButton
                label="Details"
                size="sm"
                tooltip={open ? 'Hide the details' : 'The prompt, the references and the settings of this item'}
                icon={<Icon icon={DetailsIcon} />}
                isPressed={open}
                onPressedChange={setDetails}
              />
            ) : null}
            <IconButton label="Close" size="sm" variant="ghost" icon={<Icon icon={CloseIcon} />} onClick={onClose} />
          </HStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent label="Selected item" padding={0} isScrollable={false}>
          <VStack height="100%" className="pj-view" data-details={open ? 'open' : 'closed'}>
            {notes}
            <VStack className="pj-view-stage">
              {media}
              {open ? (
                <VStack ref={scrollRef} padding={4} className="pj-view-details pj-thin" id="viewer-details">
                  {about}
                </VStack>
              ) : null}
            </VStack>
          </VStack>
        </LayoutContent>
      }
      footer={
        actions !== null ? (
          <LayoutFooter hasDivider padding={2}>
            {actions}
          </LayoutFooter>
        ) : undefined
      }
    />
  );
}
