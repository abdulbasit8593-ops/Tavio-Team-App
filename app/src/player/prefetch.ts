/** Warms the proxy of the item the arrow keys will reach next, in one hidden video element. */
export class Prefetcher {
  private video: HTMLVideoElement | null = null;

  constructor(private readonly host: HTMLElement) {}

  warm(url: string | null): void {
    if (url === null) {
      if (this.video && this.video.hasAttribute('src')) {
        this.video.removeAttribute('src');
        this.video.load();
      }
      return;
    }
    if (!this.video) {
      const v = document.createElement('video');
      v.muted = true;
      v.preload = 'auto';
      this.host.appendChild(v);
      this.video = v;
    }
    if (this.video.getAttribute('src') !== url) this.video.setAttribute('src', url);
  }

  dispose(): void {
    if (!this.video) return;
    this.video.removeAttribute('src');
    this.video.load();
    this.video.remove();
    this.video = null;
  }
}
