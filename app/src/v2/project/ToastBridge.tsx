// The stores and actions kept from the first project page say their sentences through `useUi().say`. This shows
// each sentence as a toast of the new look, with its button (Show in folder after a download) when it has one.
import { useEffect } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { useToast } from '@astryxdesign/core/Toast';
import { create } from 'zustand';
import { useUi } from '../../state/ui';

/**
 * Where the toasts stand: `aside` is how far they keep from the window's right edge (px). A project page sets it to
 * the width of its open viewer, so a toast (the one after a download most of all) comes up beside the viewer and
 * never lies over its Download and "Use as a reference" buttons; everywhere else it is 0, the usual corner. The
 * app's root hands it to the design system's own setting for this (`LayerProvider`'s `toast.inset`).
 */
export const useToastPlace = create<{ aside: number }>(() => ({ aside: 0 }));

export function ToastBridge() {
  const showToast = useToast();
  useEffect(
    () =>
      useUi.subscribe((s, prev) => {
        // Only a new sentence: the store also changes when the count of running items does, and when a sentence ends.
        if (s.toast === null || (s.toast === prev.toast && s.toastAction === prev.toastAction)) return;
        const action = s.toastAction;
        showToast({
          body: s.toast,
          autoHideDuration: action ? 8000 : 5000,
          endContent: action ? <Button label={action.label} size="sm" variant="ghost" onClick={action.run} /> : undefined,
        });
      }),
    [showToast],
  );
  return null;
}
