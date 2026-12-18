import { useState } from 'react';
import type { AppInfo, ProjectCard } from '../lib/ipc';
import { ago, plural } from '../lib/format';
import { mediaUrl } from '../lib/mediaUrl';
import { Icon } from '../ui/Icon';
import { Opt, Pop } from '../ui/Pop';
import { NamePop } from './NamePop';

export function ProjectCardView(props: {
  info: AppInfo;
  card: ProjectCard;
  onOpen(): void;
  onRename(name: string): Promise<void>;
  onArchive(archived: boolean): void;
}) {
  const { info, card } = props;
  const [open, setOpen] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const covers = card.covers.slice(0, 4);

  return (
    <article className={card.archived ? 'pcard arch' : 'pcard'}>
      <button type="button" className="pc-link" aria-label={`Open ${card.name}`} onClick={props.onOpen}>
        <div className="pc-cover">
          {covers.length > 0
            ? covers.map((hex) => <img key={hex} src={mediaUrl(info, 'poster', hex)} alt="" />)
            : <span className="pc-empty">No videos yet</span>}
        </div>
      </button>
      <div className="pc-body">
        <div>
          <strong>{card.name}</strong>
          <span>
            {card.count > 0 && card.last_created_at !== null
              ? `${plural(card.count)}, last one ${ago(card.last_created_at, Date.now())}`
              : 'No videos yet'}
          </span>
        </div>
        <Pop
          label={renaming ? 'Rename project' : `Menu for ${card.name}`}
          side="bottom-end"
          open={open}
          onOpenChange={(o) => {
            setOpen(o);
            if (!o) setRenaming(false);
          }}
          trigger={
            <button type="button" className={open ? 'ib2 open' : 'ib2'} aria-label={`More for ${card.name}`}>
              <Icon name="more" />
            </button>
          }
        >
          {renaming ? (
            <NamePop
              title="Rename project"
              initial={card.name}
              confirm="Save"
              onSubmit={async (name) => {
                await props.onRename(name);
                setOpen(false);
                setRenaming(false);
              }}
              onCancel={() => { setOpen(false); setRenaming(false); }}
            />
          ) : (
            <>
              <Opt onSelect={() => setRenaming(true)}>Rename</Opt>
              <Opt onSelect={() => { setOpen(false); props.onArchive(!card.archived); }}>
                {card.archived ? 'Restore' : 'Archive'}
              </Opt>
            </>
          )}
        </Pop>
      </div>
      {card.running > 0 ? (
        <span className="pc-run"><span className="spin" />{card.running} generating</span>
      ) : null}
    </article>
  );
}
