import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { makeError } from './core/api';
import { MockCore, seedDemo } from './core/mock';
import type { CardDetail } from './core/types';
import { openCardByTitle } from './test/helpers';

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

const JSDOM_WIDTH = window.innerWidth;
function setWindowWidth(width: number): void {
  Object.defineProperty(window, 'innerWidth', { configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

afterEach(() => {
  cleanup();
  setWindowWidth(JSDOM_WIDTH);
  window.localStorage.removeItem('switchyard.drawerWidth');
});

async function renderDemo() {
  const core = new MockCore({ seed: seedDemo, stepMs: 500 });
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Space Platform' });
  await screen.findByRole('region', { name: 'Column Ended' });
  return core;
}

describe('main window', () => {
  it('shows spaces with counts, the seven views with the Needs me count highlighted, and New space', async () => {
    await renderDemo();
    const nav = screen.getByRole('navigation', { name: 'Spaces and views' });
    // The count is shown as a number; the row's name says "N cards".
    expect(within(nav).getByRole('button', { name: 'Platform, 9 cards' })).toHaveTextContent('9');
    expect(within(nav).getByRole('button', { name: 'Mobile app, 4 cards' })).toHaveTextContent('4');
    const needsMe = within(nav).getByRole('button', {
      name: 'Needs me, 4 cards, needs attention',
    });
    expect(needsMe.querySelector('.nav-item__count--hot')).toHaveTextContent(/^4$/);
    const views = within(within(nav).getByRole('list', { name: 'Views' }));
    expect(views.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Needs me4',
      'Working1',
      'Stopped1',
      'Recently ended1',
      'Drafts8',
      'Flagged1',
      'Favourites1',
    ]);
    expect(within(nav).getByRole('button', { name: 'New space' })).toBeInTheDocument();
    expect(within(nav).getByRole('button', { name: 'Archived' })).toBeInTheDocument();
    expect(within(nav).getByRole('button', { name: 'Settings' })).toBeInTheDocument();
  });

  it('lays out the Notes column and the five state columns in order with their cards, badges, tags and model', async () => {
    await renderDemo();
    const columns = screen.getAllByRole('region').filter((r) => r.classList.contains('column'));
    expect(columns.map((c) => c.getAttribute('aria-label'))).toEqual([
      'Column Notes',
      'Column Draft',
      'Column Working',
      'Column Needs me',
      'Column Stopped',
      'Column Ended',
    ]);
    // The count reads "N cards" (singular for one) from visually hidden text, not a span label.
    const one = screen.getByRole('region', { name: 'Column Working' });
    expect(one.querySelector('.column__count')).toHaveAttribute('aria-hidden', 'true');
    expect(one.querySelector('.column__count')).not.toHaveAttribute('aria-label');
    expect(within(one).getByText('1 card')).toHaveClass('visually-hidden');
    const needsMe = screen.getByRole('region', { name: 'Column Needs me' });
    expect(within(needsMe).getByText('3 cards')).toHaveClass('visually-hidden');
    // Creation order, whatever the exact state; the badge shows the exact state.
    expect(
      within(needsMe)
        .getAllByRole('heading', { level: 3 })
        .map((h) => h.textContent),
    ).toEqual(['Fix flaky checkout test', 'Upgrade build pipeline', 'Refactor billing module']);
    const permission = within(needsMe).getByRole('button', { name: /^Fix flaky checkout test,/ });
    expect(within(permission).getByText('Needs permission')).toBeInTheDocument();
    expect(within(permission).getByText('bug')).toBeInTheDocument();
    expect(permission).toHaveTextContent('sonnet');
    expect(
      within(needsMe).getByRole('button', { name: /^Upgrade build pipeline,/ }),
    ).toHaveTextContent('Stuck');
    const working = screen.getByRole('region', { name: 'Column Working' });
    expect(within(working).getByText('Migrate auth to OAuth2')).toBeInTheDocument();
    const stopped = screen.getByRole('region', { name: 'Column Stopped' });
    expect(
      within(stopped).getByRole('button', { name: /^Cache product pages,/ }),
    ).toHaveTextContent('Stopped');
    expect(
      within(screen.getByRole('region', { name: 'Column Ended' })).getByText('Add CSV export'),
    ).toBeInTheDocument();
    // Draft: oldest first.
    expect(
      within(screen.getByRole('region', { name: 'Column Draft' }))
        .getAllByRole('heading', { level: 3 })
        .map((h) => h.textContent),
    ).toEqual([
      'Rate limiter design',
      'Dark mode for settings',
      '#12 Checkout button overlaps the footer on small screens',
    ]);
  });

  it('creates a card from New card and opens it in the drawer as a draft', async () => {
    await renderDemo();
    fireEvent.click(screen.getByRole('button', { name: 'New card' }));
    const dialog = await screen.findByRole('dialog', { name: 'New card' });
    fireEvent.change(within(dialog).getByLabelText('Title'), {
      target: { value: 'Brand new work' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Brand new work' });
    expect(within(drawer).getAllByText('Draft').length).toBeGreaterThan(0);
    // The Platform board has a primary repository, which a new card preselects (issue #4).
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Start' })).toBeEnabled(),
    );
    expect(drawer).toHaveTextContent('sy/brand-new-work');
  });

  it('filters cards by search text through the core', async () => {
    await renderDemo();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search cards' }), {
      target: { value: 'token-bucket' },
    });
    await waitFor(() =>
      expect(screen.queryByText('Dark mode for settings')).not.toBeInTheDocument(),
    );
    expect(screen.getByText('Rate limiter design')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(await screen.findByText('Dark mode for settings')).toBeInTheDocument();
  });

  it('filters by tag', async () => {
    await renderDemo();
    const group = screen.getByRole('group', { name: 'Filter by tag' });
    fireEvent.click(within(group).getByRole('button', { name: 'bug' }));
    await waitFor(() => expect(screen.queryByText('Rate limiter design')).not.toBeInTheDocument());
    expect(screen.getByText('Fix flaky checkout test')).toBeInTheDocument();
  });

  it('shows a built-in view as a list that shares the card components', async () => {
    await renderDemo();
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: /Needs me/ }),
    );
    const view = await screen.findByRole('main', { name: 'View Needs me' });
    const buttons = await within(view).findAllByRole('button', { name: /,/ });
    // Creation order, oldest first, across every space.
    expect(buttons.map((b) => b.getAttribute('aria-label'))).toEqual([
      'Fix flaky checkout test, Needs permission',
      'Upgrade build pipeline, Stuck',
      'Refactor billing module, Waiting for me',
      'Crash on rotate, Failed',
    ]);
    expect(within(view).getAllByText('Platform').length).toBeGreaterThan(0);
  });
});

describe('card drawer', () => {
  it('shows title, badge, model, start time, the cost label, repositories and the terminal', async () => {
    await renderDemo();
    const drawer = await openCardByTitle('Fix flaky checkout test');
    expect(
      within(drawer).getByRole('heading', { name: 'Fix flaky checkout test' }),
    ).toBeInTheDocument();
    // With a terminal, the details are behind the switch (issue #16).
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    expect(within(drawer).getAllByText('Needs permission').length).toBeGreaterThan(0);
    expect(within(drawer).getAllByText('Model').length).toBeGreaterThan(0);
    expect(within(drawer).getByText('Started')).toBeInTheDocument();
    expect(within(drawer).getAllByText('API-equivalent estimate').length).toBeGreaterThan(0);
    expect(within(drawer).getByText('$0.42')).toBeInTheDocument();
    expect(
      within(await screen.findByRole('list', { name: 'Repositories' })).getByText(
        '/Users/demo/projects/shop-web',
      ),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole('group', { name: 'Terminal of Fix flaky checkout test' }),
    ).toBeInTheDocument();
    expect(within(drawer).getByRole('separator', { name: 'Resize drawer' })).toBeInTheDocument();
    expect(drawer.textContent).not.toMatch(/\bbill(ed|ing)?\b/i);
  });

  it('resizes by keyboard and expands to the full window', async () => {
    setWindowWidth(1600);
    await renderDemo();
    const drawer = await openCardByTitle('Fix flaky checkout test');
    const handle = within(drawer).getByRole('separator', { name: 'Resize drawer' });
    const before = Number(handle.getAttribute('aria-valuenow'));
    fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(Number(handle.getAttribute('aria-valuenow'))).toBeGreaterThan(before);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Expand' }));
    expect(drawer).toHaveClass('drawer--expanded');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Restore' }));
    expect(drawer).not.toHaveClass('drawer--expanded');
  });

  it('keeps the single column strip 300 px wide: a saved wide card panel is shown narrower', async () => {
    // The screenshot seeder saves 920 px; at 1280 px with the expanded panel, 692 px is the most.
    window.localStorage.setItem('switchyard.drawerWidth', '920');
    setWindowWidth(1280);
    const core = await renderDemo();
    const drawer = await openCardByTitle('Fix flaky checkout test');
    const handle = within(drawer).getByRole('separator', { name: 'Resize drawer' });
    expect(handle).toHaveAttribute('aria-valuenow', '692');
    expect(handle).toHaveAttribute('aria-valuemax', '692');
    expect(drawer.style.width).toBe('692px');
    // Wider is refused by the keyboard too.
    fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(handle).toHaveAttribute('aria-valuenow', '692');
    // With the rail, the panel may grow; a narrower window shrinks it.
    await act(async () => core.settingsUpdate({ patch: { panelCollapsed: true } }));
    await waitFor(() => expect(handle).toHaveAttribute('aria-valuemax', '884'));
    act(() => setWindowWidth(1000));
    expect(handle).toHaveAttribute('aria-valuenow', '604');
  });

  it('closing the drawer detaches the terminal and never stops the session', async () => {
    const core = await renderDemo();
    const drawer = await openCardByTitle('Fix flaky checkout test');
    const stop = vi.spyOn(core, 'sessionStop');
    const detach = vi.spyOn(core, 'terminalDetach');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).not.toBeInTheDocument());
    expect(detach).toHaveBeenCalled();
    expect(stop).not.toHaveBeenCalled();
    // The session carries on: the card is still waiting for the permission it asked for.
    const summaries = await core.cardsSearch({ filter: { states: ['needsPermission'] } });
    expect(summaries).toHaveLength(1);
    expect(summaries[0]?.title).toBe('Fix flaky checkout test');
    expect((await core.cardGet({ cardId: summaries[0]?.id ?? '' })).status.state).toBe(
      'needsPermission',
    );
  });

  it('starts a draft with a directory and walks it through the states', async () => {
    const core = new MockCore({ stepMs: 400 });
    const board = await core.boardCreate({ name: 'Work' });
    await core.cardCreate({
      boardId: board.id,
      title: 'Walk',
      model: null,
      permissionMode: null,
      draftPrompt: 'go',
      directories: [{ role: 'primary', path: '/repo', mode: 'inPlace' }],
    });
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    await waitFor(() => expect(within(drawer).getAllByText('Starting').length).toBeGreaterThan(0));
    await waitFor(() => expect(within(drawer).getAllByText('Running').length).toBeGreaterThan(0), {
      timeout: 2000,
    });
    await waitFor(
      () => expect(within(drawer).getAllByText('Needs permission').length).toBeGreaterThan(0),
      { timeout: 2000 },
    );
    await waitFor(
      () => expect(within(drawer).getAllByText('Waiting for me').length).toBeGreaterThan(0),
      { timeout: 3000 },
    );
    await waitFor(() => expect(within(drawer).getAllByText('Ended').length).toBeGreaterThan(0), {
      timeout: 3000,
    });
    expect(within(drawer).getByRole('button', { name: 'Resume session' })).toBeInTheDocument();
  });

  it('shows the answer-the-prompt notice and the shared directory warning', async () => {
    const core = new MockCore({ stepMs: 400, trustPrompt: true });
    const board = await core.boardCreate({ name: 'Work' });
    const make = (title: string) =>
      core.cardCreate({
        boardId: board.id,
        title,
        model: null,
        permissionMode: null,
        directories: [{ role: 'primary', path: '/repo', mode: 'inPlace' }],
      });
    const a = await make('A');
    const b = await make('B');
    await core.sessionStart({ cardId: a.id, cols: 80, rows: 24 });
    await core.sessionStart({ cardId: b.id, cols: 80, rows: 24 });
    render(<App core={core} />);
    const drawer = await openCardByTitle('B');
    const notices = await within(drawer).findByRole('list', { name: 'Notices' });
    expect(notices).toHaveTextContent('waiting for an answer in its terminal');
    expect(notices).toHaveTextContent('Shared working directory');
  });
});

async function endedCard(core: MockCore): Promise<CardDetail> {
  const boards = await core.boardsList({});
  const view = await core.boardGet({ boardId: boards[0]?.id ?? '' });
  const done = view.cards.find((c) => c.title === 'Add CSV export');
  return core.cardGet({ cardId: done?.id ?? '' });
}

describe('destructive actions ask first', () => {
  it('deleting a card with a session asks, and only deletes after the confirmation', async () => {
    const core = await renderDemo();
    const del = vi.spyOn(core, 'cardDelete');
    const drawer = await openCardByTitle('Add CSV export');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    expect(dialog).toHaveTextContent('has a session');
    expect(del).not.toHaveBeenCalled();
    // Cancel first: nothing happens.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(del).not.toHaveBeenCalled();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete card' }));
    await waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    expect(del).toHaveBeenCalledWith({ cardId: expect.any(String), confirmed: true });
    const target = await endedCard(core).catch((e: unknown) => e);
    expect(target).toMatchObject({ code: 'notFound' });
  });

  it('moves focus into the dialog, traps Tab, closes on Escape and restores focus', async () => {
    await renderDemo();
    const drawer = await openCardByTitle('Add CSV export');
    const trigger = within(drawer).getByRole('button', { name: 'Delete' });
    trigger.focus();
    fireEvent.click(trigger);
    const dialog = await screen.findByRole('dialog', { name: 'Delete card' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    const cancel = within(dialog).getByRole('button', { name: 'Cancel' });
    const confirm = within(dialog).getByRole('button', { name: 'Delete card' });
    expect(cancel).toHaveFocus(); // the safe choice has the initial focus
    confirm.focus();
    fireEvent.keyDown(confirm, { key: 'Tab' });
    expect(cancel).toHaveFocus();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(trigger).toHaveFocus();
  });

  async function worktreeScene(dirty: number, repo = '/repo', branch = 'fix/x') {
    const core = new MockCore({ stepMs: 400 });
    const board = await core.boardCreate({ name: 'Work' });
    const card = await core.cardCreate({
      boardId: board.id,
      title: 'WT card',
      model: null,
      permissionMode: null,
      directories: [{ role: 'primary', path: repo, mode: 'newWorktree', branchName: branch }],
    });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await core.sessionStop({ cardId: card.id });
    const detail = await core.cardGet({ cardId: card.id });
    const worktree = detail.directories[0]?.worktree;
    if (!worktree) throw new Error('no worktree');
    core.setWorktreeChangedFiles(worktree.id, dirty);
    render(<App core={core} />);
    const drawer = await openCardByTitle('WT card');
    return { core, drawer, worktree };
  }

  it('removes a clean worktree after one confirmation', async () => {
    const { core, drawer, worktree } = await worktreeScene(0);
    const spy = vi.spyOn(core, 'worktreeRemove');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Remove worktree' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove worktree' });
    expect(dialog).toHaveTextContent('The branch');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove worktree' }));
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Recreate worktree' })).toBeInTheDocument(),
    );
    expect(spy).toHaveBeenCalledTimes(2); // the probe, then the confirmed call
    expect(spy.mock.calls[1]?.[0].confirmation?.kind).toBe('removeWorktree');
    expect((await core.worktreeList({ includeRemoved: true }))[0]?.removedAt).not.toBeNull();
    expect(worktree.id).toBeTruthy();
  });

  it('shows the worktree path once, in the header, and opens it in a terminal', async () => {
    const { core, drawer, worktree } = await worktreeScene(0);
    // The repository row keeps its branch and Remove worktree, not a second copy of the path.
    expect(within(drawer).getAllByText(worktree.path)).toHaveLength(1);
    const header = within(drawer).getByRole('group', { name: 'Branch and worktree' });
    expect(within(header).getByText(worktree.path)).toBeInTheDocument();
    expect(within(drawer).getByRole('button', { name: 'Remove worktree' })).toBeInTheDocument();
    fireEvent.click(within(header).getByRole('button', { name: 'Open in terminal' }));
    await waitFor(() =>
      expect(core.openedTerminals).toEqual([{ app: 'Terminal', path: worktree.path }]),
    );
    expect(within(header).queryByText(/could not be opened/)).toBeNull();
  });

  it('says so when the terminal cannot be opened', async () => {
    const { core, drawer } = await worktreeScene(0);
    core.setTerminalOpenFails(true);
    const header = within(drawer).getByRole('group', { name: 'Branch and worktree' });
    fireEvent.click(within(header).getByRole('button', { name: 'Open in terminal' }));
    expect(await within(header).findByText('The terminal could not be opened')).toBeInTheDocument();
    expect(core.openedTerminals).toEqual([]);
  });

  it('offers no terminal before the worktree exists or once it is removed', async () => {
    const core = new MockCore({ stepMs: 400 });
    const board = await core.boardCreate({ name: 'Work' });
    await core.cardCreate({
      boardId: board.id,
      title: 'Not started',
      model: null,
      permissionMode: null,
      directories: [{ role: 'primary', path: '/repo', mode: 'newWorktree', branchName: 'f/y' }],
    });
    render(<App core={core} />);
    const drawer = await openCardByTitle('Not started');
    const header = within(drawer).getByRole('group', { name: 'Branch and worktree' });
    expect(within(header).getByRole('button', { name: 'Copy path' })).toBeInTheDocument();
    expect(within(header).queryByRole('button', { name: 'Open in terminal' })).toBeNull();
    cleanup();

    const removed = await removedScene('/repo', 'fix/x');
    const removedHeader = within(removed.drawer).getByRole('group', {
      name: 'Branch and worktree',
    });
    expect(within(removedHeader).queryByRole('button', { name: 'Open in terminal' })).toBeNull();
  });

  it('needs a second confirmation when the worktree has uncommitted changes', async () => {
    const { core, drawer } = await worktreeScene(3);
    const spy = vi.spyOn(core, 'worktreeRemove');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Remove worktree' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Remove worktree' })).getByRole('button', {
        name: 'Remove worktree',
      }),
    );
    const second = await screen.findByRole('dialog', { name: 'Uncommitted changes' });
    expect(second).toHaveTextContent('3 uncommitted changes');
    expect(spy).toHaveBeenCalledTimes(2);
    expect((await core.worktreeList({})).length).toBe(1); // still there
    // Cancelling the second prompt keeps the worktree.
    fireEvent.click(within(second).getByRole('button', { name: 'Cancel' }));
    expect((await core.worktreeList({})).length).toBe(1);
    // Confirm both prompts.
    fireEvent.click(within(drawer).getByRole('button', { name: 'Remove worktree' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Remove worktree' })).getByRole('button', {
        name: 'Remove worktree',
      }),
    );
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Uncommitted changes' })).getByRole(
        'button',
        { name: 'Discard changes and remove' },
      ),
    );
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Recreate worktree' })).toBeInTheDocument(),
    );
    expect((await core.worktreeList({})).length).toBe(0);
  });

  async function removedScene(repo: string, branch: string) {
    const scene = await worktreeScene(0, repo, branch);
    fireEvent.click(await within(scene.drawer).findByRole('button', { name: 'Remove worktree' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Remove worktree' })).getByRole('button', {
        name: 'Remove worktree',
      }),
    );
    await within(scene.drawer).findByRole('button', { name: 'Recreate worktree' });
    return scene;
  }

  it('asks before recreating a deleted branch, and cancelling changes nothing', async () => {
    const { core, drawer, worktree } = await removedScene('/repo', 'gone/x');
    const spy = vi.spyOn(core, 'worktreeCreate');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Recreate worktree' }));
    const dialog = await screen.findByRole('dialog', { name: 'Branch no longer exists' });
    expect(dialog).toHaveTextContent('gone/x');
    expect(dialog).toHaveTextContent(worktree.path);
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(spy).toHaveBeenCalledTimes(1); // the probe only, never with recreateBranch
    expect(spy.mock.calls[0]?.[0].recreateBranch).toBeUndefined();
    expect(await core.worktreeList({})).toHaveLength(0);
  });

  it('recreates the branch and the same worktree once the user agrees', async () => {
    const { core, drawer, worktree } = await removedScene('/repo', 'gone/x');
    const spy = vi.spyOn(core, 'worktreeCreate');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Recreate worktree' }));
    const dialog = await screen.findByRole('dialog', { name: 'Branch no longer exists' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Recreate branch and worktree' }));
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Remove worktree' })).toBeInTheDocument(),
    );
    expect(spy.mock.calls[1]?.[0].recreateBranch).toBe(true);
    const list = await core.worktreeList({});
    expect(list.map((w) => [w.id, w.path])).toEqual([[worktree.id, worktree.path]]);
  });

  it('a restart that needs the deleted branch asks, then starts after the user agrees', async () => {
    const { core, drawer } = await removedScene('/repo', 'gone/x');
    const create = vi.spyOn(core, 'worktreeCreate');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Restart session' }));
    const dialog = await screen.findByRole('dialog', { name: 'Branch no longer exists' });
    expect(create).not.toHaveBeenCalled(); // details.directoryId names the directory, no probing
    expect(await core.worktreeList({})).toHaveLength(0); // nothing was recreated silently
    fireEvent.click(within(dialog).getByRole('button', { name: 'Recreate branch and worktree' }));
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Stop' })).toBeInTheDocument(),
    );
    expect(await core.worktreeList({})).toHaveLength(1);
  });

  it('names the folder when it is occupied and deletes nothing', async () => {
    const { core, drawer, worktree } = await removedScene('/occupied/repo', 'fix/x');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Recreate worktree' }));
    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent(worktree.path);
    expect(alert).toHaveTextContent('Nothing was deleted or overwritten');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(await core.worktreeList({})).toHaveLength(0);
    // a restart reports the same thing, without probing worktree_create
    const create = vi.spyOn(core, 'worktreeCreate');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Restart session' }));
    await waitFor(() => expect(within(drawer).getByRole('alert')).toHaveTextContent(worktree.path));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(create).not.toHaveBeenCalled();
  });

  it('falls back to probing when a restart error carries no details', async () => {
    const { core, drawer } = await removedScene('/repo', 'gone/x');
    vi.spyOn(core, 'sessionStart').mockRejectedValueOnce(
      makeError('branchNotFound', 'the kept branch no longer exists'),
    );
    const create = vi.spyOn(core, 'worktreeCreate');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Restart session' }));
    await screen.findByRole('dialog', { name: 'Branch no longer exists' });
    expect(create).toHaveBeenCalledTimes(1);
  });
});

describe('app-level flows', () => {
  it('asks before quitting with live sessions and then calls app_quit confirmed', async () => {
    const core = await renderDemo();
    const quit = vi.spyOn(core, 'appQuit');
    await act(async () => {
      core.requestQuit();
    });
    const dialog = await screen.findByRole('dialog', { name: 'Quit Switchyard' });
    expect(dialog).toHaveTextContent('4 sessions are still running');
    expect(quit).not.toHaveBeenCalled();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop sessions and quit' }));
    await waitFor(() => expect(quit).toHaveBeenCalledWith({ confirmed: true }));
  });

  it('shows in-app notifications and opens the card when clicked', async () => {
    const core = new MockCore({ stepMs: 300 });
    const board = await core.boardCreate({ name: 'Work' });
    const card = await core.cardCreate({
      boardId: board.id,
      title: 'Notify me',
      model: null,
      permissionMode: null,
      directories: [{ role: 'primary', path: '/repo', mode: 'inPlace' }],
    });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    await act(async () => {
      await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    });
    const toast = await screen.findByRole(
      'button',
      { name: /Needs permission/ },
      { timeout: 2000 },
    );
    fireEvent.click(toast);
    expect(
      await screen.findByRole('complementary', { name: 'Card Notify me' }),
    ).toBeInTheDocument();
  });
});
