// What "Get in 4K" asks or says when Google Flow does not simply hand the file over (`flowBigger.ts`):
// - Google Flow asks credits for this size: "This uses 50 Google credits. Get it?" Nothing is spent without a yes.
// - Google Flow's limit for these downloads is reached: the plain sentence, and Google Flow's own words when it gave
//   any. Nothing else changes.
// Like every dialog of the project page it closes on a click beside it, on Escape and with its cross (= no).
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { sizeLabel } from '../../lib/flow';
import { getBigger, useFlowAsk } from './flowBigger';

export function FlowBiggerAsk() {
  const ask = useFlowAsk((s) => s.ask);
  const close = () => useFlowAsk.setState({ ask: null });
  if (ask === null) return null;
  if (ask.kind === 'credits') {
    const label = sizeLabel(ask.size);
    const price = ask.credits !== null && ask.credits > 0 ? `${ask.credits} Google ${ask.credits === 1 ? 'credit' : 'credits'}` : 'Google credits';
    return (
      <Dialog isOpen onOpenChange={(open) => (open ? undefined : close())} purpose="info" width={440}>
        <Layout
          height="auto"
          header={<DialogHeader title={`Get it in ${label}?`} onOpenChange={close} />}
          content={
            <LayoutContent>
              <VStack gap={2} id="flow-credits-ask">
                <Text>{`This uses ${price}. Get it?`}</Text>
                <Text type="supporting" color="secondary">
                  The credits come from the company's Google account. Nothing was spent so far.
                </Text>
              </VStack>
            </LayoutContent>
          }
          footer={
            <LayoutFooter>
              <HStack gap={2} hAlign="end">
                <Button label="Not now" onClick={close} />
                <Button
                  label="Get it"
                  variant="primary"
                  onClick={() => {
                    close();
                    void getBigger(ask.id, ask.size, true);
                  }}
                />
              </HStack>
            </LayoutFooter>
          }
        />
      </Dialog>
    );
  }
  return (
    // 480 wide: the title fits on one line
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : close())} purpose="info" width={480}>
      <Layout
        height="auto"
        header={<DialogHeader title="Google Flow's limit is reached" onOpenChange={close} />}
        content={
          <LayoutContent>
            <VStack gap={2} id="flow-limit">
              <Text>{ask.text}</Text>
              {ask.says ? (
                <Text type="supporting" color="secondary">
                  {`Google Flow said: "${ask.says}"`}
                </Text>
              ) : null}
              <Text type="supporting" color="secondary">
                The whole team shares this limit. Your item is as it was.
              </Text>
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="OK" variant="primary" onClick={close} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}
