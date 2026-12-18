import type { KeyboardEvent } from 'react';
import type { AppInfo } from '../lib/ipc';
import { refStill } from '../lib/mediaUrl';
import { useComposer } from '../state/composer';
import { Icon } from './Icon';
import { pickAndTake } from './intake';

type SlotName = 'start' | 'end' | 'source';

/** One slot (a start or end frame, the source video): empty it asks for one file, filled it shows the picture. */
function Slot({ info, slot }: { info: AppInfo; slot: SlotName }) {
  const input = useComposer((s) => s.model?.manifest.inputs.find((i) => i.role === slot));
  const file = useComposer((s) => s.draft[slot]);
  const clearSlot = useComposer((s) => s.clearSlot);
  const kind = slot === 'source' ? 'video' : 'image';
  const label = input?.label ?? slot;

  const pick = () => {
    if (file === null) void pickAndTake(info, kind, false, slot);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return;
    e.preventDefault();
    pick();
  };

  if (file === null) {
    return (
      <div className="slot" data-drop={slot} role="button" tabIndex={0} aria-label={label} onClick={pick} onKeyDown={onKey}>
        <span>
          <Icon name="plus" />
          <b>{label}</b>
          {input?.hint ? <small>{input.hint}</small> : null}
        </span>
      </div>
    );
  }
  const still = refStill(info, file);
  return (
    <div className="slot filled" data-drop={slot}>
      {still !== null ? <img src={still} alt="" /> : null}
      <span className="rtag">{label}</span>
      <button type="button" className="rm" aria-label={`Remove ${label}`} onClick={() => clearSlot(slot)}>
        <Icon name="x" />
      </button>
    </div>
  );
}

/** The start and end frame, side by side. */
export function FramesCard({ info }: { info: AppInfo }) {
  return (
    <div className="card frames" id="framesCard">
      <Slot info={info} slot="start" />
      <Slot info={info} slot="end" />
    </div>
  );
}

/** The source video of the Edit tab. */
export function SourceCard({ info }: { info: AppInfo }) {
  return (
    <div className="card source" id="sourceCard">
      <Slot info={info} slot="source" />
    </div>
  );
}
