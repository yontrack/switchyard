import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';

// Issue #13: AppSnapshot.startupCard opens a card at start-up (commands.md revision 6).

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
    attachCustomKeyEventHandler(): void {}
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

afterEach(cleanup);

function seeded(startup: boolean) {
  let cardId = '';
  const core = new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      const { board, columns } = c.seedBoard('Work', ['Todo']);
      const card = c.seedCard({
        boardId: board.id,
        columnId: columns[0]?.id ?? '',
        title: 'Screenshot card',
      });
      cardId = card.id;
      if (startup) c.startupCard = card.id;
    },
  });
  return { core, cardId: () => cardId };
}

describe('start-up card', () => {
  it('returns null from the mock by default', async () => {
    expect((await seeded(false).core.appSnapshot()).startupCard).toBeNull();
  });

  it('opens the card drawer when the snapshot names a startup card', async () => {
    const { core, cardId } = seeded(true);
    expect((await core.appSnapshot()).startupCard).toBe(cardId());
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board Work' });
    expect(
      await screen.findByRole('complementary', { name: 'Card Screenshot card' }),
    ).toBeVisible();
  });

  it('opens nothing when startupCard is null', async () => {
    const { core } = seeded(false);
    render(<App core={core} />);
    await screen.findByRole('button', { name: /^Screenshot card,/ });
    expect(screen.queryByRole('complementary', { name: /^Card / })).toBeNull();
  });
});
