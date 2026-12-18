import { useState } from 'react';
import type { ComponentProps } from 'react';
import type { CellView, ParamValue } from '../lib/manifest';
import { useComposer } from '../state/composer';
import { Icon } from './Icon';
import { Opt, Pop, Range, Tog } from '../ui/Pop';

/** The mockup's ratio glyphs: a box of the ratio's shape (width, height in px). */
const GLYPH: Record<string, [number, number]> = {
  auto: [14, 14],
  '9:16': [9, 16],
  '16:9': [16, 9],
  '1:1': [13, 13],
  '3:4': [12, 16],
  '4:3': [16, 12],
  '21:9': [18, 8],
};

const optionText = (option: string) => (option === 'auto' ? 'Auto' : option);

function presetText(v: ParamValue, unit: string | undefined): string {
  if (v === 'auto') return 'Auto';
  return typeof v === 'number' && unit ? `${v}${unit}` : String(v);
}

type CellProps = { label: string; text: string; open?: boolean } & Omit<ComponentProps<'button'>, 'children'>;

/** A cell button. The popover's trigger hands it its props and ref, so they go on to the button. */
function Cell({ label, text, open, ...rest }: CellProps) {
  return (
    <button {...rest} type="button" className={open ? 'cell open' : 'cell'}>
      <span>
        <small>{label}</small>
        <b>{text}</b>
      </span>
      <Icon name="chevRight" />
    </button>
  );
}

function IntMenu({ view }: { view: CellView }) {
  const setParam = useComposer((s) => s.setParam);
  const p = view.param;
  const min = p.min ?? 0;
  const max = p.max ?? 100;
  // While the value is Auto the slider rests on the default.
  const shown = typeof view.value === 'number' ? view.value : typeof p.default === 'number' ? p.default : min;
  return (
    <>
      <h5>{p.label}</h5>
      <div className="durrow">
        <Range label={`${p.label} slider`} min={min} max={max} value={shown} onChange={(v) => setParam(p.id, v)} />
        <output className="rng-val">{view.text}</output>
      </div>
      <div className="chips">
        {p.presets.map((v) => (
          <button
            key={String(v)}
            type="button"
            className={view.value === v ? 'fchip on' : 'fchip'}
            onClick={() => setParam(p.id, v)}
          >
            {presetText(v, p.unit)}
          </button>
        ))}
      </div>
      {p.hint ? <p className="hint">{p.hint}</p> : null}
    </>
  );
}

function EnumMenu({ view, close }: { view: CellView; close(): void }) {
  const setParam = useComposer((s) => s.setParam);
  const p = view.param;
  return (
    <>
      <h5>{p.label}</h5>
      {p.options.map((o) => {
        const glyph = p.id === 'aspect_ratio' ? GLYPH[o] : undefined;
        return (
          <Opt
            key={o}
            on={view.value === o}
            onSelect={() => {
              setParam(p.id, o);
              close();
            }}
          >
            {glyph ? (
              <span className="optg">
                <span className="glyph">
                  <i style={{ width: glyph[0], height: glyph[1], borderStyle: o === 'auto' ? 'dashed' : undefined }} />
                </span>
                {optionText(o)}
              </span>
            ) : (
              optionText(o)
            )}
          </Opt>
        );
      })}
    </>
  );
}

/** The cells of the mockup, drawn from the manifest: one per `cell` parameter, then More. */
export function ParamCells({ cells, more, moreText }: { cells: CellView[]; more: CellView[]; moreText: string }) {
  const setParam = useComposer((s) => s.setParam);
  const [open, setOpen] = useState<string | null>(null);
  const at = (id: string) => ({ open: open === id, onOpenChange: (o: boolean) => setOpen(o ? id : null) });

  return (
    <div className="cells" id="cells">
      {cells.map((c) => {
        const id = c.param.id;
        if (c.locked) return <Cell key={id} label={c.param.label} text={c.text} disabled title={c.lockHint ?? undefined} />;
        const menu = c.param.kind === 'enum' ? <EnumMenu view={c} close={() => setOpen(null)} /> : <IntMenu view={c} />;
        return (
          <Pop
            key={id}
            label={c.param.label}
            side="beside-composer"
            {...at(id)}
            trigger={<Cell label={c.param.label} text={c.text} open={open === id} />}
          >
            {menu}
          </Pop>
        );
      })}
      {more.length > 0 ? (
        <Pop
          label="More"
          side="beside-composer"
          {...at('more')}
          trigger={<Cell label="More" text={moreText} open={open === 'more'} />}
        >
          <h5>More</h5>
          {more.map((c) => (
            <Tog
              key={c.param.id}
              on={c.value === true}
              label={c.param.label}
              hint={c.param.hint}
              onChange={(on) => setParam(c.param.id, on)}
            />
          ))}
        </Pop>
      ) : null}
    </div>
  );
}
