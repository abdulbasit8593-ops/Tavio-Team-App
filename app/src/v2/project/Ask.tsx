// A short question before something is done ("Remove this from your gallery?"): a title, one sentence, Cancel and the
// answer. Like every dialog of the project page it closes on a click beside it, on Escape and with its cross.
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { HStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';

export function Ask(props: {
  title: string;
  description: string;
  /** The words of the button that does it. */
  actionLabel: string;
  cancelLabel?: string;
  onAction(): void;
  onClose(): void;
}) {
  const { title, description, actionLabel, cancelLabel = 'Cancel', onAction, onClose } = props;
  return (
    // 480 wide: the longest title, "Remove this from your gallery?", fits on one line
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : onClose())} purpose="info" width={480}>
      <Layout
        height="auto"
        header={<DialogHeader title={title} onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <Text color="secondary">{description}</Text>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label={cancelLabel} onClick={onClose} />
              <Button label={actionLabel} variant="destructive" onClick={onAction} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}
