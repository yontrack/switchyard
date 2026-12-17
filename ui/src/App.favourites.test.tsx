import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore, seedDemo } from './core/mock';
import { openCardByTitle } from './test/helpers';

// Favourite cards (commands.md 4.18): the star on the card face, Add to favourites in the card
// menu, the Favourite button of the card panel, the Favourites view and filter.

type KeyHandler = (event: KeyboardEvent) => boolean;
const terminalKeyHandlers: KeyHandler[] = [];

// xterm.js needs a real DOM and canvas; the protocol client is tested separately.
vi.mock('@xterm/xterm', () => {
  class Terminal {
    cols = 100;
    rows = 30;
    loadAddon(): void {}
    open(): void {}
    write(_data: Uint8Array, cb?: () => void): void {
      cb?.();
    }
    reset(): void {}
    resize(): void {}
    onData() {
      return { dispose() {} };
    }
    onBinary() {
      return { dispose() {} };
    }
    attachCustomKeyEventHandler(handler: KeyHandler): void {
      terminalKeyHandlers.push(handler);
    }
    getSelection(): string {
      return '';
    }
    paste(): void {}
    dispose(): void {}
  }
  return { Terminal };
});
vi.mock('@xterm/addon-fit', () => ({
  FitAddon: class {
    fit(): void {}
  },
}));
vi.mock('@xterm/xterm/css/xterm.css', () => ({}));

afterEach(() => {
  cleanup();
  terminalKeyHandlers.length = 0;
});

async function renderDemo(core = new MockCore({ seed: seedDemo, stepMs: 1_000_000 })) {
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Space Platform' });
  await screen.findByRole('region', { name: 'Column Ended' });
  return core;
}

const nav = () => within(screen.getByRole('navigation', { name: 'Spaces and views' }));
const main = () => within(screen.getByRole('main'));
const titles = () => screen.queryAllByRole('heading', { level: 3 }).map((h) => h.textContent);

describe('favourite cards', () => {
  it('stars a card from the card menu, shows the star and lists it in the Favourites view', async () => {
    const core = await renderDemo();
    const set = vi.spyOn(core, 'cardSetFavourite');
    const favourites = () => nav().getByRole('button', { name: /^Favourites/ });
    expect(favourites()).toHaveTextContent('1');
    expect(favourites().querySelector('svg.icon')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Card Dark mode for settings actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Add to favourites' }));
    await waitFor(() =>
      expect(set).toHaveBeenCalledWith(expect.objectContaining({ favourite: true })),
    );
    const face = await screen.findByRole('button', {
      name: /^Dark mode for settings, .*, favourite/,
    });
    expect(within(face).getByRole('img', { name: 'Favourite' })).toBeInTheDocument();
    await waitFor(() => expect(favourites()).toHaveTextContent('2'));

    fireEvent.click(favourites());
    await screen.findByRole('main', { name: 'View Favourites' });
    await waitFor(() =>
      expect(titles()).toEqual(
        expect.arrayContaining(['Add CSV export', 'Dark mode for settings']),
      ),
    );
    expect(titles()).toHaveLength(2);

    // The card menu removes it again; the view drops it.
    fireEvent.click(screen.getByRole('button', { name: 'Card Dark mode for settings actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove from favourites' }));
    await waitFor(() => expect(titles()).toEqual(['Add CSV export']));
    await waitFor(() => expect(favourites()).toHaveTextContent('1'));
  });

  it('toggles the favourite from the card panel without changing the state', async () => {
    const core = await renderDemo();
    const drawer = await openCardByTitle('Rate limiter design');
    const button = () => within(drawer).getByRole('button', { name: 'Favourite' });
    expect(button()).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(button());
    await waitFor(() => expect(button()).toHaveAttribute('aria-pressed', 'true'));
    const starred = await core.cardsSearch({ filter: { favourite: true } });
    expect(starred.map((c) => c.title)).toContain('Rate limiter design');
    expect(starred.find((c) => c.title === 'Rate limiter design')?.status.state).toBe('draft');
    fireEvent.click(button());
    await waitFor(() => expect(button()).toHaveAttribute('aria-pressed', 'false'));
    expect(
      (await core.cardsSearch({ filter: { favourite: true } })).map((c) => c.title),
    ).not.toContain('Rate limiter design');
  });

  it('filters favourite cards in a space with the Favourites toggle', async () => {
    const core = await renderDemo();
    const search = vi.spyOn(core, 'cardsSearch');
    const toggle = () => main().getByRole('button', { name: 'Favourites' });
    expect(toggle()).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(toggle());
    expect(toggle()).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() =>
      expect(search).toHaveBeenLastCalledWith({
        filter: { tagMode: 'any', boardIds: [expect.any(String)], favourite: true },
      }),
    );
    await waitFor(() => expect(titles()).toEqual(['Add CSV export']));
  });
});
