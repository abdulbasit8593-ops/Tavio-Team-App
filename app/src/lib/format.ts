/** Small display formats. Times are unix seconds unless a name says Ms. */

export function ago(t: number, nowMs: number): string {
  const m = (nowMs - t * 1000) / 60e3;
  if (m < 1) return 'just now';
  if (m < 60) return `${Math.round(m)} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return h + (h === 1 ? ' hour ago' : ' hours ago');
  const d = Math.round(h / 24);
  if (d < 2) return 'yesterday';
  if (d < 30) return `${d} days ago`;
  return new Date(t * 1000).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
}

/** Local time of day, for example "2:14 PM" (built by hand: locale output may use a narrow no-break space). */
export function clock(t: number): string {
  const d = new Date(t * 1000);
  const h = d.getHours();
  const mm = String(d.getMinutes()).padStart(2, '0');
  return `${h % 12 === 0 ? 12 : h % 12}:${mm} ${h < 12 ? 'AM' : 'PM'}`;
}

export function mmss(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export function plural(n: number): string {
  return `${n.toLocaleString('en-US')} ${n === 1 ? 'video' : 'videos'}`;
}
