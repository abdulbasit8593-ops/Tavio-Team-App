// A finished video, playing: the video over its blurred poster, with a play button and a time bar. Plain elements
// (the web view's own video element does the work); the look is in project.css, on the theme's variables.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { mmss } from '../../lib/format';
import { Sym } from '../../ui/Sym';
import { raw } from './icons';

export interface PlayerHandle {
  video(): HTMLVideoElement | null;
}

export interface PlayerProps {
  /** The playable copy; null when it is not on this computer. */
  src: string | null;
  poster: string | null;
  /** The length the record knows (seconds), shown until the video tells its own. */
  seconds: number;
  /** Width divided by height: the stage keeps the item's shape. */
  aspect: number;
  /** What to say when there is nothing to play, in place of "not on this computer yet". */
  note?: string;
  /** The stage fills the box it stands in (the viewer's whole height); the video keeps its shape inside it. */
  isFull?: boolean;
}

const NOT_HERE = 'This video is not on this computer yet.';

export const Player = forwardRef<PlayerHandle, PlayerProps>(function Player({ src, poster, seconds, aspect, note, isFull = false }, ref) {
  const stageRef = useRef<HTMLDivElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [t, setT] = useState(0);
  const [dur, setDur] = useState(seconds);
  useImperativeHandle(ref, () => ({ video: () => videoRef.current }), []);
  const broken = src === null || failed === src;

  // A video that is shown starts at once.
  useEffect(() => {
    if (!broken) void Promise.resolve(videoRef.current?.play()).catch(() => {});
  }, [src, broken]);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    // Media events do not bubble: the capture phase hears the video.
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
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) void v.play().catch(() => {});
    else v.pause();
  };

  return (
    <div
      ref={stageRef}
      className={`pj-stage${broken ? '' : ' is-video'}${playing ? ' is-playing' : ''}${isFull ? ' is-full' : ''}`}
      style={isFull ? undefined : { aspectRatio: String(aspect) }}
      onClick={(e) => {
        if (!(e.target instanceof Element) || e.target.closest('button')) return;
        toggle();
      }}
    >
      {poster ? <img className="pj-stage-amb" alt="" src={poster} /> : null}
      {broken ? (
        <span className="pj-stage-note">{note ?? NOT_HERE}</span>
      ) : (
        <>
          <video ref={videoRef} src={src} playsInline preload="auto" loop onError={() => setFailed(src)} />
          <button type="button" className="pj-stage-play" aria-label={playing ? 'Pause' : 'Play'} onClick={toggle}>
            <Sym svg={playing ? raw.pauseFill : raw.playFill} size={28} />
          </button>
          <div className="pj-stage-bar">
            <span>{`${mmss(t)} / ${mmss(dur)}`}</span>
            <div className="pj-stage-track">
              <i style={{ width: `${dur > 0 ? Math.min(100, (t / dur) * 100) : 0}%` }} />
            </div>
          </div>
        </>
      )}
    </div>
  );
});
