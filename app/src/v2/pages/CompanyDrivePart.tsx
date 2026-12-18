// Settings, "Company Google Drive": for the owner only. The owner signs the company's Google account in once, in
// their own browser; the team server keeps that sign-in, and from then on everyone on the team can press Send to
// Drive without ever seeing a Google sign-in. Nobody but the owner has this part, and nobody but the owner is told
// whose account it is.
import { useEffect, useState } from 'react';
import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Spinner } from '@astryxdesign/core/Spinner';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { StatusDot } from '@astryxdesign/core/StatusDot';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { driveCancel, driveConnect, driveDisconnect, useDrive } from '../../lib/drive';
import { sentenceOf } from '../../lib/manage';
import { dayTime } from '../updateDeadline';

const CANCELLED = 'Connecting Google Drive was cancelled.';

export function CompanyDrivePart() {
  const status = useDrive((s) => s.status);
  const [read, setRead] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const [asking, setAsking] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const showToast = useToast();

  // read each time Settings opens (Google, or another window, may have changed it)
  useEffect(() => {
    let live = true;
    void useDrive
      .getState()
      .readStatus()
      .then(() => {
        if (live) setRead(true);
      });
    return () => {
      live = false;
    };
  }, []);

  const connect = async () => {
    setWaiting(true);
    try {
      const next = await driveConnect();
      useDrive.getState().setStatus(next);
      showToast({ body: next.email ? `Your team's Google Drive is connected: ${next.email}.` : "Your team's Google Drive is connected.", uniqueID: 'drive' });
    } catch (e) {
      const why = sentenceOf(e, 'Google Drive could not be connected. Try again.');
      // Cancel is the owner's own press: nothing to say
      if (why !== CANCELLED) showToast({ body: why, type: 'error', uniqueID: 'drive' });
    } finally {
      setWaiting(false);
    }
  };

  const disconnect = async () => {
    setLeaving(true);
    try {
      useDrive.getState().setStatus(await driveDisconnect());
      showToast({ body: "Your team's Google Drive is disconnected. The files stay in the Drive.", uniqueID: 'drive' });
    } catch (e) {
      showToast({ body: sentenceOf(e, 'Google Drive could not be disconnected. Try again.'), type: 'error', uniqueID: 'drive' });
    } finally {
      setLeaving(false);
      setAsking(false);
    }
  };

  if (!read || !status) return <Skeleton height={72} />;
  if (!status.set_up) return <Text color="secondary">Google Drive is not set up for this team yet. The team server needs its Google settings first.</Text>;

  if (waiting) {
    return (
      <HStack gap={4} vAlign="center">
        <Spinner size="md" aria-label="Waiting for your browser" />
        <StackItem size="fill">
          <VStack gap={0.5}>
            <Text weight="semibold">Finish in your browser</Text>
            <Text type="supporting" color="secondary">
              Sign in with the company's Google account, not your own, and allow Tavio Generator to put files in its Drive. Then come back here.
            </Text>
          </VStack>
        </StackItem>
        <Button label="Cancel" onClick={() => void driveCancel()} />
      </HStack>
    );
  }

  if (status.needs_connect) {
    return (
      <VStack gap={4}>
        <Banner
          status="warning"
          title="Google ended the sign-in"
          description={`Press Connect again and sign in with the company's Google account${status.email ? ` (${status.email})` : ''}. Nothing is lost: files that wait are sent afterwards.`}
          collapsible={false}
        />
        <HStack gap={2}>
          <Button label="Connect again" variant="primary" clickAction={connect} />
          <Button label="Disconnect" variant="ghost" onClick={() => setAsking(true)} />
        </HStack>
        <Ask isOpen={asking} isBusy={leaving} onClose={() => setAsking(false)} onYes={() => void disconnect()} />
      </VStack>
    );
  }

  if (!status.connected) {
    return (
      <VStack gap={4}>
        <Text color="secondary">
          Press Connect and sign in with the company's Google account: from then on everyone on the team can send their finished files to its Drive, and nobody else ever signs in to Google.
        </Text>
        <HStack gap={2} vAlign="center">
          <StatusDot variant="neutral" label="Not connected" />
          <Text>No Google Drive is connected yet.</Text>
        </HStack>
        <HStack gap={2}>
          <Button label="Connect" variant="primary" clickAction={connect} />
        </HStack>
      </VStack>
    );
  }

  const since = status.since ? `Since ${dayTime(status.since)}${status.by ? `, connected by ${status.by}` : ''}.` : null;
  return (
    <VStack gap={4}>
      <HStack gap={4} vAlign="center">
        <StackItem size="fill">
          <VStack gap={1}>
            <HStack gap={2} vAlign="center">
              <StatusDot variant="success" label="Connected" />
              <Text weight="semibold">{status.email ? `Connected as ${status.email}` : 'Connected'}</Text>
            </HStack>
            {since ? (
              <Text type="supporting" color="secondary">
                {since}
              </Text>
            ) : null}
          </VStack>
        </StackItem>
        <Button label="Disconnect" onClick={() => setAsking(true)} />
      </HStack>
      <Text type="supporting" color="secondary">
        Everyone on the team can press Send to Drive now. Their files go from their laptops straight into the folder Tavio Generator of this Drive. The app can see only the files it
        puts there itself, and it never deletes anything there.
      </Text>
      <Ask isOpen={asking} isBusy={leaving} onClose={() => setAsking(false)} onYes={() => void disconnect()} />
    </VStack>
  );
}

/** Disconnect asks first, and says what stays. */
function Ask({ isOpen, isBusy, onClose, onYes }: { isOpen: boolean; isBusy: boolean; onClose(): void; onYes(): void }) {
  return (
    <AlertDialog
      isOpen={isOpen}
      onOpenChange={(open) => (open || isBusy ? undefined : onClose())}
      title="Disconnect Google Drive?"
      description="The files that are in the Drive stay there, and the app still says where they are. Nobody on the team can send new files until you connect again."
      actionLabel="Disconnect"
      cancelLabel="Keep it connected"
      isActionLoading={isBusy}
      onAction={onYes}
      width={480}
    />
  );
}
