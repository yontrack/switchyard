import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';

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

beforeEach(() => window.localStorage.clear());
afterEach(cleanup);

const REPO = '/Users/demo/projects/shop-web';
const API = '/Users/demo/projects/shop-api';
const PLAIN = '/Users/demo/projects/plain';

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

function oneBoard(name = 'Work') {
  const core = new MockCore({ stepMs: 1_000_000 });
  const board = core.seedBoard(name, ['Todo']);
  return { core, board };
}

async function openDialog() {
  const button = await screen.findByRole('button', { name: 'New card' });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  return screen.findByRole('dialog', { name: 'New card' });
}

describe('New card dialog: directories', () => {
  it('creates a card with a primary directory and an additional one in a new worktree', async () => {
    const { core } = oneBoard();
    const create = vi.spyOn(core, 'cardCreate');
    render(<App core={core} />);
    const dialog = await openDialog();
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'Two repos' } });
    fireEvent.change(within(dialog).getByLabelText('Primary directory path'), {
      target: { value: REPO },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add directory' }));
    fireEvent.change(within(dialog).getByLabelText('Additional 1 directory path'), {
      target: { value: API },
    });
    fireEvent.change(within(dialog).getByLabelText('Additional 1 mode'), {
      target: { value: 'newWorktree' },
    });
    fireEvent.change(within(dialog).getByLabelText('Additional 1 branch name'), {
      target: { value: 'feature/x' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Two repos' });
    expect(create).toHaveBeenCalledTimes(1);
    expect(first(create.mock.calls)[0].directories).toEqual([
      { role: 'primary', path: REPO, mode: 'inPlace' },
      { role: 'additional', path: API, mode: 'newWorktree', branchName: 'feature/x' },
    ]);
    const repos = await within(drawer).findByRole('list', { name: 'Repositories' });
    expect(repos).toHaveTextContent(REPO);
    expect(repos).toHaveTextContent('new worktree');
    expect(within(drawer).getByRole('button', { name: 'Start' })).toBeEnabled();
  });

  it('prefills the directory last used on this board, else the last one anywhere', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    core.seedBoard('Alpha', ['Todo']);
    core.seedBoard('Beta', ['Todo']);
    render(<App core={core} />);
    let dialog = await openDialog();
    expect(within(dialog).getByLabelText('Primary directory path')).toHaveValue('');
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'One' } });
    fireEvent.change(within(dialog).getByLabelText('Primary directory path'), {
      target: { value: REPO },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    await screen.findByRole('complementary', { name: 'Card One' });
    fireEvent.click(screen.getByRole('button', { name: 'Close card' }));

    // The same board: the same directory, and the user can clear it.
    dialog = await openDialog();
    const field = within(dialog).getByLabelText('Primary directory path');
    expect(field).toHaveValue(REPO);
    fireEvent.change(field, { target: { value: '' } });
    expect(field).toHaveValue('');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));

    // Another board with nothing of its own: the last one used anywhere.
    fireEvent.click(await screen.findByRole('button', { name: /Beta/ }));
    dialog = await openDialog();
    expect(within(dialog).getByLabelText('Primary directory path')).toHaveValue(REPO);
    fireEvent.change(within(dialog).getByLabelText('Primary directory path'), {
      target: { value: API },
    });
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'Two' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    await screen.findByRole('complementary', { name: 'Card Two' });
    fireEvent.click(screen.getByRole('button', { name: 'Close card' }));

    // Board Alpha keeps its own.
    fireEvent.click(await screen.findByRole('button', { name: /Alpha/ }));
    dialog = await openDialog();
    expect(within(dialog).getByLabelText('Primary directory path')).toHaveValue(REPO);
  });

  it('a path that is not a git repository disables the worktree mode and says why', async () => {
    const { core } = oneBoard();
    render(<App core={core} />);
    const dialog = await openDialog();
    fireEvent.change(within(dialog).getByLabelText('Primary directory path'), {
      target: { value: PLAIN },
    });
    await within(dialog).findByText(/Not a git repository/);
    const option = within(dialog).getByRole('option', { name: 'New worktree' });
    expect(option).toBeDisabled();
  });

  it('a missing folder is an inline error and blocks Create', async () => {
    const { core } = oneBoard();
    render(<App core={core} />);
    const dialog = await openDialog();
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'T' } });
    fireEvent.change(within(dialog).getByLabelText('Primary directory path'), {
      target: { value: '/Users/demo/missing' },
    });
    await within(dialog).findByText('This folder does not exist.');
    expect(within(dialog).getByRole('button', { name: 'Create card' })).toBeDisabled();
  });

  it('states the first steps plainly', async () => {
    const { core } = oneBoard();
    render(<App core={core} />);
    const dialog = await openDialog();
    expect(within(dialog).getByRole('list', { name: 'First steps' })).toHaveTextContent(
      'Choose the folder the agent works in.',
    );
  });
});

describe('card drawer: directories', () => {
  it('Start on a card without a directory explains it and never reaches the core', async () => {
    const { core, board } = oneBoard();
    core.seedCard({ boardId: board.board.id, columnId: first(board.columns).id, title: 'Bare' });
    const start = vi.spyOn(core, 'sessionStart');
    render(<App core={core} />);
    fireEvent.click(await screen.findByRole('button', { name: /^Bare,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Bare' });
    const startButton = await within(drawer).findByRole('button', { name: 'Start' });
    expect(startButton).toBeDisabled();
    expect(drawer).toHaveTextContent('Choose a working directory first.');
    fireEvent.click(startButton);
    expect(start).not.toHaveBeenCalled();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Choose directory' }));
    await waitFor(() =>
      expect(within(drawer).getByLabelText('Primary directory path')).toHaveFocus(),
    );
    expect(within(drawer).getByRole('button', { name: 'Set working directory' })).toBeVisible();
  });

  it('says the directories are locked once the session has started', async () => {
    const { core, board } = oneBoard();
    core.seedCard({
      boardId: board.board.id,
      columnId: first(board.columns).id,
      title: 'Launched',
      state: 'ended',
      directories: [{ role: 'primary', path: REPO, mode: 'inPlace' }],
    });
    render(<App core={core} />);
    fireEvent.click(await screen.findByRole('button', { name: /^Launched,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Launched' });
    expect(await within(drawer).findByText(/Directories are locked/)).toBeInTheDocument();
  });
});

describe('empty board and settings', () => {
  it('a board with no cards shows the first steps', async () => {
    const { core } = oneBoard();
    render(<App core={core} />);
    const region = await screen.findByRole('region', { name: 'First steps' });
    expect(region).toHaveTextContent('choose the folder the agent works in');
  });

  it('Settings says where repositories are set', async () => {
    const { core } = oneBoard();
    render(<App core={core} />);
    fireEvent.click(await screen.findByRole('button', { name: /Settings/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Settings' });
    expect(dialog).toHaveTextContent('Repositories are chosen per card');
  });
});
