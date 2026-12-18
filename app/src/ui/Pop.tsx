import { Popover } from '@base-ui/react/popover';
import { Slider } from '@base-ui/react/slider';
import { Switch } from '@base-ui/react/switch';
import { Tooltip } from '@base-ui/react/tooltip';
import { useRef } from 'react';
import type { ReactElement, ReactNode } from 'react';
import { Icon } from './Icon';
import type { IconName } from './Icon';

type PopSide = 'bottom-start' | 'bottom-end' | 'beside-composer';

/**
 * A popover on Base UI: Escape and a press outside close it, focus returns to the trigger.
 * The popup is `div.pop` named by `label`, 8 px from the trigger.
 */
export function Pop(props: {
  trigger: ReactElement;
  label: string;
  side?: PopSide;
  open?: boolean;
  onOpenChange?(open: boolean): void;
  /** True keeps the focus where it is when the popup opens (the @ list opens while the editor types). */
  keepFocus?: boolean;
  children: ReactNode;
}) {
  const { trigger, label, side = 'bottom-start', open, onOpenChange, keepFocus, children } = props;
  const triggerRef = useRef<HTMLButtonElement | null>(null);

  // beside-composer: left edge 8 px right of #composer, top at the trigger's top (collisions keep it in the window).
  const besideComposer = () => {
    const t = triggerRef.current;
    const c = document.getElementById('composer');
    if (!t) return null;
    const tr = t.getBoundingClientRect();
    return {
      getBoundingClientRect: () => {
        const left = c ? c.getBoundingClientRect().right : tr.right;
        return new DOMRect(left, t.getBoundingClientRect().top, 0, tr.height);
      },
    };
  };

  return (
    <Popover.Root open={open} onOpenChange={onOpenChange ? (o) => onOpenChange(o) : undefined}>
      <Popover.Trigger render={trigger} ref={triggerRef} />
      <Popover.Portal>
        <Popover.Positioner
          className="pop-pos"
          side={side === 'beside-composer' ? 'right' : 'bottom'}
          align={side === 'bottom-end' ? 'end' : 'start'}
          sideOffset={8}
          collisionPadding={8}
          anchor={side === 'beside-composer' ? besideComposer : undefined}
        >
          <Popover.Popup className="pop" aria-label={label} initialFocus={keepFocus ? false : undefined} finalFocus={keepFocus ? false : undefined}>
            {children}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** A menu row. It reports the choice; the caller decides whether the popover closes. */
export function Opt(props: {
  on?: boolean;
  icon?: IconName;
  end?: ReactNode;
  onSelect(): void;
  children: ReactNode;
}) {
  return (
    <button type="button" className={props.on ? 'opt on' : 'opt'} onClick={props.onSelect}>
      {props.icon ? <Icon name={props.icon} /> : null}
      <span>{props.children}</span>
      {props.end}
      {props.on ? (
        <span className="ck">
          <Icon name="check" />
        </span>
      ) : null}
    </button>
  );
}

export function Tog(props: { on: boolean; label: string; hint?: string; onChange(on: boolean): void }) {
  return (
    <Switch.Root
      className={props.on ? 'tog on' : 'tog'}
      checked={props.on}
      onCheckedChange={(v) => props.onChange(v)}
      nativeButton
      render={<button type="button" aria-label={props.label} />}
    >
      <span>
        <b>{props.label}</b>
        {props.hint ? <small>{props.hint}</small> : null}
      </span>
      <i />
    </Switch.Root>
  );
}

export function Range(props: {
  label: string;
  min: number;
  max: number;
  step?: number;
  value: number;
  onChange(v: number): void;
}) {
  return (
    <Slider.Root
      className="rng"
      min={props.min}
      max={props.max}
      step={props.step ?? 1}
      value={props.value}
      onValueChange={(v) => props.onChange(v)}
    >
      <Slider.Control className="rng-ctl">
        <Slider.Track className="rng-track">
          <Slider.Indicator className="rng-ind" />
          <Slider.Thumb className="rng-thumb" aria-label={props.label} />
        </Slider.Track>
      </Slider.Control>
    </Slider.Root>
  );
}

/** A small label that shows on hover and keyboard focus. */
export function Tip(props: { text: string; children: ReactElement }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger render={props.children} />
      <Tooltip.Portal>
        <Tooltip.Positioner side="left" sideOffset={8}>
          <Tooltip.Popup className="tip">{props.text}</Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
