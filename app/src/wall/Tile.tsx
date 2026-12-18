import { memo, useState } from 'react';
import { Icon } from '../ui/Icon';
import { mmss } from '../lib/format';
import { failLong, failShort } from '../lib/record';
import { resolutionLabel, statusKind } from '../lib/tileIndex';

export interface TileProps {
  /** The video's id, written to `data-id`. */
  id: number;
  /** The item's position in the tile index, written to `data-i`. */
  i: number;
  x: number;
  y: number;
  w: number;
  h: number;
  thumb: string;
  poster: string | null;
  status: number;
  /** Index flags; a change gives a failed poster another try. */
  flags?: number;
  progress: number;
  /** Length in tenths of a second (0: unknown, nothing is shown). */
  durationDs: number;
  /** The quality byte (see `resolutionLabel`). */
  resolution: number;
  /** Why a failed video failed (index byte 19). */
  reason: number;
  selected: boolean;
  onClick(): void;
  onEnter?(): void;
  onLeave?(): void;
}

const POSTER: React.CSSProperties = { position: 'absolute', inset: 0 };

function TileView(p: TileProps) {
  // A poster that fails to load is hidden for that address, status and flags only; a new mount starts clean.
  const tryKey = `${p.poster}|${p.status}|${p.flags ?? 0}`;
  const [failedKey, setFailedKey] = useState<string | null>(null);
  const kind = statusKind(p.status);
  const waiting = kind === 'queued' || kind === 'running';
  const cls = `tile${waiting ? ' run' : kind === 'failed' ? ' fail' : ''}${p.selected ? ' sel' : ''}`;
  return (
    <div
      className={cls}
      data-id={p.id}
      data-i={p.i}
      title={kind === 'failed' ? failLong(p.reason) : undefined}
      onClick={p.onClick}
      onPointerEnter={p.onEnter}
      onPointerLeave={p.onLeave}
      style={{
        left: 0,
        top: 0,
        width: p.w,
        height: p.h,
        transform: `translate(${p.x}px, ${p.y}px)`,
        backgroundImage: kind === 'done' && p.thumb ? `url("${p.thumb}")` : undefined,
        backgroundSize: '100% 100%',
        contain: 'strict',
      }}
    >
      {waiting && (
        <span className="state">
          <span className="ring" style={{ '--p': kind === 'running' ? p.progress : 0 } as React.CSSProperties} />
          {kind === 'running' ? (
            <span><b className="pct">{p.progress}%</b> Generating</span>
          ) : (
            <span>Queued</span>
          )}
        </span>
      )}
      {kind === 'failed' && (
        <span className="state">
          <Icon name="alert" />
          <b>{failShort(p.reason)}</b>
        </span>
      )}
      {kind === 'done' && p.poster && failedKey !== tryKey && (
        <img
          src={p.poster}
          alt=""
          decoding="async"
          draggable={false}
          onError={() => setFailedKey(tryKey)}
          style={POSTER}
        />
      )}
      {kind === 'done' && (
        <>
          <span className="t-play"><Icon name="play" /></span>
          <span className="t-ov">
            <span>{p.durationDs > 0 ? mmss(p.durationDs / 10) : ''}</span>
            <span>{resolutionLabel(p.resolution)}</span>
          </span>
        </>
      )}
    </div>
  );
}

// onClick, onEnter and onLeave are left out of the comparison on purpose: the wall passes closures over the fixed
// tile index, so skipping them keeps unchanged tiles from re-rendering on every scroll.
export const Tile = memo(
  TileView,
  (a, b) =>
    a.id === b.id && a.i === b.i && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h && a.thumb === b.thumb && a.poster === b.poster &&
    a.status === b.status && a.flags === b.flags && a.progress === b.progress && a.selected === b.selected &&
    a.durationDs === b.durationDs && a.resolution === b.resolution && a.reason === b.reason,
);
