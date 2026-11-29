import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { makeError } from './core/api';
import { MockCore } from './core/mock';
import { ERROR_TEXT } from './domain/errors';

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

const REPO = '/Users/demo/projects/shop-web';
const inPlace = [{ role: 'primary' as const, path: REPO, mode: 'inPlace' as const }];

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

/** Two boards; a live card (a scripted session that only moves when the test says so) on each. */
function twoBoards() {
  const core = new MockCore({ stepMs: 1_000_000 });
  const one = core.seedBoard('One', ['Todo']);
  const two = core.seedBoard('Two', ['Doing']);
  const alpha = core.seedCard({
    boardId: one.board.id,
    columnId: first(one.columns).id,
    title: 'Alpha',
    state: 'running',
    directories: inPlace,
  });
  const beta = core.seedCard({
    boardId: two.board.id,
    columnId: first(two.columns).id,
    title: 'Beta',
    state: 'running',
    directories: inPlace,
  });
  return { core, alpha, beta };
}

async function draftScene(draftPrompt = 'old prompt') {
  const core = new MockCore({ stepMs: 1_000_000 });
  const board = core.seedBoard('Work', ['Todo']);
  const card = core.seedCard({
    boardId: board.board.id,
    columnId: first(board.columns).id,
    title: 'Walk',
    draftPrompt,
    directories: inPlace,
  });
  return { core, card };
}

async function openCardByTitle(title: string) {
  fireEvent.click(await screen.findByRole('button', { name: new RegExp(`^${title},`) }));
  return screen.findByRole('complementary', { name: `Card ${title}` });
}

describe('S2: an open view follows card state changes', () => {
  it('shows a card that enters Needs permission and drops it when it leaves', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: /Needs me/ }),
    );
    const view = await screen.findByRole('main', { name: 'View Needs me' });
    expect(within(view).queryByRole('button', { name: /Alpha/ })).toBeNull();
    await act(async () => core.playNextStep(alpha.id)); // permissionRequested
    expect(
      await within(view).findByRole('button', { name: 'Alpha, Needs permission' }),
    ).toBeInTheDocument();
    await act(async () => core.playNextStep(alpha.id)); // granted: running again
    await waitFor(() => expect(within(view).queryByRole('button', { name: /Alpha/ })).toBeNull());
  });
});

describe('S3: opening a card on a board that is not loaded', () => {
  it('a clicked in-app notification selects the card board and opens its drawer', async () => {
    const { core, beta } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await act(async () => core.playNextStep(beta.id));
    fireEvent.click(await screen.findByRole('button', { name: /Beta.*Needs permission/ }));
    expect(await screen.findByRole('complementary', { name: 'Card Beta' })).toBeInTheDocument();
    expect(await screen.findByRole('main', { name: 'Board Two' })).toBeInTheDocument();
  });

  it('sy:focus-card does the same', async () => {
    const { core, beta } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await act(async () => core.focusCard(beta.id));
    expect(await screen.findByRole('complementary', { name: 'Card Beta' })).toBeInTheDocument();
    expect(await screen.findByRole('main', { name: 'Board Two' })).toBeInTheDocument();
  });

  it('sy:focus-card for a card on the board on screen just opens it', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await act(async () => core.focusCard(alpha.id));
    expect(await screen.findByRole('complementary', { name: 'Card Alpha' })).toBeInTheDocument();
    expect(screen.getByRole('main', { name: 'Board One' })).toBeInTheDocument();
  });

  it('a card that does not exist shows an error and opens nothing', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await act(async () => core.focusCard('00000000-0000-7000-8000-00000000dead'));
    expect(await screen.findByRole('alert')).toHaveTextContent(ERROR_TEXT.notFound);
    expect(screen.queryByRole('complementary')).toBeNull();
  });
});

describe('S5: Start, Resume and Restart wait for the pending prompt save', () => {
  it('Start launches with the prompt typed just before the click', async () => {
    const { core, card } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    const box = await within(drawer).findByLabelText('Draft prompt');
    const release = core.holdCommand('cardUpdate'); // the real core runs commands concurrently
    fireEvent.change(box, { target: { value: 'new prompt' } });
    const start = vi.spyOn(core, 'sessionStart');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    await new Promise((r) => setTimeout(r, 150));
    expect(start).not.toHaveBeenCalled(); // the save has not reached the core yet
    release();
    await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
    expect(core.launchedPrompts.get(card.id)).toBe('new prompt');
  });

  it('does not launch when the pending save fails, and says why', async () => {
    const { core } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    const box = await within(drawer).findByLabelText('Draft prompt');
    vi.spyOn(core, 'cardUpdate').mockRejectedValue(makeError('promptTooLong', 'raw core text'));
    const start = vi.spyOn(core, 'sessionStart');
    fireEvent.change(box, { target: { value: 'x'.repeat(10) } });
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    await waitFor(() => expect(within(drawer).getAllByRole('alert').length).toBeGreaterThan(0));
    expect(start).not.toHaveBeenCalled();
  });

  it('Restart uses the edited prompt as well', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const board = core.seedBoard('Work', ['Todo']);
    const card = core.seedCard({
      boardId: board.board.id,
      columnId: first(board.columns).id,
      title: 'Again',
      state: 'failed',
      noEvidence: true,
      draftPrompt: 'first try',
      directories: inPlace,
    });
    render(<App core={core} />);
    const drawer = await openCardByTitle('Again');
    const box = await within(drawer).findByLabelText('Draft prompt');
    const release = core.holdCommand('cardUpdate');
    fireEvent.change(box, { target: { value: 'second try' } });
    const start = vi.spyOn(core, 'sessionStart');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Restart session' }));
    await new Promise((r) => setTimeout(r, 150));
    expect(start).not.toHaveBeenCalled();
    release();
    await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
    expect(core.launchedPrompts.get(card.id)).toBe('second try');
  });
});

describe('S7: card cost across sessions', () => {
  it('keeps the earlier sessions in the cost after a restart', async () => {
    const core = new MockCore({ stepMs: 100 });
    const board = core.seedBoard('Work', ['Todo']);
    core.seedCard({
      boardId: board.board.id,
      columnId: first(board.columns).id,
      title: 'Costly',
      state: 'failed',
      noEvidence: true,
      costUsd: 2,
      directories: inPlace,
    });
    render(<App core={core} />);
    const drawer = await openCardByTitle('Costly');
    const tile = () => {
      const label = within(drawer).getAllByText('API-equivalent estimate')[0];
      return label?.closest('.tile') as HTMLElement;
    };
    await waitFor(() => expect(tile()).toHaveTextContent('$2.00'));
    fireEvent.click(within(drawer).getByRole('button', { name: 'Restart session' }));
    // The new session reports its own cumulative figure (0.03, then 0.15, then 0.20); the card
    // is the sum with the earlier session, so it never drops below the $2.00 it had.
    const seen: number[] = [];
    const sample = () => {
      const match = /\$(\d+\.\d\d)/.exec(tile().textContent ?? '');
      if (match?.[1]) seen.push(Number(match[1]));
    };
    const sampler = setInterval(sample, 10);
    await waitFor(() => expect(tile()).toHaveTextContent('$2.20'), { timeout: 4000 });
    clearInterval(sampler);
    expect(seen.length).toBeGreaterThan(0);
    expect(Math.min(...seen)).toBeGreaterThanOrEqual(2);
  });
});

describe('N2: the launch size', () => {
  it('passes the mounted terminal size (fitted) to Resume, not a fixed one', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Alpha');
    await within(drawer).findByRole('group', { name: 'Terminal of Alpha' });
    fireEvent.click(within(drawer).getByRole('button', { name: 'Stop' }));
    const resumeButton = await within(drawer).findByRole('button', { name: 'Resume session' });
    const resume = vi.spyOn(core, 'sessionResume');
    fireEvent.click(resumeButton);
    await waitFor(() => expect(resume).toHaveBeenCalledTimes(1));
    expect(resume).toHaveBeenCalledWith({ cardId: alpha.id, cols: 100, rows: 30 }); // the fake xterm's size
  });

  it('falls back to a default when nothing can be measured', async () => {
    const { core } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    const start = vi.spyOn(core, 'sessionStart');
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
    expect(start.mock.calls[0]?.[0]).toMatchObject({ cols: 120, rows: 32 }); // jsdom has no layout
  });
});

describe('N8: errors', () => {
  it('shows a sentence for the code, not the core text', async () => {
    const { core } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    vi.spyOn(core, 'sessionStart').mockRejectedValueOnce(
      makeError('agentUnavailable', 'claude: command not found in /secret/path'),
    );
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Start' }));
    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent(ERROR_TEXT.agentUnavailable);
    expect(alert).not.toHaveTextContent('/secret/path');
  });

  it('a failed card_get during a refresh closes the drawer only when the card is gone', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const drawer = await openCardByTitle('Alpha');
    const get = vi.spyOn(core, 'cardGet').mockRejectedValue(makeError('storage', 'disk is full'));
    await act(async () => {
      await core.boardCreate({ name: 'Three' }); // sy:data-changed: the UI refreshes
    });
    await screen.findByRole('button', { name: /Three/ });
    await waitFor(() => expect(get).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 100));
    expect(drawer).toBeInTheDocument();
    expect(screen.getByRole('complementary', { name: 'Card Alpha' })).toBeInTheDocument();
    get.mockRejectedValue(makeError('notFound', 'gone'));
    await act(async () => {
      await core.boardCreate({ name: 'Four' });
    });
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });
});

describe('N11: events that arrive before the snapshot', () => {
  it('drops those the snapshot already counts and applies the later ones', async () => {
    const { core, alpha } = twoBoards();
    const release = core.holdCommand('appSnapshot');
    render(<App core={core} />);
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20)); // the listeners are registered, the snapshot is held
      core.playNextStep(alpha.id); // permissionRequested + its notification
      await new Promise((r) => setTimeout(r, 20)); // delivered while the snapshot is pending
    });
    release();
    await screen.findByRole('main', { name: 'Board One' });
    // The snapshot was taken after that event: its notification must not show up.
    const toasts = () => screen.getByRole('list', { name: 'Notifications' });
    expect(within(toasts()).queryAllByRole('status')).toHaveLength(0);
    await act(async () => core.playNextStep(alpha.id)); // granted
    await act(async () => core.playNextStep(alpha.id)); // turnStopped: Waiting for you
    expect(await within(toasts()).findByRole('status')).toHaveTextContent('Waiting for you');
  });

  it('applies an event that lands between the snapshot read and its answer', async () => {
    const { core, alpha } = twoBoards();
    const original = core.appSnapshot.bind(core);
    vi.spyOn(core, 'appSnapshot').mockImplementation(async () => {
      const snapshot = await original();
      core.playNextStep(alpha.id); // seq above the snapshot's, delivered before it resolves
      await new Promise((r) => setTimeout(r, 30));
      return snapshot;
    });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const toasts = screen.getByRole('list', { name: 'Notifications' });
    expect(await within(toasts).findByRole('status')).toHaveTextContent('Needs permission');
    expect(
      await screen.findByRole('button', { name: 'Alpha, Needs permission' }),
    ).toBeInTheDocument();
  });
});

describe('quit', () => {
  it('cancelling the quit dialog keeps the app and the sessions running', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const quit = vi.spyOn(core, 'appQuit');
    await act(async () => {
      core.requestQuit();
    });
    const dialog = await screen.findByRole('dialog', { name: 'Quit Switchyard' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(quit).not.toHaveBeenCalled();
    const running = await core.cardsSearch({ filter: { states: ['running'] } });
    expect(running).toHaveLength(2);
  });
});

describe('S8: the way back from Archive', () => {
  async function archivedScene() {
    const core = new MockCore({ stepMs: 1_000_000 });
    const one = core.seedBoard('One', ['Todo']);
    const two = core.seedBoard('Two', ['Doing']);
    const idea = core.seedCard({
      boardId: one.board.id,
      columnId: first(one.columns).id,
      title: 'Old idea',
      directories: inPlace,
    });
    const other = core.seedCard({
      boardId: two.board.id,
      columnId: first(two.columns).id,
      title: 'Other idea',
    });
    await core.cardArchive({ cardId: idea.id });
    await core.cardArchive({ cardId: other.id });
    await core.boardArchive({ boardId: two.board.id });
    return { core, idea, other, two };
  }

  async function openArchived() {
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: 'Archived' }),
    );
    return screen.findByRole('dialog', { name: 'Archived' });
  }

  it('lists archived boards and cards, and restores a card', async () => {
    const { core, idea } = await archivedScene();
    render(<App core={core} />);
    const dialog = await openArchived();
    const boards = await within(dialog).findByRole('list', { name: 'Archived boards' });
    expect(within(boards).getByText('Two')).toBeInTheDocument();
    const cards = within(dialog).getByRole('list', { name: 'Archived cards' });
    expect(within(cards).getByText('Old idea')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Old idea,/ })).toBeNull(); // not on the board
    const restore = vi.spyOn(core, 'cardUnarchive');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Restore card Old idea' }));
    await waitFor(() => expect(restore).toHaveBeenCalledWith({ cardId: idea.id }));
    await waitFor(() =>
      expect(within(dialog).queryByRole('button', { name: 'Restore card Old idea' })).toBeNull(),
    );
    expect(await screen.findByRole('button', { name: /^Old idea,/ })).toBeInTheDocument();
  });

  it('restores a board into the sidebar, and holds back a card whose board is archived', async () => {
    const { core, two } = await archivedScene();
    render(<App core={core} />);
    const dialog = await openArchived();
    const blocked = await within(dialog).findByRole('button', { name: 'Restore card Other idea' });
    expect(blocked).toBeDisabled(); // restore its board first
    const nav = screen.getByRole('navigation');
    expect(within(nav).queryByRole('button', { name: /^Two/ })).toBeNull();
    const restore = vi.spyOn(core, 'boardUnarchive');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Restore board Two' }));
    await waitFor(() => expect(restore).toHaveBeenCalledWith({ boardId: two.board.id }));
    expect(await within(nav).findByRole('button', { name: /^Two/ })).toBeInTheDocument();
    await waitFor(() =>
      expect(within(dialog).getByRole('button', { name: 'Restore card Other idea' })).toBeEnabled(),
    );
    expect(within(dialog).getByText('No archived boards.')).toBeInTheDocument();
  });

  it('says so when nothing is archived, and closes with Escape', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    const dialog = await openArchived();
    expect(await within(dialog).findByText('No archived boards.')).toBeInTheDocument();
    expect(within(dialog).getByText('No archived cards.')).toBeInTheDocument();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });
});

describe('S8: archived columns', () => {
  it('lists an archived column and restores it last among the active ones', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board, columns } = core.seedBoard('Work', ['Todo', 'Doing', 'Done']);
    const doing = columns[1];
    if (!doing) throw new Error('no column');
    await core.columnArchive({ columnId: doing.id });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board Work' });
    expect(screen.queryByText('Doing')).toBeNull(); // never on the board while archived
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: 'Archived' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Archived' });
    const list = await within(dialog).findByRole('list', { name: 'Archived columns' });
    expect(within(list).getByText('Doing')).toBeInTheDocument();
    const restore = vi.spyOn(core, 'columnUnarchive');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Restore column Doing' }));
    await waitFor(() => expect(restore).toHaveBeenCalledWith({ columnId: doing.id }));
    await waitFor(() => expect(within(dialog).getByText('No archived columns.')).toBeVisible());
    const view = await core.boardGet({ boardId: board.id });
    expect(view.columns.map((c) => c.name)).toEqual(['Todo', 'Done', 'Doing']);
  });
});

describe('failed before it started', () => {
  async function scene(beforeStart: boolean) {
    const core = new MockCore({ stepMs: 1_000_000 });
    const board = core.seedBoard('Work', ['Todo']);
    core.seedCard({
      boardId: board.board.id,
      columnId: first(board.columns).id,
      title: 'Trust me',
      state: 'failed',
      noEvidence: true,
      beforeStart,
      directories: inPlace,
    });
    return core;
  }

  it('explains it on the card face and in a drawer opened later, with Restart', async () => {
    render(<App core={await scene(true)} />);
    const face = await screen.findByRole('button', { name: /^Trust me,/ });
    expect(within(face).getByText('Failed before it started')).toBeInTheDocument();
    fireEvent.click(face);
    const drawer = await screen.findByRole('complementary', { name: 'Card Trust me' });
    const note = (await within(drawer).findByText(/exited before it started/)).closest('.notice');
    if (!(note instanceof HTMLElement)) throw new Error('no notice');
    expect(within(note).getByRole('button', { name: 'Restart session' })).toBeEnabled();
  });

  it('says nothing of the kind when the session did reach its start', async () => {
    render(<App core={await scene(false)} />);
    const face = await screen.findByRole('button', { name: /^Trust me,/ });
    expect(within(face).queryByText('Failed before it started')).toBeNull();
    fireEvent.click(face);
    const drawer = await screen.findByRole('complementary', { name: 'Card Trust me' });
    expect(within(drawer).queryByText(/exited before it started/)).toBeNull();
  });
});

describe('N10 and N7 in the drawer', () => {
  it('the resize separator carries its value, minimum and maximum', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const drawer = await openCardByTitle('Alpha');
    const handle = within(drawer).getByRole('separator', { name: 'Resize drawer' });
    expect(handle).toHaveAttribute('aria-valuemin', '380');
    expect(Number(handle.getAttribute('aria-valuemax'))).toBeGreaterThanOrEqual(380);
    expect(Number(handle.getAttribute('aria-valuenow'))).toBeGreaterThanOrEqual(380);
    expect(Number(handle.getAttribute('aria-valuenow'))).toBeLessThanOrEqual(
      Number(handle.getAttribute('aria-valuemax')),
    );
  });

  it('after deleting a card, focus moves to the board, not to the page body', async () => {
    const { core } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete card' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    await waitFor(() => expect(screen.getByRole('main', { name: 'Board Work' })).toHaveFocus());
  });

  it('closing the drawer returns focus to the card that was open', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Alpha');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    await waitFor(() => expect(screen.getByRole('button', { name: /^Alpha,/ })).toHaveFocus());
  });

  it('N7: dragging the colour picker sets the colour once, when it is committed', async () => {
    const { core, card } = await draftScene();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Walk');
    fireEvent.click(within(drawer).getByText('Tags and colour'));
    const input = await within(drawer).findByLabelText('Card colour');
    const setColor = vi.spyOn(core, 'cardSetColor');
    const refresh = vi.spyOn(core, 'boardsList');
    const before = refresh.mock.calls.length;
    for (const value of ['#112233', '#223344', '#334455'])
      fireEvent.input(input, { target: { value } });
    await new Promise((r) => setTimeout(r, 50));
    expect(setColor).not.toHaveBeenCalled();
    expect(refresh.mock.calls.length).toBe(before); // no refresh either
    fireEvent.change(input);
    await waitFor(() => expect(setColor).toHaveBeenCalledTimes(1));
    expect(setColor).toHaveBeenCalledWith({ cardId: card.id, color: '#334455' });
  });
});
