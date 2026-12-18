// What stands in the place of the Make form in a project that was shared with this person to look at only.
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Icon } from '@astryxdesign/core/Icon';
import { LayoutContent } from '@astryxdesign/core/Layout';
import { ViewIcon } from './icons';

export function ViewOnly({ maker }: { maker: string | null }) {
  const who = maker ?? 'the person who made it';
  return (
    <LayoutContent label="Make" padding={4}>
      <EmptyState
        isCompact
        icon={<Icon icon={ViewIcon} size="lg" color="secondary" />}
        title="You can view this project"
        description={`It was shared with you to look at, so you cannot make things in it. Ask ${who} to let you edit it.`}
      />
    </LayoutContent>
  );
}
