// One tile of the gallery wall. A plain element on purpose: hundreds are drawn, each placed by the wall's own layout,
// and the measured fast path of the first wall is kept as it was. Its look is in project.css, on the theme's variables.
import { memo, useState } from 'react';
import type { CSSProperties } from 'react';
import { sizeLabel, useFlow, waitShort } from '../../lib/flow';
import { mmss } from '../../lib/format';
import { failLong, failLongPicture, failShort } from '../../lib/record';
import { FLAG, isPictureSize, resolutionLabel, statusKind } from '../../lib/tileIndex';
import { Sym } from '../../ui/Sym';
import { raw } from './icons';

export interface TileProps {
  /** The item's id, written to `data-id`. */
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
  /** Length in tenths of a second (0: a picture, or not known). */
  durationDs: number;
  /** The quality byte (see `resolutionLabel`). */
  resolution: number;
  /** Why a failed item failed (index byte 19). */
  reason: number;
  selected: boolean;
  /** A word written on the tile, which is then dimmed: "Removed" in the list of removed items. */
  mark?: string;
  /**
   * For a finished item whose full file is not on this laptop (the index flag `elsewhere`): where it is, in words for
   * the small mark's tooltip ("In your team's Google Drive", "On Olivia Owner's laptop"). Until the wall knows
   * whose it is, the mark says it without a name.
   */
  where?: string | null;
  onClick(): void;
  onEnter?(): void;
  onLeave?(): void;
}

function TileView(p: TileProps) {
  // a take of this laptop that waits for Google Flow: why, in the helper's own words
  const flowWait = useFlow((s) => s.waits[p.id]);
  // made with Google Flow on this laptop: the bigger files fetched so far ("4k"), and the size being fetched now
  const big = useFlow((s) => s.items[p.id]);
  const getting = useFlow((s) => s.getting[p.id]);
  // A poster that fails to load is hidden for that address, status and flags only; a new mount starts clean.
  const tryKey = `${p.poster}|${p.status}|${p.flags ?? 0}`;
  const [failedKey, setFailedKey] = useState<string | null>(null);
  const kind = statusKind(p.status);
  const waiting = kind === 'queued' || kind === 'running';
  const cls = `pj-tile${waiting ? ' is-waiting' : kind === 'failed' ? ' is-failed' : ''}${p.selected ? ' is-selected' : ''}${p.mark ? ' is-dimmed' : ''}`;
  const why = failShort(p.reason);
  // The play mark says "this plays here": a video whose own file, or whose copy from the team server, this laptop
  // can play. A picture is told by its size byte and has none; another person's video, whose full file is on their
  // laptop, is a still picture here and has none either.
  const picture = isPictureSize(p.resolution);
  const video = !picture && ((p.flags ?? 0) & (FLAG.preview | FLAG.proxy)) !== 0;
  // The full file is on the laptop that made it, not on this one: a small quiet mark says so, a cloud when its maker
  // also sent it to the team's Google Drive. The person's own files on this laptop have no mark.
  const elsewhere = kind === 'done' && ((p.flags ?? 0) & FLAG.elsewhere) !== 0;
  const inDrive = ((p.flags ?? 0) & FLAG.inDrive) !== 0;
  const where = p.where ?? (inDrive ? "In your team's Google Drive" : "On its maker's laptop");
  return (
    <div
      className={cls}
      data-id={p.id}
      data-i={p.i}
      title={kind === 'failed' ? (isPictureSize(p.resolution) ? failLongPicture(p.reason) : failLong(p.reason)) : undefined}
      onClick={p.onClick}
      onPointerEnter={p.onEnter}
      onPointerLeave={p.onLeave}
      style={{
        width: p.w,
        height: p.h,
        transform: `translate(${p.x}px, ${p.y}px)`,
        backgroundImage: kind === 'done' && p.thumb ? `url("${p.thumb}")` : undefined,
      }}
    >
      {waiting && (
        <span className="pj-state">
          <span className="pj-ring" style={{ '--p': kind === 'running' ? p.progress : 0 } as CSSProperties} />
          {((p.flags ?? 0) & FLAG.waiting) !== 0 ? (
            // the app that sent it is closed or offline: it goes on when that laptop is back
            <span>Waiting for its laptop</span>
          ) : flowWait ? (
            // Google Flow cannot go on now (Chrome, the sign-in, a pause): the whole sentence is the tooltip
            <span title={flowWait.text}>{waitShort(flowWait)}</span>
          ) : kind === 'running' ? (
            <span>
              <b>{p.progress}%</b> Being made
            </span>
          ) : (
            <span>Waiting</span>
          )}
        </span>
      )}
      {kind === 'failed' && (
        <span className="pj-state">
          <Sym svg={raw.warning} size={20} />
          <b>{why === 'Cancelled' ? why : 'Failed'}</b>
          {why !== 'Cancelled' && why !== 'Failed' ? <span>{why}</span> : null}
        </span>
      )}
      {kind === 'done' && p.poster && failedKey !== tryKey && (
        <img src={p.poster} alt="" decoding="async" draggable={false} onError={() => setFailedKey(tryKey)} />
      )}
      {kind === 'done' && (
        <>
          {video ? (
            <span className="pj-tile-play">
              <Sym svg={raw.playFill} size={28} />
            </span>
          ) : null}
          <span className="pj-tile-info">
            <span>{p.durationDs > 0 ? mmss(p.durationDs / 10) : ''}</span>
            <span>{resolutionLabel(p.resolution)}</span>
          </span>
        </>
      )}
      {kind === 'done' && getting ? (
        // "Get in 4K" runs: the picture stays in sight under a veil that says so
        <span className="pj-tile-getting">
          <span className="pj-ring is-small is-turning" />
          <span>{`Getting ${sizeLabel(getting)} from Google Flow`}</span>
        </span>
      ) : null}
      {kind === 'done' && big && big.length > 0 ? (
        // its bigger file is in the project's folder, beside the original
        <span className="pj-tile-big" title={`The ${big.map(sizeLabel).join(' and ')} file is in the project's folder, beside the original.`}>
          {big.includes('4k') ? '4K' : sizeLabel(big[0])}
        </span>
      ) : null}
      {elsewhere ? (
        <span className="pj-tile-where" title={where} aria-label={where}>
          <Sym svg={inDrive ? raw.cloud : raw.laptop} size={12} />
        </span>
      ) : null}
      {/* what it is, at a glance: a picture or a video, on a small dark plate that reads on any picture */}
      <span className="pj-kind" title={picture ? 'Picture' : 'Video'} aria-label={picture ? 'Picture' : 'Video'}>
        <Sym svg={picture ? raw.image : raw.movie} size={14} />
      </span>
      {p.mark ? <span className="pj-tile-mark">{p.mark}</span> : null}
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
    a.durationDs === b.durationDs && a.resolution === b.resolution && a.reason === b.reason && a.mark === b.mark && a.where === b.where,
);
