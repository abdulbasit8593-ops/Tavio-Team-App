// "Give up on it": a manager's answer to a take that is still "being made" on a laptop that has not answered for long.
// One question for the Needs you page and for History's details: both set the take and show this. It says what
// happens before anything does: the take is marked failed, the money held for it is released, and the laptop is told
// to drop it if it comes back.
import { useState } from 'react';
import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { useToast } from '@astryxdesign/core/Toast';
import { sentenceOf } from '../../lib/manage';
import { manageGiveUp } from '../../lib/oversight';
import type { HistoryRow } from '../../lib/oversight';
import { LAPTOP_GONE } from '../../lib/record';

/** Dollars of one take: cents, and a third digit when the price needs it. */
function cost(v: number): string {
  return `$${v.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 3 })}`;
}

export function GiveUpAsk({ take, onClose, onDone }: { take: HistoryRow | null; onClose(): void; onDone(): void }) {
  const [busy, setBusy] = useState(false);
  const showToast = useToast();
  // The API finished the take before the laptop went silent: it was paid then, and that stays.
  const paid = take?.cost_usd ?? null;
  // Once the request went to the API, the API goes on making it whatever happens here, and may charge for it: the
  // manager is told before they press. (A take that still waits to start was never sent.)
  const sent = take !== null && take.state !== 'queued';
  const money =
    paid !== null
      ? `The API had already made it and was paid ${cost(paid)}: that cost stays.`
      : sent
        ? 'The money set aside for it is released. The API already has this request and may still charge for it.'
        : 'The money set aside for it is released.';

  const giveUp = async () => {
    if (!take || busy) return;
    setBusy(true);
    try {
      const gone = await manageGiveUp(take.id);
      showToast({
        body: gone.released
          ? 'Given up. The take is marked failed and the money set aside for it is released.'
          : 'Given up. The take is marked failed. Nothing more was set aside for it.',
        uniqueID: 'give-up',
      });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not give up on this take. Try again.'), type: 'error', uniqueID: 'give-up' });
    } finally {
      setBusy(false);
      onClose();
      // done or refused (its laptop came back meanwhile): the list is read again either way
      onDone();
    }
  };

  return (
    <AlertDialog
      isOpen={take !== null}
      onOpenChange={(isOpen) => (isOpen || busy ? undefined : onClose())}
      title="Give up on this take?"
      description={`It is marked failed: "${LAPTOP_GONE}" ${money} If that laptop comes back, it is told to drop the take.`}
      actionLabel="Give up on it"
      cancelLabel="Keep waiting"
      isActionLoading={busy}
      onAction={() => void giveUp()}
      width={480}
    />
  );
}
