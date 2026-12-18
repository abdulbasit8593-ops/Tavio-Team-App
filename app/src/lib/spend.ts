// The manager's Costs page: what the APIs charged, grouped. The types are the server's JSON as the app core passes it
// on (`GET /v1/admin/cost`, the route `takes cost` reads): money is US dollars, times are Unix milliseconds. Only
// managers and admins ever call the command; the app core refuses anyone else ("Only managers can do this.") without
// asking the server. An error is the server's own sentence (a string).
import { invoke } from './invoke';

/** What the spend is grouped by. `actor` tells people from AI agents. */
export type SpendBy = 'user' | 'project' | 'model' | 'provider' | 'actor';

/** From when the spend is counted. */
export type SpendPeriod = 'today' | 'week' | 'month' | 'all';

/** One group: a person, a project, a model, an API, or "human" and "agent". */
export interface SpendRow {
  /** The person's email, the project's short id, the model's id, the API's id, or `human` / `agent`. */
  key: string;
  /** The person's or the project's name; empty for the other groups. */
  name: string;
  /** How many generations were charged. */
  videos: number;
  spent_usd: number;
}

export interface SpendReport {
  by: SpendBy;
  /** The moment the period starts. */
  since_at: number;
  /** The largest spend first. */
  rows: SpendRow[];
  total_usd: number;
  /** How many generations were charged in the period. */
  videos: number;
  /** Money set aside right now for what is still being made (not part of `total_usd`). */
  held_usd: number;
}

/**
 * The server's own word for each period. Today and this month follow the calendar of the team's time zone; a week is
 * the last 7 days to the hour; "all time" is every charge since a date before the first one.
 */
const SINCE: Record<SpendPeriod, string> = { today: 'today', week: '7d', month: 'month', all: '2000-01-01' };

export function manageSpend(by: SpendBy, period: SpendPeriod): Promise<SpendReport> {
  return invoke<SpendReport>('manage_spend', { query: { by, since: SINCE[period] } });
}
