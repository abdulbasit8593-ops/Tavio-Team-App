/** Small per-viewer choices kept in the web view's localStorage under `takes.<key>`. Never throws. */

export function loadPref<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(`takes.${key}`);
    return raw == null ? fallback : (JSON.parse(raw) as T);
  } catch {
    return fallback;
  }
}

export function savePref(key: string, value: unknown): void {
  try {
    localStorage.setItem(`takes.${key}`, JSON.stringify(value));
  } catch {
    // storage blocked or full: the choice is simply not kept
  }
}
