// The files of the Make form: the references the prompt can mention, the start and end frame, and the video to edit.
// Which of them a model takes, how many and their names all come from the model's manifest. Every file is one tile
// (RefTile.tsx): shown the moment it is chosen, first as "being added", then as the picture itself in its true shape;
// a file that could not be taken says why in its own tile.
import { Button } from '@astryxdesign/core/Button';
import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import { Grid } from '@astryxdesign/core/Grid';
import { Icon } from '@astryxdesign/core/Icon';
import type { IconType } from '@astryxdesign/core/Icon';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import type { AppInfo, RefFile } from '../../lib/ipc';
import { mentionWords, taggedAt, usable } from '../../lib/manifest';
import type { Draft, Manifest } from '../../lib/manifest';
import { useComposer } from '../../state/composer';
import { AddIcon, PictureIcon, SoundIcon, VideoIcon } from './icons';
import { refOriginal, refPicture } from './media';
import { RefTile } from './RefTile';
import { addFromDisk } from './useFileIntake';
import type { Big } from './Viewer';

type Role = 'image' | 'video' | 'audio';

const KINDS: { role: Role; label: string; icon: IconType }[] = [
  { role: 'image', label: 'Picture', icon: PictureIcon },
  { role: 'video', label: 'Video', icon: VideoIcon },
  { role: 'audio', label: 'Audio', icon: SoundIcon },
];

/** "30 images", "30 images and 10 videos", "30 images, 10 videos and 10 audio clips". */
function listed(parts: string[]): string {
  return parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts[parts.length - 1]}` : parts.join('');
}

/**
 * The line under an empty list of references: how many of each kind the way of making takes, and whether it needs
 * them. A way that cannot make without its files says so ("Needed: 1 image and 1 audio clip."); any other says
 * "Optional".
 */
function hint(m: Manifest | undefined, draft: Draft, kinds: { role: string; max: number; plural: string }[]): string {
  const mode = m?.modes.find((d) => d.id === (draft.tab === 'edit' ? 'edit' : 'refs'));
  const needed = kinds.some((k) => mode?.required.includes(k.role));
  // "1 image", "7 images": the plural loses its s for one
  const many = kinds.map((k) => `${k.max} ${k.max === 1 ? k.plural.replace(/s$/, '') : k.plural}`);
  // one file in all: "Add it here", not "Add them here"
  const how = kinds.length === 1 && kinds[0].max === 1 ? 'Add it here, drop it on this form or paste it.' : 'Add them here, drop them on this form or paste them.';
  return needed
    ? `Needed: ${listed(many.map((x) => (kinds.length === 1 && kinds[0].max > 1 ? `1 to ${x}` : x)))}. ${how}`
    : `Optional. Up to ${listed(many)} for the model to follow. ${how}`;
}

/** What an Add button says for a kind of reference. */
export const addLabel = (k: { role: Role; label: string }) => (k.role === 'audio' ? 'Add audio' : `Add a ${k.label.toLowerCase()}`);

/** The kinds of reference the way of making takes (the edit of a video takes pictures only), each with its limit and how many are attached. */
export function refKinds(m: Manifest | undefined, draft: Draft) {
  const inputs = m?.inputs ?? [];
  const mode = m?.modes.find((d) => d.id === (draft.tab === 'edit' ? 'edit' : 'refs'));
  return KINDS.flatMap((k) => {
    const def = inputs.find((i) => i.role === k.role);
    // a file on its way in counts; one that was refused does not
    return def && mode?.inputs.includes(k.role) ? [{ ...k, max: def.max, plural: def.plural, have: draft.refs.filter((f) => usable(f) && f.kind === k.role).length }] : [];
  });
}

/**
 * What a click on a reference shows large: the picture itself, or the video playing; null when there is nothing to
 * show large (a sound clip, a file that is not in yet).
 */
export function bigOf(info: AppInfo, file: RefFile, alt: string): Big | null {
  if (file.state !== undefined) return null;
  if (file.kind === 'image') return { src: file.here === false ? (refPicture(info, file) ?? '') : refOriginal(info, file), alt, type: 'image' };
  if (file.kind === 'video' && file.here !== false) return { src: refOriginal(info, file), alt, type: 'video' };
  const still = refPicture(info, file);
  return still === null ? null : { src: still, alt, type: 'image' };
}

/** The references: an Add button for each kind the model takes, then one tile per file with the name the prompt uses. */
export function References({ info, onBig }: { info: AppInfo; onBig(big: Big): void }) {
  const model = useComposer((s) => s.model);
  const draft = useComposer((s) => s.draft);
  const removeRef = useComposer((s) => s.removeRef);

  const kinds = refKinds(model?.manifest, draft);
  if (kinds.length === 0) return null;

  // every entry in the order it was chosen: a reference with its name, and between them a file that was refused
  const named = new Map(taggedAt(draft, mentionWords(model?.manifest)).map((t) => [t.index, t]));
  const list = draft.refs.flatMap((file, index): { file: RefFile; index: number; name: string | null }[] => {
    const t = named.get(index);
    if (t) return [{ file, index, name: t.named ? `@${t.tag}` : t.tag }];
    return file.state === 'refused' ? [{ file, index, name: null }] : [];
  });
  const add = (role: Role) => void addFromDisk(info, role, true, 'refs');

  return (
    <VStack gap={2} data-drop="refs">
      <HStack gap={2} vAlign="center">
        <StackItem size="fill">
          <Text type="label">References</Text>
        </StackItem>
        {kinds.length === 1 ? (
          <Button label={addLabel(kinds[0])} size="sm" icon={<Icon icon={AddIcon} />} onClick={() => add(kinds[0].role)} />
        ) : (
          <DropdownMenu
            button={{ label: 'Add', size: 'sm', icon: <Icon icon={AddIcon} /> }}
            alignment="end"
            items={kinds.map((k) => ({
              label: k.label,
              icon: k.icon,
              endContent: (
                <Text type="supporting" color="secondary">
                  {`${k.have} of ${k.max}`}
                </Text>
              ),
              onClick: () => add(k.role),
            }))}
          />
        )}
      </HStack>
      {list.length === 0 ? (
        <Text type="supporting" color="secondary">
          {hint(model?.manifest, draft, kinds)}
        </Text>
      ) : (
        <HStack gap={2} wrap="wrap" vAlign="start" id="make-refs">
          {list.map(({ file, index, name }) => {
            const big = name === null ? null : bigOf(info, file, name);
            return <RefTile key={file.key ?? `${file.id}:${index}`} info={info} file={file} name={name} onOpen={big ? () => onBig(big) : undefined} onRemove={() => removeRef(index)} />;
          })}
        </HStack>
      )}
    </VStack>
  );
}

/**
 * The files that were not taken, for a way of making that shows no row of references (a start and end frame): each
 * says why in its own tile, until the person closes it.
 */
function NotAdded({ info }: { info: AppInfo }) {
  const refs = useComposer((s) => s.draft.refs);
  const removeRef = useComposer((s) => s.removeRef);
  const list = refs.flatMap((file, index) => (file.state === 'refused' ? [{ file, index }] : []));
  if (list.length === 0) return null;
  return (
    <HStack gap={2} wrap="wrap" vAlign="start" id="make-not-added">
      {list.map(({ file, index }) => (
        <RefTile key={file.key ?? index} info={info} file={file} name={null} onRemove={() => removeRef(index)} />
      ))}
    </HStack>
  );
}

/** One slot (a start or end frame, the video to edit): empty it asks for one file, filled it shows the file's tile. */
function Slot({ info, slot, onBig }: { info: AppInfo; slot: 'start' | 'end' | 'source'; onBig(big: Big): void }) {
  const input = useComposer((s) => s.model?.manifest.inputs.find((i) => i.role === slot));
  const file = useComposer((s) => s.draft[slot]);
  const clearSlot = useComposer((s) => s.clearSlot);
  const kind = slot === 'source' ? 'video' : 'image';
  const label = input?.label ?? slot;
  const big = file === null ? null : bigOf(info, file, label);

  return (
    <VStack gap={2} hAlign="start" data-drop={slot}>
      <Text type="label">{label}</Text>
      {file === null ? (
        <Button label={kind === 'video' ? 'Add a video' : 'Add a picture'} size="sm" icon={<Icon icon={AddIcon} />} onClick={() => void addFromDisk(info, kind, false, slot)} />
      ) : (
        <RefTile info={info} file={file} name={null} onOpen={big ? () => onBig(big) : undefined} onRemove={() => clearSlot(slot)} />
      )}
      {file === null && input?.hint ? (
        <Text type="supporting" color="secondary">
          {input.hint}
        </Text>
      ) : null}
    </VStack>
  );
}

/**
 * The start and the end frame, side by side; under them, any file that was not taken. A model that takes a start
 * frame only shows no place for an end frame.
 */
export function Frames({ info, onBig }: { info: AppInfo; onBig(big: Big): void }) {
  const hasEnd = useComposer((s) => s.model?.manifest.inputs.some((i) => i.role === 'end') ?? false);
  return (
    <VStack gap={3}>
      <Grid columns={2} gap={3}>
        <Slot info={info} slot="start" onBig={onBig} />
        {hasEnd ? <Slot info={info} slot="end" onBig={onBig} /> : null}
      </Grid>
      <NotAdded info={info} />
    </VStack>
  );
}

/** The video to edit. */
export function Source({ info, onBig }: { info: AppInfo; onBig(big: Big): void }) {
  return <Slot info={info} slot="source" onBig={onBig} />;
}
