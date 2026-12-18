import { Dialog } from '@base-ui/react/dialog';
import { useState } from 'react';
import { useSession } from '../state/session';

/**
 * "Send N requests made before you signed in?" — asked while the signed-in account has such requests. It stays
 * until one of its two buttons answers (Escape and a press outside do not close it).
 */
export function PreSignIn() {
  const n = useSession((s) => s.auth?.presignin ?? 0);
  const [busy, setBusy] = useState(false);

  async function answer(send: boolean) {
    if (busy) return;
    setBusy(true);
    await useSession.getState().answer(send);
    setBusy(false);
  }

  return (
    <Dialog.Root open={n > 0} disablePointerDismissal>
      <Dialog.Portal>
        <Dialog.Backdrop className="dlg-back" />
        <Dialog.Popup className="dlg">
          <Dialog.Title className="dlg-title">
            {n === 1 ? 'Send 1 request made before you signed in?' : `Send ${n} requests made before you signed in?`}
          </Dialog.Title>
          <Dialog.Description className="dlg-body">
            {`They were made on this computer before you signed in. Sending them makes ${n} ${n === 1 ? 'video' : 'videos'}.`}
          </Dialog.Description>
          <div className="dlg-foot">
            <button type="button" className="btn ghost" disabled={busy} onClick={() => void answer(false)}>Keep them here</button>
            <button type="button" className="btn accent" disabled={busy} onClick={() => void answer(true)}>Send</button>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
