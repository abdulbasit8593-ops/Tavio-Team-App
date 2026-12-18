// Small parts the manager pages share: a person with their avatar, where the picture or the video of a generation
// is read from, and how a day is said in a few letters.
import { Avatar } from '@astryxdesign/core/Avatar';
import { Badge } from '@astryxdesign/core/Badge';
import { HStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { inTauri } from '../../lib/invoke';
import type { AppInfo } from '../../lib/ipc';
import { mediaUrl } from '../../lib/mediaUrl';
import { refPreviewUrl } from '../../lib/oversight';

/**
 * The browser preview (sample data, no app) has no media to read: a flat picture whose colour follows the hash
 * stands in for every poster and reference.
 */
function samplePicture(hash: string): string {
  const hue = (parseInt(hash.slice(0, 3), 16) || 0) % 360;
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="270" height="480" viewBox="0 0 90 160" preserveAspectRatio="none">` +
    `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">` +
    `<stop offset="0" stop-color="hsl(${hue} 38% 34%)"/><stop offset="1" stop-color="hsl(${(hue + 40) % 360} 42% 14%)"/>` +
    `</linearGradient></defs><rect width="90" height="160" fill="url(#g)"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** The small picture of a generation. The app fetches it from the team server the first time it is shown. */
export function posterSrc(info: AppInfo, hash: string): string {
  return inTauri ? mediaUrl(info, 'poster', hash) : samplePicture(hash);
}

/** The video of a generation, light enough to play at once; null in the browser preview. */
export function videoSrc(info: AppInfo, hash: string): string | null {
  return inTauri ? mediaUrl(info, 'proxy', hash) : null;
}

/**
 * A picture item's own picture to look at (the hash its row keeps under `preview`); null in the browser preview, where
 * the small picture stands in.
 */
export function pictureSrc(info: AppInfo, hash: string): string | null {
  return inTauri ? mediaUrl(info, 'picture', hash) : null;
}

/** The compressed picture of a reference; null for a sound. */
export function refSrc(info: AppInfo, ref: { hash: string; kind: string }): string | null {
  if (!inTauri) return ref.kind === 'audio' ? null : samplePicture(ref.hash);
  return refPreviewUrl(info.default_transport === 'scheme' ? info.scheme_base : info.loopback_base, ref);
}

/** A person: avatar and name, with a badge when an AI agent acted for them. */
export function Who({ name, agent = false }: { name: string; agent?: boolean }) {
  return (
    <HStack gap={2} vAlign="center">
      <Avatar name={name} size="sm" tooltip={false} />
      <Text weight="semibold" maxLines={1}>
        {name}
      </Text>
      {agent ? <Badge label="AI agent" variant="purple" /> : null}
    </HStack>
  );
}

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** "Today", "Yesterday", else "21 Nov" (with the year when it is not this year). */
export function shortDay(ms: number, now: number): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / 86_400_000);
  if (days === 0) return 'Today';
  if (days === 1) return 'Yesterday';
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  return new Date(ms).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: sameYear ? undefined : 'numeric' });
}
