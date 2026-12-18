// A page that is not built yet: its name, what it will hold, and nothing to click.
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Heading } from '@astryxdesign/core/Heading';

export function Soon({ title, text }: { title: string; text: string }) {
  return (
    <Layout
      header={
        <LayoutHeader hasDivider padding={6}>
          <Heading level={1}>{title}</Heading>
        </LayoutHeader>
      }
      content={
        <LayoutContent role="main" padding={6}>
          <Center>
            <EmptyState title="This page is being built" description={text} />
          </Center>
        </LayoutContent>
      }
    />
  );
}
