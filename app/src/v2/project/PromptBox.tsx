// The prompt of the Make form: a text box that paints its @ mentions (a mirror under a see-through textarea), a handle
// at its bottom edge to drag it taller or shorter, and the list of the attached references. The list opens where the
// caret is when an @ is typed, and from the button "Mention a reference" (which types the @): then typing goes on in
// the box and narrows the list, Up and Down move through it, Enter or Tab puts the reference in, Escape closes it.
//
// A mention shows what it is by its colour: a small box with its name only ("@Video1"), a video in orange, a picture
// in green, sound in a quiet light tone. The box is painted around the name and takes no room of its own, so the
// mirror and the textarea lay the text out alike and the caret and the selection are the textarea's own. The text
// itself is not changed (what is sent to the model is exactly what is typed). The pointer over a mention shows the
// reference in a card beside it (the picture, or the video playing), and a click on a mention takes it out of the
// prompt; the file itself stays under References.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ChangeEvent, KeyboardEvent, MouseEvent, SyntheticEvent } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Field } from '@astryxdesign/core/Field';
import { HoverCard } from '@astryxdesign/core/HoverCard';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { usePopover } from '@astryxdesign/core/Popover';
import { ResizeHandle, useResizable } from '@astryxdesign/core/Resizable';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import type { AppInfo } from '../../lib/ipc';
import { mentionWords, sideOf, tagged } from '../../lib/manifest';
import type { CellView, Tagged } from '../../lib/manifest';
import { atTrigger, highlight, mentionKind, mentionQuery, removeMention, replaceMention } from '../../lib/mentions';
import { loadPref, savePref } from '../../lib/prefs';
import { useComposer } from '../../state/composer';
import { AddIcon, MentionIcon } from './icons';
import { addLabel, refKinds } from './References';
import { RefMini, RefPreview } from './RefTile';
import { addFromDisk } from './useFileIntake';

/** The least, the first and the most height of the prompt box (px), and where the height a person chose is kept. */
const MIN_HEIGHT = 120;
const FIRST_HEIGHT = 264;
const MAX_HEIGHT = 720;
const HEIGHT_PREF = 'promptHeight';
/** How long the pointer rests on a mention before its card opens (ms). */
const CARD_AFTER_MS = 350;

/** The height the person dragged the box to on this computer, else the first height. */
function keptHeight(): number {
  const kept = loadPref<unknown>(HEIGHT_PREF, null);
  return typeof kept === 'number' && Number.isFinite(kept) ? Math.max(MIN_HEIGHT, Math.min(MAX_HEIGHT, Math.round(kept))) : FIRST_HEIGHT;
}

/** The open list: where its '@' stands in the prompt, and how many characters the button put in for it (none when it was typed). */
interface Open {
  at: number;
  put: number;
}

/** A piece of the prompt as the mirror paints it: plain text, or a mention with where it stands and what it names. */
interface Piece {
  text: string;
  kind: 'plain' | 'ok' | 'bad';
  from: number;
  /** The reference an 'ok' mention names. */
  ref: Tagged | null;
}

/** A mention in the prompt, by where it stands. */
interface Chip {
  from: number;
  to: number;
}

/** What a reference is called in the list and in the prompt: `@Image1`, or `Image 1` for a model that names no file with an @. */
const nameOf = (t: Tagged) => (t.named ? `@${t.tag}` : t.tag);

/** Whether the letters typed behind the '@' fit a reference: its name (with or without the space) or the file's own name. */
function fits(t: Tagged, typed: string): boolean {
  const q = typed.toLowerCase();
  return [t.tag, t.tag.replace(/\s/g, ''), t.file.name].some((s) => s.toLowerCase().includes(q));
}


export function PromptBox(props: {
  info: AppInfo;
  /** The on/off settings that sit under the prompt (Sound). */
  toggles: CellView[];
  /** Whether the model takes references at all (in any way of making); without them there is nothing to mention. */
  canMention: boolean;
}) {
  const { info, toggles, canMention } = props;
  const model = useComposer((s) => s.model);
  const draft = useComposer((s) => s.draft);
  const setPrompt = useComposer((s) => s.setPrompt);
  const setParam = useComposer((s) => s.setParam);
  const box = useRef<HTMLDivElement>(null);
  const mirror = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const mark = useRef<HTMLSpanElement>(null);
  const chipMark = useRef<HTMLSpanElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const caret = useRef<number | null>(null);
  const [open, setOpenState] = useState<Open | null>(null);
  // the same, readable at once: two closes can come for one key press (ours and the popover's own)
  const openNow = useRef<Open | null>(null);
  const setOpen = (next: Open | null) => {
    openNow.current = next;
    setOpenState(next);
  };
  const [caretAt, setCaretAt] = useState(0);
  const [hi, setHi] = useState(0);
  // The mention under the pointer, and the one whose card is open (the same one, a moment later).
  const [hot, setHotState] = useState<Chip | null>(null);
  const hotNow = useRef<Chip | null>(null);
  const [carded, setCarded] = useState<Chip | null>(null);
  const cardTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const pointer = useRef<{ x: number; y: number } | null>(null);
  const pressed = useRef<Chip | null>(null);

  // The box is as tall as the person last dragged it; the height is kept on this computer.
  const [first] = useState(keptHeight);
  const grow = useResizable({
    direction: 'vertical',
    defaultSize: first,
    minSize: MIN_HEIGHT,
    maxSize: MAX_HEIGHT,
    onSizeChange: (px: number) => savePref(HEIGHT_PREF, Math.round(px)),
  });

  // Frames use only the start and end frame: nothing can be mentioned there.
  const frames = draft.tab === 'create' && draft.mode === 'frames';
  // Every reference the way of making uses, under the model's own names.
  const words = mentionWords(model?.manifest);
  const all = frames || !canMention ? [] : tagged(draft, words);
  const kinds = refKinds(model?.manifest, draft);
  // What is typed behind the '@' narrows the list. The list shows while the caret is behind its '@'; letters that fit
  // nothing hide it until they fit again.
  const typed = open ? mentionQuery(draft.prompt, open.at, caretAt) : null;
  const items = typed === null || typed === '' ? all : all.filter((t) => fits(t, typed));
  const showing = open !== null && typed !== null && (typed === '' || items.length > 0);
  const cur = Math.min(hi, items.length - 1);
  const showingNow = useRef(showing);
  showingNow.current = showing;

  // The list is a popover that hangs on the mark at the '@' (not on a button), and never takes the focus: the typing
  // goes on in the prompt box.
  const pop = usePopover({
    anchorRef: mark,
    role: 'none',
    hasAutoFocus: false,
    hasCloseButton: false,
    padding: items.length > 0 && !frames ? 1 : 3,
    // closed from outside (a click beside it, Escape): the list is closed for good, not only hidden
    onHide: () => {
      if (showingNow.current) close();
    },
  });
  const { show, hide } = pop;
  useLayoutEffect(() => {
    if (showing) show({ skipAutoFocus: true });
    else hide();
  }, [showing, show, hide]);

  // After a mention went in or out, the caret goes where it belongs.
  useLayoutEffect(() => {
    if (caret.current === null || !area.current) return;
    area.current.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [draft.prompt]);

  /** The prompt cut into plain text and mentions, each mention with where it stands and the reference it names. */
  const pieces = useMemo((): Piece[] => {
    const named = tagged(draft, mentionWords(model?.manifest)).filter((t) => t.named);
    const own = (model?.manifest.inputs ?? []).flatMap((i) => (i.mention ? [i.mention] : []));
    const byTag = new Map(named.map((t) => [t.tag, t]));
    let at = 0;
    return highlight(draft.prompt, named.map((t) => t.tag), own).map((p) => {
      const from = at;
      at += p.text.length;
      // read like the rules do: @Image01 is the first image
      const m = p.kind === 'ok' ? /^@(.*?)([0-9]+)$/.exec(p.text) : null;
      return { ...p, from, ref: m ? (byTag.get(`${m[1]}${Number(m[2])}`) ?? null) : null };
    });
  }, [model, draft]);

  /** Lays a mark of the box over a place of the mirror; a place that is scrolled out keeps its mark at the box's edge. */
  const layOver = (el: HTMLElement, at: DOMRect) => {
    const frame = box.current?.getBoundingClientRect();
    if (!frame) return;
    el.style.left = `${Math.max(0, Math.min(frame.width, at.left - frame.left))}px`;
    el.style.top = `${Math.max(0, Math.min(frame.height - at.height, at.top - frame.top))}px`;
    el.style.width = `${Math.max(1, Math.min(at.width, frame.width))}px`;
    el.style.height = `${at.height}px`;
  };

  // The list hangs where its '@' stands: a mark is put there, read from the mirror (it paints the same text).
  useLayoutEffect(() => {
    const [m, a, s] = [mirror.current, area.current, mark.current];
    if (!open || !m || !a || !s) return;
    m.scrollTop = a.scrollTop;
    // only the prompt's own text: the hint is no part of it
    const walker = document.createTreeWalker(m, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.parentElement?.closest('[data-aside]') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    let left = open.at;
    let node = walker.nextNode();
    while (node && left >= (node.nodeValue?.length ?? 0)) {
      left -= node.nodeValue?.length ?? 0;
      node = walker.nextNode();
    }
    if (!node) return;
    const range = document.createRange();
    range.setStart(node, left);
    range.setEnd(node, left + 1);
    layOver(s, range.getClientRects()[0] ?? range.getBoundingClientRect());
  }, [open, draft.prompt, grow.size]);

  // The card of a mention hangs on a mark that lies over the whole mention, so the card stands beside it.
  useLayoutEffect(() => {
    const [m, a, s] = [mirror.current, area.current, chipMark.current];
    if (!hot || !m || !a || !s) return;
    m.scrollTop = a.scrollTop;
    const chip = m.querySelector<HTMLElement>(`mark[data-from="${hot.from}"]`);
    if (chip) layOver(s, chip.getBoundingClientRect());
  }, [hot, draft.prompt, grow.size]);

  // The row the keys are on stays in sight in a long list.
  useEffect(() => {
    if (showing) rows.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [showing, cur]);

  useEffect(() => () => clearTimeout(cardTimer.current), []);

  /** The mention the point (in the window) lies on, read from the mirror; null when it lies on none. */
  const chipAt = (x: number, y: number): Chip | null => {
    const [m, a] = [mirror.current, area.current];
    if (!m || !a) return null;
    m.scrollTop = a.scrollTop;
    for (const el of m.querySelectorAll<HTMLElement>('mark[data-from]')) {
      for (const r of el.getClientRects()) {
        if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return { from: Number(el.dataset.from), to: Number(el.dataset.to) };
      }
    }
    return null;
  };

  /** The pointer is on this mention now (or on none): it is marked, and its card opens when the pointer rests there. */
  const setHot = (next: Chip | null) => {
    const was = hotNow.current;
    if ((was === null && next === null) || (was && next && was.from === next.from && was.to === next.to)) return;
    hotNow.current = next;
    setHotState(next);
    clearTimeout(cardTimer.current);
    setCarded(null);
    if (next) cardTimer.current = setTimeout(() => setCarded(next), CARD_AFTER_MS);
  };
  const point = (at: { x: number; y: number } | null) => {
    pointer.current = at;
    setHot(at ? chipAt(at.x, at.y) : null);
  };

  /** Closes the list. An '@' the button put in, with nothing typed behind it, goes with it. */
  const close = () => {
    const was = openNow.current;
    setOpen(null);
    const ta = area.current;
    if (!was || was.put === 0 || !ta) return;
    const text = useComposer.getState().draft.prompt;
    if (mentionQuery(text, was.at, ta.selectionStart ?? 0) !== '') return;
    const from = was.at + 1 - was.put;
    caret.current = from;
    setPrompt(text.slice(0, from) + text.slice(was.at + 1));
    setCaretAt(from);
  };

  /** Puts a reference in the place of the '@' and what was typed behind it. */
  const pick = (t: Tagged) => {
    const ta = area.current;
    if (!ta) return;
    const was = openNow.current;
    const text = useComposer.getState().draft.prompt;
    const end = ta.selectionStart ?? text.length;
    const from = was && mentionQuery(text, was.at, end) !== null ? was.at : end;
    // put in with no '@' before it (the list lost its place): a space keeps it apart from the word before
    const lead = from === end && from > 0 && !/\s/.test(text[from - 1]) ? ' ' : '';
    const done = replaceMention(text, from, end, lead + nameOf(t));
    caret.current = done.caret;
    setPrompt(done.text);
    setCaretAt(done.caret);
    setOpen(null);
    ta.focus();
  };

  /** The button: it types the '@' at the caret, and the list opens there as if the person had typed it. */
  const mention = () => {
    const ta = area.current;
    if (!ta) return;
    const text = useComposer.getState().draft.prompt;
    const end = Math.min(ta.selectionStart ?? text.length, text.length);
    const lead = end > 0 && !/\s/.test(text[end - 1]) ? ' ' : '';
    caret.current = end + lead.length + 1;
    setPrompt(text.slice(0, end) + lead + '@' + text.slice(end));
    setCaretAt(end + lead.length + 1);
    setHi(0);
    setOpen({ at: end + lead.length, put: lead.length + 1 });
    ta.focus();
  };

  /** A click on a mention takes it out of the prompt; the caret goes where it stood. The file stays attached. */
  const takeOut = (chip: Chip) => {
    const ta = area.current;
    const text = useComposer.getState().draft.prompt;
    if (!ta || text[chip.from] !== '@' || chip.to > text.length) return;
    const done = removeMention(text, chip.from, chip.to);
    caret.current = done.caret;
    setPrompt(done.text);
    setCaretAt(done.caret);
    setOpen(null);
    setHot(null);
    ta.focus();
  };

  const onChange = (e: ChangeEvent<HTMLTextAreaElement>) => {
    const text = e.target.value;
    const end = e.target.selectionStart ?? text.length;
    setPrompt(text);
    setCaretAt(end);
    // the text moved under the pointer: no mention is marked until the pointer moves again
    setHot(null);
    if (canMention && atTrigger(text, end)) {
      setHi(0);
      setOpen({ at: end - 1, put: 0 });
    } else if (openNow.current) {
      if (mentionQuery(text, openNow.current.at, end) === null) setOpen(null);
      else setHi(0);
    }
  };

  // The caret was moved with the arrows or the mouse: away from the '@', the list closes.
  const onSelect = (e: SyntheticEvent<HTMLTextAreaElement>) => {
    const end = e.currentTarget.selectionStart ?? 0;
    setCaretAt(end);
    if (openNow.current && mentionQuery(e.currentTarget.value, openNow.current.at, end) === null) setOpen(null);
  };

  // While the list shows: Up and Down move, Enter or Tab puts the reference in, Escape closes; every other key types.
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (!showing || e.nativeEvent.isComposing) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || items.length === 0) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setHi((cur + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length);
    } else if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      pick(items[cur]);
    }
  };

  // A press on a mention is the start of a click that takes it out: it places no caret and starts no selection.
  const onMouseDown = (e: MouseEvent<HTMLTextAreaElement>) => {
    pressed.current = e.button === 0 ? chipAt(e.clientX, e.clientY) : null;
    if (pressed.current) e.preventDefault();
  };
  const onClick = (e: MouseEvent<HTMLTextAreaElement>) => {
    const chip = pressed.current;
    pressed.current = null;
    const now = chip ? chipAt(e.clientX, e.clientY) : null;
    if (chip && now && now.from === chip.from) takeOut(chip);
  };

  const list = !showing ? null : frames ? (
    <VStack gap={0} width={280}>
      <Text type="supporting" color="secondary">
        A start and end frame use only those two pictures. To use other files in the prompt, choose "Prompt and references".
      </Text>
    </VStack>
  ) : all.length === 0 ? (
    <VStack gap={3} width={280}>
      <Text type="supporting" color="secondary">
        No reference is attached yet. Add a file here: it then shows in this list, ready to put in the prompt.
      </Text>
      <HStack gap={2} wrap="wrap">
        {kinds.map((k) => (
          <Button
            key={k.role}
            label={addLabel(k)}
            size="sm"
            icon={<Icon icon={AddIcon} />}
            onClick={() => {
              // the list stays where it is: the file that is added shows in it at once, ready to be put in
              area.current?.focus();
              void addFromDisk(info, k.role, true, 'refs');
            }}
          />
        ))}
      </HStack>
    </VStack>
  ) : (
    <VStack ref={rows} gap={0} width={296} className="pj-thin max-h-80 overflow-y-auto">
      <List density="compact">
        {items.map((t, i) => (
          <ListItem
            key={t.file.key ?? t.tag}
            label={nameOf(t)}
            description={t.file.state === 'adding' ? `${t.file.name} is being added` : t.file.name}
            isSelected={i === cur}
            startContent={<RefMini info={info} file={t.file} />}
            onClick={() => pick(t)}
          />
        ))}
      </List>
    </VStack>
  );

  const what = model && sideOf(model.manifest) === 'image' ? 'picture' : 'shot';
  // a model that works without a prompt (an upscaler) says so: what is typed there is not needed
  const free = model?.manifest.prompt_optional === true;
  const hint = free ? 'No prompt is needed for this model.' : canMention ? `Describe the ${what}. Type @ to use a reference.` : `Describe the ${what}.`;
  const isHot = (p: Piece) => hot !== null && hot.from === p.from;
  // the reference of the mention whose card is open
  const shown = carded ? (pieces.find((p) => p.from === carded.from && p.kind === 'ok')?.ref ?? null) : null;

  return (
    <VStack gap={2}>
      <Field label="Prompt" inputID="prompt">
        <VStack gap={0} className="pj-grow">
          <div className="pj-prompt" ref={box} style={{ height: grow.size }}>
            <div className="pj-prompt-mirror" ref={mirror} aria-hidden="true">
              {draft.prompt === '' ? (
                <span className="pj-prompt-hint" data-aside="">
                  {hint}
                </span>
              ) : null}
              {pieces.map((p, i) =>
                p.kind === 'plain' ? (
                  <span key={i}>{p.text}</span>
                ) : (
                  // the name alone, in the colour of its kind
                  <mark
                    key={i}
                    className={`pj-mention${p.kind === 'bad' ? ' is-bad' : ` is-${p.ref?.role ?? mentionKind(p.text)}`}${isHot(p) ? ' is-hot' : ''}`}
                    data-from={p.from}
                    data-to={p.from + p.text.length}>
                    {p.text}
                  </mark>
                ),
              )}
              {'\n'}
            </div>
            <textarea
              id="prompt"
              ref={area}
              className={hot ? 'is-on-mention' : undefined}
              spellCheck={false}
              aria-placeholder={hint}
              value={draft.prompt}
              onChange={onChange}
              onSelect={onSelect}
              onKeyDown={onKeyDown}
              onMouseDown={onMouseDown}
              onClick={onClick}
              onMouseMove={(e) => point({ x: e.clientX, y: e.clientY })}
              onMouseLeave={() => point(null)}
              onScroll={(e) => {
                if (mirror.current) mirror.current.scrollTop = e.currentTarget.scrollTop;
                // another piece of the text is under the pointer now
                if (pointer.current) point(pointer.current);
              }}
            />
            {/* where the open list hangs: the place of its '@' */}
            <span className="pj-prompt-mark" ref={mark} aria-hidden="true" />
            {/* where a mention's card hangs: over the mention the pointer rests on */}
            <HoverCard
              isOpen={shown !== null}
              content={shown ? <RefPreview info={info} file={shown.file} name={nameOf(shown)} note="Click the mention to take it out of the prompt." /> : null}
              placement="end"
              alignment="center"
              focusTrigger="never"
              touchTrigger="none"
              className="pj-card-aside"
              label={shown ? `${nameOf(shown)}: ${shown.file.name}` : undefined}>
              <span className="pj-prompt-mark" ref={chipMark} aria-hidden="true" />
            </HoverCard>
          </div>
          <ResizeHandle direction="vertical" resizable={grow.props} pillPlacement="center" label="Drag to make the prompt box taller or shorter" />
        </VStack>
      </Field>
      {pop.render(list, { placement: 'below', alignment: 'start', 'aria-label': 'Attached references' })}
      {canMention || toggles.length > 0 ? (
        <HStack gap={3} vAlign="center">
          <StackItem size="fill">
            {canMention ? <Button label="Mention a reference" size="sm" variant="ghost" icon={<Icon icon={MentionIcon} />} onClick={mention} /> : null}
          </StackItem>
          {toggles.map((c) => (
            <Switch
              key={c.param.id}
              label={c.param.label}
              size="sm"
              labelPosition="start"
              value={c.value === true}
              isDisabled={c.param.only !== undefined && c.param.only.length < 2}
              onChange={(on) => setParam(c.param.id, on)}
            />
          ))}
        </HStack>
      ) : null}
    </VStack>
  );
}
