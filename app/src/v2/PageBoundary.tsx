// A page that breaks while it draws does not leave an empty window: the menu stays, and the page's own area says
// what happened and offers to draw the page again. The frame gives each page a boundary of its own (a `key`), so
// going to another page always works.
import { Component } from 'react';
import type { ErrorInfo, ReactNode } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';

export class PageBoundary extends Component<{ children: ReactNode }, { isBroken: boolean }> {
  state = { isBroken: false };

  static getDerivedStateFromError(): { isBroken: boolean } {
    return { isBroken: true };
  }

  componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error('a page broke while it was drawn', error, info.componentStack);
  }

  render(): ReactNode {
    if (!this.state.isBroken) return this.props.children;
    return (
      <Center height="100%">
        <EmptyState
          title="This page hit a problem."
          description="Nothing is lost. Reload the page, or pick another page in the menu."
          actions={<Button label="Reload the page" variant="primary" onClick={() => this.setState({ isBroken: false })} />}
        />
      </Center>
    );
  }
}
