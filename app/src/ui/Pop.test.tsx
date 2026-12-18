import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, test, vi } from 'vitest';
import { Opt, Pop, Range, Tog } from './Pop';

describe('Pop', () => {
  test('a popover opens, picks and closes with Escape', async () => {
    const picked = vi.fn();
    render(
      <Pop label="Sort by" trigger={<button>Sort</button>}>
        <Opt on onSelect={picked}>Name</Opt>
        <Tog on={false} label="Hide failed" onChange={() => {}} />
      </Pop>,
    );
    expect(screen.queryByText('Name')).toBeNull();
    await userEvent.click(screen.getByText('Sort'));
    expect(screen.getByLabelText('Sort by')).toBeTruthy();
    expect(screen.getByRole('switch', { name: 'Hide failed' }).getAttribute('aria-checked')).toBe('false');
    await userEvent.click(screen.getByText('Name'));
    expect(picked).toHaveBeenCalledTimes(1);
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByText('Name')).toBeNull();
    expect(document.activeElement).toBe(screen.getByText('Sort'));
  });

  test('a press outside closes it', async () => {
    render(
      <div>
        <p>elsewhere</p>
        <Pop label="Sort by" trigger={<button>Sort</button>}><Opt onSelect={() => {}}>Name</Opt></Pop>
      </div>,
    );
    await userEvent.click(screen.getByText('Sort'));
    expect(screen.getByText('Name')).toBeTruthy();
    await userEvent.click(screen.getByText('elsewhere'));
    expect(screen.queryByText('Name')).toBeNull();
  });

  test('Tog reports the new value', async () => {
    const changed = vi.fn();
    render(<Tog on={false} label="Sound" hint="Plays audio" onChange={changed} />);
    await userEvent.click(screen.getByRole('switch', { name: 'Sound' }));
    expect(changed).toHaveBeenCalledWith(true);
  });

  test('Range changes with the arrow keys', async () => {
    const changed = vi.fn();
    render(<Range label="Duration" min={4} max={30} value={10} onChange={changed} />);
    const slider = screen.getByRole('slider', { name: 'Duration' });
    slider.focus();
    await userEvent.keyboard('{ArrowRight}');
    expect(changed).toHaveBeenCalledWith(11);
  });
});
