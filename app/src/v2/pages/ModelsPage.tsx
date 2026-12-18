// Manage > Models and APIs. The team's list of models is the APIs' own list (Revana offers about 130 video and
// picture models): managers choose here which of them the team uses. One row per model, in two groups (Videos,
// Pictures), with a search, a filter by maker and by state, and a switch; several rows can be ticked and switched at
// once. A model's name opens its side panel: what it can do, its price, which settings editors may pick, and which
// API (with which of its keys) it runs on. Every change is saved at once; when the team server refuses one, its own
// sentence is shown and the page shows what is true. Prices are for managers only: no editor is ever sent one.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { Divider } from '@astryxdesign/core/Divider';
import { Drawer, DrawerHeader } from '@astryxdesign/core/Drawer';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Link } from '@astryxdesign/core/Link';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Switch } from '@astryxdesign/core/Switch';
import { pixel, proportional, Table, TableSelectionToolbar, useTableSelection, useTableSelectionState } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { Token } from '@astryxdesign/core/Token';
import { Tooltip } from '@astryxdesign/core/Tooltip';
import animation from '@material-symbols/svg-400/rounded/animation.svg?raw';
import edit from '@material-symbols/svg-400/rounded/edit.svg?raw';
import image from '@material-symbols/svg-400/rounded/image.svg?raw';
import linearScale from '@material-symbols/svg-400/rounded/linear_scale.svg?raw';
import movieEdit from '@material-symbols/svg-400/rounded/movie_edit.svg?raw';
import photoLibrary from '@material-symbols/svg-400/rounded/photo_library.svg?raw';
import voice from '@material-symbols/svg-400/rounded/record_voice_over.svg?raw';
import refresh from '@material-symbols/svg-400/rounded/refresh.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import textFields from '@material-symbols/svg-400/rounded/text_fields.svg?raw';
import zoomOut from '@material-symbols/svg-400/rounded/zoom_out_map.svg?raw';
import { manageKeys, providerName, sentenceOf } from '../../lib/manage';
import type { Key } from '../../lib/manage';
import {
  ABILITY_NAME,
  abilities,
  manageMadeWithAll,
  manageModels,
  manageModelsSeen,
  managePatchModel,
  manageRefreshModels,
  manageSetRoutes,
  manageSwitchModels,
  priceLine,
  settingChoices,
  usd,
  withAllowed,
} from '../../lib/manageModels';
import type { Ability, ManagedModel, ModelPrice, ModelSetting, RefreshInfo, SettingValue } from '../../lib/manageModels';
import { Sym } from '../../ui/Sym';
import { CostsMoneyMark, COSTS_MONEY, FlowOffAsk } from './FlowOffAsk';
import { useNav } from '../nav';
import { symIcon } from '../symIcon';

const RefreshIcon = symIcon(refresh);
const SearchIcon = symIcon(search);

/** The small mark of each thing a model can do. */
const ABILITY_ICON: Record<Ability, string> = {
  text: textFields,
  start: image,
  start_end: linearScale,
  references: photoLibrary,
  edit_video: movieEdit,
  edit_picture: edit,
  upscale: zoomOut,
  voice,
  motion: animation,
};

/** The states the list can be narrowed to. */
const SHOW = [
  { value: 'all', label: 'All' },
  { value: 'on', label: 'On' },
  { value: 'off', label: 'Off' },
  { value: 'new', label: 'New' },
  { value: 'cannot', label: 'Cannot be used' },
] as const;
type Show = (typeof SHOW)[number]['value'];

/** A model as a row of the table (the table wants rows it can read by any name). */
type Row = ManagedModel & Record<string, unknown>;

/** One key as the panel lists it under a model: its switch in this model's list, and the key's own state. */
interface KeyLine {
  id: string;
  label: string;
  /** Its switch for this model. */
  on: boolean;
  /** The key's own switch (the Keys page). */
  keyOn: boolean;
  running: number;
}

/**
 * A change to one model. `change` gets the model as it is when its turn comes (changes are sent one after the other,
 * so two quick clicks never undo each other) and sends the request; `said` is the toast for the model as saved.
 */
type Save = (id: string, change: (now: ManagedModel) => Promise<ManagedModel>, said: (saved: ManagedModel) => string) => Promise<void>;

/** A setting's value as people read it: "Auto", "On", "10s", "480p". */
function valueLabel(setting: ModelSetting, v: SettingValue): string {
  if (v === 'auto') return 'Auto';
  if (typeof v === 'boolean') return v ? 'On' : 'Off';
  return typeof v === 'number' && setting.unit ? `${v}${setting.unit}` : String(v);
}

/** "a", "a or b", "a, b or c". */
function orList(items: string[]): string {
  if (items.length < 2) return items.join('');
  return `${items.slice(0, -1).join(', ')} or ${items[items.length - 1]}`;
}

/** What a limit means, in words. */
function limitSentence(setting: ModelSetting, limit: SettingValue[] | undefined): string {
  if (limit === undefined) return 'No limit: editors can pick any of these.';
  if (setting.kind === 'bool' && limit.length === 1) return `Always ${limit[0] ? 'on' : 'off'}: editors cannot change it.`;
  const names = orList(limit.map((v) => valueLabel(setting, v)));
  return setting.id === 'resolution' ? `Editors can only make ${names}.` : `Editors can only pick ${names}.`;
}

/** The values a setting shows as checkboxes: its usual choices, then any other value the limit names. */
function shownValues(setting: ModelSetting, limit: SettingValue[] | undefined): SettingValue[] {
  const choices = settingChoices(setting);
  return [...choices, ...(limit ?? []).filter((v) => !choices.includes(v))];
}

/**
 * The API a model runs on: the one of the first key that is on in its list. With every key off it is still the API
 * of the first key in the list, so switching the last key off does not take the choice away.
 */
function apiOf(model: ManagedModel): string | null {
  return (model.routes.find((r) => r.enabled) ?? model.routes[0])?.provider ?? null;
}

/** The keys of `api` for this model: the ones in its list in their order, then the API's other keys (off). */
function keyLines(model: ManagedModel, keys: Key[], api: string): KeyLine[] {
  const lines: KeyLine[] = model.routes
    .filter((r) => r.provider === api)
    .map((r) => ({ id: r.account_id, label: r.label, on: r.enabled, keyOn: r.account_enabled, running: r.in_flight }));
  for (const k of keys) {
    if (k.provider === api && !lines.some((l) => l.id === k.id)) {
      lines.push({ id: k.id, label: k.label, on: false, keyOn: k.enabled, running: k.in_flight });
    }
  }
  return lines;
}

/** The keys that really serve the model: on in its list and on by themselves. */
function serving(model: ManagedModel) {
  return model.routes.filter((r) => r.enabled && r.account_enabled);
}

/** Why a model cannot be switched on; null when it can. */
function blocked(model: ManagedModel): string | null {
  if (model.unusable !== null) return 'This model cannot be used yet.';
  if (!model.offered) return 'This model is no longer offered.';
  return null;
}

/** A price tier's name in plain words: "720p with sound", "Every setting". */
function tierName(tier: string): string {
  if (tier === '*') return 'Every setting';
  if (tier === 'standard') return 'Standard';
  return tier.replace('+audio', ' with sound').replace('+voice', ' and voice').replace('+', ' ');
}

/** "3 minutes ago", "2 hours ago", "on 24 November". */
function ago(at: number, now: number): string {
  const s = Math.max(0, Math.floor(now / 1000) - at);
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} ${Math.floor(s / 60) === 1 ? 'minute' : 'minutes'} ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} ${Math.floor(s / 3600) === 1 ? 'hour' : 'hours'} ago`;
  return `on ${new Date(at * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}`;
}

/** What a reading of the list changed, in a few words: "3 new, 1 no longer offered, 12 prices changed". */
function changes(r: RefreshInfo): string {
  const s = r.summary;
  if (s.error) return s.error;
  const parts = [
    s.added ? `${s.added} new` : '',
    s.gone ? `${s.gone} no longer offered` : '',
    s.back ? `${s.back} offered again` : '',
    s.changed ? `${s.changed} changed` : '',
    s.prices ? `${s.prices} ${s.prices === 1 ? 'price' : 'prices'} changed` : '',
  ].filter((p) => p !== '');
  const said = parts.length === 0 ? 'nothing changed' : parts.join(', ');
  const failed = s.failed && s.failed.length > 0 ? ` The list of ${s.failed.join(', ')} could not be read.` : '';
  return `${said}.${failed}`;
}

/** One setting: its values as checkboxes. A value without a tick is taken away from editors. */
function SettingLimit({ model, setting, save }: { model: ManagedModel; setting: ModelSetting; save: Save }) {
  const limit: SettingValue[] | undefined = model.allowed[setting.id];
  const shown = shownValues(setting, limit);
  const isOn = (v: SettingValue) => limit === undefined || limit.includes(v);
  const onCount = shown.filter(isOn).length;

  const toggle = (value: SettingValue, on: boolean) =>
    save(
      model.id,
      (now) => {
        const nowLimit: SettingValue[] | undefined = now.allowed[setting.id];
        const next = shownValues(setting, nowLimit).filter((v) => (v === value ? on : nowLimit === undefined || nowLimit.includes(v)));
        // every usual choice ticked is the same as no limit
        const lifted = settingChoices(setting).every((c) => next.includes(c));
        return managePatchModel(now.id, { allowed: withAllowed(now.allowed, setting.id, lifted ? null : next) });
      },
      (saved) => {
        const savedLimit: SettingValue[] | undefined = saved.allowed[setting.id];
        if (savedLimit === undefined) return `Saved. ${setting.label} has no limit now.`;
        const words = limitSentence(setting, savedLimit);
        return `Saved. ${setting.label}: ${words.charAt(0).toLowerCase()}${words.slice(1)}`;
      },
    );

  return (
    <VStack gap={2}>
      <Text weight="semibold">{setting.label}</Text>
      <HStack gap={4} wrap="wrap">
        {shown.map((v) => (
          <CheckboxInput
            key={String(v)}
            label={valueLabel(setting, v)}
            size="sm"
            value={isOn(v)}
            isDisabled={isOn(v) && onCount === 1}
            disabledMessage="At least one value must stay allowed."
            changeAction={(on) => toggle(v, on)}
          />
        ))}
      </HStack>
      <Text type="supporting" color="secondary">
        {limitSentence(setting, limit)}
      </Text>
    </VStack>
  );
}

/** Which API the model runs on, and which of that API's keys take its jobs. */
function ApiAndKeys({ model, keys, save }: { model: ManagedModel; keys: Key[]; save: Save }) {
  const go = useNav((s) => s.go);
  const api = apiOf(model);
  // every API that has a key; the model's own keys count even when the list of keys could not be read
  const apis = [...new Set([...keys.map((k) => k.provider), ...model.routes.map((r) => r.provider)])].sort();
  const lines = api === null ? [] : keyLines(model, keys, api);
  const on = serving(model).length;
  const elsewhere = model.routes.filter((r) => r.enabled && r.provider !== api).length;

  const pickApi = (next: string | null) => {
    if (next === null || next === api) return undefined;
    // a new API starts with all its keys on; the keys of the old one leave the list (the server keeps them, off)
    return save(
      model.id,
      (now) => manageSetRoutes(now.id, keyLines(now, keys, next).map((l) => ({ account_id: l.id, enabled: true }))),
      (saved) => `Saved. ${saved.label} now runs on ${providerName(next)}.`,
    );
  };
  const switchKey = (line: KeyLine, isOn: boolean) =>
    save(
      model.id,
      (now) => {
        const nowApi = apiOf(now);
        if (nowApi === null) return Promise.resolve(now);
        const list = keyLines(now, keys, nowApi).map((l) => ({ account_id: l.id, enabled: l.id === line.id ? isOn : l.on }));
        return manageSetRoutes(now.id, list);
      },
      (saved) => `Saved. ${line.label} is ${isOn ? 'on' : 'off'} for ${saved.label}.`,
    );

  if (apis.length === 0) {
    return (
      <EmptyState
        isCompact
        title="No API has a key yet"
        description="Add the key of an API first. Then choose here which API this model runs on."
        actions={<Button label="Go to Keys" onClick={() => go('keys')} />}
      />
    );
  }

  return (
    <VStack gap={4}>
      <Selector
        label="API"
        description="Only APIs that have a key are listed."
        placeholder="Choose an API"
        options={apis.map((p) => ({ value: p, label: providerName(p) }))}
        value={api ?? undefined}
        changeAction={pickApi}
        width={280}
      />
      {api === null ? (
        <Text type="supporting" color="secondary">
          Editors cannot use this model until it has an API with a key that is on.
        </Text>
      ) : (
        <VStack gap={3}>
          <Text weight="semibold">{`Keys of ${providerName(api)}`}</Text>
          {lines.map((line) => (
            <Switch
              key={line.id}
              label={line.label}
              description={
                !line.keyOn
                  ? 'This key is switched off on the Keys page.'
                  : line.running === 0
                    ? 'Nothing running on it now'
                    : `${line.running} ${line.running === 1 ? 'job' : 'jobs'} running on it now`
              }
              labelPosition="start"
              labelSpacing="spread"
              value={line.on}
              changeAction={(isOn) => switchKey(line, isOn)}
            />
          ))}
          <HStack gap={2} vAlign="center">
            <StatusDot variant={on === 0 ? 'warning' : 'success'} label={on === 0 ? 'No key is on' : 'Keys are on'} />
            <StackItem size="fill">
              <Text type="supporting" color="secondary">
                {on === 0
                  ? 'No key is on, so editors do not see this model.'
                  : on === 1
                    ? 'One key is on: every job of this model goes to it.'
                    : `The load is spread over the ${on} keys that are on: each new job goes to the key with the fewest jobs running.`}
              </Text>
            </StackItem>
          </HStack>
          {elsewhere > 0 ? (
            <Text type="supporting" color="secondary">
              {`${elsewhere === 1 ? 'A key' : `${elsewhere} keys`} of another API ${elsewhere === 1 ? 'is' : 'are'} also on for this model. A change here leaves only the keys of ${providerName(api)} on.`}
            </Text>
          ) : null}
        </VStack>
      )}
    </VStack>
  );
}

/** The small marks of what a model can do, each with its name on hover. */
function Marks({ model }: { model: ManagedModel }) {
  const can = abilities(model);
  if (can.length === 0) return <Text color="secondary">-</Text>;
  return (
    <HStack gap={2} vAlign="center">
      {can.map((a) => (
        <Tooltip key={a} content={ABILITY_NAME[a]} hasHoverIndication={false}>
          <Sym svg={ABILITY_ICON[a]} size={18} className="text-secondary" title={ABILITY_NAME[a]} />
        </Tooltip>
      ))}
    </HStack>
  );
}

/** A model's price on one API, tier by tier. */
function PriceList({ price }: { price: ModelPrice }) {
  const each = price.unit === 'per_image' ? 'a picture' : 'a second';
  const tiers = Object.entries(price.rates).sort((a, b) => a[1] - b[1]);
  const input = Object.entries(price.input).sort((a, b) => a[1] - b[1]);
  return (
    <VStack gap={2}>
      <HStack gap={2} vAlign="center">
        <Text weight="semibold">{`On ${providerName(price.provider)}`}</Text>
        {price.offered ? null : <Token label="No longer offered" size="sm" color="orange" />}
      </HStack>
      <MetadataList label={{ position: 'start', width: 200 }}>
        {tiers.map(([tier, n]) => (
          <MetadataListItem key={tier} label={tierName(tier)}>{`${usd(n)} ${each}`}</MetadataListItem>
        ))}
        {input.map(([tier, n]) => (
          <MetadataListItem key={`in-${tier}`} label={`${tier}, with a video put in`}>{`${usd(n)} a second`}</MetadataListItem>
        ))}
      </MetadataList>
      <Text type="supporting" color="secondary">
        {price.from_list
          ? 'These are the list prices this API gives your account. They are read again with every refresh. Some requests cost more (a video put in is counted too).'
          : 'A price set on the team server.'}
      </Text>
    </VStack>
  );
}

/** Everything about one model, in the side panel. */
/** The name of the API a model runs on, for the choice beside "Google Flow". */
function apiName(model: ManagedModel): string {
  const api = apiOf(model);
  return api === null ? 'Its API' : providerName(api);
}

/** Asks before a model goes from Google Flow back to the paid API; `go` does it. */
type AskOff = (models: ManagedModel[], offLabel: string, go: () => unknown) => void;

/**
 * Where one model is made: its API, or Google Flow. Only a model Google Flow can make has the choice. Beside it, a
 * small orange mark while the model is switched on and made with the paid API although Google Flow could make it.
 * Going from Google Flow to the API asks first (it is going to cost more).
 */
function MadeWith({ model, flowOn, save, askOff, width, isLabelHidden }: { model: ManagedModel; flowOn: boolean; save: Save; askOff: AskOff; width: number; isLabelHidden?: boolean }) {
  const set = (to: 'flow' | 'api') =>
    save(
      model.id,
      (now) => managePatchModel(now.id, { made_with: to }),
      (saved) =>
        saved.made_with === 'flow'
          ? saved.on_flow
            ? `Saved. ${saved.label} is made with Google Flow now, on each person's laptop with the company's Google account.${!model.enabled && saved.enabled ? ' It was switched on too.' : ''}`
            : `Saved. ${saved.label} is set to Google Flow, but Google Flow is switched off for the team: it is made with ${apiName(saved)} until it is on.`
          : `Saved. ${saved.label} is made with ${apiName(saved)} again. Every take of it costs money now.`,
    );
  return (
    <HStack gap={2} vAlign="center">
    <Selector
      label={`Where ${model.label} is made`}
      isLabelHidden={isLabelHidden ?? true}
      size="sm"
      width={width}
      options={[
        { value: 'api', label: apiName(model) },
        { value: 'flow', label: 'Google Flow' },
      ]}
      value={model.made_with}
      // setting it back to the API is always possible; Google Flow only while the team's option is on
      isDisabled={!flowOn && model.made_with !== 'flow'}
      disabledMessage="Switch Google Flow on first, on the Keys page."
      changeAction={(v) => {
        if (v === 'flow') return model.made_with === 'flow' ? undefined : set('flow');
        if (model.made_with !== 'flow') return undefined;
        // it is made with Google Flow now and would cost money on the API: asked first
        if (model.on_flow) return askOff([model], 'Use the paid API', () => set('api'));
        return set('api');
      }}
    />
      {model.enabled && !model.on_flow ? (
        <Tooltip content={COSTS_MONEY} hasHoverIndication={false}>
          <CostsMoneyMark />
        </Tooltip>
      ) : null}
    </HStack>
  );
}

function Details({ model, keys, save, flowOn, askOff }: { model: ManagedModel; keys: Key[]; save: Save; flowOn: boolean; askOff: AskOff }) {
  const limitable = model.manifest.params.filter((p) => settingChoices(p).length > 1);
  const can = abilities(model);
  const stop = blocked(model);
  return (
    <VStack gap={6}>
      {model.unusable !== null ? <Banner status="warning" title="Cannot be used yet" description={model.unusable} collapsible={false} /> : null}
      {!model.offered ? (
        <Banner status="warning" title="No longer offered" description="The API does not list this model any more. It stays here and nothing is erased; nobody can make with it." collapsible={false} />
      ) : null}
      <Switch
        label="Available to the team"
        description={model.enabled ? 'Editors who have a key for it can pick this model.' : 'Off: no editor is offered this model.'}
        labelPosition="start"
        labelSpacing="spread"
        value={model.enabled}
        isDisabled={stop !== null && !model.enabled}
        disabledMessage={stop ?? undefined}
        changeAction={(isOn) =>
          save(
            model.id,
            (now) => managePatchModel(now.id, { enabled: isOn }),
            (saved) => (saved.enabled ? `Saved. Editors can use ${saved.label} now.` : `Saved. ${saved.label} is switched off for everyone.`),
          )
        }
      />
      <Divider />
      <VStack gap={3}>
        <Heading level={3}>What it can do</Heading>
        {can.length === 0 ? (
          <Text color="secondary">Nothing the Make form can send yet.</Text>
        ) : (
          can.map((a) => (
            <HStack key={a} gap={2} vAlign="center">
              <Sym svg={ABILITY_ICON[a]} size={18} className="text-secondary" />
              <Text>{ABILITY_NAME[a]}</Text>
            </HStack>
          ))
        )}
        {model.left_out.map((why) => (
          <Text key={why} type="supporting" color="secondary">
            {why}
          </Text>
        ))}
      </VStack>
      {model.flow ? (
        <>
          <Divider />
          <VStack gap={3}>
            <VStack gap={1}>
              <Heading level={3}>Made with</Heading>
              <Text type="supporting" color="secondary">
                {`Google Flow can make this model as ${model.flow.name}: in each person's own Chrome, with the company's Google account, at no cost in dollars.`}
              </Text>
            </VStack>
            <MadeWith model={model} flowOn={flowOn} save={save} askOff={askOff} width={260} />
            {model.flow.note !== '' ? (
              <Text type="supporting" color="secondary">
                {model.flow.note}
              </Text>
            ) : null}
            {model.flow.costs_credits && model.flow.needs_allow_credits === false ? (
              // Veo 3.1 - Lite [Lower Priority]: it runs without being asked, and is not free although Flow says 0
              <Text type="supporting" color="secondary">
                {`${model.flow.name} uses a few credits of the company's Google account for each video (about 5 to 10), although Google Flow's own panel shows 0. It is the only Veo the app uses on Google Flow.`}
              </Text>
            ) : model.flow.costs_credits ? (
              <Text type="supporting" color="secondary">
                {`${model.flow.name} uses the credits of the company's Google account. Choosing Google Flow here allows that for every take of this model.`}
              </Text>
            ) : null}
            {model.on_flow ? (
              <Text type="supporting" color="secondary">
                While it is made with Google Flow, editors pick from the settings Google Flow offers. The allowed settings and the keys below belong to its API and are not used.
              </Text>
            ) : null}
          </VStack>
        </>
      ) : null}
      <Divider />
      <VStack gap={4}>
        <Heading level={3}>Price</Heading>
        {model.prices.length === 0 ? <Text color="secondary">No API has a price for this model.</Text> : (
          // the API the model runs on comes first
          [...model.prices]
            .sort((x, y) => Number(y.provider === apiOf(model)) - Number(x.provider === apiOf(model)))
            .map((p) => <PriceList key={p.provider} price={p} />)
        )}
      </VStack>
      <Divider />
      <VStack gap={4}>
        <VStack gap={1}>
          <Heading level={3}>Allowed settings</Heading>
          <Text type="supporting" color="secondary">
            Take a tick away and editors can no longer pick that value. All ticked means no limit.
          </Text>
        </VStack>
        {limitable.length === 0 ? (
          <Text color="secondary">This model has no setting with a list of values.</Text>
        ) : (
          limitable.map((p) => <SettingLimit key={p.id} model={model} setting={p} save={save} />)
        )}
      </VStack>
      <Divider />
      <VStack gap={4}>
        <VStack gap={1}>
          <Heading level={3}>API and keys</Heading>
          <Text type="supporting" color="secondary">
            A model runs on one API. Its jobs go to the keys of that API that are switched on.
          </Text>
        </VStack>
        <ApiAndKeys model={model} keys={keys} save={save} />
      </VStack>
    </VStack>
  );
}

export function ModelsPage() {
  const [models, setModels] = useState<ManagedModel[] | null>(null);
  const [keys, setKeys] = useState<Key[]>([]);
  const [lastRead, setLastRead] = useState<RefreshInfo | null>(null);
  // the team's Google Flow option (the Keys page) is on
  const [flowOn, setFlowOn] = useState(false);
  const [seenAt, setSeenAt] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [kind, setKind] = useState<'video' | 'image'>('video');
  const [words, setWords] = useState('');
  const [maker, setMaker] = useState<string | null>(null);
  const [show, setShow] = useState<Show>('all');
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [openId, setOpenId] = useState<string | null>(null);
  const [isOpen, setIsOpen] = useState(false);
  const showToast = useToast();
  // the models as the server last said them, known at once (the state follows at the next render), and the changes
  // that wait their turn
  const latest = useRef<ManagedModel[] | null>(null);
  const queue = useRef<Promise<void>>(Promise.resolve());

  const put = useCallback((list: ManagedModel[]) => {
    latest.current = list;
    setModels(list);
  }, []);

  const load = useCallback(async () => {
    try {
      const got = await manageModels();
      put(got.models);
      setLastRead(got.refresh);
      setFlowOn(got.flow_on);
      // what is New stays marked for the whole visit: the mark is taken from the first reading
      setSeenAt((have) => (have === null ? (got.seen_at ?? 0) : have));
      setProblem(null);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not load the models. Try again.'));
    }
    // the keys only add the APIs a model does not run on yet; the page works without them
    manageKeys().then((k) => setKeys(k.keys), () => {});
  }, [put]);
  useEffect(() => {
    void load();
  }, [load]);

  // "New" means: arrived since this manager last looked. Leaving the page is "I have looked" (a page that was only
  // on screen for a moment does not count).
  useEffect(() => {
    const since = Date.now();
    return () => {
      if (Date.now() - since > 1500) manageModelsSeen().catch(() => {});
    };
  }, []);

  const save: Save = (id, change, said) => {
    const turn = queue.current.then(async () => {
      const now = latest.current?.find((m) => m.id === id);
      if (!now) return;
      try {
        const saved = await change(now);
        put((latest.current ?? []).map((m) => (m.id === saved.id ? saved : m)));
        showToast({ body: said(saved), uniqueID: 'model-saved' });
      } catch (e) {
        showToast({ body: sentenceOf(e, 'Could not save the change. Try again.'), type: 'error', uniqueID: 'model-refused' });
        // show what is true on the server, not what was clicked
        await load();
      }
    });
    queue.current = turn;
    return turn;
  };

  const readAgain = async () => {
    try {
      const got = await manageRefreshModels();
      await load();
      if (got.refresh) showToast({ body: `The list was read: ${changes(got.refresh)}`, type: got.refresh.ok ? undefined : 'error', uniqueID: 'models-read' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not read the list. Try again.'), type: 'error', uniqueID: 'models-read' });
    }
  };

  // the models the one switch covers (Omni 1.1 Flash, the Nano Banana models and Veo 3.1, as far as the team's list
  // has them). The switch is on only when each of them is set to Google Flow AND switched on: a model that is off is
  // offered to nobody, so pressing the switch also switches them on.
  const inSwitch = (models ?? []).filter((m) => m.flow?.in_switch === true);
  const allOnFlow = inSwitch.length > 0 && inSwitch.every((m) => m.made_with === 'flow' && m.enabled);
  const setButOff = inSwitch.filter((m) => m.made_with === 'flow' && !m.enabled);
  // while Google Flow is off for the team: the models that keep their setting and are made with their API until it is on
  const waiting = inSwitch.filter((m) => m.made_with === 'flow').length;
  // the warning before Google Flow is switched off for some models (it is going to cost more)
  const [offAsk, setOffAsk] = useState<{ models: ManagedModel[]; offLabel: string; go: () => unknown } | null>(null);
  const askOff: AskOff = (list, offLabel, go) => setOffAsk({ models: list, offLabel, go });
  const makeAllWithFlow = async (on: boolean) => {
    try {
      const got = await manageMadeWithAll(on);
      await load();
      const n = got.changed.length;
      const woke = got.switched_on.length;
      const also = woke === 0 ? '' : ` ${woke === 1 ? '1 model was' : `${woke} models were`} switched on too.`;
      showToast({
        body: on
          ? n === 0 && woke === 0
            ? 'Nothing changed: they were set so already.'
            : n === 0
              ? `${woke === 1 ? '1 model was' : `${woke} models were`} switched on: the team can pick ${woke === 1 ? 'it' : 'them'} in a project now.`
              : `${n} ${n === 1 ? 'model is' : 'models are'} made with Google Flow now, with the company's Google account.${also}`
          : n === 0
            ? 'Nothing changed: they were set so already.'
            : `${n} ${n === 1 ? 'model is' : 'models are'} made with ${n === 1 ? 'its' : 'their'} API again. Every take of ${n === 1 ? 'it' : 'them'} costs money now.`,
        uniqueID: 'models-flow',
      });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not change it. Try again.'), type: 'error', uniqueID: 'models-flow' });
      await load();
    }
  };

  const isNew = useCallback((m: ManagedModel) => m.source === 'catalogue' && seenAt !== null && m.arrived_at > seenAt, [seenAt]);

  const all = models ?? [];
  const ofKind = useMemo(() => all.filter((m) => (kind === 'image' ? m.kind === 'image' : m.kind !== 'image')), [all, kind]);
  const makers = useMemo(() => [...new Set(ofKind.map((m) => m.maker).filter((x) => x !== ''))].sort(), [ofKind]);
  const rows = useMemo(() => {
    const q = words.trim().toLowerCase();
    return ofKind.filter((m) => {
      if (q !== '' && !`${m.label} ${m.id} ${m.maker}`.toLowerCase().includes(q)) return false;
      if (maker !== null && m.maker !== maker) return false;
      if (show === 'on') return m.enabled;
      if (show === 'off') return !m.enabled && m.unusable === null && m.offered;
      if (show === 'new') return isNew(m);
      if (show === 'cannot') return m.unusable !== null || !m.offered;
      return true;
    });
  }, [ofKind, words, maker, show, isNew]);

  const { selectionConfig, selectionState } = useTableSelectionState({ data: rows as Row[], idKey: 'id', selectedKeys: selected, setSelectedKeys: setSelected });
  const selection = useTableSelection({ ...selectionConfig, getRowLabel: (m: Row) => m.label });

  const switchMany = async (on: boolean) => {
    const ids = rows.filter((m) => selected.has(m.id)).map((m) => m.id);
    if (ids.length === 0) return;
    try {
      const got = await manageSwitchModels(ids, on);
      await load();
      setSelected(new Set());
      const n = got.changed.length;
      const done = n === 0 ? `Nothing changed: ${on ? 'they were on already' : 'they were off already'}.` : `${n} ${n === 1 ? 'model' : 'models'} switched ${on ? 'on' : 'off'}.`;
      const not = got.skipped.length === 0 ? '' : ` ${got.skipped.length} could not be switched on: ${got.skipped[0].why}`;
      showToast({ body: `${done}${not}`, uniqueID: 'models-switched' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Could not switch the models. Try again.'), type: 'error', uniqueID: 'models-switched' });
      await load();
    }
  };

  const open = (m: ManagedModel) => {
    setOpenId(m.id);
    setIsOpen(true);
  };
  const detail = openId === null ? null : (all.find((m) => m.id === openId) ?? null);

  const count = (k: 'video' | 'image') => all.filter((m) => (k === 'image' ? m.kind === 'image' : m.kind !== 'image')).length;
  const onCount = ofKind.filter((m) => m.enabled).length;
  const filtered = words.trim() !== '' || maker !== null || show !== 'all';
  const now = Date.now();

  // The widths are counted for a window 1440 wide: the name and the keys share what the fixed columns leave.
  const columns: TableColumn<Row>[] = [
    {
      key: 'name',
      header: 'Model',
      width: proportional(2),
      renderCell: (m) => (
        <VStack gap={0}>
          <HStack gap={2} vAlign="center">
            <Link color="primary" weight="semibold" onClick={() => open(m)}>
              {m.label}
            </Link>
            {isNew(m) ? <Token label="New" size="sm" color="green" /> : null}
          </HStack>
          {m.unusable !== null ? (
            <Text type="supporting" color="secondary">
              Cannot be used yet
            </Text>
          ) : !m.offered ? (
            <Text type="supporting" color="secondary">
              No longer offered
            </Text>
          ) : null}
        </VStack>
      ),
    },
    { key: 'maker', header: 'Maker', width: pixel(170), renderCell: (m) => <Text color="secondary">{m.maker === '' ? '-' : m.maker}</Text> },
    { key: 'can', header: 'Can do', width: pixel(150), renderCell: (m) => <Marks model={m} /> },
    // made with Google Flow, a model costs nothing in dollars (its API's price is in its side panel)
    { key: 'price', header: 'Price', width: pixel(190), renderCell: (m) => (m.on_flow ? <Text color="secondary">No cost in dollars</Text> : <Text>{priceLine(m) ?? '-'}</Text>) },
    {
      key: 'keys',
      header: 'Made with',
      width: proportional(1),
      renderCell: (m) => {
        // a model Google Flow can make has the choice: its API or Google Flow
        if (m.flow) return <MadeWith model={m} flowOn={flowOn} save={save} askOff={askOff} width={170} />;
        const api = apiOf(m);
        const n = serving(m).length;
        return <Text color="secondary">{api === null || n === 0 ? 'No key' : `${providerName(api)}, ${n === 1 ? '1 key' : `${n} keys`}`}</Text>;
      },
    },
    {
      key: 'on',
      header: 'On',
      width: pixel(84),
      renderCell: (m) => {
        const stop = blocked(m);
        return (
          <Switch
            label={`${m.label} is available to the team`}
            isLabelHidden
            size="sm"
            value={m.enabled}
            isDisabled={stop !== null && !m.enabled}
            disabledMessage={stop ?? undefined}
            changeAction={(isOn) =>
              save(
                m.id,
                (cur) => managePatchModel(cur.id, { enabled: isOn }),
                (saved) => (saved.enabled ? `Saved. Editors can use ${saved.label} now.` : `Saved. ${saved.label} is switched off for everyone.`),
              )
            }
          />
        );
      },
    },
  ];

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={4}>
            <HStack gap={4} vAlign="center">
              <StackItem size="fill">
                <VStack gap={1}>
                  <Heading level={1}>Models and APIs</Heading>
                  <Text color="secondary">Choose which models the team uses. A new model arrives switched off. Every change is saved at once.</Text>
                </VStack>
              </StackItem>
              <VStack gap={1} hAlign="end">
                <Button label="Refresh the list" icon={<Icon icon={RefreshIcon} />} clickAction={readAgain} />
                <Text type="supporting" color="secondary">
                  {lastRead === null ? 'The list was not read yet.' : `Read ${ago(lastRead.at, now)}: ${changes(lastRead)}`}
                </Text>
              </VStack>
            </HStack>
            <HStack gap={3} vAlign="center" wrap="wrap">
              <SegmentedControl
                label="Videos or pictures"
                value={kind}
                onChange={(v) => {
                  setKind(v === 'image' ? 'image' : 'video');
                  setMaker(null);
                  setSelected(new Set());
                }}
              >
                <SegmentedControlItem value="video" label={`Videos (${count('video')})`} />
                <SegmentedControlItem value="image" label={`Pictures (${count('image')})`} />
              </SegmentedControl>
              <TextInput label="Search by name" isLabelHidden placeholder="Search by name" value={words} onChange={setWords} startIcon={SearchIcon} hasClear width={240} />
              <Selector
                label="Maker"
                isLabelHidden
                placeholder="Maker"
                hasClear
                hasSearch
                options={makers.map((x) => ({ value: x, label: x }))}
                value={maker}
                onChange={setMaker}
                width={190}
              />
              <SegmentedControl label="Which models to show" value={show} onChange={(v) => setShow((SHOW.find((s) => s.value === v)?.value ?? 'all') as Show)}>
                {SHOW.map((s) => (
                  <SegmentedControlItem key={s.value} value={s.value} label={s.label} />
                ))}
              </SegmentedControl>
            </HStack>
            {inSwitch.length > 0 ? (
              <Switch
                label="Make Omni, Nano Banana and Veo 3.1 with Google Flow"
                description={
                  flowOn
                    ? `Sets ${inSwitch.map((m) => m.label).join(', ')} to be made in each person's own Chrome, with the company's Google account, at no cost in dollars, and switches them on for the team. Veo 3.1 is always made as Veo 3.1 - Lite [Lower Priority] there. Every other model stays on its API.${
                        setButOff.length > 0 ? ` ${setButOff.length === 1 ? '1 of them is' : `${setButOff.length} of them are`} set to Google Flow but switched off: press the switch to switch ${setButOff.length === 1 ? 'it' : 'them'} on.` : ''
                      }`
                    : `Google Flow is switched off for the team, so every model is made with its API now. Switch it on first, on the Keys page.${
                        waiting > 0 ? ` ${waiting === 1 ? '1 model is' : `${waiting} models are`} still set to Google Flow and will be made with it again then.` : ''
                      }`
                }
                // what is true: with Google Flow off for the team nothing is made with it, whatever the models are set to
                value={flowOn && allOnFlow}
                isDisabled={!flowOn}
                disabledMessage="Switch Google Flow on first, on the Keys page."
                changeAction={(isOn) => {
                  if (isOn) return makeAllWithFlow(true);
                  // off: the models that are made with Google Flow now go back to the paid API. Asked first.
                  const back = inSwitch.filter((m) => m.on_flow);
                  if (back.length === 0) return makeAllWithFlow(false);
                  return askOff(back, 'Switch off', () => makeAllWithFlow(false));
                }}
              />
            ) : null}
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {problem ? (
            <EmptyState title="Could not load the models" description={problem} actions={<Button label="Try again" variant="primary" onClick={() => void load()} />} />
          ) : models === null ? (
            <VStack gap={3}>
              {[0, 1, 2, 3, 4, 5].map((i) => (
                <Skeleton key={i} height={44} index={i} />
              ))}
            </VStack>
          ) : all.length === 0 ? (
            <EmptyState title="No models yet" description="Add the key of an API under Keys. Its models are listed here then." actions={<Button label="Read again" onClick={() => void load()} />} />
          ) : (
            <VStack gap={3}>
              <HStack gap={3} vAlign="center">
                <Text type="supporting" color="secondary">
                  {filtered
                    ? `${rows.length} of ${ofKind.length} ${kind === 'image' ? 'picture' : 'video'} models shown. ${onCount} switched on.`
                    : `${ofKind.length} ${kind === 'image' ? 'picture' : 'video'} models. ${onCount} switched on.`}
                </Text>
                {filtered ? (
                  <Link
                    onClick={() => {
                      setWords('');
                      setMaker(null);
                      setShow('all');
                    }}
                  >
                    Show all
                  </Link>
                ) : null}
              </HStack>
              {selectionState.hasSelection ? (
                <TableSelectionToolbar
                  selection={selectionState}
                  label="Switch the ticked models"
                  clearLabel="Untick all"
                  renderSelectionLabel={(n) => `${n} ticked`}
                  startContent={
                    <HStack gap={2}>
                      <Button label="Switch on" size="sm" variant="primary" clickAction={() => switchMany(true)} />
                      <Button label="Switch off" size="sm" clickAction={() => switchMany(false)} />
                    </HStack>
                  }
                />
              ) : null}
              <Table
                data={rows as Row[]}
                columns={columns}
                idKey="id"
                hasHover
                density="compact"
                plugins={{ selection }}
                emptyState={<EmptyState isCompact title="No model matches" description="Change the search or the filters." />}
              />
            </VStack>
          )}
          {offAsk ? (
            <FlowOffAsk
              models={offAsk.models}
              offLabel={offAsk.offLabel}
              onKeep={() => setOffAsk(null)}
              onOff={() => {
                const go = offAsk.go;
                setOffAsk(null);
                void go();
              }}
            />
          ) : null}
          <Drawer isOpen={isOpen} onOpenChange={setIsOpen} label="Everything about this model" width={600}>
            {detail ? (
              <Layout
                header={
                  <DrawerHeader
                    title={detail.label}
                    subtitle={`${detail.maker === '' ? '' : `${detail.maker} · `}${detail.kind === 'image' ? 'Picture model' : 'Video model'}`}
                    onOpenChange={setIsOpen}
                  />
                }
                content={
                  <LayoutContent>
                    <Details key={detail.id} model={detail} keys={keys} save={save} flowOn={flowOn} askOff={askOff} />
                  </LayoutContent>
                }
              />
            ) : null}
          </Drawer>
        </LayoutContent>
      }
    />
  );
}
