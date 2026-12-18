// The icons of the first composer (the bench and the first project page), by the names it always used, drawn with
// Google's Material Symbols (ui/Sym.tsx) like the rest of the app. Each is 16 px and takes the colour of its text.
import { Sym } from '../ui/Sym';
import { raw } from '../v2/project/icons';

const DRAWN = {
  plus: raw.add,
  x: raw.close,
  chevRight: raw.chevronRight,
  at: raw.alternateEmail,
  image: raw.image,
  film: raw.movie,
  music: raw.musicNote,
  frames: raw.animatedImages,
  refs: raw.wandStars,
  check: raw.check,
  play: raw.playFill,
  sound: raw.volumeUp,
  mute: raw.volumeOff,
} as const;

export type IconName = keyof typeof DRAWN;

export function Icon({ name }: { name: IconName }) {
  return <Sym svg={DRAWN[name]} size={16} />;
}
