// The gallery of everything made in the project: the bar above it (how many, All / Pictures / Videos, the filter,
// grid or list), then the wall or the list, and what stands in for them while they load, when nothing is there and
// when they could not be read.
import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import type { MouseEvent, Ref } from 'react';
import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { ContextMenu } from '@astryxdesign/core/ContextMenu';
import type { ContextMenuOption } from '@astryxdesign/core/ContextMenu';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Popover } from '@astryxdesign/core/Popover';
import { RadioList, RadioListItem } from '@astryxdesign/core/RadioList';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Slider } from '@astryxdesign/core/Slider';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Token } from '@astryxdesign/core/Token';
import { Tooltip } from '@astryxdesign/core/Tooltip';
import { ROW_HEIGHT } from '../../history/listLayout';
import type { AppInfo } from '../../lib/ipc';
import { useFlow } from '../../lib/flow';
import { FLAG, isPictureSize, positionOf, resolutionLabel, statusKind } from '../../lib/tileIndex';
import type { TileIndex } from '../../lib/tileIndex';
import { downloadVideo, revealDownload } from '../../lib/videoActions';
import { filterCount, useHistory } from '../../state/history';
import type { FilterState } from '../../state/history';
import { useUi } from '../../state/ui';
import { autoCols, useView } from '../../state/view';
import { askRemove, cancelItem, copyPrompt, restoreItem, tryAgain, useAgain, useAsReference } from './actions';
import { AgainIcon, CloseIcon, CopyIcon, DeleteIcon, DownloadIcon, FilterIcon, FolderOpenIcon, GridIcon, ListIcon, PictureIcon, PromptIcon, PutBackIcon, RetryIcon, SearchIcon, TuneIcon } from './icons';
import { FlowBiggerAsk } from './FlowBiggerAsk';
import { biggerMenuItems } from './flowBigger';
import { kindKey, onlyKind, useKind } from './kindFilter';
import type { Kind } from './kindFilter';
import { useLibraryMarks } from '../../lib/library';
import { libraryMenuItem } from './libraryActions';
import { ListView } from './ListView';
import { RemoveAsk } from './RemoveAsk';
import type { ListHandle } from './ListView';
import { Wall } from './Wall';
import type { WallHandle } from './Wall';

/** The narrowest a column may get. */
const MIN_COL = 96;
/** The search is applied this long after the last key (ms). */
const SEARCH_PAUSE = 150;

const DATES: readonly (readonly [FilterState['date'], string])[] = [
  ['any', 'All time'],
  ['today', 'Today'],
  ['d7', 'Last 7 days'],
  ['d30', 'Last 30 days'],
];

function filterFailed(e: unknown): void {
  console.error('filter failed', e);
  useUi.getState().say('Could not apply the filter.');
}

/** Changes the filter; a failure is said in a toast, never thrown. */
function applyFilter(patch: Partial<FilterState>): void {
  void Promise.resolve()
    .then(() => useHistory.getState().setFilter(patch))
    .catch(filterFailed);
}

function clearFilters(): void {
  void Promise.resolve()
    .then(() => useHistory.getState().clearFilter())
    .catch(filterFailed);
}

/** The three choices of "All / Pictures / Videos", and what the gallery calls the items of each. */
const KINDS: readonly { kind: Kind; label: string; one: string; many: string }[] = [
  { kind: 'all', label: 'All', one: 'item', many: 'items' },
  { kind: 'image', label: 'Pictures', one: 'picture', many: 'pictures' },
  { kind: 'video', label: 'Videos', one: 'video', many: 'videos' },
];

type ChipKey = 'q' | 'date' | 'hideFailed' | 'downloaded' | 'removed';

const REMOVE: Record<ChipKey, Partial<FilterState>> = {
  q: { q: '' },
  date: { date: 'any' },
  hideFailed: { hideFailed: false },
  downloaded: { downloaded: false },
  removed: { removed: false },
};

function chipsOf(f: FilterState): { key: ChipKey; label: string }[] {
  const chips: { key: ChipKey; label: string }[] = [];
  if (f.q.trim() !== '') chips.push({ key: 'q', label: `Search: ${f.q.trim()}` });
  if (f.date !== 'any') chips.push({ key: 'date', label: DATES.find(([k]) => k === f.date)![1] });
  if (f.hideFailed) chips.push({ key: 'hideFailed', label: 'Failed hidden' });
  if (f.downloaded) chips.push({ key: 'downloaded', label: 'Downloaded only' });
  if (f.removed) chips.push({ key: 'removed', label: 'Removed by me' });
  return chips;
}

/**
 * The Filter popover: search the prompts, the day it was made, hide the failed ones, the downloaded ones only, and
 * (with a team server) "Removed by me": what this person removed from the project's gallery, to put it back.
 */
function FilterBody({ canPutBack }: { canPutBack: boolean }) {
  const filter = useHistory((s) => s.filter);
  const [text, setText] = useState(filter.q);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const type = (value: string) => {
    setText(value);
    clearTimeout(timer.current);
    // Not cancelled on close: a search typed just before the popover closes still applies.
    timer.current = setTimeout(() => applyFilter({ q: value }), SEARCH_PAUSE);
  };
  return (
    <VStack gap={4}>
      <TextInput
        label="Search prompts"
        isLabelHidden
        placeholder="Search prompts"
        value={text}
        onChange={type}
        startIcon={SearchIcon}
        hasClear
        hasAutoFocus
      />
      <RadioList label="Made" size="sm" value={filter.date} onChange={(v) => applyFilter({ date: v as FilterState['date'] })}>
        {DATES.map(([value, label]) => (
          <RadioListItem key={value} value={value} label={label} />
        ))}
      </RadioList>
      <VStack gap={2}>
        <Switch label="Hide failed" size="sm" labelPosition="start" labelSpacing="spread" value={filter.hideFailed} onChange={(on) => applyFilter({ hideFailed: on })} />
        <Switch label="Downloaded only" size="sm" labelPosition="start" labelSpacing="spread" value={filter.downloaded} onChange={(on) => applyFilter({ downloaded: on })} />
        {canPutBack ? (
          <Switch
            label="Removed by me"
            description="What you removed from this gallery. You can put it back."
            size="sm"
            labelPosition="start"
            labelSpacing="spread"
            value={filter.removed === true}
            onChange={(on) => applyFilter({ removed: on })}
          />
        ) : null}
      </VStack>
    </VStack>
  );
}

/** The View popover: the size of the tiles (2 to 7 columns: the slider's value is 9 minus the columns) and the days. */
function ViewBody({ cols }: { cols: number }) {
  const layout = useView((s) => s.layout);
  const split = useView((s) => s.split);
  const set = useView.getState().set;
  return (
    <VStack gap={4}>
      <Slider label={layout === 'list' ? 'Row size' : 'Tile size'} min={2} max={7} step={1} value={9 - cols} valueDisplay="none" onChange={(v: number) => set({ cols: 9 - v })} />
      {layout === 'masonry' ? (
        <Switch label="Group by day" size="sm" labelPosition="start" labelSpacing="spread" value={split} onChange={(on) => set({ split: on })} />
      ) : null}
    </VStack>
  );
}

/** The shape of the gallery while it loads: tiles (or rows) of the size the real ones will have. */
function Loading({ layout, cols }: { layout: 'masonry' | 'list'; cols: number }) {
  if (layout === 'list') {
    const h = ROW_HEIGHT[cols] ?? ROW_HEIGHT[4];
    return (
      <VStack gap={2}>
        {[0, 1, 2, 3, 4, 5].map((i) => (
          <HStack key={i} gap={3} vAlign="center" padding={2}>
            <Skeleton width={(h * 3) / 4} height={h} radius={2} index={i} />
            <StackItem size="fill">
              <VStack gap={2}>
                <Skeleton width="80%" height={16} index={i} />
                <Skeleton width="40%" height={16} index={i} />
              </VStack>
            </StackItem>
          </HStack>
        ))}
      </VStack>
    );
  }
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

/** What a right-click on a tile or a row offers, for the item as it is now. `removed`: the list is "Removed by me". */
function menuOf(info: AppInfo, index: TileIndex | null, id: number | null, removed: boolean): ContextMenuOption[] {
  const i = index && id !== null ? positionOf(index, id) : -1;
  if (!index || id === null || i < 0) return [];
  // A removed item is out of the gallery: the way back comes first, and its prompt can still be read and used.
  if (removed) {
    return [
      { label: 'Put back in my gallery', icon: PutBackIcon, onClick: () => void restoreItem(id) },
      { type: 'divider' },
      { label: 'Use the prompt and settings again', icon: AgainIcon, onClick: () => void useAgain(id) },
      { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPrompt(id) },
    ];
  }
  const kind = statusKind(index.status[i]);
  const done = kind === 'done';
  // An item this laptop made is already in the project's folder: there is nothing to download, only a folder to show.
  // An older item (its files are on the team server) keeps Download.
  const saved = (index.flags[i] & FLAG.downloaded) !== 0;
  const items: ContextMenuOption[] = [];
  // a take that failed: the same request again, as a new take (the failed one stays)
  if (kind === 'failed') items.push({ label: 'Try again', icon: RetryIcon, onClick: () => void tryAgain(id) });
  // With a team server an item that is still being made lands in the project's folder by itself when it is ready:
  // there will be nothing to download, so the menu does not promise it.
  if (done ? !saved : info.mode !== 'server') {
    items.push({ label: 'Download', icon: DownloadIcon, isDisabled: !done, description: done ? undefined : 'When it is finished', onClick: () => void downloadVideo(id) });
  }
  if (saved) items.push({ label: 'Show in folder', icon: FolderOpenIcon, onClick: () => void revealDownload(id) });
  // made with Google Flow: the same picture or video can be fetched there in a bigger size
  if (done) items.push(...biggerMenuItems(id, isPictureSize(index.resolution[i]), resolutionLabel(index.resolution[i])));
  items.push(
    { label: 'Use as a reference', icon: PictureIcon, isDisabled: !done, onClick: () => void useAsReference(info, id) },
    { label: 'Use the prompt and settings again', icon: AgainIcon, onClick: () => void useAgain(id) },
    { label: 'Copy the prompt', icon: CopyIcon, onClick: () => void copyPrompt(id) },
  );
  // A finished item can be saved to the team's library; one that is in it can be taken out.
  const library = done ? libraryMenuItem(info.mode, id, done) : null;
  if (library) items.push(library);
  // a take that waits for Google Flow (a sign-in, a pause) has not started either: it can be cancelled like one that waits
  if (kind === 'queued' || (!done && kind !== 'failed' && useFlow.getState().waits[id] !== undefined)) {
    items.push({ type: 'divider' }, { label: 'Cancel', icon: CloseIcon, variant: 'destructive', onClick: () => void cancelItem(id) });
  }
  // With a team server an item can leave the person's own gallery (it asks first); the team keeps its record.
  else if (info.mode === 'server') items.push({ type: 'divider' }, { label: 'Remove from my gallery', icon: DeleteIcon, variant: 'destructive', onClick: () => askRemove(id) });
  return items;
}

export function Gallery(props: {
  info: AppInfo;
  /** Gives the page the wall's handle (keys, scrolling). */
  wallRef: Ref<WallHandle>;
  /** Gives the page the list's handle when the layout is List. */
  listRef: Ref<ListHandle>;
  /** The item the viewer shows; none while the viewer is closed. */
  selectedId: number | null;
  onSelect(id: number): void;
}) {
  const { info, wallRef, listRef, selectedId, onSelect } = props;
  const all = useHistory((s) => s.index);
  const rev = useHistory((s) => s.rev);
  const projectId = useHistory((s) => s.projectId);
  // All, or only the pictures, or only the videos: this tab's own choice for this project (kindFilter.ts).
  const at = kindKey(projectId);
  const kind = useKind((s) => s.by[at] ?? 'all');
  const index = all === null ? null : onlyKind(all, kind, rev);
  const words = KINDS.find((k) => k.kind === kind) ?? KINDS[0];
  const listKey = useHistory((s) => s.listKey);
  const loadError = useHistory((s) => s.loadError);
  const filter = useHistory((s) => s.filter);
  const layout = useView((s) => s.layout);
  const userCols = useView((s) => s.cols);
  const split = useView((s) => s.split);
  const [feedW, setFeedW] = useState(0);
  const feedRef = useRef<HTMLElement>(null);
  const gridRef = useRef<HTMLButtonElement>(null);
  const listButtonRef = useRef<HTMLButtonElement>(null);
  // The item the right-click menu is for, whichever item is selected.
  const [menuId, setMenuId] = useState<number | null>(null);
  // which items were made with Google Flow, and which are being fetched in a bigger size now: the menu follows
  useFlow((s) => s.items);
  useFlow((s) => s.getting);
  useFlow((s) => s.waits);
  // which items are in the team's library: the menu says "Take out of the library" for one the moment it was saved
  useLibraryMarks((s) => s.marks);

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

  // A right-click on an item (an element with `data-id`) opens the menu for it; anywhere else no menu opens (the
  // browser's own is switched off: `browserGuard.ts`).
  const onMenu = useCallback((e: MouseEvent<HTMLElement>) => {
    const hit = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-id]') : null;
    const id = hit ? Number(hit.dataset.id) : NaN;
    if (Number.isInteger(id)) setMenuId(id);
    else e.stopPropagation();
  }, []);

  const n = filterCount(filter);
  // Until the slider is moved the columns follow the width; the wall never gets columns narrower than MIN_COL, nor fewer than 2.
  const wanted = userCols ?? autoCols(feedW);
  // In List the slider sets the row height, so the width does not limit it.
  const cols = layout === 'list' ? Math.max(2, Math.min(wanted, 7)) : Math.max(2, Math.min(wanted, Math.floor(feedW / MIN_COL)));
  const retry = () => {
    const id = useHistory.getState().projectId;
    if (id === null) return;
    void useHistory.getState().open(id).catch((e) => {
      console.error('open failed', e);
      useUi.getState().say('Could not load the gallery.');
    });
  };

  let body;
  if (loadError !== null) {
    body = (
      <Center height="100%">
        <EmptyState
          title="Could not load the gallery"
          description="What was made in this project could not be read. Nothing is lost."
          actions={<Button label="Try again" variant="primary" onClick={retry} />}
        />
      </Center>
    );
  } else if (index === null) {
    body = (
      <VStack>
        <Loading layout={layout} cols={cols} />
      </VStack>
    );
  } else if (index.count === 0) {
    body = (
      <Center height="100%">
        {kind !== 'all' && all !== null && all.count > 0 ? (
          // the other kind is there, only not shown
          <EmptyState
            title={kind === 'image' ? 'No pictures here' : 'No videos here'}
            description={`Nothing ${n > 0 ? 'that matches the filters ' : ''}in this project is a ${words.one}.`}
            actions={<Button label="Show all" onClick={() => useKind.getState().pick(at, 'all')} />}
          />
        ) : filter.removed && n === 1 ? (
          <EmptyState
            title="Nothing removed"
            description="What you remove from this project's gallery is listed here, and can be put back. Nothing is ever erased."
            actions={<Button label="Back to the gallery" onClick={clearFilters} />}
          />
        ) : n > 0 ? (
          <EmptyState
            title="Nothing matches these filters"
            description="Change the filters, or clear them to see everything made in this project."
            actions={<Button label="Clear filters" onClick={clearFilters} />}
          />
        ) : (
          <EmptyState
            icon={<Icon icon={PromptIcon} size="lg" color="secondary" />}
            title="Nothing made yet"
            description="Write a prompt in the Make form on the left and press Generate. Everything you make appears here."
          />
        )}
      </Center>
    );
  } else {
    body = (
      <ContextMenu label="Item" menuWidth={260} items={menuOf(info, index, menuId, filter.removed === true)}>
        <VStack height="100%" onContextMenu={onMenu}>
          {layout === 'list' ? (
            <ListView ref={listRef} info={info} index={index} rev={rev} listKey={`${listKey}:${kind}`} cols={cols} selectedId={selectedId} onSelect={onSelect} />
          ) : (
            <Wall
              ref={wallRef}
              info={info}
              index={index}
              rev={rev}
              listKey={`${listKey}:${kind}`}
              cols={cols}
              split={split}
              selectedId={selectedId}
              onSelect={onSelect}
              mark={filter.removed ? 'Removed' : undefined}
            />
          )}
        </VStack>
      </ContextMenu>
    );
  }

  return (
    <Layout
      height="fill"
      header={
        <LayoutHeader padding={3}>
          <VStack gap={2}>
            {/* Beside an open viewer in a small window there is no room for one row: the controls go under the heading,
                whole, and are never squeezed. */}
            <HStack gap={2} vAlign="center" wrap="wrap">
              <StackItem size="fill">
                <HStack gap={2} vAlign="center">
                  <Heading level={2}>Gallery</Heading>
                  <Text color="secondary" textWrap="nowrap">
                    {index ? `${index.count === 1 ? `1 ${words.one}` : `${index.count.toLocaleString('en-US')} ${words.many}`}${filter.removed ? ' removed by you' : ''}` : ''}
                  </Text>
                </HStack>
              </StackItem>
              <HStack gap={2} vAlign="center" wrap="wrap" className="max-w-full shrink-0">
              {/* only the pictures, or only the videos, at one press */}
              <SegmentedControl label="Show" size="sm" value={kind} onChange={(v) => useKind.getState().pick(at, v === 'image' || v === 'video' ? v : 'all')}>
                {KINDS.map((k) => (
                  <SegmentedControlItem key={k.kind} value={k.kind} label={k.label} />
                ))}
              </SegmentedControl>
              <Popover label="Filter" placement="below" alignment="end" width={280} content={<FilterBody canPutBack={info.mode === 'server'} />}>
                <Button label="Filter" size="sm" icon={<Icon icon={FilterIcon} />} endContent={n > 0 ? <Badge label={n} variant="info" /> : undefined} />
              </Popover>
              <SegmentedControl label="Grid or list" size="sm" value={layout} onChange={(v) => useView.getState().set({ layout: v === 'list' ? 'list' : 'masonry' })}>
                <SegmentedControlItem ref={gridRef} value="masonry" label="Grid" isLabelHidden icon={<Icon icon={GridIcon} />} />
                <SegmentedControlItem ref={listButtonRef} value="list" label="List" isLabelHidden icon={<Icon icon={ListIcon} />} />
              </SegmentedControl>
              {/* the two icons say their word under the pointer */}
              <Tooltip anchorRef={gridRef} content="Grid" />
              <Tooltip anchorRef={listButtonRef} content="List" />
              <Popover label="View" placement="below" alignment="end" width={260} content={<ViewBody cols={wanted} />}>
                <IconButton label="Size and grouping" tooltip="Size and grouping" size="sm" variant="ghost" icon={<Icon icon={TuneIcon} />} />
              </Popover>
              </HStack>
            </HStack>
            {n > 0 ? (
              <HStack gap={2} vAlign="center" wrap="wrap">
                {chipsOf(filter).map((c) => (
                  <Token key={c.key} label={c.label} size="sm" onRemove={() => applyFilter(REMOVE[c.key])} />
                ))}
                <Button label="Clear filters" variant="ghost" size="sm" onClick={clearFilters} />
              </HStack>
            ) : null}
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent label="Gallery" padding={0} isScrollable={false}>
          <VStack height="100%" paddingInline={3} paddingBlockEnd={3}>
            {/* One cell that its content fills: the wall and the list scroll inside it, and the menu of a tile floats free. */}
            <VStack ref={feedRef} height="100%" className="relative grid min-h-0 grid-cols-1 grid-rows-1 overflow-hidden">
              {body}
            </VStack>
            {/* The question "Remove from my gallery" asks, for a tile's menu and for the viewer's More menu. */}
            <RemoveAsk />
            {/* What "Get in 4K" asks (credits) or says (Google Flow's limit), for a tile's menu and the viewer's. */}
            <FlowBiggerAsk />
          </VStack>
        </LayoutContent>
      }
    />
  );
}
