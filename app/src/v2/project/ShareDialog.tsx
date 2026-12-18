// "Share with people": who has this project, and the way to give it to another person of the team or take it back.
// Sharing adds the person to the project; it never makes a copy. Every change is saved at once and said in a toast.
// It is about people only: the files go to the company's Google Drive with "Send to Drive", and the dialog says so.
// With nobody else on the team it says that in one plain sentence (and, to a manager, where people are invited).
import { useEffect, useState } from 'react';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Heading } from '@astryxdesign/core/Heading';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { List, ListItem } from '@astryxdesign/core/List';
import { Selector } from '@astryxdesign/core/Selector';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { canManage } from '../../lib/manage';
import { ACCESS_LABEL, ACCESS_WORDS, projectShare, projectSharing, projectUnshare } from '../../lib/sharing';
import type { Access, Member, Sharing } from '../../lib/sharing';
import { useSession } from '../../state/session';
import { useNav } from '../nav';

const ACCESS_OPTIONS = (['edit', 'view'] as Access[]).map((a) => ({ value: a, label: ACCESS_LABEL[a], description: ACCESS_WORDS[a] }));

const sentenceOf = (e: unknown, fallback: string) => (typeof e === 'string' && e !== '' ? e : fallback);

/** One person who has the project: their name, what they may do, and (for someone who may share) the ways to change it. */
function MemberRow(props: { m: Member; canShare: boolean; busy: boolean; onAccess(access: Access): void; onTakeBack(): void }) {
  const { m, canShare, busy, onAccess, onTakeBack } = props;
  return (
    <ListItem
      label={m.name}
      description={m.owner ? 'Made this project' : m.added_by ? `Shared by ${m.added_by}` : undefined}
      startContent={<Avatar name={m.name} size="sm" tooltip={false} />}
      endContent={
        m.owner ? (
          <Text color="secondary">Always has it</Text>
        ) : canShare ? (
          <HStack gap={2} vAlign="center">
            <Selector
              label={`What ${m.name} may do`}
              isLabelHidden
              size="sm"
              options={ACCESS_OPTIONS}
              value={m.access}
              isDisabled={busy}
              onChange={(v) => {
                if (v === 'edit' || v === 'view') onAccess(v);
              }}
            />
            <Button label="Take back" size="sm" isDisabled={busy} onClick={onTakeBack} />
          </HStack>
        ) : (
          <Text color="secondary">{ACCESS_LABEL[m.access]}</Text>
        )
      }
    />
  );
}

export function ShareDialog({ projectId, onClose }: { projectId: number; onClose(): void }) {
  const showToast = useToast();
  const go = useNav((s) => s.go);
  const manager = canManage(useSession((s) => s.auth));
  const [sharing, setSharing] = useState<Sharing | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [person, setPerson] = useState<string | null>(null);
  const [access, setAccess] = useState<Access>('edit');
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    setFailed(null);
    projectSharing(projectId).then(
      (s) => {
        if (live) setSharing(s);
      },
      (e) => {
        console.error('project_sharing failed', e);
        if (live) setFailed(sentenceOf(e, 'Could not read who has this project. Try again.'));
      },
    );
    return () => {
      live = false;
    };
  }, [projectId, attempt]);

  // The people to pick from stay those of the first read; an answer to a change brings the members only.
  const people = sharing?.people ?? [];
  const inIt = new Set((sharing?.members ?? []).map((m) => m.id));
  const choices = people.filter((p) => !inIt.has(p.id));

  /** One change at a time: the dialog shows what the server answered, and says it in a toast. */
  const change = async (run: () => Promise<Sharing>, done: string, fallback: string) => {
    if (busy) return;
    setBusy(true);
    try {
      const next = await run();
      setSharing((s) => ({ ...next, people: s?.people ?? [] }));
      showToast({ body: done });
    } catch (e) {
      console.error('sharing failed', e);
      showToast({ body: sentenceOf(e, fallback), type: 'error' });
      setAttempt((n) => n + 1); // read the truth again
    } finally {
      setBusy(false);
    }
  };

  const share = async () => {
    const who = choices.find((p) => p.id === person);
    if (!who) return;
    await change(
      () => projectShare(projectId, who.id, access),
      access === 'edit' ? `${who.name} can now make things in this project.` : `${who.name} can now look at this project.`,
      `Could not share the project with ${who.name}.`,
    );
    setPerson(null);
  };

  const others = (sharing?.members ?? []).filter((m) => !m.owner);
  // Nobody to pick and nobody else in the project: there is no other person on the team at all.
  const alone = sharing !== null && choices.length === 0 && others.length === 0;
  // while a change is being saved the dialog stays (a click beside it, Escape and its cross wait)
  const close = () => {
    if (!busy) onClose();
  };

  return (
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : close())} purpose="info" width={560}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title={sharing && !sharing.can_share ? 'People in this project' : 'Share with people'}
            subtitle={
              sharing && !sharing.can_share
                ? 'Everyone here works in the same project. Nobody has a copy.'
                : 'Give people on your team this project. It does not make a copy: you all work in the same project. To put its files into Google Drive, use Send to Drive.'
            }
            onOpenChange={close}
          />
        }
        content={
          <LayoutContent>
            {failed ? (
              <Banner
                status="error"
                title="This could not be read"
                description={failed}
                collapsible={false}
                endContent={<Button label="Try again" onClick={() => setAttempt((n) => n + 1)} />}
              />
            ) : !sharing ? (
              <VStack gap={3}>
                <Skeleton height={56} />
                <Skeleton height={44} index={1} />
                <Skeleton height={44} index={2} />
              </VStack>
            ) : (
              <VStack gap={5}>
                {alone ? (
                  // the owner pressed Share to send a project to Drive and read "Everyone already has it": say what is so
                  <Banner
                    status="info"
                    title="You are the only person on the team."
                    description={
                      manager
                        ? 'There is nobody to share this project with yet. Invite people on the People page; then you can share it here.'
                        : 'There is nobody to share this project with yet. A manager can invite people to the team.'
                    }
                    collapsible={false}
                    endContent={
                      manager ? (
                        <Button
                          label="Open People"
                          onClick={() => {
                            onClose();
                            go('people');
                          }}
                        />
                      ) : undefined
                    }
                  />
                ) : sharing.can_share ? (
                  <VStack gap={2}>
                    <HStack gap={2} vAlign="end">
                      <StackItem size="fill">
                        <Selector
                          label="Person"
                          placeholder={choices.length === 0 ? 'Everyone on the team has it' : 'Pick a person'}
                          emptyText="Everyone on the team already has this project."
                          hasSearch={choices.length > 8}
                          options={choices.map((p) => ({ value: p.id, label: p.name }))}
                          value={person ?? undefined}
                          isDisabled={busy || choices.length === 0}
                          onChange={setPerson}
                        />
                      </StackItem>
                      <Selector
                        label="They"
                        options={ACCESS_OPTIONS}
                        value={access}
                        isDisabled={busy}
                        onChange={(v) => {
                          if (v === 'edit' || v === 'view') setAccess(v);
                        }}
                      />
                      <Button label="Share" variant="primary" isDisabled={person === null} clickAction={share} />
                    </HStack>
                    <Text type="supporting" color="secondary">
                      The project appears in their app on the "Shared with me" tab within seconds, with every take in it. What they
                      make in it stays theirs.
                    </Text>
                  </VStack>
                ) : (
                  <Text color="secondary">{`Only ${sharing.owner.name} or a manager can share this project or take it back.`}</Text>
                )}
                <VStack gap={2}>
                  <Heading level={3}>Who has this project</Heading>
                  <List hasDividers density="compact" edge="flush">
                    {sharing.members.map((m) => (
                      <MemberRow
                        key={m.id}
                        m={m}
                        canShare={sharing.can_share}
                        busy={busy}
                        onAccess={(next) => {
                          if (next === m.access) return;
                          void change(
                            () => projectShare(projectId, m.id, next),
                            next === 'edit' ? `${m.name} can now make things in this project.` : `${m.name} can now only look at this project.`,
                            `Could not change what ${m.name} may do.`,
                          );
                        }}
                        onTakeBack={() =>
                          void change(
                            () => projectUnshare(projectId, m.id),
                            `${m.name} no longer has this project. Nothing was erased.`,
                            `Could not take the project back from ${m.name}.`,
                          )
                        }
                      />
                    ))}
                  </List>
                  {others.length === 0 ? (
                    <Text type="supporting" color="secondary">
                      Nobody else has this project yet.
                    </Text>
                  ) : null}
                </VStack>
              </VStack>
            )}
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Done" onClick={close} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}
