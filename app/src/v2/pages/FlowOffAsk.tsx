// The warning before Google Flow is switched off, for the whole team (the Keys page), for the models of the one
// switch (Models and APIs) or for one model (its "Made with"): those models are then made with the paid API again,
// and every take costs money. It names the models and, since only managers see these pages, the API's price of each
// where one is known. Nothing changes until "Switch off" is pressed; a click beside the dialog, Escape and its cross
// keep Google Flow.
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { HStack, VStack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import warning from '@material-symbols/svg-400/rounded/warning.svg?raw';
import { priceLine } from '../../lib/manageModels';
import type { ManagedModel } from '../../lib/manageModels';
import { Sym } from '../../ui/Sym';

/** What the costs-money mark says under the pointer. */
export const COSTS_MONEY = 'Costs money on the API. Google Flow makes it at no cost in dollars.';

/** The small orange mark of a model Google Flow could make but that is made with the paid API. */
export function CostsMoneyMark() {
  return <Sym svg={warning} size={18} className="tv-costs-money" title={COSTS_MONEY} />;
}

export function FlowOffAsk(props: {
  /** The models that go back to the paid API. */
  models: ManagedModel[];
  /** The words of the button that does it: "Switch off", or "Use the paid API" for one model. */
  offLabel?: string;
  onKeep(): void;
  onOff(): void;
}) {
  const { models, offLabel = 'Switch off', onKeep, onOff } = props;
  const n = models.length;
  const lead =
    n === 0
      ? 'No model is made with Google Flow now. Models that are set to it later will be made with the paid API, and every take then costs money.'
      : n === 1
        ? `${models[0].label} will be made with the paid API again. Every take then costs money.`
        : `These ${n} models will be made with the paid API again. Every take then costs money.`;
  return (
    <Dialog isOpen onOpenChange={(open) => (open ? undefined : onKeep())} purpose="info" width={520}>
      <Layout
        height="auto"
        header={
          <DialogHeader title="It is going to cost more" startContent={<Sym svg={warning} size={22} className="tv-costs-money" />} onOpenChange={onKeep} />
        }
        content={
          <LayoutContent>
            <VStack gap={4} id="flow-off-ask">
              <Text>{lead}</Text>
              {n > 0 ? (
                <MetadataList label={{ position: 'start', width: 220 }}>
                  {models.map((m) => (
                    <MetadataListItem key={m.id} label={m.label}>
                      {priceLine(m) ?? 'The API has no price for it'}
                    </MetadataListItem>
                  ))}
                </MetadataList>
              ) : null}
              <Text type="supporting" color="secondary">
                {`With Google Flow ${n === 1 ? 'it costs' : 'these cost'} nothing in dollars. What is being made right now is finished as it was started.`}
              </Text>
            </VStack>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} hAlign="end">
              <Button label="Keep Google Flow" variant="primary" onClick={onKeep} />
              <Button label={offLabel} variant="destructive" onClick={onOff} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}
