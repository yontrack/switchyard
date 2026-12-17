import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore, seedDemo } from './core/mock';
import { openCardByTitle } from './test/helpers';

// Spaces with fixed state columns, the left panel, the single column of an open card, the
// Full / Reduced switch, the space filter of the views and flags (issue #26).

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

const REPO = '/Users/demo/projects/shop-web';
const inPlace = [{ role: 'primary' as const, path: REPO, mode: 'inPlace' as const }];

async function renderDemo(core = new MockCore({ seed: seedDemo, stepMs: 1_000_000 })) {
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Space Platform' });
  await screen.findByRole('region', { name: 'Column Ended' });
  return core;
}

const nav = () => within(screen.getByRole('navigation', { name: 'Spaces and views' }));
const main = () => within(screen.getByRole('main'));
const columnNames = () =>
  screen
    .queryAllByRole('region')
    .filter((r) => r.classList.contains('column'))
    .map((r) => r.getAttribute('aria-label'));

const key = (init: KeyboardEventInit, target: Element = document.body) =>
  fireEvent.keyDown(target, init);
const OPT_CMD_RIGHT = { key: 'ArrowRight', code: 'ArrowRight', altKey: true, metaKey: true };
const OPT_CMD_LEFT = { key: 'ArrowLeft', code: 'ArrowLeft', altKey: true, metaKey: true };
const CMD_BACKSLASH = { key: '\\', code: 'Backslash', metaKey: true };

describe('the five state columns of a space', () => {
  it('Archive all asks first with the count, then archives every Ended card', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const ended = ['One', 'Two', 'Three'].map(
      (title) =>
        core.seedCard({ boardId: board.id, title, state: 'ended', directories: inPlace }).id,
    );
    core.seedCard({ boardId: board.id, title: 'Draft one', directories: inPlace });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    const spy = vi.spyOn(core, 'cardsArchive');
    fireEvent.click(await screen.findByRole('button', { name: 'Column Ended actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive all' }));
    const dialog = await screen.findByRole('dialog', { name: 'Archive all' });
    expect(dialog).toHaveTextContent('Archive all 3 cards in the Ended column?');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(spy).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Column Ended actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive all' }));
    fireEvent.click(
      within(await screen.findByRole('dialog', { name: 'Archive all' })).getByRole('button', {
        name: 'Archive 3 cards',
      }),
    );
    await waitFor(() => expect(spy).toHaveBeenCalledWith({ cardIds: ended }));
    const column = screen.getByRole('region', { name: 'Column Ended' });
    await waitFor(() => expect(within(column).queryAllByRole('heading', { level: 3 })).toEqual([]));
    expect(screen.getByText('3 cards archived.')).toBeInTheDocument();
    expect(await core.cardsSearch({ filter: { includeArchived: true } })).toHaveLength(4);
    expect((await core.boardGet({ boardId: board.id })).cards.map((c) => c.title)).toEqual([
      'Draft one',
    ]);
  });

  it('has no column menu except on Ended, and + Add card only on Draft', async () => {
    await renderDemo();
    expect(screen.getAllByRole('button', { name: /^Column .* actions$/ })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: '+ Add card' })).toHaveLength(1);
    expect(
      within(screen.getByRole('region', { name: 'Column Draft' })).getByRole('button', {
        name: '+ Add card',
      }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /New column/ })).toBeNull();
    expect(screen.queryByRole('menuitem', { name: /Add column/ })).toBeNull();
  });

  it('moves a card to another column when its state changes, not within a column', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const alpha = core.seedCard({
      boardId: board.id,
      title: 'Alpha',
      state: 'running',
      directories: inPlace,
    });
    core.seedCard({ boardId: board.id, title: 'Beta', state: 'running', directories: inPlace });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    await screen.findByRole('button', { name: /^Alpha, Running/ });
    const working = () => within(screen.getByRole('region', { name: 'Column Working' }));
    expect(
      working()
        .getAllByRole('heading', { level: 3 })
        .map((h) => h.textContent),
    ).toEqual(['Alpha', 'Beta']);
    await act(async () => core.playNextStep(alpha.id)); // permissionRequested
    const needsMe = within(screen.getByRole('region', { name: 'Column Needs me' }));
    expect(await needsMe.findByRole('button', { name: /^Alpha, Needs permission/ })).toBeVisible();
    expect(
      working()
        .getAllByRole('heading', { level: 3 })
        .map((h) => h.textContent),
    ).toEqual(['Beta']);
    await act(async () => core.playNextStep(alpha.id)); // granted: running again
    await waitFor(() =>
      expect(
        working()
          .getAllByRole('heading', { level: 3 })
          .map((h) => h.textContent),
      ).toEqual(['Alpha', 'Beta']),
    );
  });
});

describe('the left panel', () => {
  it('shows spaces with colour monograms and views with icons, and the footer rows', async () => {
    await renderDemo();
    const spaces = within(nav().getByRole('list', { name: 'Spaces' }));
    const platform = spaces.getByRole('button', { name: /Platform/ });
    expect(platform).toHaveAttribute('aria-current', 'page');
    expect(platform).toHaveTextContent('9');
    const monogram = platform.querySelector<HTMLElement>('.monogram');
    expect(monogram).toHaveTextContent('P');
    const mobile = spaces
      .getByRole('button', { name: /Mobile app/ })
      .querySelector<HTMLElement>('.monogram');
    expect(mobile).toHaveTextContent('M');
    // The colour comes from the ID: stable between renders, and not the same for every space.
    expect(monogram?.style.background).not.toBe('');
    expect(monogram?.style.background).not.toBe(mobile?.style.background);
    const views = within(nav().getByRole('list', { name: 'Views' }));
    expect(views.getAllByRole('button')).toHaveLength(7);
    expect(views.getAllByRole('button').every((b) => b.querySelector('svg.icon') !== null)).toBe(
      true,
    );
    expect(
      views.getByRole('button', { name: /Needs me/ }).querySelector('.nav-item__count--hot'),
    ).toHaveTextContent('4');
    for (const name of ['New space', 'Archived', 'Settings']) {
      expect(nav().getByRole('button', { name }).querySelector('svg.icon')).not.toBeNull();
    }
    expect(nav().getByRole('button', { name: 'Collapse the panel' })).toBeInTheDocument();
  });

  it('collapses to a rail with the collapse button and expands with the logo, saving the choice', async () => {
    const core = await renderDemo();
    expect(screen.getByRole('navigation')).not.toHaveClass('sidebar--collapsed');
    fireEvent.click(nav().getByRole('button', { name: 'Collapse the panel' }));
    expect(screen.getByRole('navigation')).toHaveClass('sidebar--collapsed');
    await waitFor(async () => expect((await core.settingsGet()).panelCollapsed).toBe(true));
    // The rail: every icon has a name and a count in its label and its tooltip.
    const platform = nav().getByRole('button', { name: 'Platform, 9 cards' });
    expect(platform).toHaveAttribute('title', 'Platform, 9 cards');
    expect(platform).toHaveAttribute('aria-current', 'page');
    expect(nav().getByRole('button', { name: 'Mobile app, 4 cards' })).toBeInTheDocument();
    const needsMe = nav().getByRole('button', { name: 'Needs me, 4 cards, needs attention' });
    expect(needsMe).toHaveAttribute('title', 'Needs me, 4 cards, needs attention');
    expect(needsMe.querySelector('.nav-item__count--hot')).toHaveTextContent('4');
    expect(nav().getByRole('button', { name: 'Working, 1 card' })).toBeInTheDocument();
    for (const name of ['New space', 'Archived', 'Settings']) {
      expect(nav().getByRole('button', { name })).toHaveAttribute('title', name);
    }
    expect(nav().queryByText('Switchyard')).toBeNull();
    fireEvent.click(nav().getByRole('button', { name: 'Expand the panel' }));
    expect(screen.getByRole('navigation')).not.toHaveClass('sidebar--collapsed');
    await waitFor(async () => expect((await core.settingsGet()).panelCollapsed).toBe(false));
  });

  it('Cmd+Backslash toggles it, and a new launch starts as it was left', async () => {
    const core = await renderDemo();
    key(CMD_BACKSLASH);
    await waitFor(() => expect(screen.getByRole('navigation')).toHaveClass('sidebar--collapsed'));
    await waitFor(async () => expect((await core.settingsGet()).panelCollapsed).toBe(true));
    cleanup();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Platform' });
    expect(screen.getByRole('navigation')).toHaveClass('sidebar--collapsed');
    key(CMD_BACKSLASH);
    await waitFor(() =>
      expect(screen.getByRole('navigation')).not.toHaveClass('sidebar--collapsed'),
    );
    // Other combinations are not the shortcut.
    key({ key: '\\' });
    key({ ...CMD_BACKSLASH, shiftKey: true });
    key({ ...CMD_BACKSLASH, altKey: true });
    expect(screen.getByRole('navigation')).not.toHaveClass('sidebar--collapsed');
  });

  it('selects a space or a view from the rail', async () => {
    await renderDemo();
    fireEvent.click(nav().getByRole('button', { name: 'Collapse the panel' }));
    fireEvent.click(nav().getByRole('button', { name: 'Mobile app, 4 cards' }));
    await screen.findByRole('main', { name: 'Space Mobile app' });
    fireEvent.click(nav().getByRole('button', { name: 'Stopped, 1 card' }));
    await screen.findByRole('main', { name: 'View Stopped' });
    expect(nav().getByRole('button', { name: 'Stopped, 1 card' })).toHaveAttribute(
      'aria-current',
      'page',
    );
  });

  it('keeps the keep-awake cup in the footer in both widths', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    await core.settingsUpdate({ patch: { keepAwake: true } });
    const { board } = core.seedBoard('Work');
    core.seedCard({ boardId: board.id, title: 'Alpha', state: 'running', directories: inPlace });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    const cup = await screen.findByRole('status', { name: /Keeping the computer awake/ });
    expect(cup).toHaveTextContent('Awake');
    fireEvent.click(nav().getByRole('button', { name: 'Collapse the panel' }));
    expect(screen.getByRole('status', { name: /Keeping the computer awake/ })).toBeInTheDocument();
  });
});

describe('one column at a time while a card is open', () => {
  async function openMigrate() {
    const core = await renderDemo();
    const drawer = await openCardByTitle('Migrate auth to OAuth2');
    return { core, drawer };
  }

  it('shows the switch with the counts and opens on the column of the card', async () => {
    await openMigrate();
    expect(columnNames()).toEqual(['Column Working']);
    const switcher = within(screen.getByRole('navigation', { name: 'Columns' }));
    const items = switcher.getAllByRole('button').map((b) => b.textContent?.trim());
    expect(items).toEqual(['', 'Draft 3', 'Working 1', 'Needs me 3', 'Stopped 1', 'Ended 1', '']);
    expect(switcher.getByRole('button', { name: 'Working 1' })).toHaveAttribute(
      'aria-current',
      'true',
    );
    expect(switcher.getByRole('button', { name: 'Previous column' })).toBeEnabled();
    expect(switcher.getByRole('button', { name: 'Next column' })).toBeEnabled();
  });

  it('switches by clicking the switch', async () => {
    await openMigrate();
    const switcher = within(screen.getByRole('navigation', { name: 'Columns' }));
    fireEvent.click(switcher.getByRole('button', { name: 'Needs me 3' }));
    expect(columnNames()).toEqual(['Column Needs me']);
    expect(
      within(screen.getByRole('region', { name: 'Column Needs me' })).getAllByRole('heading', {
        level: 3,
      }),
    ).toHaveLength(3);
    fireEvent.click(switcher.getByRole('button', { name: 'Next column' }));
    expect(columnNames()).toEqual(['Column Stopped']);
    fireEvent.click(switcher.getByRole('button', { name: 'Previous column' }));
    fireEvent.click(switcher.getByRole('button', { name: 'Previous column' }));
    fireEvent.click(switcher.getByRole('button', { name: 'Previous column' }));
    expect(columnNames()).toEqual(['Column Draft']);
    expect(switcher.getByRole('button', { name: 'Previous column' })).toBeDisabled();
  });

  it('switches with Option+Cmd+Left and Right, whatever has the focus', async () => {
    const { drawer } = await openMigrate();
    key(OPT_CMD_RIGHT);
    expect(columnNames()).toEqual(['Column Needs me']);
    key(OPT_CMD_LEFT);
    key(OPT_CMD_LEFT);
    expect(columnNames()).toEqual(['Column Draft']);
    key(OPT_CMD_LEFT); // the first column: nothing further
    expect(columnNames()).toEqual(['Column Draft']);
    // A terminal has a textarea that takes the focus; the keys must work from there too.
    const textarea = document.createElement('textarea');
    drawer.appendChild(textarea);
    textarea.focus();
    key(OPT_CMD_RIGHT, textarea);
    key(OPT_CMD_RIGHT, textarea);
    key(OPT_CMD_RIGHT, textarea);
    expect(columnNames()).toEqual(['Column Stopped']);
    // The plain arrows, and the other modifier mixes, are not the shortcut.
    key({ key: 'ArrowRight', code: 'ArrowRight' }, textarea);
    key({ key: 'ArrowRight', code: 'ArrowRight', altKey: true }, textarea);
    key({ key: 'ArrowRight', code: 'ArrowRight', metaKey: true }, textarea);
    expect(columnNames()).toEqual(['Column Stopped']);
  });

  it('stops the key before it reaches the terminal, and tells xterm to ignore it', async () => {
    const { drawer } = await openMigrate();
    await waitFor(() => expect(terminalKeyHandlers.length).toBeGreaterThan(0));
    const handler = terminalKeyHandlers[terminalKeyHandlers.length - 1] as KeyHandler;
    const event = (init: KeyboardEventInit) => new KeyboardEvent('keydown', init);
    expect(handler(event(OPT_CMD_RIGHT))).toBe(false);
    expect(handler(event(OPT_CMD_LEFT))).toBe(false);
    expect(handler(event(CMD_BACKSLASH))).toBe(false);
    expect(handler(event({ key: 'ArrowLeft', code: 'ArrowLeft' }))).toBe(true);
    expect(handler(event({ key: 'ArrowLeft', code: 'ArrowLeft', altKey: true }))).toBe(true);
    const textarea = document.createElement('textarea');
    drawer.appendChild(textarea);
    const seen = vi.fn();
    textarea.addEventListener('keydown', seen);
    key(OPT_CMD_RIGHT, textarea);
    expect(seen).not.toHaveBeenCalled();
  });

  it('opens the start-up card on its own column', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    core.seedCard({ boardId: board.id, title: 'Draft one', directories: inPlace });
    const stuck = core.seedCard({
      boardId: board.id,
      title: 'Stuck one',
      state: 'needsPermission',
      directories: inPlace,
    });
    core.startupCard = stuck.id;
    render(<App core={core} />);
    await screen.findByRole('complementary', { name: 'Card Stuck one' });
    await waitFor(() => expect(columnNames()).toEqual(['Column Needs me']));
    expect(
      within(screen.getByRole('navigation', { name: 'Columns' })).getByRole('button', {
        name: 'Needs me 1',
      }),
    ).toHaveAttribute('aria-current', 'true');
  });

  it('opens a card focused from a notification on its own column, in another space', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board: work } = core.seedBoard('Work');
    const { board: docs } = core.seedBoard('Docs');
    core.seedCard({ boardId: work.id, title: 'Draft one', directories: inPlace });
    const ended = core.seedCard({
      boardId: docs.id,
      title: 'Ended one',
      state: 'ended',
      directories: inPlace,
    });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    act(() => core.focusCard(ended.id));
    await screen.findByRole('complementary', { name: 'Card Ended one' });
    expect(screen.getByRole('main', { name: 'Space Docs' })).toBeInTheDocument();
    await waitFor(() => expect(columnNames()).toEqual(['Column Ended']));
  });

  it('ignores Cmd+Backslash and Option+Cmd+Left/Right while a modal dialog is open', async () => {
    const { drawer } = await openMigrate();
    fireEvent.click(within(drawer).getByRole('button', { name: /Rename/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Rename card' });
    const input = within(dialog).getByRole('textbox');
    // Each key once, from the dialog's field and from the page: none of them acts.
    key(OPT_CMD_RIGHT, input);
    key(OPT_CMD_RIGHT);
    key(CMD_BACKSLASH, input);
    expect(columnNames()).toEqual(['Column Working']);
    expect(screen.getByRole('navigation', { name: 'Spaces and views' })).not.toHaveClass(
      'sidebar--collapsed',
    );
    // Closed, the keys work again.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    key(OPT_CMD_RIGHT);
    expect(columnNames()).toEqual(['Column Needs me']);
  });

  it('does not follow the card when its state changes, and returns to five columns on close', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const alpha = core.seedCard({
      boardId: board.id,
      title: 'Alpha',
      state: 'running',
      directories: inPlace,
    });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    const drawer = await openCardByTitle('Alpha');
    expect(columnNames()).toEqual(['Column Working']);
    await act(async () => core.playNextStep(alpha.id)); // permissionRequested
    await waitFor(() =>
      expect(within(drawer).getAllByText('Needs permission').length).toBeGreaterThan(0),
    );
    // The card is a Needs me card now, but the screen does not jump.
    expect(columnNames()).toEqual(['Column Working']);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    expect(columnNames()).toEqual([
      'Column Notes',
      'Column Draft',
      'Column Working',
      'Column Needs me',
      'Column Stopped',
      'Column Ended',
    ]);
    expect(screen.queryByRole('navigation', { name: 'Columns' })).toBeNull();
    // Opening it again lands on its column now.
    await openCardByTitle('Alpha');
    expect(columnNames()).toEqual(['Column Needs me']);
  });

  it("goes to the card's column when its state is clicked in the card panel", async () => {
    const { drawer } = await openMigrate();
    const switcher = within(screen.getByRole('navigation', { name: 'Columns' }));
    fireEvent.click(switcher.getByRole('button', { name: 'Draft 3' }));
    expect(columnNames()).toEqual(['Column Draft']);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Running' }));
    expect(columnNames()).toEqual(['Column Working']);
    expect(screen.getByRole('complementary', { name: 'Card Migrate auth to OAuth2' })).toBe(drawer);
  });

  it('closes the card and shows the whole space when the space name is clicked', async () => {
    await openMigrate();
    expect(screen.getByRole('heading', { level: 1, name: 'Platform' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Platform' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    expect(columnNames()).toHaveLength(6); // the Notes column and the five state columns
    expect(screen.queryByRole('button', { name: 'Platform' })).toBeNull();
  });

  it('leaves a view as it is', async () => {
    await renderDemo();
    fireEvent.click(nav().getByRole('button', { name: /Needs me/ }));
    await screen.findByRole('main', { name: 'View Needs me' });
    fireEvent.click(await screen.findByRole('button', { name: /^Upgrade build pipeline,/ }));
    const viewDrawer = await screen.findByRole('complementary', {
      name: 'Card Upgrade build pipeline',
    });
    expect(screen.queryByRole('navigation', { name: 'Columns' })).toBeNull();
    expect(within(viewDrawer).queryByRole('button', { name: /^Needs/ })).toBeNull();
    expect(
      screen.getAllByRole('button', { name: /,/ }).filter((b) => b.dataset.cardId !== undefined),
    ).toHaveLength(4);
    key(OPT_CMD_RIGHT); // nothing to switch in a view
    expect(screen.queryByRole('navigation', { name: 'Columns' })).toBeNull();
  });
});

describe('the Full and Reduced switch', () => {
  it('reduces the card face in a space and in a view, and remembers the choice', async () => {
    const core = await renderDemo();
    const group = () => main().getByRole('group', { name: 'Card detail' });
    expect(within(group()).getByRole('button', { name: 'Full' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    const card = () => screen.getByRole('button', { name: /^Fix flaky checkout test,/ });
    expect(card()).toHaveTextContent('sonnet');
    expect(card()).toHaveTextContent('bug');
    fireEvent.click(within(group()).getByRole('button', { name: 'Reduced' }));
    expect(within(group()).getByRole('button', { name: 'Reduced' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(card()).not.toHaveTextContent('sonnet');
    expect(card()).not.toHaveTextContent('bug');
    expect(card()).toHaveTextContent('Needs permission');
    expect(card().querySelector('.card--reduced')).not.toBeNull();
    await waitFor(async () => expect((await core.settingsGet()).cardDetail).toBe('reduced'));

    // The same setting in a view, where the space name stays.
    fireEvent.click(nav().getByRole('button', { name: /Needs me/ }));
    await screen.findByRole('main', { name: 'View Needs me' });
    expect(within(group()).getByRole('button', { name: 'Reduced' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    const inView = await screen.findByRole('button', { name: /^Fix flaky checkout test,/ });
    expect(inView).toHaveTextContent('Platform');
    expect(inView).toHaveTextContent('Needs permission');
    expect(inView).not.toHaveTextContent('sonnet');

    // Available with a card open, and it survives a relaunch.
    fireEvent.click(inView);
    await screen.findByRole('complementary', { name: 'Card Fix flaky checkout test' });
    fireEvent.click(within(group()).getByRole('button', { name: 'Full' }));
    await waitFor(async () => expect((await core.settingsGet()).cardDetail).toBe('full'));
    fireEvent.click(within(group()).getByRole('button', { name: 'Reduced' }));
    await waitFor(async () => expect((await core.settingsGet()).cardDetail).toBe('reduced'));
    cleanup();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Platform' });
    expect(
      within(screen.getByRole('group', { name: 'Card detail' })).getByRole('button', {
        name: 'Reduced',
      }),
    ).toHaveAttribute('aria-pressed', 'true');
  });
});

describe('the space filter and the Flagged filter of the views', () => {
  it('narrows every view to the chosen spaces, keeps the panel counts global and saves the choice', async () => {
    const core = await renderDemo();
    const spy = vi.spyOn(core, 'viewCards');
    fireEvent.click(nav().getByRole('button', { name: /Needs me/ }));
    await screen.findByRole('main', { name: 'View Needs me' });
    expect(await screen.findAllByRole('button', { name: /,/ })).not.toHaveLength(0);
    const titles = () => screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent);
    expect(titles()).toHaveLength(4);
    const mobile = (await core.boardsList({}))[1];
    fireEvent.click(main().getByRole('button', { name: 'Spaces' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'Mobile app' }));
    await waitFor(() => expect(titles()).toEqual(['Crash on rotate']));
    expect(spy).toHaveBeenLastCalledWith({ viewId: 'builtin:needsMe', boardIds: [mobile?.id] });
    expect(main().getByRole('button', { name: 'Spaces (1)' })).toBeInTheDocument();
    await waitFor(async () =>
      expect((await core.settingsGet()).viewSpaceFilter).toEqual([mobile?.id]),
    );
    // The panel counts and the Needs me badge ignore the filter.
    expect(nav().getByRole('button', { name: /Needs me/ })).toHaveTextContent('4');
    // One filter for every view: Working has nothing on Mobile.
    fireEvent.click(nav().getByRole('button', { name: /Working/ }));
    await screen.findByRole('main', { name: 'View Working' });
    await waitFor(() => expect(screen.queryAllByRole('heading', { level: 3 })).toEqual([]));
    expect(nav().getByRole('button', { name: /Working/ })).toHaveTextContent('1');
    // It survives a relaunch.
    cleanup();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Platform' });
    fireEvent.click(nav().getByRole('button', { name: /Needs me/ }));
    await screen.findByRole('main', { name: 'View Needs me' });
    await waitFor(() => expect(titles()).toEqual(['Crash on rotate']));
    // Unticking the space brings every space back.
    fireEvent.click(main().getByRole('button', { name: 'Spaces (1)' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'Mobile app' }));
    await waitFor(() => expect(titles()).toHaveLength(4));
    await waitFor(async () => expect((await core.settingsGet()).viewSpaceFilter).toEqual([]));
  });

  it('filters flagged cards in a space and in a view with the Flagged toggle', async () => {
    const core = await renderDemo();
    const search = vi.spyOn(core, 'cardsSearch');
    const toggle = () => main().getByRole('button', { name: 'Flagged' });
    expect(toggle()).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(toggle());
    expect(toggle()).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() =>
      expect(search).toHaveBeenLastCalledWith({
        filter: { tagMode: 'any', boardIds: [expect.any(String)], flagged: true },
      }),
    );
    await waitFor(() =>
      expect(screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent)).toEqual([
        'Cache product pages',
      ]),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(toggle()).toHaveAttribute('aria-pressed', 'false');
    await waitFor(() =>
      expect(screen.getAllByRole('heading', { level: 3 }).length).toBeGreaterThan(5),
    );

    // In a view the same toggle narrows the list, with the spaces filter applied as well.
    fireEvent.click(nav().getByRole('button', { name: /Stopped/ }));
    await screen.findByRole('main', { name: 'View Stopped' });
    expect(
      await screen.findByRole('button', { name: /^Cache product pages,/ }),
    ).toBeInTheDocument();
    fireEvent.click(main().getByRole('button', { name: 'Flagged' }));
    await waitFor(() =>
      expect(search).toHaveBeenLastCalledWith({ filter: { tagMode: 'any', flagged: true } }),
    );
    expect(screen.getByRole('button', { name: /^Cache product pages,/ })).toBeInTheDocument();
    fireEvent.click(nav().getByRole('button', { name: /Working/ }));
    await screen.findByRole('main', { name: 'View Working' });
    await waitFor(() => expect(screen.queryAllByRole('heading', { level: 3 })).toEqual([]));
  });

  it('has the Flagged view, with its flag icon, its count and no amber highlight', async () => {
    await renderDemo();
    const flagged = nav().getByRole('button', { name: /Flagged/ });
    expect(flagged).toHaveTextContent('1');
    expect(flagged.querySelector('.nav-item__count--hot')).toBeNull();
    fireEvent.click(flagged);
    await screen.findByRole('main', { name: 'View Flagged' });
    const card = await screen.findByRole('button', { name: /^Cache product pages,/ });
    expect(card).toHaveTextContent('Check with the infra team before merging');
  });
});

describe('flags', () => {
  const flagButton = (drawer: HTMLElement) => within(drawer).getByRole('button', { name: 'Flag' });
  const popover = () => screen.findByRole('dialog', { name: 'Flag card' });

  it('flags a card from the card panel with a message, and shows it everywhere', async () => {
    const core = await renderDemo();
    const set = vi.spyOn(core, 'cardSetFlag');
    const drawer = await openCardByTitle('Rate limiter design');
    fireEvent.click(flagButton(drawer));
    const dialog = within(await popover());
    const field = dialog.getByLabelText('Message (optional)');
    fireEvent.change(field, { target: { value: '  Ship it  ' } });
    expect(dialog.getByText('7 / 200')).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: 'Flag' }));
    await waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    const request = set.mock.calls[0]?.[0];
    expect(request).toMatchObject({ flagged: true, message: 'Ship it' });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Flag card' })).toBeNull());
    // The whole message under the title of the panel, the icon and the message on the face.
    expect(within(drawer).getByTestId('drawer-flag')).toHaveTextContent('Ship it');
    const face = screen.getByRole('button', { name: /^Rate limiter design, Draft, flagged/ });
    expect(face).toHaveTextContent('Ship it');
    expect(within(face).getByRole('img', { name: 'Flagged: Ship it' })).toBeInTheDocument();
    expect(flagButton(drawer)).toHaveAttribute('aria-pressed', 'true');
    // The flag changed neither the column nor the state.
    expect(columnNames()).toEqual(['Column Draft']);
    expect((await core.cardGet({ cardId: request?.cardId ?? '' })).status.state).toBe('draft');
  });

  it('flags without a message, and Clear flag removes it', async () => {
    const core = await renderDemo();
    const drawer = await openCardByTitle('Rate limiter design');
    fireEvent.click(flagButton(drawer));
    let dialog = within(await popover());
    expect(dialog.queryByRole('button', { name: 'Clear flag' })).toBeNull();
    fireEvent.click(dialog.getByRole('button', { name: 'Flag' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Flag card' })).toBeNull());
    expect(await core.cardsSearch({ filter: { flagged: true } })).toHaveLength(2);
    expect(within(drawer).getByTestId('drawer-flag')).toBeInTheDocument();
    fireEvent.click(flagButton(drawer));
    dialog = within(await popover());
    fireEvent.click(dialog.getByRole('button', { name: 'Clear flag' }));
    await waitFor(() => expect(within(drawer).queryByTestId('drawer-flag')).toBeNull());
    expect(await core.cardsSearch({ filter: { flagged: true } })).toHaveLength(1);
    expect(flagButton(drawer)).toHaveAttribute('aria-pressed', 'false');
  });

  it('opens the same popover from "Flag…" in the card menu', async () => {
    const core = await renderDemo();
    const set = vi.spyOn(core, 'cardSetFlag');
    fireEvent.click(screen.getByRole('button', { name: 'Card Dark mode for settings actions' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Flag…' }));
    const dialog = within(await popover());
    fireEvent.change(dialog.getByLabelText('Message (optional)'), { target: { value: 'Later' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Flag' }));
    await waitFor(() =>
      expect(set).toHaveBeenCalledWith(expect.objectContaining({ message: 'Later' })),
    );
    const face = await screen.findByRole('button', {
      name: /^Dark mode for settings, Draft, flagged/,
    });
    expect(face).toHaveTextContent('Later');
    // The flagged card's message is one ellipsised line with the whole text in a tooltip.
    expect(within(face).getByText('Later')).toHaveAttribute('title', 'Later');
  });

  it('lists the recent messages: a click fills the field, the cross removes one', async () => {
    const core = await renderDemo();
    const [first] = await core.cardsSearch({ filter: { states: ['draft'] } });
    for (const message of ['Needs review', 'Blocked by infra']) {
      await core.cardSetFlag({ cardId: first?.id ?? '', flagged: true, message });
    }
    await core.cardSetFlag({ cardId: first?.id ?? '', flagged: false });
    const drawer = await openCardByTitle('Dark mode for settings');
    fireEvent.click(flagButton(drawer));
    const dialog = within(await popover());
    const list = within(await dialog.findByRole('list', { name: 'Recent flag messages' }));
    expect(list.getAllByRole('listitem').map((li) => li.textContent?.trim())).toEqual([
      'Blocked by infra',
      'Needs review',
    ]);
    fireEvent.click(list.getByRole('button', { name: 'Needs review' }));
    expect(dialog.getByLabelText('Message (optional)')).toHaveValue('Needs review');
    // Still editable before saving.
    fireEvent.change(dialog.getByLabelText('Message (optional)'), {
      target: { value: 'Needs review today' },
    });
    fireEvent.click(
      list.getByRole('button', {
        name: 'Remove the message "Blocked by infra" from the recent messages',
      }),
    );
    await waitFor(() => expect(core.flagMessagesList()).resolves.toEqual(['Needs review']));
    await waitFor(() => expect(list.queryByText('Blocked by infra')).toBeNull());
    fireEvent.click(dialog.getByRole('button', { name: 'Flag' }));
    await waitFor(async () =>
      expect((await core.flagMessagesList())[0]).toBe('Needs review today'),
    );
  });

  it('follows the recent list when it changes elsewhere (sy:data-changed flagMessages)', async () => {
    const core = await renderDemo();
    const drawer = await openCardByTitle('Dark mode for settings');
    fireEvent.click(flagButton(drawer));
    const dialog = within(await popover());
    expect(dialog.queryByRole('list', { name: 'Recent flag messages' })).toBeNull();
    const other = (await core.cardsSearch({ filter: { states: ['draft'] } }))[0];
    await act(async () => {
      await core.cardSetFlag({ cardId: other?.id ?? '', flagged: true, message: 'From elsewhere' });
    });
    expect(await dialog.findByRole('button', { name: 'From elsewhere' })).toBeInTheDocument();
  });

  it('refuses a message over 200 characters in the popover and shows the count', async () => {
    const core = await renderDemo();
    const set = vi.spyOn(core, 'cardSetFlag');
    const drawer = await openCardByTitle('Dark mode for settings');
    fireEvent.click(flagButton(drawer));
    const dialog = within(await popover());
    const field = dialog.getByLabelText('Message (optional)');
    fireEvent.change(field, { target: { value: 'x'.repeat(200) } });
    expect(dialog.getByText('200 / 200')).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Flag' })).toBeEnabled();
    fireEvent.change(field, { target: { value: 'x'.repeat(201) } });
    expect(dialog.getByText('201 / 200')).toBeInTheDocument();
    expect(field).toBeInvalid();
    expect(dialog.getByRole('button', { name: 'Flag' })).toBeDisabled();
    fireEvent.submit(field.closest('form') as HTMLFormElement);
    expect(set).not.toHaveBeenCalled();
  });

  it('closes with Escape without changing the flag', async () => {
    const core = await renderDemo();
    const set = vi.spyOn(core, 'cardSetFlag');
    const drawer = await openCardByTitle('Dark mode for settings');
    fireEvent.click(flagButton(drawer));
    const dialog = await popover();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Flag card' })).toBeNull());
    expect(set).not.toHaveBeenCalled();
  });

  it('shows the error of a refused flag and keeps the popover open', async () => {
    const core = await renderDemo();
    vi.spyOn(core, 'cardSetFlag').mockRejectedValueOnce({
      code: 'storage',
      message: 'disk is full',
      details: null,
    });
    const drawer = await openCardByTitle('Dark mode for settings');
    fireEvent.click(flagButton(drawer));
    const dialog = within(await popover());
    fireEvent.click(dialog.getByRole('button', { name: 'Flag' }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: 'Flag card' })).toBeInTheDocument();
  });
});

describe('a space says "space"', () => {
  it('uses space in the text of the main screen', async () => {
    await renderDemo();
    expect(screen.getByRole('button', { name: 'Space settings' })).toBeInTheDocument();
    expect(nav().getByRole('button', { name: 'New space' })).toBeInTheDocument();
    fireEvent.click(main().getByRole('button', { name: 'Space actions' }));
    const items = screen.getAllByRole('menuitem').map((i) => i.textContent);
    expect(items).toEqual([
      'Rename space',
      'Move up in the panel',
      'Move down in the panel',
      'Remove worktrees…',
      'Archive space',
    ]);
    expect(document.body.textContent).not.toMatch(/\bboards?\b/i);
  });
});
