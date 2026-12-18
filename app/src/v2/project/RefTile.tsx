// One reference file as the Make form and the viewer show it, and the card that shows it larger under the pointer.
//
// A reference is always shown as it is: the picture itself in its true shape, never cropped, with nothing laid over
// it. Its box has one height and takes its width from the picture (a 9:16 picture is narrow, a 16:9 one wide); a very
// long picture is fitted inside the widest box, whole. A video shows its frame with a small play mark, a sound clip a
// note. A file that is still being added says so (a turning ring and the file's name); a file that could not be taken
// says why, with its name. Plain elements on purpose, like Tile.tsx: their look is in project.css.
import { useState } from 'react';
import { HoverCard } from '@astryxdesign/core/HoverCard';
import { Spinner } from '@astryxdesign/core/Spinner';
import { smallPictureComing } from '../../composer/intake';
import { mmss } from '../../lib/format';
import type { AppInfo, RefFile } from '../../lib/ipc';
import { Sym } from '../../ui/Sym';
import { raw } from './icons';
import { refOriginal, refPicture } from './media';

/** The long side of the card's picture or video, in pixels. */
const CARD_SIDE = 320;

/** The width and height of a `w` by `h` picture fitted inside a square of `side`, never enlarged past it; null when the size is not known. */
function fitIn(w: number, h: number, side: number): { width: number; height: number } | null {
  if (!(w > 0 && h > 0)) return null;
  const scale = side / Math.max(w, h);
  return { width: Math.max(1, Math.round(w * scale)), height: Math.max(1, Math.round(h * scale)) };
}

/**
 * The picture to show for a reference: its small picture, else the file itself. Null while there is none to show: a
 * file on its way in, a sound clip, a video whose frame is not read yet, and a picture whose small picture is being
 * made right now (it is here in a moment, and the whole file is not loaded meanwhile: `smallPictureComing`).
 */
function stillOf(info: AppInfo, file: RefFile): string | null {
  if (file.state !== undefined) return null;
  if (file.kind === 'image' && file.thumb === null && smallPictureComing(file.id)) return null;
  return refPicture(info, file);
}

/** The icon of a file that has no picture to show. */
function KindIcon({ kind, size = 24 }: { kind: string; size?: number }) {
  return <Sym svg={kind === 'audio' ? raw.musicNote : kind === 'video' ? raw.movie : kind === 'image' ? raw.image : raw.description} size={size} />;
}

/**
 * The card that shows a reference larger: the picture, or the video playing (muted, again and again), in its true
 * shape and never cropped, fitted inside `CARD_SIDE` on its long side, with its name and the file's name under it.
 */
export function RefPreview({ info, file, name, note }: { info: AppInfo; file: RefFile; name: string | null; /** A quiet last line, when given. */ note?: string }) {
  const still = stillOf(info, file);
  const size = fitIn(file.width, file.height, CARD_SIDE);
  // the full file plays only when it is on this laptop
  const plays = file.state === undefined && file.kind === 'video' && file.here !== false;
  let media;
  if (file.state === 'adding') {
    media = (
      <span className="pj-card-note">
        <Spinner size="lg" aria-label="Being added" />
      </span>
    );
  } else if (plays) {
    media = <video className="pj-card-media" src={refOriginal(info, file)} poster={still ?? undefined} style={size ?? undefined} muted loop autoPlay playsInline />;
  } else if (still !== null) {
    media = <img className="pj-card-media" src={still} alt="" style={size ?? undefined} draggable={false} />;
  } else {
    media = (
      <span className="pj-card-note">
        <KindIcon kind={file.kind} size={32} />
      </span>
    );
  }
  const length = file.kind !== 'image' && file.duration_ms > 0 ? mmss(file.duration_ms / 1000) : null;
  return (
    <figure className="pj-card">
      {media}
      <figcaption>
        {name !== null ? <b>{name}</b> : null}
        <span>{file.state === 'adding' ? `${file.name} is being added` : length !== null ? `${file.name} · ${length}` : file.name}</span>
        {note ? <i>{note}</i> : null}
      </figcaption>
    </figure>
  );
}

/** The small picture of a reference inside a line of text or a list row: its still, fitted whole, or its kind's icon. */
export function RefMini({ info, file, className }: { info: AppInfo; file: RefFile; className?: string }) {
  const still = stillOf(info, file);
  return (
    <span className={className ? `pj-refmini ${className}` : 'pj-refmini'} data-kind={file.kind}>
      {file.state === 'adding' ? (
        <Spinner size="sm" aria-label="Being added" />
      ) : still !== null ? (
        <>
          <img src={still} alt="" draggable={false} />
          {file.kind === 'video' ? <Sym svg={raw.playFill} size={12} className="pj-refmini-play" /> : null}
        </>
      ) : (
        <KindIcon kind={file.kind} size={20} />
      )}
    </span>
  );
}

export function RefTile(props: {
  info: AppInfo;
  file: RefFile;
  /** What the prompt calls the file (`@Image1`), shown under it; null when it has no such name. */
  name: string | null;
  /** A click shows it large, when given. */
  onOpen?: () => void;
  /** Its small cross takes it away, when given. */
  onRemove?: () => void;
  /** Where the card under the pointer opens; 'none' for no card. */
  card?: 'above' | 'end' | 'none';
}) {
  const { info, file, name, onOpen, onRemove, card = 'end' } = props;
  // until the picture is on the screen its box shows that it is coming
  const [painted, setPainted] = useState(false);
  // the card's picture or video is there only while the card is open: a video stops when the pointer leaves
  const [carded, setCarded] = useState(false);
  const called = name ?? file.name;
  const remove = onRemove ? (
    <button type="button" className="pj-ref-x" aria-label={`Remove ${called}`} title="Remove" onClick={onRemove}>
      <Sym svg={raw.close} size={12} />
    </button>
  ) : null;

  if (file.state === 'refused') {
    return (
      <figure className="pj-ref is-refused" role="alert" data-ref="refused">
        <span className="pj-ref-why">
          <Sym svg={raw.warning} size={16} />
          <b title={file.name}>{file.name}</b>
          <span>{file.why ?? 'This file could not be added.'}</span>
        </span>
        {remove}
      </figure>
    );
  }

  if (file.state === 'adding') {
    return (
      <figure className="pj-ref is-adding" data-ref="adding" aria-busy="true">
        <span className="pj-ref-box" title={`Adding ${file.name}`}>
          <span className="pj-ref-wait">
            <Spinner size="md" aria-label={`Adding ${file.name}`} />
            <span>{file.name}</span>
          </span>
          {remove}
        </span>
        {name !== null ? <figcaption>{name}</figcaption> : null}
      </figure>
    );
  }

  // a picture that just came in: its small picture is here in a moment, and until then its place is shown
  const still = stillOf(info, file);
  const coming = still === null && file.kind === 'image';
  // the picture's own shape keeps its place while it loads; with no size known, the picture sets it once it is here
  const shape = file.width > 0 && file.height > 0 ? { aspectRatio: `${file.width} / ${file.height}` } : undefined;
  const inside = coming ? (
    <span className="pj-ref-blank" style={shape}>
      <Spinner size="sm" aria-label={`Loading ${file.name}`} />
    </span>
  ) : still !== null ? (
      <>
        <img src={still} alt="" style={shape} draggable={false} onLoad={() => setPainted(true)} onError={() => setPainted(true)} />
        {file.kind === 'video' ? (
          <span className="pj-ref-play">
            <Sym svg={raw.playFill} size={10} />
          </span>
        ) : null}
      </>
    ) : (
      <span className="pj-ref-icon">
        <KindIcon kind={file.kind} />
      </span>
    );
  const tile = (
    <figure className="pj-ref" data-ref="in" data-kind={file.kind}>
      <span className={coming || (still !== null && !painted) ? 'pj-ref-box is-loading' : 'pj-ref-box'} title={card === 'none' ? `${called}: ${file.name}` : undefined}>
        {onOpen ? (
          <button type="button" className="pj-ref-open" aria-label={`View ${called} large`} onClick={onOpen}>
            {inside}
          </button>
        ) : (
          inside
        )}
        {remove}
      </span>
      {name !== null ? <figcaption>{name}</figcaption> : null}
    </figure>
  );
  if (card === 'none') return tile;
  return (
    <HoverCard
      content={carded ? <RefPreview info={info} file={file} name={name} /> : null}
      onOpenChange={setCarded}
      placement={card}
      alignment="start"
      delay={350}
      hideDelay={80}
      focusTrigger="never"
      className="pj-card-aside"
      label={`${called}: ${file.name}`}>
      {tile}
    </HoverCard>
  );
}
