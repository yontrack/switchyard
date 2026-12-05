import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { StartupDialog } from './core/types';

// Issue #13: AppSnapshot.startupCard opens a card at start-up (commands.md revision 6).
// Issue #10: AppSnapshot.startupDialog opens a dialog at start-up (commands.md revision 18).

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

/** Two boards, so a board dialog must select its own board, not the first one. */
function withDialog(dialog: (boardId: string) => StartupDialog | null) {
  return new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      c.seedBoard('Work', ['Todo']);
      const { board } = c.seedBoard('Docs', ['Todo']);
      c.startupDialog = dialog(board.id);
    },
  });
}

describe('start-up dialog', () => {
  it('returns null from the mock by default', async () => {
    expect((await seeded(false).core.appSnapshot()).startupDialog).toBeNull();
  });

  it('opens Settings on the named tab', async () => {
    window.localStorage.removeItem('switchyard.settingsTab');
    render(<App core={withDialog(() => ({ kind: 'settings', tab: 'instructions' }))} />);
    const dialog = await screen.findByRole('dialog', { name: 'Settings' });
    expect(within(dialog).getByRole('tab', { name: 'Instructions' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('opens Board settings of the named board, and selects that board', async () => {
    render(<App core={withDialog((id) => ({ kind: 'boardSettings', boardId: id }))} />);
    await screen.findByRole('dialog', { name: 'Board settings: Docs' });
    expect(screen.getByRole('main', { name: 'Board Docs' })).toBeVisible();
    expect(screen.queryByRole('dialog', { name: /^Effective instructions/ })).toBeNull();
  });

  it('opens the effective instructions preview over Board settings', async () => {
    render(<App core={withDialog((id) => ({ kind: 'instructionsPreview', boardId: id }))} />);
    await screen.findByRole('dialog', { name: 'Effective instructions: Docs' });
    expect(screen.getByRole('dialog', { name: 'Board settings: Docs' })).toBeInTheDocument();
  });

  it('opens it once: closing it does not bring it back', async () => {
    render(<App core={withDialog((id) => ({ kind: 'boardSettings', boardId: id }))} />);
    const dialog = await screen.findByRole('dialog', { name: 'Board settings: Docs' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Done' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Board settings: Docs' })).toBeNull(),
    );
    fireEvent.click(screen.getByRole('button', { name: /^Work/ }));
    fireEvent.click(screen.getByRole('button', { name: /^Docs/ }));
    await screen.findByRole('main', { name: 'Board Docs' });
    expect(screen.queryByRole('dialog', { name: 'Board settings: Docs' })).toBeNull();
  });

  it('opens nothing when startupDialog is null', async () => {
    render(<App core={withDialog(() => null)} />);
    await screen.findByRole('main', { name: 'Board Work' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
