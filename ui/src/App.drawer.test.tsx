import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { SessionState } from './core/types';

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

const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];

type Seed = Omit<Parameters<MockCore['seedCard']>[0], 'boardId' | 'columnId' | 'title'> & {
  title?: string;
};

/** One board with one card per seed; a card is titled after its state unless the seed names it. */
function boardWith(seeds: (SessionState | Seed)[], stepMs = 1_000_000) {
  const core = new MockCore({ stepMs });
  const seeded = core.seedBoard('Work', ['Todo']);
  const column = seeded.columns[0];
  if (column === undefined) throw new Error('no column');
  for (const seed of seeds) {
    const init: Seed = typeof seed === 'string' ? { state: seed } : seed;
    core.seedCard({
      directories: inPlace,
      ...init,
      boardId: seeded.board.id,
      columnId: column.id,
      title: init.title ?? `Card ${init.state ?? 'draft'}`,
    });
  }
  render(<App core={core} />);
  return core;
}

async function openCardByTitle(title: string) {
  fireEvent.click(await screen.findByRole('button', { name: new RegExp(`^${title},`) }));
  return screen.findByRole('complementary', { name: `Card ${title}` });
}

const detailsToggle = (drawer: HTMLElement) =>
  within(drawer).getByRole('button', { name: 'Details' });
const detailsShown = (drawer: HTMLElement) =>
  within(drawer).queryByRole('region', { name: 'Card details' }) !== null;

describe('card drawer: terminal first, details on demand', () => {
  it('hides the details when a terminal is shown', async () => {
    boardWith(['running']);
    const drawer = await openCardByTitle('Card running');
    expect(within(drawer).getByRole('group', { name: 'Terminal of Card running' })).toBeVisible();
    expect(detailsToggle(drawer)).toHaveAttribute('aria-pressed', 'false');
    expect(detailsShown(drawer)).toBe(false);
  });

  it('shows the details when there is no terminal', async () => {
    boardWith(['draft']);
    const drawer = await openCardByTitle('Card draft');
    expect(detailsToggle(drawer)).toHaveAttribute('aria-pressed', 'true');
    expect(detailsShown(drawer)).toBe(true);
  });
});

describe('card drawer: the details switch', () => {
  it('flips on demand and goes back to the default when another card opens', async () => {
    boardWith(['running', 'waitingForMe']);
    let drawer = await openCardByTitle('Card running');
    fireEvent.click(detailsToggle(drawer));
    expect(detailsToggle(drawer)).toHaveAttribute('aria-pressed', 'true');
    expect(detailsShown(drawer)).toBe(true);
    fireEvent.click(detailsToggle(drawer));
    expect(detailsShown(drawer)).toBe(false);
    fireEvent.click(detailsToggle(drawer));
    drawer = await openCardByTitle('Card waitingForMe');
    expect(detailsToggle(drawer)).toHaveAttribute('aria-pressed', 'false');
    expect(detailsShown(drawer)).toBe(false);
  });

  it('goes back to the default when the terminal appears', async () => {
    boardWith(['draft']);
    const drawer = await openCardByTitle('Card draft');
    fireEvent.click(detailsToggle(drawer));
    expect(detailsShown(drawer)).toBe(false);
    fireEvent.click(detailsToggle(drawer));
    expect(detailsShown(drawer)).toBe(true);
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    await waitFor(() =>
      expect(within(drawer).getByRole('group', { name: 'Terminal of Card draft' })).toBeVisible(),
    );
    expect(detailsShown(drawer)).toBe(false);
  });
});

describe('card drawer: what stays on screen with the details hidden', () => {
  const header = (drawer: HTMLElement) => {
    const el = drawer.querySelector('header');
    if (el === null) throw new Error('no header');
    return within(el);
  };

  it('keeps Stop in the header of a live card, and moves the card actions behind the switch', async () => {
    boardWith(['running']);
    const drawer = await openCardByTitle('Card running');
    expect(header(drawer).getByRole('button', { name: 'Stop' })).toBeVisible();
    expect(within(drawer).queryByRole('button', { name: 'Move to board' })).toBeNull();
    expect(within(drawer).queryByRole('button', { name: 'Archive' })).toBeNull();
    expect(within(drawer).queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('puts Start, Resume session or Restart session in the header', async () => {
    boardWith([
      'draft',
      { state: 'ended', title: 'Resumable' },
      { state: 'ended', title: 'Restartable', noEvidence: true },
    ]);
    let drawer = await openCardByTitle('Card draft');
    expect(header(drawer).getByRole('button', { name: 'Start' })).toBeInTheDocument();
    drawer = await openCardByTitle('Resumable');
    fireEvent.click(detailsToggle(drawer));
    expect(detailsShown(drawer)).toBe(false);
    expect(header(drawer).getByRole('button', { name: 'Resume session' })).toBeVisible();
    drawer = await openCardByTitle('Restartable');
    fireEvent.click(detailsToggle(drawer));
    expect(header(drawer).getByRole('button', { name: 'Restart session' })).toBeVisible();
  });

  it('keeps the notices visible', async () => {
    boardWith([{ state: 'running', notices: [{ kind: 'answerPromptInTerminal' }] }]);
    const drawer = await openCardByTitle('Card running');
    expect(detailsShown(drawer)).toBe(false);
    const notices = within(drawer).getByRole('list', { name: 'Notices' });
    expect(within(notices).getByRole('button', { name: 'Go to terminal' })).toBeVisible();
  });
});

describe('card drawer: every button has an icon and a tooltip', () => {
  /** Every drawer button, the hidden details included; tag chips and the issue chip are chips. */
  function auditedButtons(drawer: HTMLElement) {
    return within(drawer)
      .getAllByRole('button', { hidden: true })
      .filter((b) => !b.classList.contains('tag-filter') && !b.classList.contains('chip'));
  }

  function expectIconAndTooltip(buttons: HTMLElement[]) {
    const missing = buttons
      .filter((b) => b.querySelector('svg') === null || !b.getAttribute('title'))
      .map((b) => b.getAttribute('aria-label') ?? b.textContent);
    expect(missing).toEqual([]);
  }

  it('on a live card', async () => {
    boardWith([{ state: 'running', notices: [{ kind: 'answerPromptInTerminal' }] }]);
    const drawer = await openCardByTitle('Card running');
    await within(drawer).findByRole('button', { name: 'Copy path', hidden: true });
    const buttons = auditedButtons(drawer);
    for (const name of ['Stop', 'Details', 'Rename', 'Expand', 'Close card', 'Go to terminal']) {
      expect(buttons.map((b) => b.getAttribute('aria-label') ?? b.textContent)).toContain(name);
    }
    expectIconAndTooltip(buttons);
    // A disabled button says why.
    const archive = within(drawer).getByRole('button', { name: 'Archive', hidden: true });
    expect(archive).toBeDisabled();
    expect(archive).toHaveAttribute('title', 'Stop the session first');
  });

  it('on a draft that cannot start, with Restore after expanding', async () => {
    boardWith([{ title: 'Empty', directories: [] }]);
    const drawer = await openCardByTitle('Empty');
    const start = await within(drawer).findByRole('button', { name: 'Start' });
    await waitFor(() => expect(start).toBeDisabled());
    expect(start).toHaveAttribute('title', 'Add a primary directory to start.');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Expand' }));
    expect(within(drawer).getByRole('button', { name: 'Restore' })).toHaveAttribute(
      'title',
      'Restore the drawer',
    );
    expectIconAndTooltip(auditedButtons(drawer));
  });

  it('on an ended card that can only restart', async () => {
    boardWith([{ state: 'ended', title: 'Done', noEvidence: true }]);
    const drawer = await openCardByTitle('Done');
    await within(drawer).findByRole('button', { name: 'Restart session' });
    expectIconAndTooltip(auditedButtons(drawer));
  });
});
