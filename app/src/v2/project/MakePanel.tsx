// Make: the form that asks for a new video or picture. It has two sides, videos and pictures, picked with the two
// large icons at its top; each side has its own models and keeps its own form (what is typed, attached and set on
// one side is there again when the person comes back to it). Under the model stand the ways of making that model
// offers, one button each, one of them on. Only the models the managers chose are offered (`models` returns nothing
// else), and the rest of the form is drawn from the chosen model's manifest: its files, its prompt and its settings.
import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Icon } from '@astryxdesign/core/Icon';
import type { IconType } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { ToggleButton, ToggleButtonGroup } from '@astryxdesign/core/ToggleButton';
import { Tooltip } from '@astryxdesign/core/Tooltip';
import { Link } from '@astryxdesign/core/Link';
import { useGenerate } from '../../composer/useGenerate';
import { FLOW_CAP, useFlow } from '../../lib/flow';
import type { AppInfo } from '../../lib/ipc';
import { canManage } from '../../lib/manage';
import { cellViews, heldMiss, heldStop, pinStop, sideOf, wayName, wayOf, waysOf } from '../../lib/manifest';
import type { Side, Way } from '../../lib/manifest';
import { useComposer } from '../../state/composer';
import { useLocks } from '../../state/locks';
import { useSession } from '../../state/session';
import { useNav } from '../nav';
import { CutIcon, FramesIcon, PictureIcon, PromptIcon, VideoIcon } from './icons';
import { LockHead, LockMark } from './Lock';
import { PromptBox } from './PromptBox';
import { Frames, References, Source } from './References';
import { Settings } from './Settings';
import { useFileIntake } from './useFileIntake';
import type { Big } from './Viewer';

/** How long the form is marked after an item was put back into it (ms). */
const FLASH_MS = 600;

/** The two sides of the form, in the order of their buttons. */
const SIDES: { side: Side; label: string; noun: string; icon: IconType }[] = [
  { side: 'video', label: 'Video', noun: 'video', icon: VideoIcon },
  { side: 'image', label: 'Picture', noun: 'picture', icon: PictureIcon },
];

const WAY_ICON: Record<Way, IconType> = { new: PromptIcon, frames: FramesIcon, edit: CutIcon };

/**
 * Ctrl+Enter is ours anywhere on the project page except in another text field (the prompt is ours), inside an open
 * menu or dialog; the caller also skips it while text is being composed.
 */
/**
 * Under the model, when it is made with Google Flow: one quiet line says so (the person makes it in their own Chrome,
 * signed in to the company's Google account),
 * with what Google Flow needs from them now, in its helper's own words, and the way to its settings.
 */
function FlowLine() {
  const view = useFlow((s) => s.view);
  const go = useNav((s) => s.go);
  const st = view?.status;
  const why = view && !view.running ? view.problem : st && st.ready === false ? (st.text ?? null) : null;
  return (
    <Text type="supporting" color="secondary" display="block" id="make-flow">
      {`Made with Google Flow, in your own Chrome with the company's Google account. ${why ? `${why} ` : ''}`}
      <Link onClick={() => go('settings')}>Google Flow settings</Link>
    </Text>
  );
}

function mayGenerate(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : null;
  if (!el) return true;
  if (el.closest('dialog, [role="dialog"], [role="menu"], [role="listbox"]')) return false;
  if (el.id === 'prompt') return true;
  return !(el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
}

/**
 * The two sides, at the top left of the form: two large icons, one is on; a side with no model is shown, off. Each
 * icon's word ("Video", "Picture") is under the pointer and is its name for a screen reader. `value` is null while
 * there is no form at all (nothing is switched on, or the list is not read yet).
 */
function Sides({ value, offered }: { value: Side | null; offered: Side[] }) {
  const video = useRef<HTMLButtonElement>(null);
  const picture = useRef<HTMLButtonElement>(null);
  const at = { video, image: picture };
  return (
    <HStack vAlign="center" className="pj-sides">
      <SegmentedControl
        label="What to make"
        size="lg"
        value={value ?? ''}
        onChange={(side) => useComposer.getState().pickSide(side === 'image' ? 'image' : 'video')}>
        {SIDES.map((s) => (
          <SegmentedControlItem
            key={s.side}
            ref={at[s.side]}
            value={s.side}
            label={s.label}
            isLabelHidden
            icon={<Icon icon={s.icon} size="lg" />}
            isDisabled={!offered.includes(s.side)}
          />
        ))}
      </SegmentedControl>
      {SIDES.map((s) => (
        <Tooltip key={s.side} anchorRef={at[s.side]} content={s.label} />
      ))}
    </HStack>
  );
}

export function MakePanel({ info, projectId, onBig }: { info: AppInfo; projectId: number; onBig(big: Big): void }) {
  const models = useComposer((s) => s.models);
  const model = useComposer((s) => s.model);
  const loaded = useComposer((s) => s.loaded);
  const loadError = useComposer((s) => s.loadError);
  const draft = useComposer((s) => s.draft);
  const flash = useComposer((s) => s.flash);
  const notice = useComposer((s) => s.notice);
  // The settings this person locked on the side that is shown (the lock beside a setting): they keep their values.
  const held = useLocks((s) => (model !== null && sideOf(model.manifest) === 'image' ? s.image : s.video));
  // The model and the way of making this person locked on that side (the locks of the two headings).
  const pins = useLocks((s) => (model !== null && sideOf(model.manifest) === 'image' ? s.picks.image : s.picks.video));
  const manager = canManage(useSession((s) => s.auth));
  const generate = useGenerate(projectId);
  const dropping = useFileIntake(info);

  // Ctrl+Enter (Cmd+Enter) generates wherever the focus is on the page, other than in another field or a menu.
  const run = useRef(generate);
  run.current = generate;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' || !(e.ctrlKey || e.metaKey) || e.repeat || e.isComposing) return;
      if (!mayGenerate(e.target)) return;
      e.preventDefault();
      void run.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // The form is marked for a moment when an item of the gallery was put back into it.
  const [flashing, setFlashing] = useState(false);
  const seen = useRef(flash);
  useEffect(() => {
    if (seen.current === flash) return;
    seen.current = flash;
    setFlashing(true);
    const t = setTimeout(() => setFlashing(false), FLASH_MS);
    return () => clearTimeout(t);
  }, [flash]);

  if (!model) {
    return (
      <LayoutContent label="Make" padding={4}>
        <VStack gap={5}>
          <Sides value={null} offered={[]} />
          {loadError ? (
            <EmptyState
              isCompact
              title="The Make form could not be loaded"
              description="The list of models could not be read. Nothing is lost."
              actions={<Button label="Try again" variant="primary" onClick={() => void useComposer.getState().init()} />}
            />
          ) : loaded ? (
            <EmptyState
              isCompact
              title="No model is switched on yet"
              description={manager ? 'Choose the models for the team on the Models and APIs page. They appear here at once.' : 'A manager chooses the models for the team. Ask one to switch a model on.'}
            />
          ) : (
            <VStack gap={4}>
              <Skeleton height={56} />
              <Skeleton height={72} index={1} />
              <Skeleton height={216} index={2} />
              <Skeleton height={56} index={3} />
            </VStack>
          )}
        </VStack>
      </LayoutContent>
    );
  }

  const m = model.manifest;
  const side = sideOf(m);
  // The models of this side, and which sides have one at all.
  const choices = models.filter((x) => sideOf(x.manifest) === side);
  const offered = SIDES.filter((s) => models.some((x) => sideOf(x.manifest) === s.side)).map((s) => s.side);
  const off = SIDES.find((s) => !offered.includes(s.side));
  const ways = waysOf(m);
  const way = wayOf(draft);
  const views = cellViews(model, draft, held);
  // A locked value this model cannot have: nothing can be sent until the lock is opened or another model is picked.
  // The same for a locked model that is no longer offered, and a locked way of making this model does not have.
  const stop = heldStop(model, draft, held, pins);
  const pinned = pinStop(model, draft, pins);
  const modelLocked = pins.model !== undefined;
  const wayLocked = pins.way !== undefined;
  const modelSays = modelLocked
    ? `The model is locked on ${pins.model?.name ?? m.name}. Nothing changes it. Press to unlock.`
    : 'Lock the model. Nothing changes it until you press this lock again.';
  const waySays = wayLocked
    ? 'The way of making is locked. Nothing changes it. Press to unlock.'
    : 'Lock the way of making. Nothing changes it until you press this lock again.';
  // The prompt can use files where the model takes references: in the way the form is on, or (frames) in another
  // one, and then the list says where.
  const takes = (id: string) => (m.modes.find((d) => d.id === id)?.inputs ?? []).some((role) => role === 'image' || role === 'video' || role === 'audio');
  const canMention = takes(way === 'edit' ? 'edit' : 'refs');

  let files: ReactNode;
  if (way === 'edit') {
    files = (
      <>
        <Source info={info} onBig={onBig} />
        <References info={info} onBig={onBig} />
      </>
    );
  } else files = way === 'frames' ? <Frames info={info} onBig={onBig} /> : <References info={info} onBig={onBig} />;

  return (
    <Layout
      height="fill"
      data-make=""
      className={dropping ? 'pj-make is-dropping' : flashing ? 'pj-make is-flashing' : 'pj-make'}
      content={
        <LayoutContent label="Make" padding={4} className="pj-thin">
          <VStack gap={5}>
            <VStack gap={2}>
              <Sides value={side} offered={offered} />
              {/* A side with no model stays in sight, off: one line says why. */}
              {off ? (
                <Text type="supporting" color="secondary" display="block" id="make-side-off">
                  {`No ${off.noun} model is switched on yet. ${manager ? 'You can switch one on under Models and APIs.' : 'A manager can switch one on.'}`}
                </Text>
              ) : null}
            </VStack>
            <VStack gap={3}>
              {/* The model, with its lock at the right end of the heading: locked, the list cannot be opened and
                  nothing else changes the model (`state/locks.ts`). */}
              <VStack gap={1} id="make-model">
                <LockHead
                  label="Model"
                  lock={<LockMark on={modelLocked} says={modelSays} onPress={() => useLocks.getState().toggleModel(side, { id: m.id, name: m.name })} />}
                />
                {choices.length > 1 ? (
                  <Selector
                    label="Model"
                    isLabelHidden
                    width="100%"
                    options={choices.map((x) => ({ value: x.manifest.id, label: x.manifest.name, description: heldMiss(x, held, pins) ?? undefined }))}
                    value={m.id}
                    isReadOnly={modelLocked}
                    onChange={(id) => {
                      if (id !== null && !modelLocked) useComposer.getState().pickModel(id);
                    }}
                  />
                ) : (
                  <Text color="secondary">{m.name}</Text>
                )}
                {model.caps.includes(FLOW_CAP) ? <FlowLine /> : null}
              </VStack>
              {/* A manager's change moved a setting of this form, or its model: one quiet line says so, where it is
                  seen without scrolling. */}
              {notice ? (
                <Text type="supporting" color="secondary" display="block" id="make-notice">
                  {notice}
                </Text>
              ) : null}
              {/* The ways of making this model offers: one button each, one of them on. A model with one way shows
                  it as the one button, on. */}
              <VStack gap={1} id="make-ways" className={wayLocked ? 'pj-ways is-locked' : 'pj-ways'}>
                <LockHead label="How to make it" lock={<LockMark on={wayLocked} says={waySays} onPress={() => useLocks.getState().toggleWay(side, way)} />} />
                <ToggleButtonGroup
                  label="How to make it"
                  orientation="vertical"
                  value={way}
                  onChange={(picked) => {
                    // a press on the way that is on leaves it on: one is always picked; a locked way stays
                    if (typeof picked === 'string' && !wayLocked) useComposer.getState().pickWay(picked as Way);
                  }}>
                  {ways.map((w) => (
                    <ToggleButton key={w} value={w} label={wayName(m, w)} icon={<Icon icon={WAY_ICON[w]} />} />
                  ))}
                </ToggleButtonGroup>
              </VStack>
              {/* A locked model that is no longer offered, or a locked way this model does not have: the line that
                  also stands above Generate, here where the two locks are. */}
              {pinned !== null ? (
                <Text type="supporting" color="secondary" display="block" id="make-pinned">
                  {pinned}
                </Text>
              ) : null}
            </VStack>
            {files}
            <PromptBox info={info} toggles={views.prompt} canMention={canMention} />
            <Settings cells={views.cells} more={views.more} />
          </VStack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter hasDivider padding={4}>
          <VStack gap={2}>
            {/* Generate is off while a locked setting holds a value this model cannot have: the same line as under
                that setting says why, where it is seen without scrolling. */}
            {stop !== null ? (
              <Text type="supporting" color="secondary" display="block" id="make-stop">
                {stop}
              </Text>
            ) : null}
            <Button label="Generate" variant="primary" size="lg" width="100%" tooltip={stop ?? 'Ctrl + Enter'} isDisabled={stop !== null} isInterruptible clickAction={generate} />
          </VStack>
        </LayoutFooter>
      }
    />
  );
}
