import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { Board } from './core/types';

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

const WEB = '/Users/demo/projects/shop-web';
const API = '/Users/demo/projects/shop-api';

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

interface Seeded {
  boardId: string;
  columnId: string;
  /** The ids of the repositories, in board order. */
  repoIds: string[];
}

/** One board "Work" with a Todo column; `repos` become its repositories (the first is primary). */
async function renderBoard(repos: string[], seed?: (core: MockCore, seeded: Seeded) => void) {
  const core = new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      const { board, columns } = c.seedBoard('Work', ['Todo']);
      const repoIds = repos.map(
        (path, i) => c.seedRepository(board.id, { path, primary: i === 0 }).id,
      );
      seed?.(c, { boardId: board.id, columnId: first(columns).id, repoIds });
    },
  });
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Board Work' });
  await screen.findByRole('region', { name: 'Column Todo' });
  return core;
}

async function workBoard(core: MockCore): Promise<Board> {
  return first(await core.boardsList({}));
}

async function openBoardSettings(): Promise<HTMLElement> {
  fireEvent.click(screen.getByRole('button', { name: 'Board settings' }));
  return screen.findByRole('dialog', { name: /Board settings/ });
}

/** Opens a repository row's menu and picks an action. */
async function pick(dialog: HTMLElement, repository: string, action: string): Promise<void> {
  fireEvent.click(await within(dialog).findByRole('button', { name: `Actions for ${repository}` }));
  fireEvent.click(within(dialog).getByRole('menuitem', { name: action }));
}

async function newCardDialog(): Promise<HTMLElement> {
  fireEvent.click(screen.getByRole('button', { name: 'New card' }));
  return screen.findByRole('dialog', { name: 'New card' });
}

describe('Board settings', () => {
  it('adds a repository with the folder picker and shows the folder name', async () => {
    const core = await renderBoard([]);
    const dialog = await openBoardSettings();
    expect(within(dialog).getByText('This board has no repositories.')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add repository' }));
    const item = await within(dialog).findByRole('listitem', { name: 'Repository shop-web' });
    expect(within(item).getByText(WEB)).toBeInTheDocument();
    expect(item).toHaveTextContent('Branches sy/…');
    expect(item).toHaveTextContent('From HEAD');
    expect(item).not.toHaveTextContent('Default');
    expect((await workBoard(core)).repositories.map((r) => r.path)).toEqual([WEB]);
  });

  it('says in words that a folder is not a git repository', async () => {
    const core = await renderBoard([]);
    core.dialogPickDirectory = () => Promise.resolve('/Users/demo/plain/notes');
    const dialog = await openBoardSettings();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add repository' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'That folder is not inside a git repository',
    );
    expect((await workBoard(core)).repositories).toEqual([]);
  });

  it('edits the display name, the base ref and the branch prefix', async () => {
    const core = await renderBoard([WEB]);
    const dialog = await openBoardSettings();
    await pick(dialog, 'shop-web', 'Edit…');
    fireEvent.change(within(dialog).getByLabelText(/Display name/), {
      target: { value: 'Storefront' },
    });
    fireEvent.change(within(dialog).getByLabelText(/New branches start from/), {
      target: { value: 'origin/main' },
    });
    fireEvent.change(within(dialog).getByLabelText('Branch prefix'), {
      target: { value: 'feat/' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    const item = await within(dialog).findByRole('listitem', { name: 'Repository Storefront' });
    expect(item).toHaveTextContent('Branches feat/…');
    expect(item).toHaveTextContent('From origin/main');
    expect(first((await workBoard(core)).repositories)).toMatchObject({
      displayName: 'Storefront',
      baseRef: 'origin/main',
      branchPrefix: 'feat/',
    });
  });

  it('refuses an invalid branch prefix and keeps the form open', async () => {
    await renderBoard([WEB]);
    const dialog = await openBoardSettings();
    await pick(dialog, 'shop-web', 'Edit…');
    fireEvent.change(within(dialog).getByLabelText('Branch prefix'), { target: { value: 'a b/' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('branchPrefix');
    expect(within(dialog).getByLabelText('Branch prefix')).toBeInTheDocument();
  });

  it('moves the default from the row menu, and a board may have none', async () => {
    const core = await renderBoard([WEB, API]);
    const dialog = await openBoardSettings();
    const row = (name: string) =>
      within(dialog).getByRole('listitem', { name: `Repository ${name}` });
    expect(row('shop-web')).toHaveTextContent('Default');
    expect(row('shop-api')).not.toHaveTextContent('Default');
    await pick(dialog, 'shop-api', 'Make default');
    await waitFor(() => expect(row('shop-api')).toHaveTextContent('Default'));
    expect(row('shop-web')).not.toHaveTextContent('Default');
    await pick(dialog, 'shop-api', 'Unset as default');
    await waitFor(() => expect(row('shop-api')).not.toHaveTextContent('Default'));
    expect((await workBoard(core)).repositories.some((r) => r.primary)).toBe(false);
  });

  it('reorders from the row menu (the keyboard-accessible way)', async () => {
    const core = await renderBoard([WEB, API]);
    const dialog = await openBoardSettings();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Actions for shop-web' }));
    expect(within(dialog).getByRole('menuitem', { name: 'Move up' })).toBeDisabled();
    fireEvent.keyDown(within(dialog).getByRole('menu'), { key: 'Escape' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Actions for shop-api' }));
    expect(within(dialog).getByRole('menuitem', { name: 'Move down' })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole('menuitem', { name: 'Move up' }));
    await waitFor(async () =>
      expect((await workBoard(core)).repositories.map((r) => r.path)).toEqual([API, WEB]),
    );
    const items = within(dialog).getAllByRole('listitem', { name: /^Repository / });
    expect(items.map((i) => i.getAttribute('aria-label'))).toEqual([
      'Repository shop-api',
      'Repository shop-web',
    ]);
    // The drag handle is a focusable button for dnd-kit's keyboard sensor.
    expect(
      within(dialog).getByRole('button', { name: 'Drag shop-api to reorder' }),
    ).toBeInTheDocument();
  });

  it('offers no move actions when there is only one repository', async () => {
    await renderBoard([WEB]);
    const dialog = await openBoardSettings();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Actions for shop-web' }));
    expect(within(dialog).queryByRole('menuitem', { name: 'Move up' })).toBeNull();
    expect(within(dialog).queryByRole('menuitem', { name: 'Move down' })).toBeNull();
  });

  it('removes a repository', async () => {
    const core = await renderBoard([WEB, API]);
    const dialog = await openBoardSettings();
    await pick(dialog, 'shop-web', 'Remove');
    await waitFor(() =>
      expect(within(dialog).queryByRole('listitem', { name: 'Repository shop-web' })).toBeNull(),
    );
    expect((await workBoard(core)).repositories.map((r) => r.path)).toEqual([API]);
  });
});

describe('board creation dialog', () => {
  it('creates a board with repositories, a primary and settings', async () => {
    const core = await renderBoard([]);
    fireEvent.click(screen.getByRole('button', { name: 'New board' }));
    const dialog = await screen.findByRole('dialog', { name: 'New board' });
    fireEvent.change(within(dialog).getByLabelText('Board name'), { target: { value: 'Shop' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add repository' }));
    await within(dialog).findByRole('listitem', { name: 'Repository shop-web' });
    await pick(dialog, 'shop-web', 'Edit…');
    fireEvent.change(within(dialog).getByLabelText('Branch prefix'), {
      target: { value: 'feat/' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await pick(dialog, 'shop-web', 'Make default');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add repository' }));
    await within(dialog).findByRole('listitem', { name: 'Repository shop-api' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create board' }));
    await screen.findByRole('main', { name: 'Board Shop' });
    const shop = (await core.boardsList({})).find((b) => b.name === 'Shop');
    expect(shop?.repositories.map((r) => [r.path, r.primary, r.branchPrefix])).toEqual([
      [WEB, true, 'feat/'],
      [API, false, 'sy/'],
    ]);
  });

  it('shows a refused repository as a readable error and keeps the dialog', async () => {
    const core = await renderBoard([]);
    core.dialogPickDirectory = () => Promise.resolve('/Users/demo/plain/notes');
    fireEvent.click(screen.getByRole('button', { name: 'New board' }));
    const dialog = await screen.findByRole('dialog', { name: 'New board' });
    fireEvent.change(within(dialog).getByLabelText('Board name'), { target: { value: 'Notes' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add repository' }));
    await within(dialog).findByRole('listitem', { name: 'Repository notes' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create board' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'not inside a git repository',
    );
    expect((await core.boardsList({})).map((b) => b.name)).toEqual(['Work']);
  });
});

describe('card repository selection', () => {
  it('preselects the board primary on a new card, which can be unchecked', async () => {
    const core = await renderBoard([WEB, API]);
    let dialog = await newCardDialog();
    expect(within(dialog).getByRole('checkbox', { name: /shop-web/ })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: /shop-api/ })).not.toBeChecked();
    expect(within(dialog).getByText('Session directory')).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'With primary' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    await screen.findByRole('complementary', { name: 'Card With primary' });
    fireEvent.click(screen.getByRole('button', { name: 'Close card' }));

    dialog = await newCardDialog();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /shop-web/ }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /shop-api/ }));
    expect(within(dialog).getByText('Session directory')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /shop-api/ }));
    expect(within(dialog).getByText('Select a repository to start the card.')).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'Unchecked' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    await screen.findByRole('complementary', { name: 'Card Unchecked' });

    const cards = await core.cardsSearch({ filter: {} });
    const byTitle = async (title: string) =>
      core.cardGet({ cardId: first(cards.filter((c) => c.title === title)).id });
    expect((await byTitle('With primary')).directories.map((d) => d.path)).toEqual([WEB]);
    expect((await byTitle('Unchecked')).directories).toEqual([]);
  });

  it('checks and unchecks repositories in the drawer, showing the session directory and the branch', async () => {
    const core = await renderBoard([WEB, API], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'Add search',
        repositoryIds: web ? [web] : [],
      });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Add search,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Add search' });
    const api = await within(drawer).findByRole('checkbox', { name: /shop-api/ });
    const web = within(drawer).getByRole('checkbox', { name: /shop-web/ });
    await waitFor(() => expect(web).toBeChecked());
    expect(drawer).toHaveTextContent('on branch sy/add-search');
    fireEvent.click(api);
    await waitFor(() => expect(api).toBeChecked());
    fireEvent.click(web);
    await waitFor(() => expect(web).not.toBeChecked());
    const card = first(await core.cardsSearch({ filter: {} }));
    expect((await core.cardGet({ cardId: card.id })).directories.map((d) => d.path)).toEqual([API]);
    // Unchecking everything: Start says why it is disabled.
    fireEvent.click(api);
    await waitFor(() => expect(api).not.toBeChecked());
    expect(within(drawer).getByRole('button', { name: 'Start' })).toBeDisabled();
    expect(within(drawer).getByText('Select a repository to start.')).toBeInTheDocument();
  });

  it('says the board has no repositories, disables Start and opens Board settings', async () => {
    await renderBoard([], (c, { boardId, columnId }) => {
      c.seedCard({ boardId, columnId, title: 'Orphan' });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Orphan,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Orphan' });
    expect(await within(drawer).findAllByText(/This board has no repositories\./)).toHaveLength(2); // the section and the Start reason
    expect(within(drawer).getByRole('button', { name: 'Start' })).toBeDisabled();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Open board settings' }));
    const settings = await screen.findByRole('dialog', { name: /Board settings/ });
    fireEvent.click(within(settings).getByRole('button', { name: 'Add repository' }));
    await within(settings).findByRole('listitem', { name: 'Repository shop-web' });
    fireEvent.click(within(settings).getByRole('button', { name: 'Done' }));
    // The new repository can now be checked on the card.
    const box = await within(drawer).findByRole('checkbox', { name: /shop-web/ });
    expect(box).not.toBeChecked();
  });

  it('shows the same empty state in the new card dialog', async () => {
    await renderBoard([]);
    const dialog = await newCardDialog();
    expect(within(dialog).getByText(/This board has no repositories\./)).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Open board settings' }));
    expect(await screen.findByRole('dialog', { name: /Board settings/ })).toBeInTheDocument();
  });

  it('locks the directories once the card has a session', async () => {
    const core = await renderBoard([WEB], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'Ready',
        repositoryIds: web ? [web] : [],
      });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Ready,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Ready' });
    const start = await within(drawer).findByRole('button', { name: 'Start' });
    await waitFor(() => expect(start).toBeEnabled());
    fireEvent.click(start);
    await waitFor(() =>
      expect(within(drawer).getByRole('button', { name: 'Stop' })).toBeInTheDocument(),
    );
    // With a terminal, the details are behind the switch (issue #16).
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    expect(within(drawer).queryByRole('checkbox')).toBeNull();
    expect(await within(drawer).findByRole('list', { name: 'Repositories' })).toHaveTextContent(
      WEB,
    );
    void core;
  });
});

describe('cards created before board repositories', () => {
  const inPlace = [
    { role: 'primary' as const, path: '/Users/demo/projects/old', mode: 'inPlace' as const },
  ];

  it('shows the stored directories read-only and offers Use board repositories, after a confirmation', async () => {
    const core = await renderBoard([WEB, API], (c, { boardId, columnId }) => {
      c.seedCard({ boardId, columnId, title: 'Old card', directories: inPlace });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Old card,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Old card' });
    expect(await within(drawer).findAllByText('/Users/demo/projects/old')).toHaveLength(2); // header and list
    expect(within(drawer).queryByRole('checkbox')).toBeNull();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Use board repositories' }));
    const confirm = await screen.findByRole('dialog', { name: 'Use board repositories' });
    expect(confirm).toHaveTextContent('discarded');
    // Cancel keeps the card as it was.
    fireEvent.click(within(confirm).getByRole('button', { name: 'Cancel' }));
    const card = first(await core.cardsSearch({ filter: {} }));
    expect((await core.cardGet({ cardId: card.id })).usesBoardRepositories).toBe(false);

    fireEvent.click(within(drawer).getByRole('button', { name: 'Use board repositories' }));
    const again = await screen.findByRole('dialog', { name: 'Use board repositories' });
    fireEvent.click(within(again).getByRole('button', { name: 'Use board repositories' }));
    const web = await within(drawer).findByRole('checkbox', { name: /shop-web/ });
    expect(web).toBeChecked();
    expect(within(drawer).getByRole('checkbox', { name: /shop-api/ })).not.toBeChecked();
    const detail = await core.cardGet({ cardId: card.id });
    expect(detail.usesBoardRepositories).toBe(true);
    expect(detail.directories.map((d) => d.path)).toEqual([WEB]);
    expect(within(drawer).queryByRole('button', { name: 'Use board repositories' })).toBeNull();
  });
});

describe('where the branch is visible', () => {
  it('shows a branch chip on the card face', async () => {
    await renderBoard([WEB], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'Fix the login bug',
        repositoryIds: web ? [web] : [],
      });
      c.seedCard({ boardId, columnId, title: 'No repository' });
    });
    const withBranch = await screen.findByRole('button', { name: /^Fix the login bug,/ });
    expect(withBranch).toHaveTextContent('sy/fix-the-login-bug');
    expect(screen.getByRole('button', { name: /^No repository,/ })).not.toHaveTextContent('sy/');
  });

  it('shows the branch and the worktree path at the top of the drawer, with a copy button', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await renderBoard([WEB], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'Ship it',
        repositoryIds: web ? [web] : [],
      });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Ship it,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Ship it' });
    const header = await within(drawer).findByRole('group', { name: 'Branch and worktree' });
    expect(header).toHaveTextContent('sy/ship-it');
    expect(header).toHaveTextContent(WEB);
    // It sits above the prompt.
    const prompt = within(drawer).getByText('Prompt and setup');
    expect(header.compareDocumentPosition(prompt) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(within(header).getByRole('button', { name: 'Copy path' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(WEB));
    expect(await within(header).findByText(/Copied/)).toBeInTheDocument();
  });

  it('says so when the path cannot be copied', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true });
    await renderBoard([WEB], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'No clip',
        repositoryIds: web ? [web] : [],
      });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^No clip,/ }));
    const header = await screen.findByRole('group', { name: 'Branch and worktree' });
    fireEvent.click(within(header).getByRole('button', { name: 'Copy path' }));
    expect(await within(header).findByText(/could not be copied/)).toBeInTheDocument();
  });

  it('shows the worktree path and the branch in the terminal header once started', async () => {
    await renderBoard([WEB], (c, { boardId, columnId, repoIds }) => {
      const web = repoIds[0];
      c.seedCard({
        boardId,
        columnId,
        title: 'Run me',
        repositoryIds: web ? [web] : [],
      });
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Run me,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Run me' });
    const start = await within(drawer).findByRole('button', { name: 'Start' });
    await waitFor(() => expect(start).toBeEnabled());
    fireEvent.click(start);
    const terminal = await within(drawer).findByRole('group', { name: 'Terminal of Run me' });
    const header = terminal.parentElement?.querySelector('.terminal__header');
    expect(header).toHaveTextContent('sy/run-me');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    const info = await within(drawer).findByRole('group', { name: 'Branch and worktree' });
    await waitFor(() => expect(info).toHaveTextContent('Worktree'));
    expect(info).toHaveTextContent('/mock-data/worktrees/shop-web/');
  });
});
