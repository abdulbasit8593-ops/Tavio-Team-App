// Settings > Your account: the person's own password. Someone who joined with Google has none and sets one here (the
// `takes` program in a terminal signs in with a password); someone who has one changes it, and is asked for the old one.
import { useEffect, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Divider } from '@astryxdesign/core/Divider';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { HStack, StackItem, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { sentenceOf } from '../../lib/manage';
import { MIN_PASSWORD_CHARS, myPassword, setMyPassword } from '../../lib/password';
import type { PasswordState } from '../../lib/password';
import { useSaving } from '../dialogs';
import { useFirstFocus } from '../firstFocus';

function PasswordDialog({ hasPassword, onClose, onDone }: { hasPassword: boolean; onClose: () => void; onDone: (state: PasswordState) => void }) {
  const [current, setCurrent] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const showToast = useToast();
  const firstField = useFirstFocus();
  const [saving, run] = useSaving();

  const save = async () => {
    if ((hasPassword && current === '') || password === '' || confirm === '') {
      setProblem('Fill in every field.');
      return;
    }
    if (password !== confirm) {
      setProblem('The two passwords are not the same.');
      setConfirm('');
      return;
    }
    if ([...password].length < MIN_PASSWORD_CHARS) {
      setProblem(`Choose a password with at least ${MIN_PASSWORD_CHARS} characters.`);
      return;
    }
    const [old, next] = [current, password];
    // the passwords leave this screen the moment they are sent
    setCurrent('');
    setPassword('');
    setConfirm('');
    try {
      const state = await setMyPassword(hasPassword ? old : null, next);
      showToast({
        body: !hasPassword
          ? 'Your password is set. You can now sign in with your email and this password too.'
          : state.sessions_ended
            ? 'Your password is changed. Your other computers were signed out.'
            : 'Your password is changed.',
        uniqueID: 'my-password',
      });
      onDone(state);
    } catch (e) {
      setProblem(sentenceOf(e, 'Could not save the password. Try again.'));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(open) => (open || saving.current ? undefined : onClose())} width={440}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title={hasPassword ? 'Change your password' : 'Set a password'}
            subtitle={hasPassword ? 'Your other computers are signed out' : 'You can then sign in with your email and this password too'}
            onOpenChange={onClose}
          />
        }
        content={
          <LayoutContent>
            <VStack gap={4}>
              {hasPassword ? (
                <TextInput
                  label="Current password"
                  type="password"
                  value={current}
                  onChange={setCurrent}
                  autoComplete="current-password"
                  ref={firstField}
                  hasAutoFocus
                />
              ) : null}
              <TextInput
                label="New password"
                description={`At least ${MIN_PASSWORD_CHARS} characters`}
                type="password"
                value={password}
                onChange={setPassword}
                autoComplete="new-password"
                ref={hasPassword ? undefined : firstField}
                hasAutoFocus={!hasPassword}
              />
              <TextInput
                label="Type it again"
                type="password"
                value={confirm}
                onChange={setConfirm}
                onEnter={() => void save()}
                autoComplete="new-password"
              />
              {problem ? (
                <Text type="supporting" color="secondary">
                  {problem}
                </Text>
              ) : null}
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={onClose} />
              <Button label={hasPassword ? 'Change the password' : 'Set the password'} variant="primary" clickAction={run(save)} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

/** One row of the account part. It is not there until the team server has said whether the person has a password. */
export function PasswordRow() {
  const [state, setState] = useState<PasswordState | null>(null);
  const [isChanging, setIsChanging] = useState(false);
  useEffect(() => {
    myPassword().then(setState, () => setState(null));
  }, []);
  if (!state) return null;
  const has = state.has_password;
  return (
    <>
      <Divider />
      <HStack gap={4} vAlign="center">
        <StackItem size="fill">
          <VStack gap={0.5}>
            <Text weight="semibold">Password</Text>
            <Text type="supporting" color="secondary">
              {has
                ? 'You can sign in with your email and your password.'
                : 'You have no password: you sign in with Google. With a password you can also sign in with your email.'}
            </Text>
          </VStack>
        </StackItem>
        <Button label={has ? 'Change the password' : 'Set a password'} onClick={() => setIsChanging(true)} />
      </HStack>
      {isChanging ? (
        <PasswordDialog
          hasPassword={has}
          onClose={() => setIsChanging(false)}
          onDone={(next) => {
            setState(next);
            setIsChanging(false);
          }}
        />
      ) : null}
    </>
  );
}
