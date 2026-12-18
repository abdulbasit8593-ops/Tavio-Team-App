// The manager's Models page: every model with its switch, the managers' limit on its settings and the keys that serve
// it. The types are the server's JSON as the app core passes it on (`GET /v1/manage/models`, `PATCH
// /v1/manage/models/{id}`, `PUT /v1/manage/models/{id}/routes`). Only managers and admins ever call these commands;
// the app core refuses anyone else ("Only managers can do this.") without asking the server. An error is the server's
// own sentence (a string).
import { invoke } from './invoke';

/** A setting's value as it travels in JSON. */
export type SettingValue = string | number | boolean;

/** One setting of a model, as its manifest describes it (the whole manifest, not cut down to the limit). */
export interface ModelSetting {
  id: string;
  label: string;
  /** "enum": one of `options`. "int": a whole number from `min` to `max`. "int_or_auto": the same, or "auto". "bool". */
  kind: string;
  default: SettingValue;
  min?: number | null;
  max?: number | null;
  options: string[];
  /** The values a number setting offers as quick choices. */
  presets: SettingValue[];
  /** A number that can only be one of these (5 or 10 seconds and nothing between); absent: any from `min` to `max`. */
  values?: SettingValue[] | null;
  unit?: string | null;
  hint?: string | null;
  /** The ways of making that fix this setting, and the value they fix it to. */
  lock?: { modes: string[]; value: SettingValue; hint: string } | null;
}

/** One way of making a model has (`text`, `refs`, `frames`, `edit`), with the files it takes. */
export interface ModelMode {
  id: string;
  tab: string;
  inputs: string[];
  required: string[];
  /** The words on its button when the usual ones do not fit ("Upscale a video"). */
  label?: string | null;
}

/** A kind of file a way of making takes. */
export interface ModelInput {
  role: string;
  /** "image", "video" or "audio". */
  kind: string;
  max: number;
  label: string;
}

/** A model's manifest; the Models page reads its settings. */
export interface ManagedManifest {
  id: string;
  name: string;
  /** "video" or "image". */
  kind: string;
  prompt_max_chars: number;
  modes: ModelMode[];
  inputs: ModelInput[];
  params: ModelSetting[];
}

/** A model's price on one API. Managers only: no editor is ever sent one. */
export interface ModelPrice {
  provider: string;
  /** "per_second" (a video) or "per_image" (a picture). */
  unit: string;
  /** US dollars by the API's own tier names ("720p", "720p+audio", "high"); "*" is one price for every setting. */
  rates: Record<string, number>;
  /** US dollars a second when the request brings a video, by size. */
  input: Record<string, number>;
  /** The API still offers the model. */
  offered: boolean;
  /** The price comes from the API's own list (read again at every refresh), not typed by hand. */
  from_list: boolean;
}

/** What one reading of the APIs' own lists of models found. */
export interface RefreshSummary {
  keys?: number;
  read?: number;
  failed?: string[];
  total?: number;
  added?: number;
  gone?: number;
  back?: number;
  changed?: number;
  prices?: number;
  cannot?: number;
  other_kinds?: number;
  error?: string;
}

export interface RefreshInfo {
  /** Seconds since 1970. */
  at: number;
  ok: boolean;
  summary: RefreshSummary;
}

/** One key in a model's list of keys. */
export interface ModelRoute {
  account_id: string;
  provider: string;
  label: string;
  /** Its switch in this model's list. */
  enabled: boolean;
  /** The key's own switch (the Keys page). A key serves the model only while both switches are on. */
  account_enabled: boolean;
  /** Its place in the list, 0 first. Requests go to the key with the fewest in hand; the place breaks ties. */
  priority: number;
  /** What the key has in hand, for every model: requests queued for it, being sent and being made. */
  in_flight: number;
}

/** The managers' limit: `{"<setting id>": [allowed values]}`. A setting that is absent allows everything. */
export type Allowed = Record<string, SettingValue[]>;

export interface ManagedModel {
  id: string;
  /** The name everyone sees. */
  label: string;
  /** The type of generation: "video" or "image". */
  kind: string;
  /** Off: nobody is offered the model and new requests for it are refused. */
  enabled: boolean;
  allowed: Allowed;
  manifest: ManagedManifest;
  /** In order. A key that was taken off the list stays in it, switched off, after the others. */
  routes: ModelRoute[];
  /** Who made the model ("Google"); empty when not known. */
  maker: string;
  /** "builtin" (the app describes it itself) or "catalogue" (made from an API's own list). */
  source: string;
  /** Why the model cannot be used yet; null when it can. */
  unusable: string | null;
  /** Ways of making the model has that the form leaves out, each with its reason. */
  left_out: string[];
  /** An API still offers the model. */
  offered: boolean;
  /** When the model arrived in the team's list (seconds since 1970). */
  arrived_at: number;
  prices: ModelPrice[];
  /** Where the managers set the model to be made: with its API, or with Google Flow on each maker's laptop. */
  made_with: 'api' | 'flow';
  /** It is made with Google Flow now: set so, and the team's Google Flow option is switched on. */
  on_flow: boolean;
  /** Its twin on Google Flow; null for a model Google Flow cannot make. */
  flow: FlowTwin | null;
}

/** The model of Google Flow that can make one of the team's models. */
export interface FlowTwin {
  /** Google Flow's own name of it. */
  name: string;
  /** It uses the credits of the company's Google account. */
  costs_credits: boolean;
  /**
   * A take of it needs the managers' yes for those credits (setting the model to Google Flow is that yes). False for
   * Veo 3.1 - Lite [Lower Priority]: it runs without being asked, and still uses a few credits for each video.
   */
  needs_allow_credits?: boolean;
  /** The switch "Make Omni, Nano Banana and Veo 3.1 with Google Flow" sets this model too. */
  in_switch: boolean;
  /** What a manager should know about the pair; empty when the two are the same model. */
  note: string;
}

export interface ManagedModels {
  models: ManagedModel[];
  /** The newest reading of the APIs' own lists; null when they were never read. */
  refresh: RefreshInfo | null;
  /** When this manager last looked at the list (seconds since 1970); null: never. */
  seen_at: number | null;
  /** The team's Google Flow option is switched on (the Keys page). */
  flow_on: boolean;
}

/** A model as the page uses it: a field an older team server does not send has its plain value. */
function whole(m: ManagedModel): ManagedModel {
  return { ...m, maker: m.maker ?? '', source: m.source ?? 'builtin', unusable: m.unusable ?? null, left_out: m.left_out ?? [], offered: m.offered ?? true, arrived_at: m.arrived_at ?? 0, prices: m.prices ?? [], made_with: m.made_with ?? 'api', on_flow: m.on_flow ?? false, flow: m.flow ?? null };
}

/** Only the fields that are set change. `allowed` replaces the whole limit; `{}` lifts every limit. */
export interface ModelPatch {
  enabled?: boolean;
  allowed?: Allowed;
  label?: string;
  /** Where the model is made: 'flow' only for a model Google Flow can make, while the team's option is on. */
  made_with?: 'api' | 'flow';
}

/** One entry of the list `manageSetRoutes` sends; the list's order is the order of the keys. */
export interface RouteEntry {
  account_id: string;
  enabled: boolean;
}

export async function manageModels(): Promise<ManagedModels> {
  const got = await invoke<ManagedModels & { flow?: { on?: boolean } }>('manage_models');
  return { models: got.models.map(whole), refresh: got.refresh ?? null, seen_at: got.seen_at ?? null, flow_on: got.flow?.on ?? false };
}

/**
 * The managers' one switch "Make Omni and Nano Banana with Google Flow": on sets Omni 1.1 Flash and every Nano Banana
 * model Google Flow has and Veo 3.1 to be made with Google Flow, and switches each of them on (`switched_on`: the
 * ones that were off); off sets them back to their API and switches nothing off.
 */
export async function manageMadeWithAll(flow: boolean): Promise<{ changed: string[]; switched_on: string[]; flow_on: boolean }> {
  const got = await invoke<{ changed: string[]; switched_on?: string[]; flow_on: boolean }>('manage_made_with_all', { flow });
  return { ...got, switched_on: got.switched_on ?? [] };
}

/** Answers the model as changed. A value the setting cannot have is refused with a sentence that names it. */
export async function managePatchModel(id: string, patch: ModelPatch): Promise<ManagedModel> {
  return whole(await invoke<ManagedModel>('manage_patch_model', { id, patch }));
}

/**
 * Reads the APIs' own lists of models again (the team server does it with the keys it holds; nothing is made and
 * nothing is charged). Answers what it found; read the models again afterwards.
 */
export function manageRefreshModels(): Promise<{ refresh: RefreshInfo | null }> {
  return invoke<{ refresh: RefreshInfo | null }>('manage_refresh_models');
}

/** Switches several models on or off at once. `skipped`: the ones that could not be switched on, each with why. */
export function manageSwitchModels(ids: string[], enabled: boolean): Promise<{ changed: string[]; skipped: { id: string; why: string }[] }> {
  return invoke('manage_switch_models', { ids, enabled });
}

/** This manager has looked at the list: what arrived before now is no longer marked New for them. */
export function manageModelsSeen(): Promise<{ seen_at: number }> {
  return invoke('manage_models_seen');
}

/**
 * Sets the model's keys, in order. Answers the model. A key whose provider has no price for the model is refused
 * with a plain sentence; a key the list leaves out is kept in the model's list, switched off.
 */
export async function manageSetRoutes(id: string, routes: RouteEntry[]): Promise<ManagedModel> {
  return whole(await invoke<ManagedModel>('manage_set_routes', { id, routes }));
}

/** The values a manager can allow for a setting: an enum's options, true and false, or a number setting's presets. */
export function settingChoices(setting: ModelSetting): SettingValue[] {
  if (setting.kind === 'enum') return setting.options;
  if (setting.kind === 'bool') return [true, false];
  return setting.values && setting.values.length > 0 ? setting.values : setting.presets;
}

/** What a model can do, as the page marks it: one small mark for each. */
export type Ability = 'text' | 'start' | 'start_end' | 'references' | 'edit_video' | 'edit_picture' | 'upscale' | 'voice' | 'motion';

/** The name of each mark, in plain words. */
export const ABILITY_NAME: Record<Ability, string> = {
  text: 'From a prompt',
  start: 'From a start frame',
  start_end: 'From a start and an end frame',
  references: 'With reference pictures',
  edit_video: 'Edits a video',
  edit_picture: 'Edits a picture',
  upscale: 'Makes it larger (upscale)',
  voice: 'Makes a picture speak (picture and voice)',
  motion: 'Moves a picture like a video',
};

/** What the model can do, read from its ways of making, in the order the page shows the marks. */
export function abilities(model: ManagedModel): Ability[] {
  const modes = model.manifest.modes ?? [];
  const mode = (id: string) => modes.find((m) => m.id === id);
  const picture = model.kind === 'image';
  const out: Ability[] = [];
  if (mode('text')) out.push('text');
  const frames = mode('frames');
  if (frames) out.push(frames.inputs.includes('end') ? 'start_end' : 'start');
  const refs = mode('refs');
  if (refs) {
    if (refs.label?.startsWith('Upscale')) out.push('upscale');
    else if (refs.required.includes('audio')) out.push('voice');
    else if (picture) out.push(mode('text') ? 'references' : 'edit_picture');
    else out.push('references');
  }
  const edit = mode('edit');
  if (edit) out.push(edit.label?.startsWith('Upscale') ? 'upscale' : edit.label?.startsWith('Move') ? 'motion' : 'edit_video');
  return out;
}

/** US dollars as a manager reads them: "$0.09", "$0.135", "$1.20". */
export function usd(n: number): string {
  const text = n.toFixed(4).replace(/0{1,2}$/, '');
  return `$${text}`;
}

/**
 * A model's price in one line ("from $0.09 a second", "$0.03 a picture"), from its cheapest tier; null without one.
 * It is the price on the API the model runs on (the API of its first key that is on), so the line agrees with
 * "Made with"; only a model with no key yet shows the first price there is.
 */
export function priceLine(model: ManagedModel): string | null {
  const api = (model.routes.find((r) => r.enabled) ?? model.routes[0])?.provider;
  const price = model.prices.find((p) => p.provider === api) ?? model.prices.find((p) => p.offered) ?? model.prices[0];
  if (!price) return null;
  const all = Object.values(price.rates).filter((v) => typeof v === 'number');
  if (all.length === 0) return null;
  const [low, high] = [Math.min(...all), Math.max(...all)];
  const each = price.unit === 'per_image' ? 'a picture' : 'a second';
  return low === high ? `${usd(low)} ${each}` : `from ${usd(low)} ${each}`;
}

/** The limit with one setting's allowed values replaced; `null` (or an empty list) lifts that setting's limit. */
export function withAllowed(allowed: Allowed, settingId: string, values: SettingValue[] | null): Allowed {
  const next: Allowed = { ...allowed };
  if (values === null || values.length === 0) delete next[settingId];
  else next[settingId] = values;
  return next;
}
