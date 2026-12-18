// The settings of the Make form, drawn from the model's manifest: one control per parameter, with only the values
// the manifest lists. When the managers allow a single value, the control shows it and cannot be changed.
//
// Every list and every slider has a small lock at the right end of its heading (Lock.tsx). Open: the setting can be
// changed. Closed: it keeps its value until the same lock is pressed again, whatever else changes the form
// (`state/locks.ts`). A locked list cannot be opened and its value stays easy to read; a locked value the model cannot
// have stays too, with one line under the control that says so (Generate is off meanwhile). The on/off switches have
// no lock.
import { Grid, GridSpan } from '@astryxdesign/core/Grid';
import { Selector } from '@astryxdesign/core/Selector';
import { Slider } from '@astryxdesign/core/Slider';
import { VStack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import { sideOf } from '../../lib/manifest';
import type { CellView, ParamDef, ParamValue } from '../../lib/manifest';
import { useComposer } from '../../state/composer';
import { useLocks } from '../../state/locks';
import { LockHead, LockMark } from './Lock';

function valueText(p: ParamDef, v: ParamValue): string {
  if (v === 'auto') return 'Auto';
  return typeof v === 'number' && p.unit ? `${v}${p.unit}` : String(v);
}

/** Why a control with one value cannot be changed. */
function onlyOne(p: ParamDef): string {
  return p.only !== undefined ? 'Your managers allow only this one.' : 'This model has only this one.';
}

/** The plain line under a control whose locked value the model cannot have (the same line stands by Generate). */
function Problem({ view }: { view: CellView }) {
  if (view.heldProblem === null) return null;
  return (
    <Text type="supporting" color="secondary" display="block">
      {view.heldProblem}
    </Text>
  );
}

/**
 * The lock of a setting. Open: a press locks the setting on the value it shows. Closed: a press opens it again. Where
 * the way of making fixes the value there is nothing to lock; a lock that was closed before stays closed, keeps the
 * person's value for the other ways, and can be opened.
 */
function Lock({ view }: { view: CellView }) {
  const side = useComposer((s) => (s.model && sideOf(s.model.manifest) === 'image' ? 'image' : 'video'));
  const toggle = useLocks((s) => s.toggle);
  const fixedByWay = view.locked && !view.held;
  const name = view.param.label.toLowerCase();
  let says = `Lock the ${name}. Nothing changes it until you press this lock again.`;
  if (view.held) {
    says = view.locked
      ? `Locked at ${view.heldText}. It comes back with another way of making. Press to unlock.`
      : `The ${name} is locked at ${view.heldText}. Nothing changes it. Press to unlock.`;
  } else if (fixedByWay) says = 'Nothing to lock: this way of making sets it.';
  return <LockMark on={view.held} says={says} isOff={fixedByWay} onPress={() => toggle(side, view.param.id, view.value)} />;
}

/** A setting with a list of values: the options of the manifest, or the numbers the managers allow. */
function Choice({ view, values }: { view: CellView; values: ParamValue[] }) {
  const setParam = useComposer((s) => s.setParam);
  const p = view.param;
  const fixed = values.length < 2;
  // a locked value this model does not list is still the one that is shown
  const listed = values.some((v) => v === view.value) ? values : [view.value];
  return (
    <VStack gap={1}>
      <LockHead label={p.label} lock={<Lock view={view} />} />
      <Selector
        label={p.label}
        isLabelHidden
        width="100%"
        options={listed.map((v) => ({ value: String(v), label: valueText(p, v) }))}
        value={String(view.value)}
        onChange={(picked) => {
          const value = values.find((v) => String(v) === picked);
          if (value !== undefined) setParam(p.id, value);
        }}
        isReadOnly={view.held}
        isDisabled={fixed && !view.held}
        disabledMessage={fixed && !view.held ? onlyOne(p) : undefined}
      />
      <Problem view={view} />
    </VStack>
  );
}

/** A number with a range: a slider and, where the model can choose by itself, an Auto switch. */
function Amount({ view }: { view: CellView }) {
  const setParam = useComposer((s) => s.setParam);
  const p = view.param;
  const auto = view.value === 'auto';
  const [min, max] = [p.min ?? 0, p.max ?? 100];
  // While the value is Auto the slider rests on the default. A locked number outside this model's range rests at the
  // nearest end; the words in the heading say the locked value itself.
  const rest = typeof view.value === 'number' ? view.value : typeof p.default === 'number' ? p.default : min;
  const shown = Math.min(max, Math.max(min, rest));
  return (
    <VStack gap={1}>
      <LockHead label={p.label} value={view.held ? view.text : auto ? 'Auto' : `${shown}${p.unit ?? ''}`} lock={<Lock view={view} />} />
      <Slider
        label={p.label}
        isLabelHidden
        min={min}
        max={max}
        step={1}
        value={shown}
        valueDisplay="none"
        formatValue={(v) => (view.held ? view.text : auto ? 'Auto' : `${v}${p.unit ?? ''}`)}
        onChange={(v: number) => setParam(p.id, v)}
        isDisabled={view.held}
        disabledMessage={view.held ? 'Unlock to change it' : undefined}
      />
      {/* what the slider can be set to ("4 to 30 seconds. Auto lets the model choose.") */}
      {p.hint ? (
        <Text type="supporting" color="secondary" display="block">
          {p.hint}
        </Text>
      ) : null}
      <Problem view={view} />
      {p.kind === 'int_or_auto' ? (
        <Switch label="Auto" size="sm" value={auto} isDisabled={view.held} onChange={(on) => setParam(p.id, on ? 'auto' : shown)} />
      ) : null}
    </VStack>
  );
}

function Setting({ view }: { view: CellView }) {
  const p = view.param;
  // A value the way of making fixes (the shape of a video made from a frame follows the frame).
  if (view.locked) {
    return (
      <VStack gap={1}>
        <LockHead label={p.label} lock={<Lock view={view} />} />
        <Selector
          label={p.label}
          isLabelHidden
          width="100%"
          options={[{ value: String(view.value), label: view.text }]}
          value={String(view.value)}
          isDisabled
          disabledMessage={view.lockHint ?? undefined}
        />
        {/* the person's own lock is on it too: one line says why another value shows, and that theirs is not lost */}
        {view.held ? (
          <Text type="supporting" color="secondary" display="block">
            {`${view.lockHint ?? 'This way of making sets it'}. Your locked ${view.heldText} is kept.`}
          </Text>
        ) : null}
      </VStack>
    );
  }
  if (p.kind === 'enum') return <Choice view={view} values={p.options} />;
  if (p.only !== undefined) return <Choice view={view} values={p.only} />;
  // a number the model makes in a few lengths only (5 or 10 seconds): a list, not a slider
  if (p.values !== undefined && p.values.length > 0) return <Choice view={view} values={p.values} />;
  return <Amount view={view} />;
}

/** One control per setting, in the manifest's order: lists side by side, sliders across, then the extra switches. */
export function Settings({ cells, more }: { cells: CellView[]; more: CellView[] }) {
  const setParam = useComposer((s) => s.setParam);
  if (cells.length === 0 && more.length === 0) return null;
  return (
    <VStack gap={4}>
      {cells.length > 0 ? (
        <Grid columns={2} gap={3}>
          {cells.map((c) => {
            const wide = !c.locked && c.param.kind !== 'enum' && c.param.only === undefined && !(c.param.values !== undefined && c.param.values.length > 0);
            return (
              <GridSpan key={c.param.id} columns={wide ? 'full' : 1}>
                <Setting view={c} />
              </GridSpan>
            );
          })}
        </Grid>
      ) : null}
      {more.map((c) => {
        const fixed = c.param.only !== undefined && c.param.only.length < 2;
        return (
          <Switch
            key={c.param.id}
            label={c.param.label}
            description={c.param.hint}
            size="sm"
            value={c.value === true}
            isDisabled={fixed}
            disabledMessage={fixed ? onlyOne(c.param) : undefined}
            onChange={(on) => setParam(c.param.id, on)}
          />
        );
      })}
    </VStack>
  );
}
