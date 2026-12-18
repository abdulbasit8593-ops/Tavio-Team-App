import { useEffect, useRef, useState } from 'react';
import type { CSSProperties, Ref } from 'react';
import { mmss } from '../lib/format';
import type { AppInfo, Row } from '../lib/ipc';
import { mediaUrl } from '../lib/mediaUrl';
import { failText } from '../lib/record';
import { Icon } from '../ui/Icon';
import { Player } from '../player/Player';
import type { PlayerHandle } from '../player/Player';

export interface StageActions {
  onReuse(): void;
  onDownload(): void;
  onDetails(): void;
}

/** The round buttons on the video: Reuse, and Download when the video is finished (`downloaded` is null when it is not). */
function Actions({ downloaded, onReuse, onDownload }: { downloaded: boolean | null; onReuse(): void; onDownload(): void }) {
  return (
    <div className="st-actions">
      <button type="button" className="ib" id="reuseBtn" data-tip="Reuse prompt and settings" aria-label="Reuse prompt and settings" onClick={onReuse}>
        <Icon name="reuse" />
      </button>
      {downloaded !== null && (
        <button type="button" className={`ib${downloaded ? ' done' : ''}`} id="dlBtn" data-tip="Download" aria-label="Download" onClick={onDownload}>
          <Icon name="download" />
        </button>
      )}
    </div>
  );
}

/** Nothing selected. */
export function EmptyStage() {
  return (
    <div className="stage" style={{ cursor: 'default' }}>
      <div className="st-msg">
        <Icon name="film" />
        <b>Nothing selected</b>
        <span>Pick a video from the history to watch it here.</span>
      </div>
    </div>
  );
}

/** The selected video could not be read. */
export function ErrorStage({ message }: { message: string }) {
  return (
    <div className="stage" style={{ cursor: 'default' }}>
      <div className="st-msg bad">
        <Icon name="alert" />
        <b>{message}</b>
      </div>
    </div>
  );
}

/** Queued or running: the ring and one button. */
export function WaitingStage({ queued, progress, onReuse, onCancel }: { queued: boolean; progress: number; onReuse(): void; onCancel?(): void }) {
  return (
    <div className={`stage${queued ? '' : ' run'}`} style={{ cursor: 'default' }}>
      <div className="st-msg">
        <span className="ring lg" style={{ '--p': queued ? 0 : progress } as CSSProperties} />
        <b>{queued ? 'Queued' : `${Math.round(progress)}% Generating`}</b>
        <span>You can send the next prompt while this one runs.</span>
        {queued && onCancel ? (
          <button type="button" className="btn ghost" id="cancelBtn" onClick={onCancel}>
            Cancel
          </button>
        ) : null}
      </div>
      <Actions downloaded={null} onReuse={onReuse} onDownload={() => {}} />
    </div>
  );
}

/** A failed video: why, in words, and one button. */
export function FailedStage({ row, onReuse }: { row: Row; onReuse(): void }) {
  const f = failText(row);
  return (
    <div className="stage" style={{ cursor: 'default' }}>
      <div className="st-msg bad">
        <Icon name="alert" />
        <b>{f.short}</b>
        <span>{f.long}</span>
      </div>
      <Actions downloaded={null} onReuse={onReuse} onDownload={() => {}} />
    </div>
  );
}

/** A finished video: the player over its blurred poster, two round buttons, the play button and the bottom bar. */
export function DoneStage({
  info,
  row,
  playerRef,
  onReuse,
  onDownload,
  onDetails,
}: StageActions & { info: AppInfo; row: Row; playerRef: Ref<PlayerHandle> }) {
  const stageRef = useRef<HTMLDivElement>(null);
  const [playing, setPlaying] = useState(false);
  const [t, setT] = useState(0);
  const [dur, setDur] = useState(row.duration_ms / 1000);
  const src = row.proxy ? mediaUrl(info, 'proxy', row.proxy) : null;

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    // Media events do not bubble: the capture phase hears the player's video.
    const sync = (e: Event) => {
      const v = e.target;
      if (!(v instanceof HTMLVideoElement)) return;
      setT(v.currentTime);
      if (Number.isFinite(v.duration) && v.duration > 0) setDur(v.duration);
      setPlaying(!v.paused);
    };
    const events = ['play', 'pause', 'timeupdate', 'durationchange', 'loadedmetadata', 'seeked', 'ended'];
    for (const n of events) el.addEventListener(n, sync, true);
    return () => {
      for (const n of events) el.removeEventListener(n, sync, true);
    };
  }, []);

  const toggle = () => {
    const v = stageRef.current?.querySelector('video');
    if (!v) return;
    if (v.paused) void v.play().catch(() => {});
    else v.pause();
  };

  return (
    <div
      ref={stageRef}
      className={`stage${playing ? ' playing' : ''}`}
      onClick={(e) => {
        if (!(e.target instanceof Element) || e.target.closest('button')) return;
        toggle();
      }}
    >
      {row.poster && <img className="amb" alt="" src={mediaUrl(info, 'poster', row.poster)} />}
      <Player ref={playerRef} src={src} missing={src === null} autoPlay />
      <Actions downloaded={row.downloaded} onReuse={onReuse} onDownload={onDownload} />
      <button type="button" className="st-play" id="playBtn" aria-label={playing ? 'Pause' : 'Play'} onClick={toggle}>
        <Icon name={playing ? 'pause' : 'play'} />
      </button>
      <div className="st-bot">
        <div className="st-row">
          <span id="stT">{`${mmss(t)} / ${mmss(dur)}`}</span>
          <button type="button" className="st-more" id="moreBtn" onClick={onDetails}>
            Details
            <Icon name="chevDown" />
          </button>
        </div>
        <div className="st-prog">
          <i style={{ width: `${dur > 0 ? Math.min(100, (t / dur) * 100) : 0}%` }} />
        </div>
      </div>
    </div>
  );
}

/** A reference shown big: the image over its blurred copy, its label and one button back. */
export function RefStage({ src, label, onBack }: { src: string; label: string; onBack(): void }) {
  return (
    <div className="stage" style={{ cursor: 'default' }}>
      <img className="amb" alt="" src={src} />
      <img className="main" alt="Reference preview" src={src} />
      <div className="st-actions">
        <button type="button" className="ib" id="backBtn" data-tip="Back to the video" aria-label="Back to the video" onClick={onBack}>
          <Icon name="arrowLeft" />
        </button>
      </div>
      <span className="st-label">{label}</span>
    </div>
  );
}
