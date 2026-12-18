// Settings: who is signed in, the Connect Claude button, and the app's version.
import { useCallback, useEffect, useState } from 'react';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Heading } from '@astryxdesign/core/Heading';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { claudeConnect, claudeConnectLine, claudeDisconnect } from '../../lib/claude';
import type { ConnectLine } from '../../lib/claude';
import type { AppInfo } from '../../lib/ipc';
import { roleName, sentenceOf } from '../../lib/manage';
import { isOlder, updateInstall, updateReady } from '../../lib/updates';
import { useDeadline } from '../updateDeadline';
import { useSession } from '../../state/session';
import { CompanyDrivePart } from './CompanyDrivePart';
import { GoogleFlowPart } from './GoogleFlowPart';
import { PasswordRow } from './PasswordRow';
import { UpdatesPart } from './UpdatesPart';

function Account() {
  const auth = useSession((s) => s.auth);
  const signOut = useSession((s) => s.signOut);
  const user = auth?.user;
  if (!user) {
    return <Text color="secondary">This app runs on this laptop only. Nobody is signed in.</Text>;
  }
  return (
    <VStack gap={4}>
      <HStack gap={4} vAlign="center">
        <Avatar name={user.name} size="lg" />
        <StackItem size="fill">
          <VStack gap={0.5}>
            <Text weight="semibold">{user.name}</Text>
            <Text type="supporting" color="secondary">{`${user.email} · ${roleName(user.role)}`}</Text>
            <Text type="supporting" color="secondary">{`Team server: ${auth?.server ?? 'none'}`}</Text>
          </VStack>
        </StackItem>
        <Button label="Sign out" clickAction={signOut} />
      </HStack>
      <PasswordRow />
    </VStack>
  );
}

/**
 * Connects Claude Code to this app in one click: the app is added to Claude Code, and Claude is signed in as the
 * person who is signed in here. Disconnect takes both back.
 */
function Claude() {
  const [line, setLine] = useState<ConnectLine | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const name = useSession((s) => s.auth?.user?.name ?? null);
  const showToast = useToast();

  const read = useCallback(
    () => claudeConnectLine().then(setLine, (e) => setProblem(sentenceOf(e, 'Could not read how to connect Claude.'))),
    [],
  );
  useEffect(() => {
    void read();
  }, [read]);

  const run = (what: () => Promise<string>, fallback: string) => async () => {
    try {
      showToast({ body: await what(), uniqueID: 'claude-connect' });
    } catch (e) {
      showToast({ body: sentenceOf(e, fallback), type: 'error', uniqueID: 'claude-connect' });
    }
    // done or not, Claude may be signed in or out now
    await read();
  };
  const copy = async () => {
    if (!line) return;
    await navigator.clipboard.writeText(line.line);
    showToast({ body: 'The line is copied.', uniqueID: 'claude-line' });
  };

  if (problem) return <Text color="secondary">{problem}</Text>;
  if (!line) return <Skeleton height={96} />;
  // The button signs Claude in also when the `claude` program is not found: the person then runs the line themselves.
  const ready = line.takes_found;
  return (
    <VStack gap={4}>
      <Text color="secondary">
        With Claude connected, Claude can do in this app what you can do: plan and make, look things up, and show you
        the right page. It works for you, with your rights, and its work is marked as done by an AI agent.
      </Text>
      <HStack gap={2} vAlign="center">
        <StatusDot variant={line.signed_in ? 'success' : 'neutral'} label={line.signed_in ? 'Signed in' : 'Not signed in'} />
        <Text>
          {line.signed_in
            ? `Claude is signed in on this laptop${name ? ` as ${name}` : ''}.`
            : 'Claude is not signed in on this laptop yet.'}
        </Text>
      </HStack>
      {!line.takes_found ? (
        <Banner
          status="warning"
          title="A part of the app is missing"
          description="The program that Claude talks to was not found beside the app. Installing the app again brings it back."
        />
      ) : !line.claude_found ? (
        <Banner
          status="info"
          title="Claude Code was not found on this laptop"
          description="Install Claude Code first, then press Connect Claude. If it is installed already, press Connect Claude and then run the line below yourself."
        />
      ) : null}
      <HStack gap={2}>
        <Button
          label="Connect Claude"
          variant="primary"
          isDisabled={!ready}
          clickAction={run(claudeConnect, 'Could not connect Claude.')}
        />
        <Button label="Disconnect" variant="ghost" isDisabled={!ready} clickAction={run(claudeDisconnect, 'Could not disconnect Claude.')} />
      </HStack>
      <Text type="supporting" color="secondary">
        Connect Claude adds this app to Claude Code and signs Claude in as you, in one click, so it can start working
        at once. Disconnect takes both back.
      </Text>
      <VStack gap={2}>
        <Text type="supporting" color="secondary">
          To add the app, the button runs this one line:
        </Text>
        <Card variant="muted" padding={3}>
          <Text type="code" wordBreak="break-all">
            {line.line}
          </Text>
        </Card>
        <HStack>
          <Button label="Copy the line" size="sm" clickAction={copy} />
        </HStack>
      </VStack>
    </VStack>
  );
}

function Version({ info }: { info: AppInfo }) {
  const [ready, setReady] = useState<string | null>(null);
  useEffect(() => {
    updateReady().then(setReady, () => setReady(null));
  }, []);
  // what the team server offers, as the app read it last (with the update deadline)
  const newest = useDeadline((s) => s.read?.newest ?? null);
  const isBehind = newest !== null && isOlder(info.version, newest);
  return (
    <HStack gap={4} vAlign="center">
      <StackItem size="fill">
        <VStack gap={0.5}>
          <Text weight="semibold">{`${info.name} ${info.version}`}</Text>
          <Text type="supporting" color="secondary">
            {ready
              ? `Version ${ready} is downloaded and installs at the next start.`
              : isBehind
                ? `Version ${newest} is on the team server. The app downloads it by itself and installs it at the next start.`
                : 'This is the newest version.'}
          </Text>
        </VStack>
      </StackItem>
      {ready ? <Button label="Restart and update now" variant="primary" clickAction={updateInstall} /> : null}
    </HStack>
  );
}

/** The parts start at the page's left edge, under the heading, and are never wider than this (the heading is at the left on every page). */
const PARTS_WIDTH = 760;

export function SettingsPage({ info }: { info: AppInfo }) {
  // Only the owner sets the update deadline and connects the company's Google Drive, so only the owner has the
  // parts for them. Nobody else sees anything of Google Drive here: they never sign in to it.
  const isOwner = useSession((s) => s.auth?.mode === 'server' && s.auth.signed_in && s.auth.user?.role === 'admin');
  // Google Flow is set up by every person: their laptop, their Chrome, signed in to the company's Google account
  const onTeam = useSession((s) => s.auth?.mode === 'server' && s.auth.signed_in);
  const part = (title: string, body: React.ReactNode) => (
    <VStack gap={3}>
      <Heading level={2}>{title}</Heading>
      <Card padding={5}>{body}</Card>
    </VStack>
  );
  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <Heading level={1}>Settings</Heading>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          <VStack gap={8} maxWidth={PARTS_WIDTH}>
            {part('Your account', <Account />)}
            {isOwner ? part('Company Google Drive', <CompanyDrivePart />) : null}
            {onTeam ? part('Google Flow', <GoogleFlowPart />) : null}
            {part('Claude', <Claude />)}
            {part('This app', <Version info={info} />)}
            {isOwner ? part('Updates', <UpdatesPart />) : null}
          </VStack>
        </LayoutContent>
      }
    />
  );
}
