import { rows } from './ipc';
import type { Row } from './ipc';

const MAX_ROWS = 2000;

// Insertion order is use order: the least recently used row is the first key.
const cache = new Map<number, Row>();
const pending = new Map<number, Promise<void>>();
// Bumped by clearRows: an answer to a call made before it belongs to rows that are gone (perhaps another account's,
// under the same local ids) and is dropped.
let epoch = 0;

/** A row that was loaded before, or undefined. */
export function cachedRow(id: number): Row | undefined {
  const hit = cache.get(id);
  if (hit !== undefined) {
    cache.delete(id);
    cache.set(id, hit);
  }
  return hit;
}

/**
 * Loads the rows that are neither cached nor already on the way with one `rows` call. A failed call rejects for every
 * id it asked. An answer that comes after `clearRows` is dropped (the call resolves and caches nothing).
 */
export function loadRows(ids: number[]): Promise<void> {
  const missing = ids.filter((id) => !cache.has(id) && !pending.has(id));
  if (missing.length > 0) {
    const asked = epoch;
    const call = rows(missing).then(
      (got) => {
        if (asked !== epoch) return;
        for (const r of got) cache.set(r.id, r);
        for (const id of missing) pending.delete(id);
        while (cache.size > MAX_ROWS) cache.delete(cache.keys().next().value as number);
      },
      (e) => {
        if (asked !== epoch) return;
        for (const id of missing) pending.delete(id);
        throw e;
      },
    );
    for (const id of missing) pending.set(id, call);
  }
  const waits = new Set<Promise<void>>();
  for (const id of ids) {
    const p = pending.get(id);
    if (p) waits.add(p);
  }
  return Promise.all(waits).then(() => undefined);
}

/** Forgets rows that changed; a call already on the way is not stopped, and its answer is kept. */
export function dropRows(ids: number[]): void {
  for (const id of ids) cache.delete(id);
}

/** Forgets every row, and the answers of every call still on the way. */
export function clearRows(): void {
  epoch += 1;
  cache.clear();
  pending.clear();
}
