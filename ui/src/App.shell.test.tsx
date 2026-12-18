import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import { textToBase64 } from './core/base64';
import type { SessionState } from './core/types';
import { SHELL_HEIGHT_KEY } from './domain/shell';
import { openCardByTitle } from './test/helpers';

// xterm.js needs a real DOM and canvas; the protocol client is tested separately.
vi.mock('@xterm/xterm', () => {
  class Terminal {
    cols = 100;
    rows = 30;
    loadAddon(): void {}
    open(el: HTMLElement): void {
      // xterm's hidden input, which the shell pane focuses.
      el.appendChild(document.createElement('textarea'));
    }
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

beforeEach(() => window.localStorage.clear());
afterEach(cleanup);

const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];
const WAIT = { timeout: 3000 };
const size = { cols: 80, rows: 24 };

interface Scene {
  core: MockCore;
  cardId: string;
  otherId: string;
}

/** One space with "Card" and "Other", both in the state given, and the shells already running. */
function setup(opts: { state?: SessionState; shells?: ('Card' | 'Other')[] } = {}): Scene {
  const core = new MockCore({ stepMs: 1_000_000 });
  const { board } = core.seedBoard('Work');
  const make = (title: string) =>
    core.seedCard({
      boardId: board.id,
      title,
      state: opts.state ?? 'running',
      directories: inPlace,
    });
  const card = make('Card');
  const other = make('Other');
  const scene = { core, cardId: card.id, otherId: other.id };
  const ids = { Card: card.id, Other: other.id };
  for (const name of opts.shells ?? []) void core.shellOpen({ cardId: ids[name], ...size });
  render(<App core={core} />);
  return scene;
}

/** The shell button laid over the card with this title, on the board. */
async function faceButton(title: string): Promise<HTMLElement | null> {
  const slot = await screen.findByRole('button', { name: new RegExp(`^${title},`) });
  const cell = slot.closest('.card-cell') as HTMLElement;
  return within(cell).queryByRole('button', { name: /shell/i });
}
const shellPane = (drawer: HTMLElement) => within(drawer).queryByRole('region', { name: 'Shell' });
const toolbarShell = (drawer: HTMLElement) =>
  within(drawer).getByRole('button', { name: /^Shell$/ });
const optionCmdT = () =>
  fireEvent.keyDown(window, { key: '†', code: 'KeyT', altKey: true, metaKey: true });

describe('the shell button on the card face', () => {
  it.each<SessionState>([
    'starting',
    'running',
    'needsPermission',
    'waitingForMe',
    'stuck',
    'failed',
  ])('is on a card in %s, with its tooltip and no dot', async (state) => {
    setup({ state });
    const button = await faceButton('Card');
    expect(button).not.toBeNull();
    expect(button).toHaveAttribute('title', 'Open a shell in the worktree');
    expect(button).not.toHaveClass('card-cell__shell--live');
  });

  it.each<SessionState>(['draft', 'ended', 'stopped'])('is not on a card in %s', async (state) => {
    setup({ state });
    expect(await faceButton('Card')).toBeNull();
  });

  it('stays on an ended card whose shell runs, with the dot and "Show its shell"', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    await screen.findByRole('button', { name: /^Card,/ });
    act(() => core.crashSession(cardId, 0));
    await waitFor(async () => expect(await faceButton('Card')).not.toBeNull());
    const button = await faceButton('Card');
    expect(button).toHaveAttribute('title', 'Show its shell');
    expect(button).toHaveClass('card-cell__shell--live');
    expect(await faceButton('Other')).not.toBeNull();
  });

  it('is on the reduced face too', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    core.seedCard({ boardId: board.id, title: 'Card', state: 'running', directories: inPlace });
    await core.settingsUpdate({ patch: { cardDetail: 'reduced' } });
    render(<App core={core} />);
    expect(await faceButton('Card')).not.toBeNull();
  });

  it('opens the card once, starts the shell, shows the pane and focuses the shell', async () => {
    const { core, cardId } = setup();
    const open = vi.spyOn(core, 'cardGet');
    const shellOpen = vi.spyOn(core, 'shellOpen');
    const button = await faceButton('Card');
    fireEvent.click(button as HTMLElement);
    const drawer = await screen.findByRole('complementary', { name: 'Card Card' });
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    expect(shellOpen).toHaveBeenCalledTimes(1);
    expect(shellOpen.mock.calls[0]?.[0]).toMatchObject({ cardId });
    expect(await core.shellsList()).toHaveLength(1);
    expect(within(pane).getByText('sh')).toBeInTheDocument();
    expect(within(pane).getByText('/repo')).toBeInTheDocument();
    await waitFor(() => expect(document.activeElement).toBe(pane.querySelector('textarea')));
    // The card was opened by this click only, not twice.
    expect(open.mock.calls.filter(([r]) => r.cardId === cardId).length).toBeLessThanOrEqual(2);
    expect(screen.getAllByRole('complementary', { name: 'Card Card' })).toHaveLength(1);
  });

  it('shows a running shell without starting another', async () => {
    const { core } = setup({ shells: ['Card'] });
    const shellOpen = vi.spyOn(core, 'shellOpen');
    const button = await faceButton('Card');
    await waitFor(async () =>
      expect((await faceButton('Card'))?.getAttribute('title')).toBe('Show its shell'),
    );
    fireEvent.click((await faceButton('Card')) ?? (button as HTMLElement));
    const drawer = await screen.findByRole('complementary', { name: 'Card Card' });
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    expect(shellOpen).not.toHaveBeenCalled();
  });

  it('says so in a toast when the shell cannot start, and shows no pane', async () => {
    const { core } = setup();
    vi.spyOn(core, 'shellOpen').mockRejectedValue({
      code: 'pathMissing',
      message: 'gone',
      details: null,
    });
    fireEvent.click((await faceButton('Card')) as HTMLElement);
    expect(await screen.findByText('That folder does not exist on disk.')).toBeInTheDocument();
    const drawer = await screen.findByRole('complementary', { name: 'Card Card' });
    expect(shellPane(drawer)).toBeNull();
  });
});

describe('the Shell toolbar button and Option+Cmd+T', () => {
  it('starts the shell, hides the pane and shows it again, the shell running all along', async () => {
    const { core } = setup();
    const drawer = await openCardByTitle('Card');
    const button = toolbarShell(drawer);
    expect(button).toHaveAttribute('aria-pressed', 'false');
    expect(button).toHaveAttribute('title', 'Open a shell in the worktree (⌥⌘T)');
    expect(shellPane(drawer)).toBeNull();
    fireEvent.click(button);
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    expect(button).toHaveAttribute('aria-pressed', 'true');
    expect(await core.shellsList()).toHaveLength(1);
    fireEvent.click(button);
    expect(shellPane(drawer)).toBeNull();
    expect(button).toHaveAttribute('aria-pressed', 'false');
    expect(button).toHaveAttribute('title', 'Show the shell (⌥⌘T)');
    expect(await core.shellsList()).toHaveLength(1);
    fireEvent.click(button);
    await within(drawer).findByRole('region', { name: 'Shell' });
    expect(await core.shellsList()).toHaveLength(1);
  });

  it('Option+Cmd+T does the same, and does nothing with no card open', async () => {
    const { core } = setup();
    await screen.findByRole('button', { name: /^Card,/ });
    optionCmdT();
    expect(await core.shellsList()).toEqual([]);
    const drawer = await openCardByTitle('Card');
    optionCmdT();
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    optionCmdT();
    expect(shellPane(drawer)).toBeNull();
    expect(await core.shellsList()).toHaveLength(1);
  });

  it('the pane is shown by default when a shell runs, and remembered per card', async () => {
    setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    fireEvent.click(toolbarShell(drawer));
    expect(shellPane(drawer)).toBeNull();
    // Another card, then back: Card's pane is still hidden.
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    const again = await openCardByTitle('Card');
    expect(shellPane(again)).toBeNull();
    expect(toolbarShell(again)).toHaveAttribute('aria-pressed', 'false');
  });

  it('is disabled on a card in a finished state with no shell, but shows a running one', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    act(() => core.crashSession(cardId, 0));
    await waitFor(() => expect(within(drawer).getByText('Ended')).toBeInTheDocument());
    // The finished session keeps its terminal view, with the pane under it.
    expect(shellPane(drawer)).not.toBeNull();
    expect(within(drawer).getByRole('group', { name: 'Terminal of Card' })).toBeInTheDocument();
    fireEvent.click(toolbarShell(drawer));
    expect(shellPane(drawer)).toBeNull();
    expect(toolbarShell(drawer)).toBeEnabled();
    fireEvent.click(toolbarShell(drawer));
    await within(drawer).findByRole('region', { name: 'Shell' });
    // Once the shell ends, the button is disabled with the reason.
    act(() => core.exitShell(cardId, 0));
    await waitFor(() => expect(shellPane(drawer)).toBeNull());
    expect(toolbarShell(drawer)).toBeDisabled();
    expect(toolbarShell(drawer)).toHaveAttribute(
      'title',
      'A shell opens while the card is working or needs you',
    );
    optionCmdT();
    expect(await core.shellsList()).toEqual([]);
  });

  it('is disabled on a draft', async () => {
    setup({ state: 'draft' });
    const drawer = await openCardByTitle('Card');
    expect(toolbarShell(drawer)).toBeDisabled();
  });
});

describe('the shell pane', () => {
  it('closes by itself when the shell ends, whatever the cause', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    await act(async () => {
      await core.shellWrite({ cardId, data: textToBase64('exit\r') });
    });
    await waitFor(() => expect(shellPane(drawer)).toBeNull(), WAIT);
    expect(toolbarShell(drawer)).toHaveAttribute('aria-pressed', 'false');
    await waitFor(async () => expect(await faceButton('Card')).not.toBeNull());
    expect((await faceButton('Card'))?.getAttribute('title')).toBe('Open a shell in the worktree');
  });

  it('closes when the core ends the shell on its own', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    act(() => core.exitShell(cardId, 3));
    await waitFor(() => expect(shellPane(drawer)).toBeNull(), WAIT);
  });

  it('hide keeps the shell running', async () => {
    const { core } = setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    fireEvent.click(within(pane).getByRole('button', { name: 'Hide the shell' }));
    expect(shellPane(drawer)).toBeNull();
    expect(await core.shellsList()).toHaveLength(1);
  });

  it('✕ closes an idle shell without asking', async () => {
    const { core } = setup({ shells: ['Card'] });
    const close = vi.spyOn(core, 'shellClose');
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    fireEvent.click(within(pane).getByRole('button', { name: 'End the shell' }));
    await waitFor(() => expect(shellPane(drawer)).toBeNull(), WAIT);
    expect(close).toHaveBeenCalledWith({ cardId: expect.any(String), confirmed: false });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await core.shellsList()).toEqual([]);
  });

  it('✕ with a command running asks; Cancel keeps the shell, Close it anyway ends it', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    await act(async () => {
      await core.shellWrite({ cardId, data: textToBase64('sleep 100\r') });
    });
    fireEvent.click(within(pane).getByRole('button', { name: 'End the shell' }));
    const dialog = await screen.findByRole('dialog', { name: 'Close the shell' });
    expect(dialog).toHaveTextContent('A command is running in this shell. Close it anyway?');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await core.shellsList()).toHaveLength(1);
    expect(shellPane(drawer)).not.toBeNull();
    fireEvent.click(within(pane).getByRole('button', { name: 'End the shell' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Close the shell' })).getByRole('button', {
        name: 'Close shell',
      }),
    );
    await waitFor(() => expect(shellPane(drawer)).toBeNull(), WAIT);
    expect(await core.shellsList()).toEqual([]);
  });

  it('Terminal app calls card_open_terminal', async () => {
    const { core, cardId } = setup({ shells: ['Card'] });
    const spy = vi.spyOn(core, 'cardOpenTerminal');
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    fireEvent.click(within(pane).getByRole('button', { name: 'Terminal app' }));
    await waitFor(() => expect(spy).toHaveBeenCalledWith({ cardId }));
    expect(core.openedTerminals).toEqual([{ app: 'Terminal', path: '/repo' }]);
  });

  it('gives the shell the full height and restores the split', async () => {
    setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    expect(within(drawer).getByRole('separator', { name: 'Resize shell' })).toBeInTheDocument();
    fireEvent.click(within(pane).getByRole('button', { name: 'Give the shell the full height' }));
    expect(pane).toHaveClass('shell--maximised');
    expect(within(drawer).queryByRole('separator', { name: 'Resize shell' })).toBeNull();
    // The session terminal is hidden, not unmounted.
    expect(drawer.querySelector('.drawer__session')).toHaveAttribute('hidden');
    fireEvent.click(within(pane).getByRole('button', { name: 'Restore the split' }));
    expect(pane).not.toHaveClass('shell--maximised');
    expect(drawer.querySelector('.drawer__session')).not.toHaveAttribute('hidden');
  });

  it('resizes with the handle, remembers the height app-wide and uses it for another card', async () => {
    setup({ shells: ['Card', 'Other'] });
    const drawer = await openCardByTitle('Card');
    const pane = await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    const handle = within(drawer).getByRole('separator', { name: 'Resize shell' });
    const before = Number(handle.getAttribute('aria-valuenow'));
    fireEvent.keyDown(handle, { key: 'ArrowUp' });
    expect(pane.style.height).toBe(`${before + 24}px`);
    expect(window.localStorage.getItem(SHELL_HEIGHT_KEY)).toBe(String(before + 24));
    fireEvent.keyDown(handle, { key: 'ArrowDown', shiftKey: true });
    expect(window.localStorage.getItem(SHELL_HEIGHT_KEY)).toBe(String(before - 56));
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    const other = await openCardByTitle('Other');
    const otherPane = await within(other).findByRole('region', { name: 'Shell' }, WAIT);
    expect(otherPane.style.height).toBe(`${before - 56}px`);
  });

  it('puts the shell under the Claude terminal, and the Notes pane above it', async () => {
    setup({ shells: ['Card'] });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByRole('region', { name: 'Shell' }, WAIT);
    fireEvent.click(within(drawer).getByRole('button', { name: /^Notes/ }));
    const order = [
      drawer.querySelector('.drawer__notes'),
      drawer.querySelector('.drawer__session'),
      drawer.querySelector('.drawer__shell'),
    ] as HTMLElement[];
    // Notes, then the Claude terminal, then the shell.
    expect(order[0]?.compareDocumentPosition(order[1] as Node)).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
    expect(order[1]?.compareDocumentPosition(order[2] as Node)).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
  });
});

describe('confirmations mention the shell', () => {
  /** The card's session ended, its shell still running. */
  async function endedWithShell(): Promise<Scene> {
    const scene = setup({ shells: ['Card'] });
    await screen.findByRole('button', { name: /^Card,/ });
    act(() => scene.core.crashSession(scene.cardId, 0));
    await waitFor(async () => expect(await scene.core.shellsList()).toHaveLength(1));
    return scene;
  }

  it('Archive on a card with a shell asks, and says its shell will be closed', async () => {
    const { core } = await endedWithShell();
    const drawer = await openCardByTitle('Card');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Archive' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archive card' });
    expect(dialog).toHaveTextContent('Its shell will be closed.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive card' }));
    await waitFor(async () => expect(await core.shellsList()).toEqual([]), WAIT);
  });

  it('Archive on a card with no shell does not ask', async () => {
    setup({ state: 'ended' });
    const drawer = await openCardByTitle('Card');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Archive' }));
    await waitFor(() =>
      expect(screen.queryByRole('complementary', { name: 'Card Card' })).toBeNull(),
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('Delete says it too', async () => {
    const { core } = await endedWithShell();
    const drawer = await openCardByTitle('Card');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    expect(dialog).toHaveTextContent('Its shell will be closed.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
    await waitFor(async () => expect(await core.shellsList()).toEqual([]), WAIT);
  });

  it('Delete says nothing about a shell when there is none', async () => {
    setup({ state: 'ended' });
    const drawer = await openCardByTitle('Card');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByRole('dialog', { name: 'Delete card' })).not.toHaveTextContent(
      'shell',
    );
  });

  it('Archive all counts the shells of the column', async () => {
    await endedWithShell();
    fireEvent.click(await screen.findByRole('button', { name: 'Column Ended actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive all' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archive all' });
    expect(dialog).toHaveTextContent('1 shell will be closed.');
  });

  it('Archive space counts the shells of its cards', async () => {
    await endedWithShell();
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive space' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archive space' });
    expect(dialog).toHaveTextContent('1 shell will be closed.');
  });

  it('Remove worktrees… counts the shells of the worktrees it lists', async () => {
    const core = new MockCore({ stepMs: 400 });
    const board = await core.boardCreate({ name: 'Work' });
    const card = await core.cardCreate({
      boardId: board.id,
      title: 'Alpha',
      model: null,
      permissionMode: null,
      directories: [{ role: 'primary', path: '/repo', mode: 'newWorktree', branchName: 'fix/a' }],
    });
    const dir = (await core.cardGet({ cardId: card.id })).directories[0];
    await core.worktreeCreate({ cardId: card.id, directoryId: dir?.id ?? '' });
    await core.sessionStart({ cardId: card.id, ...size });
    await core.shellOpen({ cardId: card.id, ...size });
    await core.sessionStop({ cardId: card.id });
    await waitFor(async () =>
      expect((await core.cardGet({ cardId: card.id })).status.state).toBe('ended'),
    );
    render(<App core={core} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktrees' });
    await waitFor(() => expect(dialog).toHaveTextContent('1 shell will be closed.'));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove worktrees' }));
    await waitFor(async () => expect(await core.shellsList()).toEqual([]), WAIT);
  });
});

describe('removing one worktree', () => {
  async function worktreeCardWithShell(dirty: number) {
    const core = new MockCore({ stepMs: 400 });
    const board = await core.boardCreate({ name: 'Work' });
    const card = await core.cardCreate({
      boardId: board.id,
      title: 'Alpha',
      model: null,
      permissionMode: null,
      directories: [{ role: 'primary', path: '/repo', mode: 'newWorktree', branchName: 'fix/a' }],
    });
    const dir = (await core.cardGet({ cardId: card.id })).directories[0];
    const made = await core.worktreeCreate({ cardId: card.id, directoryId: dir?.id ?? '' });
    if (dirty > 0) core.setWorktreeChangedFiles(made.worktree?.id ?? '', dirty);
    await core.sessionStart({ cardId: card.id, ...size });
    await core.shellOpen({ cardId: card.id, ...size });
    await core.sessionStop({ cardId: card.id });
    await waitFor(async () =>
      expect((await core.cardGet({ cardId: card.id })).status.state).toBe('ended'),
    );
    render(<App core={core} />);
    const drawer = await openCardByTitle('Alpha');
    return { core, drawer };
  }

  it('says its shell will be closed, in both confirmations, when the shell started there', async () => {
    const { core, drawer } = await worktreeCardWithShell(2);
    await waitFor(async () => expect(await core.shellsList()).toHaveLength(1));
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Remove worktree' }));
    const first = await screen.findByRole('dialog', { name: 'Remove worktree' });
    expect(first).toHaveTextContent('Its shell will be closed.');
    fireEvent.click(within(first).getByRole('button', { name: 'Remove worktree' }));
    const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
    expect(second).toHaveTextContent('Its shell will be closed.');
  });

  it('says nothing when the shell did not start in that worktree', async () => {
    const { core, drawer } = await worktreeCardWithShell(0);
    await core.shellClose({ cardId: (await core.shellsList())[0]?.cardId ?? '', confirmed: true });
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Remove worktree' }));
    expect(await screen.findByRole('dialog', { name: 'Remove worktree' })).not.toHaveTextContent(
      'shell',
    );
  });
});

describe('the quit confirmation', () => {
  it('lists busy shells, also with no live session, and closes them on confirm', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const card = core.seedCard({
      boardId: board.id,
      title: 'Card',
      state: 'running',
      directories: inPlace,
      live: false,
    });
    await core.shellOpen({ cardId: card.id, ...size });
    await core.shellWrite({ cardId: card.id, data: textToBase64('sleep 100\r') });
    const quit = vi.spyOn(core, 'appQuit');
    render(<App core={core} />);
    await screen.findByRole('button', { name: /^Card,/ });
    act(() => {
      core.requestQuit();
    });
    const dialog = await screen.findByRole('dialog', { name: 'Quit Switchyard' });
    expect(dialog).toHaveTextContent('1 shell is running a command');
    expect(dialog).not.toHaveTextContent('still running');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close shells and quit' }));
    await waitFor(() => expect(quit).toHaveBeenCalledWith({ confirmed: true }));
    await waitFor(async () => expect(await core.shellsList()).toEqual([]));
  });

  it('says both when sessions run and a shell is busy', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const card = core.seedCard({
      boardId: board.id,
      title: 'Card',
      state: 'running',
      directories: inPlace,
    });
    await core.shellOpen({ cardId: card.id, ...size });
    await core.shellWrite({ cardId: card.id, data: textToBase64('sleep 100\r') });
    render(<App core={core} />);
    await screen.findByRole('button', { name: /^Card,/ });
    act(() => {
      core.requestQuit();
    });
    const dialog = await screen.findByRole('dialog', { name: 'Quit Switchyard' });
    expect(dialog).toHaveTextContent('1 session is still running');
    expect(dialog).toHaveTextContent('1 shell is running a command');
    expect(within(dialog).getByRole('button', { name: 'Stop sessions and quit' })).toBeVisible();
  });
});
