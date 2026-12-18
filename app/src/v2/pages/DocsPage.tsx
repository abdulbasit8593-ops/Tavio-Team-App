// Docs: the help pages. For people, short how-to pages in plain words (their text is data, in `docs/howTo.ts`); for
// Claude, the tools it has in this app, read from the same one table the agent door is made from, so the page is
// always current. A list of the pages on the left, a search box over titles and text, the page on the right.
import { useEffect, useMemo, useState } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { Divider } from '@astryxdesign/core/Divider';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Heading } from '@astryxdesign/core/Heading';
import { Layout, LayoutContent, LayoutHeader, LayoutPanel } from '@astryxdesign/core/Layout';
import { List, ListItem } from '@astryxdesign/core/List';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Token } from '@astryxdesign/core/Token';
import { claudeTools } from '../../lib/claude';
import type { ClaudeTool } from '../../lib/claude';
import { canManage, sentenceOf } from '../../lib/manage';
import { useSession } from '../../state/session';
import { HOW_TO, howToText } from '../docs/howTo';
import type { HowTo } from '../docs/howTo';
import { textOf, useShownFilters } from '../shown';

/** The page of Claude's tools, in the list beside the how-tos. */
const TOOLS = 'tools';

/** The words of a search, in lower case. */
const wordsOf = (query: string) => query.toLowerCase().split(/\s+/).filter(Boolean);
const hasAll = (text: string, words: string[]) => words.every((w) => text.includes(w));
const toolText = (t: ClaudeTool) => `${t.name} ${t.name.replace(/_/g, ' ')} ${t.title} ${t.about}`.toLowerCase();

/** The page an agent named with `topic`: its id, else the words of its title, else words anywhere in it. */
function pageFor(topic: string, pages: HowTo[]): string | null {
  const id = topic.trim().toLowerCase().replace(/[\s_]+/g, '-');
  if (id === TOOLS || id === 'claude-tools') return TOOLS;
  const words = wordsOf(topic);
  const found = pages.find((p) => p.id === id) ?? pages.find((p) => hasAll(p.title.toLowerCase(), words)) ?? pages.find((p) => hasAll(howToText(p), words));
  return found?.id ?? null;
}

/** What kind of value an input takes, in a few words. */
function kindWords(input: { type?: string | string[]; enum?: string[] }): string {
  if (input.enum) return `one of ${input.enum.join(', ')}`;
  const kinds = Array.isArray(input.type) ? input.type : [input.type ?? 'text'];
  const word: Record<string, string> = { string: 'text', boolean: 'true or false', integer: 'whole number', array: 'list', object: 'object', null: 'nothing' };
  return kinds.map((k) => word[k] ?? k).join(' or ');
}

const RISK_WORDS: Record<string, string> = {
  read: 'Only reads',
  change: 'Changes something',
  spend: 'Sends paid work',
  outward: 'Reaches a person',
};

function HowToArticle({ page }: { page: HowTo }) {
  return (
    <VStack gap={6}>
      <VStack gap={2}>
        <Heading level={2}>{page.title}</Heading>
        <Text color="secondary">{page.summary}</Text>
      </VStack>
      {page.parts.map((part, i) => (
        <VStack gap={2} key={part.heading ?? i}>
          {part.heading ? <Heading level={3}>{part.heading}</Heading> : null}
          <List listStyle="decimal" density="compact">
            {part.steps.map((step) => (
              // a node label wraps; a string label is cut to one line
              <ListItem key={step} label={<Text>{step}</Text>} />
            ))}
          </List>
        </VStack>
      ))}
      {page.notes && page.notes.length > 0 ? (
        <VStack gap={2}>
          <Heading level={3}>Good to know</Heading>
          <List listStyle="disc" density="compact">
            {page.notes.map((note) => (
              <ListItem key={note} label={<Text color="secondary">{note}</Text>} />
            ))}
          </List>
        </VStack>
      ) : null}
    </VStack>
  );
}

function ToolRow({ tool }: { tool: ClaudeTool }) {
  const inputs = Object.entries(tool.input.properties ?? {});
  const needed = tool.input.required ?? [];
  return (
    <VStack gap={2} paddingBlock={3}>
      <HStack gap={2} vAlign="center" wrap="wrap">
        <Text type="code" weight="semibold">
          {tool.name}
        </Text>
        <StackItem size="fill">
          <Text weight="semibold">{tool.title}</Text>
        </StackItem>
        <Token label={RISK_WORDS[tool.risk] ?? tool.risk} size="sm" color={tool.risk === 'read' ? 'gray' : tool.risk === 'change' ? 'blue' : 'orange'} />
      </HStack>
      <Text color="secondary">{tool.about}</Text>
      {inputs.length > 0 ? (
        <VStack gap={1}>
          {inputs.map(([name, input]) => (
            <Text type="supporting" key={name}>
              <Text type="code" size="sm">
                {name}
              </Text>
              {` (${kindWords(input)}${needed.includes(name) ? ', needed' : ''}): ${input.description ?? ''}`}
            </Text>
          ))}
        </VStack>
      ) : null}
    </VStack>
  );
}

/** The tools in the order of the table, under the heading each belongs to. */
function groupsOf(tools: ClaudeTool[]): { heading: string; tools: ClaudeTool[] }[] {
  const heading = (t: ClaudeTool) =>
    t.name === 'ui_show' ? 'The screen' : t.for !== 'everyone' ? 'For managers and the owner' : t.risk === 'read' ? 'Read' : 'Make and change';
  const out: { heading: string; tools: ClaudeTool[] }[] = [];
  for (const tool of tools) {
    const group = out.find((g) => g.heading === heading(tool));
    if (group) group.tools.push(tool);
    else out.push({ heading: heading(tool), tools: [tool] });
  }
  return out;
}

function ToolsArticle({ tools, problem, total, onRetry }: { tools: ClaudeTool[] | null; problem: string | null; total: number; onRetry: () => void }) {
  return (
    <VStack gap={6}>
      <VStack gap={2}>
        <Heading level={2}>Claude's tools</Heading>
        <Text color="secondary">
          With Claude connected (Settings, Connect Claude), Claude can use these tools in this app, as you and with your
          rights. The list is read from the app itself, so it is always the list Claude really has.
        </Text>
      </VStack>
      {problem ? (
        <Banner status="warning" title="The list could not be read" description={problem} collapsible={false} endContent={<Button label="Try again" size="sm" onClick={onRetry} />} />
      ) : tools === null ? (
        <VStack gap={3}>
          <Skeleton height={72} />
          <Skeleton height={72} index={1} />
          <Skeleton height={72} index={2} />
        </VStack>
      ) : (
        <>
          {tools.length < total ? <Text type="supporting" color="secondary">{`${tools.length} of ${total} tools match the search.`}</Text> : null}
          {groupsOf(tools).map((group) => (
            <VStack gap={1} key={group.heading}>
              <Heading level={3}>{group.heading}</Heading>
              {group.tools.map((tool, i) => (
                <VStack gap={0} key={tool.name}>
                  {i > 0 ? <Divider /> : null}
                  <ToolRow tool={tool} />
                </VStack>
              ))}
            </VStack>
          ))}
        </>
      )}
    </VStack>
  );
}

export function DocsPage() {
  const auth = useSession((s) => s.auth);
  const role = auth?.user?.role;
  const isManager = canManage(auth);
  const [query, setQuery] = useState('');
  const [picked, setPicked] = useState<string>(HOW_TO[0].id);
  const [tools, setTools] = useState<ClaudeTool[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // An editor is not shown the managers' pages, and only the owner the owner's.
  const pages = useMemo(() => HOW_TO.filter((p) => p.for === 'everyone' || (p.for === 'managers' && isManager) || (p.for === 'owner' && role === 'admin')), [isManager, role]);

  useEffect(() => {
    let live = true;
    setProblem(null);
    claudeTools().then(
      (read) => {
        if (live) setTools(read.tools);
      },
      (e) => {
        if (live) setProblem(sentenceOf(e, "The list of Claude's tools could not be read."));
      },
    );
    return () => {
      live = false;
    };
  }, [attempt]);

  // An agent may open one how-to: `ui_show` with page docs and the filter `topic`.
  useShownFilters('docs', (shown) => {
    const topic = textOf(shown.filters.topic);
    const page = topic ? pageFor(topic, pages) : null;
    if (page) {
      setQuery('');
      setPicked(page);
    }
  });

  const words = wordsOf(query);
  const found = words.length === 0 ? pages : pages.filter((p) => hasAll(howToText(p), words));
  const foundTools = tools === null || words.length === 0 ? tools : tools.filter((t) => hasAll(toolText(t), words));
  // the tools page stays in the list while the search has no words, or fits one of its tools (or its own name)
  const showsTools = words.length === 0 || (foundTools?.length ?? 0) > 0 || hasAll("claude's tools for claude", words);
  const shownId = picked === TOOLS ? (showsTools ? TOOLS : (found[0]?.id ?? null)) : found.some((p) => p.id === picked) ? picked : (found[0]?.id ?? (showsTools ? TOOLS : null));
  const page = pages.find((p) => p.id === shownId) ?? null;

  const group = (title: string, list: HowTo[]) =>
    list.length === 0 ? null : (
      <List
        density="compact"
        header={
          <Text type="label" color="secondary">
            {title}
          </Text>
        }>
        {list.map((p) => (
          <ListItem key={p.id} label={p.title} isSelected={p.id === shownId} onClick={() => setPicked(p.id)} />
        ))}
      </List>
    );

  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <HStack gap={4} vAlign="center">
            <StackItem size="fill">
              <Heading level={1}>Docs</Heading>
            </StackItem>
            <TextInput
              type="search"
              label="Search the docs"
              isLabelHidden
              placeholder="Search the docs"
              value={query}
              onChange={setQuery}
              hasClear
              startIcon="search"
              width={320}
            />
          </HStack>
        </LayoutHeader>
      }
      start={
        <LayoutPanel label="The pages of Docs" role="navigation" width={300} hasDivider padding={3}>
          <VStack gap={4}>
            {group('How to', found.filter((p) => p.for === 'everyone'))}
            {group('For managers', found.filter((p) => p.for === 'managers'))}
            {group('For the owner', found.filter((p) => p.for === 'owner'))}
            {showsTools ? (
              <List
                density="compact"
                header={
                  <Text type="label" color="secondary">
                    For Claude
                  </Text>
                }>
                <ListItem label="Claude's tools" isSelected={shownId === TOOLS} onClick={() => setPicked(TOOLS)} />
              </List>
            ) : null}
          </VStack>
        </LayoutPanel>
      }
      content={
        <LayoutContent role="main" padding={8}>
          {shownId === null ? (
            <Center>
              <EmptyState
                title="Nothing matches"
                description="No page of Docs has these words. Try other words."
                actions={<Button label="Clear the search" onClick={() => setQuery('')} />}
              />
            </Center>
          ) : (
            <VStack maxWidth={760}>
              {page ? (
                <HowToArticle page={page} />
              ) : (
                <ToolsArticle tools={foundTools} problem={problem} total={tools?.length ?? 0} onRetry={() => setAttempt((n) => n + 1)} />
              )}
            </VStack>
          )}
        </LayoutContent>
      }
    />
  );
}
