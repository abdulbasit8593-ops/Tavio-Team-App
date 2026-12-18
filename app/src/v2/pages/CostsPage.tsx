// Manage > Costs. What the APIs charged for work made through the app, in one table: grouped by person, project,
// model, API, or by who asked (a person or an AI agent), for today, the last 7 days, this month or all time.
import { useEffect, useState } from 'react';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Link } from '@astryxdesign/core/Link';
import { ProgressBar } from '@astryxdesign/core/ProgressBar';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { pixel, proportional, Table } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { clock } from '../../lib/format';
import { providerName, sentenceOf, usd } from '../../lib/manage';
import { manageModels } from '../../lib/manageModels';
import type { ManagedModel } from '../../lib/manageModels';
import { manageSpend } from '../../lib/spend';
import type { SpendBy, SpendPeriod, SpendReport, SpendRow } from '../../lib/spend';
import { amountOf, useShownFilters } from '../shown';
import { shortDay } from './oversightBits';

/** A group as a table row: the Table wants rows it can index by any column name. */
type Row = SpendRow & Record<string, unknown>;

const GROUPS: ReadonlyArray<{ value: SpendBy; label: string; column: string; many: string }> = [
  { value: 'user', label: 'Person', column: 'Person', many: 'people' },
  { value: 'project', label: 'Project', column: 'Project', many: 'projects' },
  { value: 'model', label: 'Model', column: 'Model', many: 'models' },
  { value: 'provider', label: 'API', column: 'API', many: 'APIs' },
  { value: 'actor', label: 'Person or AI agent', column: 'Who asked', many: 'rows' },
];

const PERIODS: ReadonlyArray<{ value: SpendPeriod; label: string; words: string }> = [
  { value: 'today', label: 'Today', words: 'today' },
  { value: 'week', label: '7 days', words: 'in the last 7 days' },
  { value: 'month', label: 'This month', words: 'this month' },
  { value: 'all', label: 'All time', words: 'in all' },
];

/**
 * What an AI agent's "show me" may name: the grouping (`group_by`), the period (`since`) and an amount (`min_usd`:
 * rows that spent less are hidden, and one line says so).
 */
const SHOWN_BY: Record<string, SpendBy> = { person: 'user', user: 'user', project: 'project', model: 'model', api: 'provider', provider: 'provider', actor: 'actor', agent: 'actor' };
const SHOWN_PERIOD: Record<string, SpendPeriod> = { today: 'today', week: 'week', '7d': 'week', month: 'month', all: 'all' };

/** An answer of the server with the choice it was asked for, so the words on screen always fit the numbers. */
interface Loaded {
  by: SpendBy;
  period: SpendPeriod;
  report: SpendReport;
}

/** The name of a group, and a second line when there is one (a person's email). */
function groupName(by: SpendBy, row: SpendRow, models: ManagedModel[]): { title: string; note: string | null } {
  const unknown = row.key === '?';
  switch (by) {
    case 'user':
      return unknown ? { title: 'Someone who is no longer known', note: null } : { title: row.name || row.key, note: row.name ? row.key : null };
    case 'project':
      return { title: unknown ? 'A project that is no longer known' : row.name || row.key, note: null };
    case 'model':
      return { title: unknown ? 'Not known' : (models.find((m) => m.id === row.key)?.label ?? row.key), note: null };
    case 'provider':
      return { title: unknown ? 'Not known' : providerName(row.key), note: null };
    default:
      return row.key === 'agent'
        ? { title: 'AI agents', note: 'Sent by Claude or another agent for a person' }
        : { title: 'People', note: 'Sent by hand in the app' };
  }
}

/** When a period started, to follow the word "Since": "today, 12:00 AM", "16 Nov, 2:23 AM". */
function sinceWords(ms: number, now: number): string {
  const day = shortDay(ms, now);
  return `${day === 'Today' || day === 'Yesterday' ? day.toLowerCase() : day}, ${clock(Math.floor(ms / 1000))}`;
}

/** One figure of the summary on top: what it is, the number, and a line under it. */
function Figure({ label, value, note, isLead = false }: { label: string; value: string; note: string; isLead?: boolean }) {
  return (
    <VStack gap={1}>
      <Text type="supporting" color="secondary">
        {label}
      </Text>
      <Text size={isLead ? '3xl' : 'xl'} weight="semibold">
        {value}
      </Text>
      <Text type="supporting" color="secondary">
        {note}
      </Text>
    </VStack>
  );
}

/** The shape of the page while the first figures load. */
function LoadingCosts() {
  return (
    <VStack gap={8}>
      <HStack gap={10}>
        {[0, 1, 2].map((i) => (
          <Skeleton key={i} width={200} height={84} index={i} />
        ))}
      </HStack>
      <VStack gap={3}>
        {[0, 1, 2, 3].map((i) => (
          <Skeleton key={i} height={48} index={i} />
        ))}
      </VStack>
    </VStack>
  );
}

export function CostsPage() {
  const [by, setBy] = useState<SpendBy>('user');
  const [period, setPeriod] = useState<SpendPeriod>('week');
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [models, setModels] = useState<ManagedModel[]>([]);

  // the models only give their names to the table; the page works without them
  useEffect(() => {
    manageModels().then((m) => setModels(m.models), () => {});
  }, []);

  // An AI agent that opened this page may have named the grouping, the period and an amount: taken once for each
  // showing. The amount is the agent's alone: the page has no box for it, only the line that says so and takes it away.
  const [minUsd, setMinUsd] = useState<number | null>(null);
  useShownFilters('costs', ({ filters }) => {
    const wantBy = SHOWN_BY[String(filters.group_by ?? '').toLowerCase()];
    const wantPeriod = SHOWN_PERIOD[String(filters.since ?? '').toLowerCase()];
    if (wantBy) setBy(wantBy);
    if (wantPeriod) setPeriod(wantPeriod);
    setMinUsd(amountOf(filters.min_usd));
  });

  useEffect(() => {
    let live = true;
    setReading(true);
    manageSpend(by, period).then(
      (report) => {
        if (!live) return;
        setLoaded({ by, period, report });
        setProblem(null);
        setReading(false);
      },
      (e) => {
        if (!live) return;
        setProblem(sentenceOf(e, 'Could not load the costs. Try again.'));
        setReading(false);
      },
    );
    return () => {
      live = false;
    };
  }, [by, period, attempt]);

  const now = Date.now();

  /** The summary and the table of one answer. While a new choice is read, the answer before stays on screen. */
  const view = (l: Loaded) => {
    const { report } = l;
    const group = GROUPS.find((g) => g.value === l.by) ?? GROUPS[0];
    const span = PERIODS.find((p) => p.value === l.period) ?? PERIODS[1];
    const rows = minUsd === null ? report.rows : report.rows.filter((r) => r.spent_usd >= minUsd);
    const columns: TableColumn<Row>[] = [
      {
        key: 'key',
        header: group.column,
        width: proportional(3, { minWidth: 240 }),
        renderCell: (r) => {
          const name = groupName(l.by, r, models);
          return (
            <HStack gap={3} vAlign="center">
              {l.by === 'user' ? <Avatar name={name.title} size="sm" tooltip={false} /> : null}
              <VStack gap={0.5}>
                <Text weight="semibold" maxLines={1}>
                  {name.title}
                </Text>
                {name.note ? (
                  <Text type="supporting" color="secondary" maxLines={1}>
                    {name.note}
                  </Text>
                ) : null}
              </VStack>
            </HStack>
          );
        },
      },
      {
        key: 'share',
        header: 'Share of the total',
        width: proportional(2, { minWidth: 200 }),
        renderCell: (r) => {
          const share = report.total_usd > 0 ? (r.spent_usd / report.total_usd) * 100 : 0;
          return (
            <HStack gap={3} vAlign="center">
              <StackItem size="fill">
                <ProgressBar label={`Share of ${groupName(l.by, r, models).title}`} isLabelHidden value={share} variant="neutral" />
              </StackItem>
              <Text hasTabularNumbers textWrap="nowrap" color="secondary">
                {`${share > 0 && share < 1 ? '<1' : Math.round(share)}%`}
              </Text>
            </HStack>
          );
        },
      },
      {
        key: 'videos',
        header: 'Paid generations',
        width: pixel(168),
        align: 'end',
        renderCell: (r) => (
          <Text hasTabularNumbers textWrap="nowrap">
            {r.videos.toLocaleString('en-US')}
          </Text>
        ),
      },
      {
        key: 'each',
        header: 'On average',
        width: pixel(130),
        align: 'end',
        renderCell: (r) => (
          // no tabular numbers for money: in this font they put a gap on each side of the point ("$0 . 34")
          <Text textWrap="nowrap" color="secondary">
            {r.videos > 0 ? `${usd(r.spent_usd / r.videos)} each` : '—'}
          </Text>
        ),
      },
      {
        key: 'spent_usd',
        header: 'Spent',
        width: pixel(130),
        align: 'end',
        renderCell: (r) => (
          <Text weight="semibold" textWrap="nowrap">
            {usd(r.spent_usd)}
          </Text>
        ),
      },
    ];
    return (
      <VStack gap={8}>
        <HStack gap={10} wrap="wrap">
          <Figure
            isLead
            label={`Spent ${span.words}`}
            value={usd(report.total_usd)}
            note={l.period === 'all' ? 'Since the first generation' : `Since ${sinceWords(report.since_at, now)}`}
          />
          <Figure
            label="Paid generations"
            value={report.videos.toLocaleString('en-US')}
            note={report.videos > 0 ? `${usd(report.total_usd / report.videos)} each on average` : 'Failed ones are not charged'}
          />
          <Figure label="Set aside right now" value={usd(report.held_usd)} note="For what is being made at this moment" />
        </HStack>
        {minUsd !== null ? (
          <HStack gap={3} vAlign="center">
            <Text color="secondary">
              {`Only ${group.many} with ${usd(minUsd)} or more are shown: ${rows.length} of ${report.rows.length}.`}
            </Text>
            <Link onClick={() => setMinUsd(null)}>Show all</Link>
          </HStack>
        ) : null}
        <Table
          data={rows as Row[]}
          columns={columns}
          idKey="key"
          hasHover
          emptyState={
            report.rows.length > 0 ? (
              <EmptyState isCompact title={`Nothing reached ${usd(minUsd ?? 0)} ${span.words}`} actions={<Button label="Show all" onClick={() => setMinUsd(null)} />} />
            ) : (
              <EmptyState
                isCompact
                title={`Nothing was spent ${span.words}`}
                description="A generation is counted when it is finished and the API has charged for it. Pick a longer period to see earlier spend."
                actions={l.period === 'all' ? undefined : <Button label="Show all time" onClick={() => setPeriod('all')} />}
              />
            )
          }
        />
      </VStack>
    );
  };

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <VStack gap={4}>
            <VStack gap={1}>
              <Heading level={1}>Costs</Heading>
              <Text color="secondary">
                What the APIs charged for work made through this app. Only spend made through the app is counted.
              </Text>
            </VStack>
            <HStack gap={4} vAlign="center" wrap="wrap">
              <SegmentedControl label="Group the spend by" value={by} onChange={(v) => setBy(v as SpendBy)}>
                {GROUPS.map((g) => (
                  <SegmentedControlItem key={g.value} value={g.value} label={g.label} />
                ))}
              </SegmentedControl>
              <SegmentedControl label="Period" value={period} onChange={(v) => setPeriod(v as SpendPeriod)}>
                {PERIODS.map((p) => (
                  <SegmentedControlItem key={p.value} value={p.value} label={p.label} />
                ))}
              </SegmentedControl>
              {reading && loaded !== null ? <Spinner size="sm" aria-label="Reading the costs" /> : null}
            </HStack>
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          {problem ? (
            <EmptyState
              title="Could not load the costs"
              description={problem}
              actions={<Button label="Try again" variant="primary" onClick={() => setAttempt((n) => n + 1)} />}
            />
          ) : loaded === null ? (
            <LoadingCosts />
          ) : (
            view(loaded)
          )}
        </LayoutContent>
      }
    />
  );
}
