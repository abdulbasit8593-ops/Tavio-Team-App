// What every dialog of the app does when the person clicks beside it: it closes, like on Escape. Never while it is
// saving.
//
// - A form dialog (the design system's `Dialog`) closes on a click outside when it has no `purpose="form"`; it then
//   calls its own `onOpenChange(false)`. `useSaving` gives it the "not while it is saving" part.
// - A question (the design system's `AlertDialog`) never closes on a click outside by itself: it is always built with
//   `purpose="form"`. `closeAsksOnOutsideClick` adds that once, for every question of the app.
import { useCallback, useRef } from 'react';
import type { RefObject } from 'react';

/**
 * For a dialog with a button that saves: `run(work)` is the button's action and `saving.current` is true while it
 * runs. The dialog's `onOpenChange` leaves the dialog open while that is true:
 *
 *   const [saving, run] = useSaving();
 *   <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())}>
 *   <Button clickAction={run(save)} />
 */
export function useSaving(): [RefObject<boolean>, (work: () => unknown) => () => Promise<void>] {
  const saving = useRef(false);
  const run = useCallback(
    (work: () => unknown) => async () => {
      if (saving.current) return;
      saving.current = true;
      try {
        await work();
      } finally {
        saving.current = false;
      }
    },
    [],
  );
  return [saving, run];
}

/**
 * A click beside an open question ("Remove this?", "Give up this take?") closes it, as Escape does. The click must
 * start and end on the dimmed page around the dialog: a press on the `::backdrop` of a `<dialog>` targets the dialog
 * element itself. The dialog is then asked to close the way the web view asks it (the `cancel` event), so its own
 * rules still count: the question on top closes first, and one that says "not now" (it is busy) stays.
 * Called once, before the app is drawn.
 */
export function closeAsksOnOutsideClick(): void {
  let startedOn: EventTarget | null = null;
  window.addEventListener(
    'pointerdown',
    (e) => {
      startedOn = e.target;
    },
    true,
  );
  window.addEventListener('click', (e) => {
    const on = e.target;
    const began = startedOn;
    startedOn = null;
    if (!(on instanceof HTMLDialogElement) || began !== on) return;
    if (!on.open || on.getAttribute('role') !== 'alertdialog') return;
    on.dispatchEvent(new Event('cancel', { cancelable: true }));
  });
}
