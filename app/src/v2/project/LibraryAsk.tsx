// The two questions of the library: "Save to the library" asks for a short name (optional), and "Take out of the
// library" asks before it does. One place for the gallery's menus, the viewer and the Library page: they all open a
// question in `useLibraryAsk`, and whichever page is open shows this.
import { useEffect, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useFirstFocus } from '../firstFocus';
import { Ask } from './Ask';
import { saveToLibrary, takeOut, useLibraryAsk } from './libraryActions';

/** The longest name a clip takes (the server's limit). */
const NAME_MAX = 120;

export function LibraryAsk() {
  const ask = useLibraryAsk((s) => s.ask);
  const [name, setName] = useState('');
  // while the name is being saved the dialog stays (a click beside it, Escape and its cross wait)
  const [busy, setBusy] = useState(false);
  const close = () => {
    if (!busy) useLibraryAsk.setState({ ask: null });
  };
  const nameField = useFirstFocus(ask !== null && ask.kind !== 'remove');

  // each question starts with its own name: empty for a new save, the clip's name for a new name
  useEffect(() => {
    setName(ask?.name ?? '');
  }, [ask]);

  if (!ask) return null;

  if (ask.kind === 'remove') {
    return (
      <Ask
        title="Take this out of the library?"
        description={`It leaves the Library for everyone on the team. Nothing is erased: the ${ask.noun} stays in its project, and it can be saved again.`}
        actionLabel="Take it out"
        onClose={close}
        onAction={() => void takeOut(ask)}
      />
    );
  }

  const renaming = ask.kind === 'rename';
  const tooLong = name.trim().length > NAME_MAX;
  const save = async () => {
    if (tooLong || busy) return;
    setBusy(true);
    try {
      await saveToLibrary(ask, name);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog isOpen onOpenChange={(isOpen) => (isOpen ? undefined : close())} purpose="info" width={480}>
      <Layout
        height="auto"
        header={
          <DialogHeader
            title={renaming ? 'Change the name' : 'Save to the library'}
            subtitle={renaming ? 'The name everyone finds this clip by' : `Everyone on the team will find this ${ask.noun} in the Library`}
            onOpenChange={close}
          />
        }
        content={
          <LayoutContent>
            <VStack gap={3}>
              <TextInput
                label="Name (optional)"
                placeholder="A few words to find it by: dog scratching ear, close-up"
                value={name}
                onChange={setName}
                onEnter={() => void save()}
                autoComplete="off"
                ref={nameField}
                hasAutoFocus
                status={tooLong ? { type: 'error', message: `A name can be ${NAME_MAX} characters at most.` } : undefined}
              />
              <Text type="supporting" color="secondary">
                {renaming
                  ? 'The search also looks in the prompt and the name of who made it.'
                  : 'The search also looks in the prompt and the name of who made it, so a name is not needed. Nothing is copied or moved: it stays in this project too.'}
              </Text>
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Cancel" onClick={close} />
              <Button label={renaming ? 'Save the name' : 'Save to the library'} variant="primary" isDisabled={tooLong} clickAction={save} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}
