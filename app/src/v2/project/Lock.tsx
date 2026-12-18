// The small lock at the right end of a heading of the Make form (Model, How to make it, and every setting), and the
// heading itself. Open: a quiet outline; a press locks what stands under the heading. Closed: filled, in orange; a
// press opens it again. Under the pointer the lock says in plain words what a press does. A plain button on purpose
// (the design system's smallest button is twice this size); its look is in project.css.
import { useRef } from 'react';
import type { ReactNode } from 'react';
import { HStack, StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { Tooltip } from '@astryxdesign/core/Tooltip';
import { Sym } from '../../ui/Sym';
import { raw } from './icons';

export function LockMark(props: {
  /** Whether the lock is closed. */
  on: boolean;
  /** What the lock says under the pointer, and its name for a screen reader. */
  says: string;
  /** There is nothing to lock here now: the lock is shown, quiet, and a press does nothing. */
  isOff?: boolean;
  onPress(): void;
}) {
  const { on, says, isOff = false, onPress } = props;
  const at = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={at}
        type="button"
        className={`pj-lock${on ? ' is-on' : ''}${isOff ? ' is-off' : ''}`}
        aria-pressed={on}
        aria-label={says}
        aria-disabled={isOff || undefined}
        data-lock={on ? 'closed' : 'open'}
        onClick={() => {
          if (!isOff) onPress();
        }}>
        <Sym svg={on ? raw.lockFill : raw.lockOpen} size={14} />
      </button>
      <Tooltip anchorRef={at} content={says} placement="above" alignment="end" />
    </>
  );
}

/** A heading of the Make form: its words at the left, then (when given) the value in words, and the lock at the right end. */
export function LockHead({ label, value, lock }: { label: string; value?: string; lock: ReactNode }) {
  return (
    <HStack gap={2} vAlign="center" className="pj-lockhead">
      <StackItem size="fill">
        <Text type="label">{label}</Text>
      </StackItem>
      {value !== undefined ? (
        <Text type="supporting" color="secondary">
          {value}
        </Text>
      ) : null}
      {lock}
    </HStack>
  );
}
