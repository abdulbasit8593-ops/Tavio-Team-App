import { clock } from '../lib/format';
import type { AppInfo, RefUse, Row } from '../lib/ipc';
import { refStill, refThumbUrl } from '../lib/mediaUrl';
import { highlight } from '../lib/mentions';
import { failText, metaTags, moreTags, refName } from '../lib/record';
import { STATUS, statusKind } from '../lib/tileIndex';
import { useComposer } from '../state/composer';
import { useUi } from '../state/ui';
import { Icon } from '../ui/Icon';
import { dayLabel } from '../wall/useWall';

const DEFAULT_WORDS = ['Image', 'Video', 'Audio'];
const MENTIONABLE = ['image', 'video', 'audio'];

function RefButton({ info, use }: { info: AppInfo; use: RefUse }) {
  const still = refStill(info, use.file);
  const thumb = refThumbUrl(info, use.file) ?? still;
  const open = () => {
    if (still === null) {
      useUi.getState().say('There is no picture to show for this file.');
      return;
    }
    useUi.getState().showRef({ src: still, label: refName(use) });
  };
  return (
    <button type="button" className="d-ref" onClick={open}>
      {thumb ? (
        <img src={thumb} alt="" />
      ) : (
        <span className="aud">
          <Icon name="film" />
        </span>
      )}
      {refName(use)}
    </button>
  );
}

/** Everything the editor entered, below the stage: prompt, tags, references, when and where. */
export function RecordView({ info, row }: { info: AppInfo; row: Row }) {
  const model = useComposer((s) => s.model);
  const words = (model?.manifest.inputs ?? []).flatMap((i) => (i.mention ? [i.mention] : []));
  const tags = row.refs.filter((u) => MENTIONABLE.includes(u.role)).map((u) => refName(u).slice(1));
  const parts = highlight(row.prompt, tags, words.length > 0 ? words : DEFAULT_WORDS);
  const failed = statusKind(row.status) === 'failed';
  const fail = failed ? failText(row) : null;

  return (
    <div className="details" id="details">
      <section>
        <h4>Prompt</h4>
        <p className="d-prompt">
          {parts.map((p, i) =>
            p.kind === 'plain' ? (
              <span key={i}>{p.text}</span>
            ) : (
              <mark key={i} className={p.kind === 'bad' ? 'bad' : undefined}>
                {p.text}
              </mark>
            ),
          )}
        </p>
      </section>
      <div className="d-tags">
        {[...metaTags(row, true), ...moreTags(row, model?.manifest.params ?? [])].map((t) => (
          <span key={t} className="tag">
            {t}
          </span>
        ))}
        {fail && <span className="tag bad">{fail.short}</span>}
      </div>
      {fail && <p className="d-prompt">{fail.long}</p>}
      {row.refs.length > 0 && (
        <section>
          <h4>References</h4>
          <div className="d-refs">
            {row.refs.map((u) =>
              u.file.kind === 'audio' ? (
                <span key={`${u.role}${u.ord}`} className="d-ref">
                  <span className="aud">
                    <Icon name="music" />
                  </span>
                  {refName(u)}
                </span>
              ) : (
                <RefButton key={`${u.role}${u.ord}`} info={info} use={u} />
              ),
            )}
          </div>
        </section>
      )}
      <div className="d-meta">
        <div>
          <Icon name="clock" />
          <span>{`${dayLabel(row.created_at, Date.now(), -new Date().getTimezoneOffset())}, ${clock(row.created_at)}`}</span>
        </div>
        {row.status === STATUS.done && (
          <div>
            <Icon name="folder" />
            <span>{row.archived ? 'Archived to Drive' : 'Not in Drive yet'}</span>
          </div>
        )}
        {row.downloaded && row.download_path && (
          <div>
            <Icon name="download" />
            <span>{`Downloaded to ${row.download_path}`}</span>
          </div>
        )}
      </div>
    </div>
  );
}
