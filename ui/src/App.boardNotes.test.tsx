import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { makeError } from './core/api';
import { MockCore } from './core/mock';
import type { BoardNote } from './core/types';
import { NOTES_OPEN_KEY } from './domain/notes';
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

afterEach(cleanup);

const WAIT = { timeout: 3000 };
const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];

interface Scene {
  core: MockCore;
  boardId: string;
  cardId: string;
}

/** One space "Work" with a running card "Card", the notes given (top first) and a draft "Idea". */
function setup(notes: string[] = [], options: { noteStartMs?: number } = {}): Scene {
  const core = new MockCore({ stepMs: 1_000_000, noteStartMs: options.noteStartMs ?? 60 });
  const { board } = core.seedBoard('Work');
  const card = core.seedCard({
    boardId: board.id,
    title: 'Card',
    state: 'running',
    directories: inPlace,
  });
  core.seedCard({ boardId: board.id, title: 'Idea', state: 'draft' });
  notes.forEach((body, i) => core.seedBoardNote(board.id, body, 1_000 + i));
  render(<App core={core} />);
  return { core, boardId: board.id, cardId: card.id };
}

const column = () => screen.getByRole('region', { name: 'Column Notes' });
const columnReady = () => screen.findByRole('region', { name: 'Column Notes' });
const rows = () => within(column()).queryAllByRole('listitem');
const row = (n: number) => rows()[n - 1] as HTMLElement;
const shown = () => rows().map((r) => r.querySelector('.note__text, textarea')?.textContent ?? '');
const stored = (core: MockCore, boardId: string): Promise<BoardNote[]> =>
  core.boardNotesList({ boardId });
const bodies = async (core: MockCore, boardId: string) =>
  (await stored(core, boardId)).map((n) => n.body);
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
const text = (r: HTMLElement) => r.querySelector('.note__text') as HTMLElement;
const toasts = () => within(screen.getByRole('list', { name: 'Notifications' }));

/** Opens a note for editing and returns its field. */
async function edit(n: number): Promise<HTMLTextAreaElement> {
  fireEvent.click(text(row(n)));
  return within(row(n)).findByRole('textbox') as Promise<HTMLTextAreaElement>;
}

describe('the Notes column', () => {
  it('sits to the left of the five state columns of a space, with the notes in order and a count', async () => {
    setup(['first', 'second']);
    await columnReady();
    const names = screen
      .getAllByRole('region')
      .filter((r) => r.classList.contains('column'))
      .map((c) => c.getAttribute('aria-label'));
    expect(names).toEqual([
      'Column Notes',
      'Column Draft',
      'Column Working',
      'Column Needs me',
      'Column Stopped',
      'Column Ended',
    ]);
    await waitFor(() => expect(shown()).toEqual(['first', 'second']));
    expect(within(column()).getByText('2 notes')).toBeInTheDocument();
    expect(within(column()).getByRole('heading', { name: 'Notes' })).toBeInTheDocument();
  });

  it('says what it is for when empty', async () => {
    setup();
    await columnReady();
    expect(
      await within(column()).findByText(/Start task turns a note into a Draft card/),
    ).toBeVisible();
  });

  it('is not in the views of the cross-space lists', async () => {
    setup(['a']);
    await columnReady();
    const nav = within(screen.getByRole('navigation', { name: 'Spaces and views' }));
    fireEvent.click(nav.getByRole('button', { name: /^Drafts/ }));
    await screen.findByRole('main', { name: 'View Drafts' });
    expect(screen.queryByRole('region', { name: 'Column Notes' })).toBeNull();
  });

  it('is not shown while a card is open, and Option+Cmd+Left/Right never step to it', async () => {
    setup(['a']);
    await columnReady();
    await openCardByTitle('Card');
    expect(screen.queryByRole('region', { name: 'Column Notes' })).toBeNull();
    const switcher = screen.getByRole('navigation', { name: 'Columns' });
    expect(within(switcher).queryByText(/^Notes/)).toBeNull();
    const names = () =>
      screen
        .getAllByRole('region')
        .filter((r) => r.classList.contains('column'))
        .map((c) => c.getAttribute('aria-label'));
    expect(names()).toEqual(['Column Working']);
    fireEvent.keyDown(window, { key: 'ArrowLeft', code: 'ArrowLeft', metaKey: true, altKey: true });
    expect(names()).toEqual(['Column Draft']);
    fireEvent.keyDown(window, { key: 'ArrowLeft', code: 'ArrowLeft', metaKey: true, altKey: true });
    expect(names()).toEqual(['Column Draft']);
    // Closing the card brings it back.
    fireEvent.click(screen.getByRole('button', { name: 'Work' }));
    await columnReady();
  });
});

describe('writing a space note', () => {
  it('+ New note opens an empty field that exists only on screen until it has text', async () => {
    const { core, boardId } = setup(['old']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['old']));
    const create = vi.spyOn(core, 'boardNoteCreate');
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    const field = within(row(1)).getByRole('textbox', { name: 'New note' });
    expect(field).toHaveFocus();
    expect(rows()).toHaveLength(2);
    expect(row(1)).toHaveAccessibleName('New note');
    // Blank text saves nothing, and a second request reuses the empty field.
    type(field, '   ');
    await new Promise((r) => setTimeout(r, 600));
    expect(create).not.toHaveBeenCalled();
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    expect(rows()).toHaveLength(2);
    type(field, 'Remember the milk');
    expect(within(row(1)).getByText('Saving…')).toBeInTheDocument();
    await waitFor(() => expect(create).toHaveBeenCalledTimes(1), WAIT);
    expect(create).toHaveBeenCalledWith({ boardId, body: 'Remember the milk' });
    expect(await within(row(1)).findByText('Saved')).toBeInTheDocument();
    expect(await bodies(core, boardId)).toEqual(['Remember the milk', 'old']);
    expect(row(1)).toHaveAccessibleName('Note 1');
    // Still the same field, with its focus.
    expect(within(row(1)).getByRole('textbox')).toHaveFocus();
  });

  it('drops a new note that was left empty, without a call to the core', async () => {
    const { core } = setup();
    await columnReady();
    const create = vi.spyOn(core, 'boardNoteCreate');
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    const field = within(row(1)).getByRole('textbox');
    fireEvent.keyDown(field, { key: 'Escape' });
    fireEvent.blur(field);
    await waitFor(() => expect(rows()).toHaveLength(0));
    expect(create).not.toHaveBeenCalled();
  });

  it('Option+Cmd+J adds a note on the space, and nothing while a card is open', async () => {
    setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    fireEvent.keyDown(window, { key: '∆', code: 'KeyJ', metaKey: true, altKey: true });
    const field = await within(column()).findByRole('textbox', { name: 'New note' });
    await waitFor(() => expect(field).toHaveFocus());
    fireEvent.keyDown(field, { key: 'Escape' });
    fireEvent.blur(field);
    await openCardByTitle('Card');
    fireEvent.keyDown(window, { key: '∆', code: 'KeyJ', metaKey: true, altKey: true });
    expect(screen.queryByRole('textbox', { name: 'New note' })).toBeNull();
  });

  it('edits in place, saves as you type with one call per pause, and finishes on Escape', async () => {
    const { core, boardId } = setup(['one', 'two']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['one', 'two']));
    const update = vi.spyOn(core, 'boardNoteUpdate');
    const field = await edit(2);
    expect(field).toHaveFocus();
    type(field, 'tw');
    type(field, 'two!');
    expect(update).not.toHaveBeenCalled();
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1), WAIT);
    expect(update).toHaveBeenCalledWith({ noteId: expect.any(String), body: 'two!' });
    expect(await within(row(2)).findByText('Saved')).toBeInTheDocument();
    // Editing never moves the note.
    expect(await bodies(core, boardId)).toEqual(['one', 'two!']);
    fireEvent.keyDown(field, { key: 'Escape' });
    fireEvent.blur(field);
    await waitFor(() => expect(within(row(2)).queryByRole('textbox')).toBeNull());
    expect(text(row(2))).toHaveTextContent('two!');
  });

  it('writes at once when the field loses focus, before the pause is over', async () => {
    const { core } = setup(['x']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['x']));
    const update = vi.spyOn(core, 'boardNoteUpdate');
    const field = await edit(1);
    type(field, 'xy');
    fireEvent.blur(field);
    await waitFor(() =>
      expect(update).toHaveBeenCalledWith(expect.objectContaining({ body: 'xy' })),
    );
  });

  it('keeps the edit going when the focus moves to a button of the same note', async () => {
    const { core } = setup(['x']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['x']));
    const update = vi.spyOn(core, 'boardNoteUpdate');
    const field = await edit(1);
    type(field, 'xy');
    fireEvent.blur(field, {
      relatedTarget: within(row(1)).getByRole('button', { name: 'Start task' }),
    });
    expect(within(row(1)).getByRole('textbox')).toBeInTheDocument();
    await waitFor(() => expect(update).toHaveBeenCalled());
  });

  it('deletes a note the user emptied, when the field is left', async () => {
    const { core, boardId } = setup(['keep', 'empty me']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['keep', 'empty me']));
    const del = vi.spyOn(core, 'boardNoteDelete');
    const update = vi.spyOn(core, 'boardNoteUpdate');
    const field = await edit(2);
    type(field, '');
    await new Promise((r) => setTimeout(r, 600));
    expect(del).not.toHaveBeenCalled(); // not while the field is still being edited
    fireEvent.blur(field);
    await waitFor(() => expect(del).toHaveBeenCalledTimes(1), WAIT);
    expect(update).not.toHaveBeenCalled();
    await waitFor(() => expect(shown()).toEqual(['keep']));
    expect(await bodies(core, boardId)).toEqual(['keep']);
  });

  it('flushes what was typed when the space is left', async () => {
    const { core, boardId } = setup(['x']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['x']));
    const field = await edit(1);
    type(field, 'switching');
    await openCardByTitle('Card');
    await waitFor(async () => expect(await bodies(core, boardId)).toEqual(['switching']));
  });

  it('shows a refusal under the note and keeps the text', async () => {
    const { core } = setup(['x']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['x']));
    vi.spyOn(core, 'boardNoteUpdate').mockRejectedValue(makeError('storage', 'disk is full'));
    const field = await edit(1);
    type(field, 'xy');
    const alert = await within(row(1)).findByRole('alert', undefined, WAIT);
    expect(alert).toHaveTextContent('Your text is kept here.');
    expect(field).toHaveValue('xy');
  });

  it('follows the notes of the space when another screen changes them', async () => {
    const { core, boardId } = setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    await act(async () => {
      await core.boardNoteCreate({ boardId, body: 'from elsewhere' });
    });
    await waitFor(() => expect(shown()).toEqual(['from elsewhere', 'a']));
    expect(within(column()).getByText('2 notes')).toBeInTheDocument();
  });

  it('does not list again for its own writes', async () => {
    const { core } = setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    const list = vi.spyOn(core, 'boardNotesList');
    const field = await edit(1);
    type(field, 'ab');
    await waitFor(() => expect(within(row(1)).getByText('Saved')).toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 100));
    expect(list).not.toHaveBeenCalled();
  });
});

describe('the count', () => {
  it('counts only saved notes, not the empty new one', async () => {
    setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    const field = within(row(1)).getByRole('textbox');
    type(field, 'typing');
    expect(within(column()).getByText('1 note')).toBeInTheDocument();
  });
});

describe('delete', () => {
  it('deletes at once and Undo puts the note back where it was', async () => {
    const { core, boardId } = setup(['a', 'b', 'c']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']));
    const create = vi.spyOn(core, 'boardNoteCreate');
    // No confirmation: the button deletes.
    fireEvent.click(within(row(2)).getByRole('button', { name: 'Delete note' }));
    await waitFor(() => expect(shown()).toEqual(['a', 'c']));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await bodies(core, boardId)).toEqual(['a', 'c']);
    const toast = await toasts().findByText('Note deleted');
    expect(toast).toBeInTheDocument();
    fireEvent.click(toasts().getByRole('button', { name: 'Undo' }));
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']), WAIT);
    expect(create).toHaveBeenCalledWith({ boardId, body: 'b', toIndex: 1 });
    expect(await bodies(core, boardId)).toEqual(['a', 'b', 'c']);
    expect(toasts().queryByRole('button', { name: 'Undo' })).toBeNull();
    // The note that came back is shown with a brief highlight.
    expect(row(2)).toHaveClass('note--arrived');
  });

  it('shows a failure as an error toast and keeps the note', async () => {
    const { core } = setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    vi.spyOn(core, 'boardNoteDelete').mockRejectedValue(makeError('storage', 'disk is full'));
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Delete note' }));
    await toasts().findByRole('alert');
    expect(shown()).toEqual(['a']);
  });
});

describe('start task', () => {
  const draftCards = (core: MockCore, boardId: string) =>
    core.boardGet({ boardId }).then((v) => v.cards.filter((c) => c.status.state === 'draft'));

  it('shows Haiku naming the card on the note, then the note leaves and the card is in Draft', async () => {
    const { core, boardId } = setup(['Fix the login bug\nit loops'], { noteStartMs: 150 });
    await columnReady();
    await waitFor(() => expect(shown()).toHaveLength(1));
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Start task' }));
    const status = await within(row(1)).findByRole('status');
    expect(status).toHaveTextContent('Haiku is naming the card…');
    expect(row(1)).toHaveAttribute('aria-busy', 'true');
    // Not editable while it runs.
    fireEvent.click(text(row(1)));
    expect(within(row(1)).queryByRole('textbox')).toBeNull();
    // Its buttons are out of reach under the overlay.
    expect(within(row(1)).queryByRole('button', { name: 'Delete note' })).toBeNull();
    expect(within(row(1)).queryByRole('button', { name: 'Start task' })).toBeNull();
    await waitFor(() => expect(rows()).toHaveLength(0), WAIT);
    expect(await bodies(core, boardId)).toEqual([]);
    const draft = within(screen.getByRole('region', { name: 'Column Draft' }));
    const face = await draft.findByRole('button', { name: /^Haiku: Fix the login bug, Draft/ });
    expect(face.closest('.card-cell')).toHaveClass('card-cell--new');
    const toast = await toasts().findByText('Haiku: Fix the login bug is in Draft.');
    expect(toast).toBeInTheDocument();
    expect(toasts().queryByText(/could not name it/)).toBeNull();
    const cards = await draftCards(core, boardId);
    const created = cards.find((c) => c.title === 'Haiku: Fix the login bug');
    expect(created).toBeDefined();
    expect((await core.cardGet({ cardId: created?.id ?? '' })).draftPrompt).toBe(
      'Fix the login bug\nit loops',
    );
  });

  it('Undo deletes the new card and puts the note back at its place', async () => {
    const { core, boardId } = setup(['a', 'b', 'c']);
    await columnReady();
    await waitFor(() => expect(shown()).toHaveLength(3));
    const create = vi.spyOn(core, 'boardNoteCreate');
    const del = vi.spyOn(core, 'cardDelete');
    fireEvent.click(within(row(2)).getByRole('button', { name: 'Start task' }));
    await toasts().findByText('Haiku: b is in Draft.', undefined, WAIT);
    expect(shown()).toEqual(['a', 'c']);
    fireEvent.click(toasts().getByRole('button', { name: 'Undo' }));
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']), WAIT);
    expect(del).toHaveBeenCalledWith({ cardId: expect.any(String), confirmed: false });
    expect(create).toHaveBeenCalledWith({ boardId, body: 'b', toIndex: 1 });
    await waitFor(async () =>
      expect((await draftCards(core, boardId)).map((c) => c.title)).toEqual(['Idea']),
    );
    expect(
      within(screen.getByRole('region', { name: 'Column Draft' })).queryByText('Haiku: b'),
    ).toBeNull();
  });

  it('says the title is the first line when Haiku could not name it, and not that Haiku did not answer comes from the first line', async () => {
    const { core } = setup(['Plain first line\nrest']);
    core.setNoteTitleSource('firstLine');
    await columnReady();
    await waitFor(() => expect(shown()).toHaveLength(1));
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Start task' }));
    const toast = await toasts().findByText(/Haiku could not name it/, undefined, WAIT);
    expect(toast).toHaveTextContent("the title is the note's first line");
    expect(toast).toHaveTextContent('Plain first line is in Draft.');
    expect(toasts().getByRole('button', { name: 'Undo' })).toBeInTheDocument();
    await within(screen.getByRole('region', { name: 'Column Draft' })).findByRole('button', {
      name: /^Plain first line, Draft/,
    });
  });

  it('shows an error toast, drops the overlay and keeps the note when the start fails', async () => {
    const { core, boardId } = setup(['keep me']);
    await columnReady();
    await waitFor(() => expect(shown()).toHaveLength(1));
    vi.spyOn(core, 'boardNoteStart').mockRejectedValue(
      makeError('storage', 'raw text of the core'),
    );
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Start task' }));
    const alert = await toasts().findByRole('alert', undefined, WAIT);
    expect(alert).not.toHaveTextContent('raw text of the core');
    await waitFor(() => expect(within(row(1)).queryByRole('status')).toBeNull());
    expect(shown()).toEqual(['keep me']);
    expect(within(row(1)).getByRole('button', { name: 'Start task' })).toBeEnabled();
    expect(await bodies(core, boardId)).toEqual(['keep me']);
  });

  it('Cmd+Enter in the field saves the text on screen and starts the task', async () => {
    const { core, boardId } = setup(['draft text']);
    await columnReady();
    await waitFor(() => expect(shown()).toHaveLength(1));
    const start = vi.spyOn(core, 'boardNoteStart');
    const field = await edit(1);
    type(field, 'draft text, edited');
    fireEvent.keyDown(field, { key: 'Enter', metaKey: true });
    await toasts().findByText(/is in Draft/, undefined, WAIT);
    expect(start).toHaveBeenCalledTimes(1);
    const card = (await draftCards(core, boardId)).find((c) => c.title.startsWith('Haiku'));
    expect((await core.cardGet({ cardId: card?.id ?? '' })).draftPrompt).toBe('draft text, edited');
    expect(await bodies(core, boardId)).toEqual([]);
  });

  it('is off for a blank note, and for Cmd+Enter on one', async () => {
    const { core } = setup();
    await columnReady();
    const start = vi.spyOn(core, 'boardNoteStart');
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    expect(within(row(1)).getByRole('button', { name: 'Start task' })).toBeDisabled();
    fireEvent.keyDown(within(row(1)).getByRole('textbox'), { key: 'Enter', metaKey: true });
    expect(start).not.toHaveBeenCalled();
  });
});

describe('a note being started across remounts of the column', () => {
  it('stays marked as starting when a card is opened and closed, and goes when the card appears', async () => {
    const { core, boardId } = setup(['Slow one'], { noteStartMs: 400 });
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['Slow one']));
    const update = vi.spyOn(core, 'boardNoteUpdate');
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Start task' }));
    await within(row(1)).findByRole('status');
    await openCardByTitle('Card');
    expect(screen.queryByRole('region', { name: 'Column Notes' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Work' }));
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['Slow one']));
    expect(row(1)).toHaveAttribute('aria-busy', 'true');
    expect(within(row(1)).getByLabelText('Delete note')).toBeDisabled();
    fireEvent.click(text(row(1)));
    expect(within(row(1)).queryByRole('textbox')).toBeNull();
    // The answer comes: the note is gone, with its toast, and nothing was written meanwhile.
    await waitFor(() => expect(shown()).toEqual([]), WAIT);
    await toasts().findByText('Task started', undefined, WAIT);
    expect(update).not.toHaveBeenCalled();
    expect(await bodies(core, boardId)).toEqual([]);
  });
});

describe('a note that the core no longer has', () => {
  it('is dropped, not kept as an orphan, once a save finds it missing', async () => {
    const { core, boardId } = setup(['a']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a']));
    const field = await edit(1);
    const [note] = await stored(core, boardId);
    await act(async () => {
      await core.boardNoteDelete({ noteId: (note as BoardNote).id });
    });
    type(field, 'ab');
    await waitFor(() => expect(shown()).toEqual([]), WAIT);
    expect(await bodies(core, boardId)).toEqual([]);
  });
});

describe('deleting a new note while it is being created', () => {
  it('deletes the note the create made, so none is left in the core', async () => {
    const { core, boardId } = setup([]);
    await columnReady();
    const create = core.boardNoteCreate.bind(core);
    vi.spyOn(core, 'boardNoteCreate').mockImplementation(async (req) => {
      await new Promise((r) => setTimeout(r, 120));
      return create(req);
    });
    fireEvent.click(within(column()).getByRole('button', { name: /New note/ }));
    const field = (await within(row(1)).findByRole('textbox')) as HTMLTextAreaElement;
    type(field, 'quick');
    fireEvent.blur(field);
    await new Promise((r) => setTimeout(r, 20));
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Delete note' }));
    await waitFor(() => expect(shown()).toEqual([]), WAIT);
    await new Promise((r) => setTimeout(r, 300));
    expect(await bodies(core, boardId)).toEqual([]);
  });
});

describe('reordering', () => {
  it('moves a note with Alt+Up and Alt+Down and keeps the focus on it', async () => {
    const { core, boardId } = setup(['a', 'b', 'c']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']));
    const move = vi.spyOn(core, 'boardNoteMove');
    fireEvent.keyDown(text(row(1)), { key: 'ArrowDown', altKey: true });
    await waitFor(() => expect(shown()).toEqual(['b', 'a', 'c']));
    expect(move).toHaveBeenCalledWith({ noteId: expect.any(String), toIndex: 1 });
    await waitFor(() => expect(text(row(2))).toHaveFocus());
    fireEvent.keyDown(text(row(2)), { key: 'ArrowUp', altKey: true });
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']));
    // At the ends nothing happens.
    move.mockClear();
    fireEvent.keyDown(text(row(1)), { key: 'ArrowUp', altKey: true });
    fireEvent.keyDown(text(row(3)), { key: 'ArrowDown', altKey: true });
    expect(move).not.toHaveBeenCalled();
    expect(await bodies(core, boardId)).toEqual(['a', 'b', 'c']);
  });

  it('moves a note from its actions menu, with the ends disabled', async () => {
    const { core, boardId } = setup(['a', 'b']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b']));
    fireEvent.click(within(row(1)).getByRole('button', { name: 'Note 1 actions' }));
    expect(screen.getByRole('menuitem', { name: 'Move up' })).toBeDisabled();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Move down' }));
    await waitFor(() => expect(shown()).toEqual(['b', 'a']));
    expect(await bodies(core, boardId)).toEqual(['b', 'a']);
    fireEvent.click(within(row(2)).getByRole('button', { name: 'Note 2 actions' }));
    expect(screen.getByRole('menuitem', { name: 'Move down' })).toBeDisabled();
  });

  /** Gives each note of the column a 40 px tall box, one under the other. */
  function layOut() {
    const spy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockImplementation(function (this: HTMLElement) {
        const index = Number(this.closest<HTMLElement>('[data-note-key]')?.dataset.index ?? 0);
        const top = index * 40;
        return {
          top,
          bottom: top + 40,
          left: 0,
          right: 100,
          width: 100,
          height: 40,
          x: 0,
          y: top,
          toJSON: () => ({}),
        };
      });
    return () => spy.mockRestore();
  }

  it('moves a note by dragging it with the pointer, and shows where it will land', async () => {
    const { core, boardId } = setup(['a', 'b', 'c']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']));
    const restore = layOut();
    try {
      const move = vi.spyOn(core, 'boardNoteMove');
      const handle = text(row(1));
      fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientY: 20 });
      fireEvent.pointerMove(handle, { pointerId: 1, clientY: 80 });
      // Below the middle of the second note (60), above the middle of the third (100).
      expect(row(1)).toHaveClass('note--dragging');
      expect(row(3)).toHaveClass('note--drop-before');
      fireEvent.pointerMove(handle, { pointerId: 1, clientY: 140 });
      expect(row(3)).toHaveClass('note--drop-after');
      fireEvent.pointerUp(handle, { pointerId: 1, clientY: 140 });
      fireEvent.click(handle);
      await waitFor(() => expect(shown()).toEqual(['b', 'c', 'a']));
      expect(move).toHaveBeenCalledWith({ noteId: expect.any(String), toIndex: 2 });
      expect(await bodies(core, boardId)).toEqual(['b', 'c', 'a']);
      // The release of a drag is not a click to edit.
      expect(screen.queryByRole('textbox')).toBeNull();
      expect(rows().some((r) => r.classList.contains('note--dragging'))).toBe(false);
    } finally {
      restore();
    }
  });

  it('drags a note to the top, and a short press is a click that edits', async () => {
    const { core, boardId } = setup(['a', 'b', 'c']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b', 'c']));
    const restore = layOut();
    try {
      const move = vi.spyOn(core, 'boardNoteMove');
      const handle = text(row(3));
      fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientY: 100 });
      fireEvent.pointerMove(handle, { pointerId: 1, clientY: 2 });
      fireEvent.pointerUp(handle, { pointerId: 1, clientY: 2 });
      await waitFor(() => expect(shown()).toEqual(['c', 'a', 'b']));
      expect(await bodies(core, boardId)).toEqual(['c', 'a', 'b']);
      move.mockClear();
      // A press that stays within the threshold is a click.
      const first = text(row(1));
      fireEvent.pointerDown(first, { button: 0, pointerId: 1, clientY: 20 });
      fireEvent.pointerMove(first, { pointerId: 1, clientY: 22 });
      fireEvent.pointerUp(first, { pointerId: 1, clientY: 22 });
      fireEvent.click(first);
      expect(await within(row(1)).findByRole('textbox')).toBeInTheDocument();
      expect(move).not.toHaveBeenCalled();
    } finally {
      restore();
    }
  });

  it('puts the order back and shows an error toast when the move fails', async () => {
    const { core, boardId } = setup(['a', 'b']);
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['a', 'b']));
    vi.spyOn(core, 'boardNoteMove').mockRejectedValue(makeError('storage', 'disk is full'));
    fireEvent.keyDown(text(row(1)), { key: 'ArrowDown', altKey: true });
    await toasts().findByRole('alert', undefined, WAIT);
    await waitFor(() => expect(shown()).toEqual(['a', 'b']));
    expect(await bodies(core, boardId)).toEqual(['a', 'b']);
  });
});

describe('moving a card note to the space notes', () => {
  async function openPane(core: MockCore, cardId: string, notes: string[]) {
    notes.forEach((body, i) => core.seedNote(cardId, body, 5_000 + i));
    window.localStorage.setItem(NOTES_OPEN_KEY, JSON.stringify([cardId]));
    return openCardByTitle('Card');
  }

  it('takes the note off the card and puts it at the top of the space notes, with a toast and no undo', async () => {
    const { core, boardId, cardId } = setup(['existing']);
    const move = vi.spyOn(core, 'cardNoteMoveToBoard');
    const drawer = await openPane(core, cardId, ['old thought', 'new thought']);
    const pane = await within(drawer).findByRole('region', { name: 'Card notes' });
    const button = await within(pane).findByRole('button', { name: 'Move note 2 to space notes' });
    expect(button).toHaveAttribute('title', expect.stringMatching(/leaves this card/));
    fireEvent.click(button);
    await waitFor(() => expect(move).toHaveBeenCalledTimes(1));
    await waitFor(async () => expect(await core.cardNotesList({ cardId })).toHaveLength(1));
    expect(await bodies(core, boardId)).toEqual(['old thought', 'existing']);
    expect(await toasts().findByText('Moved to space notes')).toBeInTheDocument();
    expect(toasts().queryByRole('button', { name: 'Undo' })).toBeNull();
    await waitFor(() => expect(within(pane).getAllByRole('textbox')).toHaveLength(1));
    expect(within(pane).getByDisplayValue('new thought')).toBeInTheDocument();
    // Close the card: the note is in the column.
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    await columnReady();
    await waitFor(() => expect(shown()).toEqual(['old thought', 'existing']));
  });

  it('saves a note that has unsaved text first, so the text on screen moves', async () => {
    const { core, boardId, cardId } = setup();
    const drawer = await openPane(core, cardId, ['draft']);
    const pane = await within(drawer).findByRole('region', { name: 'Card notes' });
    const field = await within(pane).findByDisplayValue('draft');
    type(field, 'draft, edited');
    fireEvent.click(within(pane).getByRole('button', { name: 'Move note 1 to space notes' }));
    await waitFor(async () => expect(await bodies(core, boardId)).toEqual(['draft, edited']), WAIT);
  });

  it('shows a refusal as an error toast and keeps the note', async () => {
    const { core, cardId } = setup();
    vi.spyOn(core, 'cardNoteMoveToBoard').mockRejectedValue(makeError('notFound', 'gone'));
    const drawer = await openPane(core, cardId, ['stay']);
    const pane = await within(drawer).findByRole('region', { name: 'Card notes' });
    fireEvent.click(
      await within(pane).findByRole('button', { name: 'Move note 1 to space notes' }),
    );
    await toasts().findByRole('alert', undefined, WAIT);
    expect(within(pane).getByDisplayValue('stay')).toBeInTheDocument();
  });
});
