import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { CoreError, WorktreesScope } from './core/types';
import { openCardByTitle as openCard } from './test/helpers';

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

/** Ends a card's session the way the Stop button does, and waits until it is Ended. */
async function endCard(core: MockCore, cardId: string) {
  await core.sessionStart({ cardId, cols: 80, rows: 24 });
  await core.sessionStop({ cardId });
  await waitFor(async () => expect((await core.cardGet({ cardId })).status.state).toBe('ended'));
}

/** The first confirmation token of a `worktrees_remove` call, which the core refuses with. */
async function firstToken(core: MockCore, scope: WorktreesScope): Promise<string> {
  try {
    await core.worktreesRemove({ scope });
  } catch (error) {
    const details = (error as CoreError).details;
    if (details?.kind === 'confirmation' && details.token) return details.token;
  }
  throw new Error('no confirmation token');
}

/** Issue #17: removing worktrees with a card, the Ended column or a space. Bravo is ended. */
async function scene(opts: { dirty?: Record<string, number>; extraCard?: boolean } = {}) {
  const core = new MockCore({ stepMs: 400 });
  const board = await core.boardCreate({ name: 'Work' });
  const make = async (title: string, branch: string | null) => {
    const card = await core.cardCreate({
      boardId: board.id,
      title,
      model: null,
      permissionMode: null,
      directories: [
        branch === null
          ? { role: 'primary', path: '/repo', mode: 'inPlace' }
          : { role: 'primary', path: '/repo', mode: 'newWorktree', branchName: branch },
      ],
    });
    let worktreeId: string | null = null;
    if (branch !== null) {
      const dir = (await core.cardGet({ cardId: card.id })).directories[0];
      const made = await core.worktreeCreate({ cardId: card.id, directoryId: dir?.id ?? '' });
      worktreeId = made.worktree?.id ?? null;
      const dirty = opts.dirty?.[title];
      if (dirty && worktreeId) core.setWorktreeChangedFiles(worktreeId, dirty);
    }
    return { card, worktreeId: worktreeId ?? '' };
  };
  const a = await make('Alpha', 'fix/a');
  const b = await make('Bravo', 'fix/b');
  const plain = await make('Plain', null);
  await endCard(core, b.card.id);
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Space Work' });
  await screen.findByRole('region', { name: 'Column Ended' });
  return { core, board, a, b, plain };
}

const live = async (core: MockCore) => (await core.worktreeList({})).map((w) => w.id).sort();
const cardIds = async (core: MockCore) =>
  (await core.cardsSearch({ filter: { includeArchived: true } })).map((c) => c.title).sort();

describe('card Delete and Archive: Also remove its worktrees', () => {
  it('ticks the box by default on Delete and removes the worktree before the card', async () => {
    const { core, a } = await scene();
    const drawer = await openCard('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    const box = within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' });
    expect(box).toBeChecked();
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
    await waitFor(async () => expect(await cardIds(core)).toEqual(['Bravo', 'Plain']));
    expect(await live(core)).not.toContain(a.worktreeId);
    // Preview, then the first token at once: no extra dialog for a clean worktree.
    expect(spy).toHaveBeenCalledTimes(2);
    expect(spy.mock.calls[0]?.[0]).toEqual({ scope: { kind: 'card', cardId: a.card.id } });
    expect(spy.mock.calls[1]?.[0].confirmation?.kind).toBe('removeWorktrees');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('leaves the worktree when the box is unticked on Delete', async () => {
    const { core, a } = await scene();
    const drawer = await openCard('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
    await waitFor(async () => expect(await cardIds(core)).toEqual(['Bravo', 'Plain']));
    expect(spy).not.toHaveBeenCalled();
    expect(await live(core)).toContain(a.worktreeId);
  });

  it('shows no checkbox when the card has no worktree', async () => {
    await scene();
    const drawer = await openCard('Plain');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    expect(within(dialog).queryByRole('checkbox')).toBeNull();
  });

  it('shows no checkbox for a worktree that is already removed', async () => {
    const { core, a } = await scene();
    const first = await core
      .worktreesRemove({ scope: { kind: 'card', cardId: a.card.id } })
      .catch((e: { details: { token: string } }) => e);
    const token = (first as { details: { token: string } }).details.token;
    await core.worktreesRemove({
      scope: { kind: 'card', cardId: a.card.id },
      confirmation: { kind: 'removeWorktrees', token },
    });
    const drawer = await openCard('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    expect(within(dialog).queryByRole('checkbox')).toBeNull();
  });

  it('archives at once, with no dialog, when the card has no worktree', async () => {
    const { core } = await scene();
    const drawer = await openCard('Plain');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Archive' }));
    await waitFor(async () =>
      expect((await core.cardsSearch({ filter: {} })).map((c) => c.title).sort()).toEqual([
        'Alpha',
        'Bravo',
      ]),
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks on Archive when there is a worktree, with the box unticked by default', async () => {
    const { core, a } = await scene();
    const drawer = await openCard('Alpha');
    // Archive asks only once the card's detail, with its worktree, is read.
    await within(drawer).findAllByText(/fix\/a/);
    const archive = within(drawer).getByRole('button', { name: 'Archive' });
    expect(archive).toHaveAttribute('title');
    fireEvent.click(archive);
    const dialog = await screen.findByRole('dialog', { name: 'Archive card' });
    expect(
      within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }),
    ).not.toBeChecked();
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive card' }));
    await waitFor(async () =>
      expect((await core.cardsSearch({ filter: {} })).map((c) => c.title).sort()).toEqual([
        'Bravo',
        'Plain',
      ]),
    );
    expect(spy).not.toHaveBeenCalled();
    expect(await live(core)).toContain(a.worktreeId);
  });

  it('removes the worktree before archiving when the box is ticked', async () => {
    const { core, a } = await scene();
    const drawer = await openCard('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Archive' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archive card' });
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive card' }));
    await waitFor(async () =>
      expect((await core.cardsSearch({ filter: {} })).map((c) => c.title).sort()).toEqual([
        'Bravo',
        'Plain',
      ]),
    );
    expect(await live(core)).not.toContain(a.worktreeId);
    expect(await cardIds(core)).toContain('Alpha'); // archived, not deleted
  });

  describe('uncommitted changes', () => {
    async function toSecondDialog() {
      const ctx = await scene({ dirty: { Alpha: 3 } });
      const drawer = await openCard('Alpha');
      fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
      const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
      const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
      return { ...ctx, second };
    }

    it('lists the dirty worktrees with their paths and offers three buttons with tooltips', async () => {
      const { core, second } = await toSecondDialog();
      const path = (await core.worktreeList({}))[0]?.path ?? '';
      expect(within(second).getByText(path)).toBeInTheDocument();
      expect(within(second).getByText('3 changed files')).toBeInTheDocument();
      for (const name of ['Remove anyway', 'Keep them', 'Cancel']) {
        expect(within(second).getByRole('button', { name })).toHaveAttribute('title');
      }
      // Nothing happened yet.
      expect(await cardIds(core)).toEqual(['Alpha', 'Bravo', 'Plain']);
    });

    it('Cancel stops: the card and the worktree are untouched', async () => {
      const { core, a, second } = await toSecondDialog();
      fireEvent.click(within(second).getByRole('button', { name: 'Cancel' }));
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(await cardIds(core)).toEqual(['Alpha', 'Bravo', 'Plain']);
      expect(await live(core)).toContain(a.worktreeId);
    });

    it('Remove anyway removes the worktree and deletes the card', async () => {
      const { core, a, second } = await toSecondDialog();
      fireEvent.click(within(second).getByRole('button', { name: 'Remove anyway' }));
      await waitFor(async () => expect(await cardIds(core)).toEqual(['Bravo', 'Plain']));
      expect(await live(core)).not.toContain(a.worktreeId);
    });

    it('Keep them leaves the dirty worktree and still deletes the card', async () => {
      const { core, a, second } = await toSecondDialog();
      const spy = vi.spyOn(core, 'worktreesRemove');
      fireEvent.click(within(second).getByRole('button', { name: 'Keep them' }));
      await waitFor(async () => expect(await cardIds(core)).toEqual(['Bravo', 'Plain']));
      expect(spy.mock.calls[0]?.[0]).toMatchObject({
        confirmation: { kind: 'removeDirtyWorktrees' },
        keepDirty: true,
      });
      expect(await live(core)).toContain(a.worktreeId);
    });
  });

  it('leaves the card and shows the error when a removal fails', async () => {
    const { core, a } = await scene();
    core.failWorktreeRemoval(a.worktreeId, 'fatal: cannot remove a locked working tree');
    const drawer = await openCard('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Delete card' })).getByRole('button', {
        name: 'Delete card',
      }),
    );
    expect(await within(drawer).findByText(/locked working tree/)).toBeInTheDocument();
    expect(await within(drawer).findByText(/The card was not changed/)).toBeInTheDocument();
    expect(await cardIds(core)).toEqual(['Alpha', 'Bravo', 'Plain']);
    expect(await live(core)).toContain(a.worktreeId);
  });
});

describe('Remove worktrees… in the Ended column and space menus', () => {
  it('lists the Ended column worktrees, removes them after one confirmation and says what happened', async () => {
    const { core, a, b } = await scene();
    fireEvent.click(await screen.findByRole('button', { name: 'Column Ended actions' }));
    const entry = screen.getByRole('menuitem', { name: 'Remove worktrees…' });
    expect(entry).toHaveAttribute('title');
    fireEvent.click(entry);
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktrees' });
    expect(dialog).toHaveTextContent('Remove 1 worktree of the Ended column');
    const paths = (await core.worktreeList({})).filter((w) => w.id === b.worktreeId);
    expect(within(dialog).getByText(paths[0]?.path ?? '')).toBeInTheDocument();
    expect(await live(core)).toHaveLength(2); // nothing removed by the preview
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove worktrees' }));
    const toast = await screen.findByText('Removed 1 worktree.');
    expect(toast).toBeInTheDocument();
    expect(await live(core)).toEqual([a.worktreeId]);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('sends the cards of the column as the cards scope', async () => {
    const { core, b } = await scene();
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(await screen.findByRole('button', { name: 'Column Ended actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    await screen.findByRole('dialog', { name: 'Remove worktrees' });
    expect(spy.mock.calls[0]?.[0]).toEqual({ scope: { kind: 'cards', cardIds: [b.card.id] } });
  });

  it('says so in a toast when there is nothing to remove', async () => {
    const { core, b } = await scene();
    // The only ended card loses its worktree behind the screen's back.
    const scope = { kind: 'card', cardId: b.card.id } as const;
    const token = await firstToken(core, scope);
    await core.worktreesRemove({ scope, confirmation: { kind: 'removeWorktrees', token } });
    fireEvent.click(await screen.findByRole('button', { name: 'Column Ended actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    expect(await screen.findByText('No worktrees to remove.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('Cancel in the first dialog removes nothing', async () => {
    const { core } = await scene();
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktrees' });
    expect(dialog).toHaveTextContent('Remove 2 worktrees of the space "Work"');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await live(core)).toHaveLength(2);
  });

  it('counts the dirty ones, then asks the second question; Keep them keeps those', async () => {
    const { core, a, b } = await scene({ dirty: { Alpha: 2 } });
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktrees' });
    expect(dialog).toHaveTextContent('1 of them has uncommitted changes');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove worktrees' }));
    const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
    fireEvent.click(within(second).getByRole('button', { name: 'Keep them' }));
    expect(await screen.findByText('Removed 1 worktree, kept 1 with changes.')).toBeInTheDocument();
    expect(await live(core)).toEqual([a.worktreeId]);
    expect(b.worktreeId).toBeTruthy();
  });

  it('Cancel in the second dialog removes nothing and shows no summary', async () => {
    const { core } = await scene({ dirty: { Alpha: 2 } });
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Remove worktrees' })).getByRole('button', {
        name: 'Remove worktrees',
      }),
    );
    const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
    fireEvent.click(within(second).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await live(core)).toHaveLength(2);
    expect(screen.queryByText(/^Removed/)).toBeNull();
  });

  it('reports a failure and the worktrees that did go', async () => {
    const { core, a } = await scene();
    core.failWorktreeRemoval(a.worktreeId, 'fatal: locked');
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Remove worktrees' })).getByRole('button', {
        name: 'Remove worktrees',
      }),
    );
    expect(
      await screen.findByText(/Removed 1 worktree, 1 failed\..*fatal: locked/),
    ).toBeInTheDocument();
    expect(await live(core)).toEqual([a.worktreeId]);
  });

  it('mentions the skipped card with a running session', async () => {
    const { core, a } = await scene();
    await core.sessionStart({ cardId: a.card.id, cols: 80, rows: 24 });
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove worktrees…' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktrees' });
    expect(dialog).toHaveTextContent('1 card with a running session is skipped');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove worktrees' }));
    expect(
      await screen.findByText('Removed 1 worktree, skipped 1 running card.'),
    ).toBeInTheDocument();
  });
});

describe('Archive space: Also remove its worktrees', () => {
  async function archiveDialog() {
    fireEvent.click(await screen.findByRole('button', { name: 'Space actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive space' }));
    return screen.findByRole('dialog', { name: 'Archive space' });
  }

  it('is unticked by default and archives without touching worktrees', async () => {
    const { core } = await scene();
    const dialog = await archiveDialog();
    const box = within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' });
    expect(box).not.toBeChecked();
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive space' }));
    await waitFor(async () => expect(await core.boardsList({})).toHaveLength(0));
    expect(spy).not.toHaveBeenCalled();
    expect(await live(core)).toHaveLength(2);
  });

  it('removes the worktrees, archived cards included, then archives the board', async () => {
    const { core, a } = await scene();
    await core.cardArchive({ cardId: a.card.id });
    const dialog = await archiveDialog();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive space' }));
    await waitFor(async () => expect(await core.boardsList({})).toHaveLength(0));
    expect(await live(core)).toEqual([]);
  });

  it('stops before removing anything when a card is live', async () => {
    const { core, a } = await scene();
    await core.sessionStart({ cardId: a.card.id, cols: 80, rows: 24 });
    const dialog = await archiveDialog();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    const spy = vi.spyOn(core, 'worktreesRemove');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive space' }));
    expect(await screen.findByText('Stop the session first.')).toBeInTheDocument();
    expect(await core.boardsList({})).toHaveLength(1);
    expect(await live(core)).toHaveLength(2);
    expect(spy).toHaveBeenCalledTimes(1); // the preview only
  });

  it('leaves the board when a removal fails', async () => {
    const { core, b } = await scene();
    core.failWorktreeRemoval(b.worktreeId, 'fatal: locked');
    const dialog = await archiveDialog();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive space' }));
    expect(await screen.findByText(/fatal: locked/)).toBeInTheDocument();
    expect(await core.boardsList({})).toHaveLength(1);
  });

  it('Cancel at the second confirmation leaves the board and the worktrees', async () => {
    const { core } = await scene({ dirty: { Bravo: 1 } });
    const dialog = await archiveDialog();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Also remove its worktrees' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Archive space' }));
    const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
    fireEvent.click(within(second).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await core.boardsList({})).toHaveLength(1);
    expect(await live(core)).toHaveLength(2);
  });
});
