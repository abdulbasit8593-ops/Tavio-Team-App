import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';

export interface PlayerHandle {
  video(): HTMLVideoElement | null;
}

const MESSAGE = 'This video is not on this computer yet.';

export const Player = forwardRef<PlayerHandle, { src: string | null; missing: boolean; autoPlay?: boolean }>(function Player({ src, missing, autoPlay }, ref) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useImperativeHandle(ref, () => ({ video: () => videoRef.current }), []);
  const broken = missing || (src !== null && failed === src);

  // A video that is shown starts at once.
  useEffect(() => {
    if (autoPlay && src !== null && !broken) void Promise.resolve(videoRef.current?.play()).catch(() => {});
  }, [autoPlay, src, broken]);

  return (
    <div style={{ position: 'relative', width: '100%', height: '100%', background: 'transparent' }}>
      {broken ? (
        <div style={{ position: 'absolute', inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 24, textAlign: 'center', color: 'var(--text-2)' }}>
          {MESSAGE}
        </div>
      ) : (
        <video
          ref={videoRef}
          src={src ?? undefined}
          playsInline
          preload="auto"
          loop
          onError={() => setFailed(src)}
          style={{ width: '100%', height: '100%', objectFit: 'contain', display: 'block' }}
        />
      )}
    </div>
  );
});
