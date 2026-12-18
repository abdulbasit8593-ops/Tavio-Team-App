import { thumbHashToDataURL } from 'thumbhash';

const MAX_CACHED = 2000;
const cache = new Map<string, string>();

/** Data URL of the blurred placeholder for a ThumbHash; '' for empty input. Keeps the last 2,000 decoded images. */
export function thumbUrl(bytes: Uint8Array): string {
  if (bytes.length === 0) return '';
  let key = '';
  for (let i = 0; i < bytes.length; i++) key += String.fromCharCode(bytes[i]);
  const hit = cache.get(key);
  if (hit !== undefined) {
    cache.delete(key); // refresh recency
    cache.set(key, hit);
    return hit;
  }
  const url = thumbHashToDataURL(bytes);
  cache.set(key, url);
  if (cache.size > MAX_CACHED) cache.delete(cache.keys().next().value as string);
  return url;
}
