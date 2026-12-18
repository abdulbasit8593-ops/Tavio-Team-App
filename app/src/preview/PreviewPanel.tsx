import { useCallback, useEffect, useRef, useState } from 'react';
import type { Ref } from 'react';
import { cancelGeneration } from '../lib/ipc';
import type { AppInfo, Row } from '../lib/ipc';
import { cachedRow, loadRows } from '../lib/rowCache';
import { STATUS, positionOf, statusKind } from '../lib/tileIndex';
import { downloadVideo, reuseRow } from '../lib/videoActions';
import { useHistory } from '../state/history';
import { useUi } from '../state/ui';
import type { PlayerHandle } from '../player/Player';
import { RecordView } from './RecordView';
import { DoneStage, EmptyStage, ErrorStage, FailedStage, RefStage, WaitingStage } from './Stage';

const LOAD_FAILED = 'Could not load this video.';

/** The right panel: the stage at the panel's full height and, on scroll, the record of what was entered. */
export function PreviewPanel({ info, playerRef }: { info: AppInfo; playerRef: Ref<PlayerHandle> }) {
  const selectedId = useHistory((s) => s.selectedId);
  const index = useHistory((s) => s.index);
  const rev = useHistory((s) => s.rev);
  const refPreview = useUi((s) => s.refPreview);
  const [loaded, setLoaded] = useState<{ id: number; row: Row | null } | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const cancelling = useRef(false);

  // The row of the selected video. A merge drops the rows it touched from the cache, so a video that finishes
  // while selected is read again here and the ring turns into the player.
  useEffect(() => {
    if (selectedId === null) return;
    const id = selectedId;
    let live = true;
    const hit = cachedRow(id);
    if (hit) setLoaded((l) => (l && l.id === id && l.row === hit ? l : { id, row: hit }));
    loadRows([id]).then(
      () => {
        if (live) setLoaded({ id, row: cachedRow(id) ?? null });
      },
      (e) => {
        console.error('rows failed', e);
        if (!live) return;
        setLoaded((l) => (l && l.id === id && l.row ? l : { id, row: null }));
        useUi.getState().say(LOAD_FAILED);
      },
    );
    return () => {
      live = false;
    };
  }, [selectedId, rev]);

  // Another video leaves the reference preview and starts at the stage.
  useEffect(() => {
    useUi.getState().showRef(null);
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [selectedId]);

  useEffect(() => {
    if (!refPreview) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') useUi.getState().showRef(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [refPreview]);

  const ready = loaded !== null && selectedId !== null && loaded.id === selectedId;
  const row = ready ? loaded.row : null;

  // The same actions as the history's right-click menu (lib/videoActions).
  const reuse = useCallback(() => {
    if (row) reuseRow(row);
  }, [row]);

  // A second press while the first runs is ignored (downloadVideo keeps one download per video).
  const save = useCallback(async () => {
    if (row) await downloadVideo(row.id);
  }, [row]);

  // A second press while the first runs is ignored (it would come back refused, saying the video is being made).
  const cancel = useCallback(async () => {
    if (!row || cancelling.current) return;
    cancelling.current = true;
    const id = row.id;
    try {
      await cancelGeneration(id);
    } catch (e) {
      console.error('cancel failed', e);
      useUi.getState().say(typeof e === 'string' && e !== '' ? e : 'Could not cancel this video.');
    }
    try {
      await useHistory.getState().refresh([id]);
    } finally {
      cancelling.current = false;
    }
  }, [row]);

  const details = useCallback(() => {
    document.getElementById('details')?.scrollIntoView?.({ behavior: 'smooth', block: 'start' });
  }, []);

  let stage;
  if (refPreview) {
    stage = <RefStage src={refPreview.src} label={refPreview.label} onBack={() => useUi.getState().showRef(null)} />;
  } else if (selectedId === null) {
    stage = <EmptyStage />;
  } else if (!ready) {
    stage = <div className="stage" />;
  } else if (!row) {
    stage = <ErrorStage message={LOAD_FAILED} />;
  } else if (statusKind(row.status) === 'failed') {
    stage = <FailedStage row={row} onReuse={reuse} />;
  } else if (row.status === STATUS.done) {
    stage = <DoneStage key={row.id} info={info} row={row} playerRef={playerRef} onReuse={reuse} onDownload={() => void save()} onDetails={details} />;
  } else {
    const pos = index !== null ? positionOf(index, row.id) : -1;
    const progress = pos >= 0 && index !== null ? index.progress[pos] : row.progress;
    stage = <WaitingStage queued={statusKind(row.status) === 'queued'} progress={progress} onReuse={reuse} onCancel={() => void cancel()} />;
  }

  return (
    <aside className="insp" id="insp" aria-label="Preview">
      <div className="i-scroll" id="iScroll" ref={scrollRef}>
        {stage}
        {row && <RecordView info={info} row={row} />}
      </div>
    </aside>
  );
}
