import { useEffect, useRef } from 'react';
import type { RefObject } from 'react';

/**
 * The field of a dialog that typing goes straight into: give the ref to the field that also has `hasAutoFocus`.
 *
 * The design system's dialog gives its first focus to the field that asks for it, and only without one to its title.
 * But its header also takes the focus for the title whenever it mounts into a dialog that is already open, and under
 * the page server React mounts everything twice (StrictMode), so there the title ended with the focus and a person had
 * to click the field first. This asks once more, after every mount effect of the opening has run.
 *
 * `isOpen` is for a component that stays mounted while its dialog comes and goes: the field is asked each time it
 * becomes true.
 */
export function useFirstFocus<T extends HTMLElement = HTMLInputElement>(isOpen = true): RefObject<T | null> {
  const field = useRef<T>(null);
  useEffect(() => {
    if (!isOpen) return undefined;
    const timer = setTimeout(() => field.current?.focus(), 0);
    return () => clearTimeout(timer);
  }, [isOpen]);
  return field;
}
