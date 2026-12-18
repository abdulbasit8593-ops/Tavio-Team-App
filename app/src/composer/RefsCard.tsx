import { useState } from 'react';
import type { KeyboardEvent } from 'react';
import type { AppInfo } from '../lib/ipc';
import { taggedAt } from '../lib/manifest';
import { refStill, refUrl } from '../lib/mediaUrl';
import { useComposer } from '../state/composer';
import { useUi } from '../state/ui';
import { Icon } from './Icon';
import type { IconName } from './Icon';
import { Opt, Pop } from '../ui/Pop';
import { pickAndTake } from './intake';

const KINDS: { role: 'image' | 'video' | 'audio'; label: string; icon: IconName }[] = [
  { role: 'image', label: 'Image', icon: 'image' },
  { role: 'video', label: 'Video', icon: 'film' },
  { role: 'audio', label: 'Audio', icon: 'music' },
];

/** The references card: the big button when empty, else the add tile and one tile per reference. */
export function RefsCard({ info }: { info: AppInfo }) {
  const model = useComposer((s) => s.model);
  const draft = useComposer((s) => s.draft);
  const removeRef = useComposer((s) => s.removeRef);
  const showRef = useUi((s) => s.showRef);
  const [menu, setMenu] = useState(false);

  const list = taggedAt(draft);
  const inputs = model?.manifest.inputs ?? [];
  const kinds = draft.tab === 'edit' ? KINDS.filter((k) => k.role === 'image') : KINDS;
  const limits = KINDS.flatMap((k) => {
    const def = inputs.find((i) => i.role === k.role);
    return def ? [`${def.max} ${def.plural}`] : [];
  });
  const limitText = limits.length > 1 ? `Up to ${limits.slice(0, -1).join(', ')} and ${limits[limits.length - 1]}` : `Up to ${limits.join('')}`;

  const open = (tag: string, i: number) => {
    const t = list[i];
    if (t.role === 'audio') return;
    const src = t.role === 'image' ? refUrl(info, t.file) : refStill(info, t.file);
    if (src !== null) showRef({ src, label: `@${tag}` });
  };
  const onKey = (e: KeyboardEvent, tag: string, i: number) => {
    if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return;
    e.preventDefault();
    open(tag, i);
  };

  const empty = list.length === 0;
  const trigger = empty ? (
    <button type="button" className="refs-empty">
      <span className="trio">
        <Icon name="image" />
        <Icon name="film" />
        <Icon name="music" />
      </span>
      <b>Add references</b>
      <small>Images, video or audio</small>
    </button>
  ) : (
    <button type="button" className="ref-add" aria-label="Add a reference" title={limitText}>
      <Icon name="plus" />
    </button>
  );

  return (
    <div className={empty ? 'card' : 'card refs scroll'} id="refsCard" data-drop="refs">
      <Pop label="Add a reference" side="beside-composer" open={menu} onOpenChange={setMenu} trigger={trigger}>
        <h5>Add a reference</h5>
        {kinds.map((k) => {
          const have = draft.refs.filter((f) => f.kind === k.role).length;
          const max = inputs.find((i) => i.role === k.role)?.max ?? 0;
          return (
            <Opt
              key={k.role}
              icon={k.icon}
              end={<small>{`${have} of ${max}`}</small>}
              onSelect={() => {
                setMenu(false);
                void pickAndTake(info, k.role, true, 'refs');
              }}
            >
              {k.label}
            </Opt>
          );
        })}
      </Pop>
      {list.map((t, i) => {
        const still = refStill(info, t.file);
        return (
          <div
            key={t.file.id + ':' + t.index}
            className={t.role === 'audio' ? 'ref audio' : still === null ? 'ref bare' : 'ref'}
            role="button"
            tabIndex={0}
            aria-label={`@${t.tag}`}
            title={`@${t.tag}`}
            onClick={() => open(t.tag, i)}
            onKeyDown={(e) => onKey(e, t.tag, i)}
          >
            {t.role === 'audio' ? <Icon name="music" /> : still !== null ? <img src={still} alt="" /> : <Icon name="film" />}
            {t.role === 'video' ? (
              <span className="vid">
                <Icon name="play" />
              </span>
            ) : null}
            <span className="rtag">{t.tag}</span>
            <button
              type="button"
              className="rm"
              aria-label={`Remove ${t.tag}`}
              onClick={(e) => {
                e.stopPropagation();
                removeRef(t.index);
              }}
            >
              <Icon name="x" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
