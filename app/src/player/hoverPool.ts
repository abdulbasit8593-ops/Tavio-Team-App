export const HOVER_DELAY_MS = 100;
export const HOVER_POOL_SIZE = 2;

export interface HoverTarget {
  key: number;
  rect: { x: number; y: number; w: number; h: number };
  url(): Promise<string | null>;
}

interface Slot {
  video: HTMLVideoElement;
  key: number | null;
  usedAt: number;
  /** Bumped on every assignment and release so a late frame callback can tell it is stale. */
  gen: number;
}

interface Pending {
  timer: ReturnType<typeof setTimeout>;
  token: number;
}

const now = () => performance.now();

/**
 * At most `size` preview videos, created lazily and re-used. They live in `layer`, a sibling of the
 * tiles, and are placed over the hovered tile. A hover starts `delayMs` after `enter`.
 */
export class HoverPool {
  onFirstFrame?: (key: number, msSinceIntent: number) => void;

  private readonly slots: Slot[] = [];
  private readonly pending = new Map<number, Pending>();
  private tokens = 0;
  private disposed = false;

  constructor(
    private readonly layer: HTMLElement,
    private readonly size: number = HOVER_POOL_SIZE,
    private readonly delayMs: number = HOVER_DELAY_MS,
  ) {}

  enter(target: HoverTarget): void {
    if (this.disposed) return;
    this.cancel(target.key);
    const token = ++this.tokens;
    const timer = setTimeout(() => { void this.start(target, token); }, this.delayMs);
    this.pending.set(target.key, { timer, token });
  }

  leave(key: number): void {
    this.cancel(key);
    const slot = this.slots.find((s) => s.key === key);
    if (slot) this.release(slot);
  }

  dispose(): void {
    this.disposed = true;
    for (const p of this.pending.values()) clearTimeout(p.timer);
    this.pending.clear();
    for (const s of this.slots) {
      this.release(s);
      s.video.remove();
    }
    this.slots.length = 0;
  }

  private cancel(key: number): void {
    const p = this.pending.get(key);
    if (!p) return;
    clearTimeout(p.timer);
    this.pending.delete(key);
  }

  private async start(target: HoverTarget, token: number): Promise<void> {
    const intent = now();
    let url: string | null = null;
    try {
      url = await target.url();
    } catch {
      url = null;
    }
    // The pointer may have left (or come back) while the url was being looked up.
    if (this.disposed || this.pending.get(target.key)?.token !== token) return;
    this.pending.delete(target.key);
    if (url === null) return;
    const slot = this.acquire(target.key);
    this.play(slot, target, url, intent);
  }

  private acquire(key: number): Slot {
    const own = this.slots.find((s) => s.key === key);
    if (own) return own;
    const free = this.slots.find((s) => s.key === null);
    if (free) return free;
    if (this.slots.length < this.size) {
      const video = document.createElement('video');
      video.muted = true;
      video.loop = true;
      video.playsInline = true;
      video.preload = 'auto';
      const s = video.style;
      s.position = 'absolute';
      s.left = '0';
      s.top = '0';
      s.pointerEvents = 'none';
      s.objectFit = 'cover';
      s.opacity = '0';
      this.layer.appendChild(video);
      const slot: Slot = { video, key: null, usedAt: 0, gen: 0 };
      this.slots.push(slot);
      return slot;
    }
    let oldest = this.slots[0];
    for (const s of this.slots) if (s.usedAt < oldest.usedAt) oldest = s;
    this.release(oldest);
    return oldest;
  }

  private play(slot: Slot, target: HoverTarget, url: string, intent: number): void {
    const { video } = slot;
    const gen = ++slot.gen;
    slot.key = target.key;
    slot.usedAt = now();
    const { x, y, w, h } = target.rect;
    const s = video.style;
    s.width = `${w}px`;
    s.height = `${h}px`;
    s.transform = `translate(${x}px, ${y}px)`;
    s.opacity = '0';

    let shown = false;
    const show = () => {
      if (shown || slot.gen !== gen) return;
      shown = true;
      video.removeEventListener('playing', show);
      s.opacity = '1';
      this.onFirstFrame?.(target.key, now() - intent);
    };
    // Missing in jsdom and older engines; the `playing` event stands in.
    const rvfc = (video as { requestVideoFrameCallback?: (cb: () => void) => number }).requestVideoFrameCallback;
    if (typeof rvfc === 'function') rvfc.call(video, show);
    else video.addEventListener('playing', show);

    video.src = url;
    video.play().catch(() => {});
  }

  private release(slot: Slot): void {
    const { video } = slot;
    slot.gen++;
    slot.key = null;
    video.style.opacity = '0';
    video.pause();
    video.removeAttribute('src');
    video.load();
  }
}
