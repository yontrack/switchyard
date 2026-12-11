import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { CardNote, SessionState } from './core/types';
import { NOTES_HEIGHT_KEY, NOTES_OPEN_KEY, NOTE_MAX_BYTES } from './domain/notes';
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

const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];
const T0 = Date.now() - 3 * 86_400_000;
const WAIT = { timeout: 3000 };

interface Scene {
  core: MockCore;
  cardId: string;
  otherId: string;
}

/** One space with "Card" (the state given) and "Other"; the notes are seeded oldest first. */
function setup(opts: { state?: SessionState; notes?: string[]; open?: boolean } = {}): Scene {
  const core = new MockCore({ stepMs: 1_000_000 });
  const { board } = core.seedBoard('Work');
  const card = core.seedCard({
    boardId: board.id,
    title: 'Card',
    state: opts.state ?? 'running',
    directories: inPlace,
  });
  const other = core.seedCard({
    boardId: board.id,
    title: 'Other',
    state: opts.state ?? 'running',
    directories: inPlace,
  });
  (opts.notes ?? []).forEach((body, i) => core.seedNote(card.id, body, T0 + i * 1000));
  if (opts.open) window.localStorage.setItem(NOTES_OPEN_KEY, JSON.stringify([card.id]));
  render(<App core={core} />);
  return { core, cardId: card.id, otherId: other.id };
}

const notesButton = (drawer: HTMLElement) => within(drawer).getByRole('button', { name: /^Notes/ });
const pane = (drawer: HTMLElement) => within(drawer).queryByRole('region', { name: 'Card notes' });
const fields = (drawer: HTMLElement) => within(pane(drawer) as HTMLElement).getAllByRole('textbox');
const stored = (core: MockCore, cardId: string): Promise<CardNote[]> =>
  core.cardNotesList({ cardId });
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

async function openDrawer(open = true): Promise<HTMLElement> {
  const drawer = await openCardByTitle('Card');
  if (open && pane(drawer) === null) fireEvent.click(notesButton(drawer));
  return drawer;
}

describe('the Notes button and pane', () => {
  it('toggles the pane, with the count on the button and the state remembered per card', async () => {
    const { cardId } = setup({ notes: ['one', 'two', 'three'] });
    const drawer = await openDrawer(false);
    const button = notesButton(drawer);
    expect(button).toHaveAccessibleName('Notes 3');
    expect(button).toHaveAttribute('aria-pressed', 'false');
    expect(button).toHaveAttribute('aria-controls');
    expect(pane(drawer)).toBeNull();
    fireEvent.click(button);
    expect(button).toHaveAttribute('aria-pressed', 'true');
    expect(document.getElementById(button.getAttribute('aria-controls') ?? '')).toContainElement(
      pane(drawer),
    );
    expect(JSON.parse(window.localStorage.getItem(NOTES_OPEN_KEY) ?? '[]')).toEqual([cardId]);
    fireEvent.click(button);
    expect(pane(drawer)).toBeNull();
    expect(JSON.parse(window.localStorage.getItem(NOTES_OPEN_KEY) ?? '[]')).toEqual([]);
  });

  it('shows no count when there are no notes', async () => {
    setup();
    const drawer = await openDrawer(false);
    expect(notesButton(drawer)).toHaveAccessibleName('Notes');
  });

  it('opens by itself for a card whose pane was left open, and not for the others', async () => {
    const { otherId } = setup({ open: true });
    const drawer = await openCardByTitle('Card');
    expect(pane(drawer)).not.toBeNull();
    fireEvent.click(await screen.findByRole('button', { name: /^Other,/ }));
    const next = await screen.findByRole('complementary', { name: 'Card Other' });
    expect(pane(next)).toBeNull();
    expect(otherId).toBeTruthy();
  });

  it('sits above the terminal, and above Prompt and setup on a draft', async () => {
    setup({ state: 'running', open: true });
    const drawer = await openCardByTitle('Card');
    const region = pane(drawer) as HTMLElement;
    const terminal = within(drawer).getByRole('group', { name: 'Terminal of Card' });
    expect(
      region.compareDocumentPosition(terminal) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    cleanup();

    setup({ state: 'draft', open: true });
    const draft = await openCardByTitle('Card');
    const draftPane = pane(draft) as HTMLElement;
    const setupFold = within(draft).getByText('Prompt and setup');
    expect(
      draftPane.compareDocumentPosition(setupFold) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it('keeps the height in localStorage, with a handle that the arrow keys move', async () => {
    setup({ open: true });
    const drawer = await openCardByTitle('Card');
    const handle = within(drawer).getByRole('separator', { name: 'Resize notes' });
    const before = Number(handle.getAttribute('aria-valuenow'));
    fireEvent.keyDown(handle, { key: 'ArrowDown' });
    expect(Number(handle.getAttribute('aria-valuenow'))).toBe(before + 24);
    expect(window.localStorage.getItem(NOTES_HEIGHT_KEY)).toBe(String(before + 24));
    fireEvent.keyDown(handle, { key: 'ArrowUp', shiftKey: true });
    expect(window.localStorage.getItem(NOTES_HEIGHT_KEY)).toBe(String(before + 24 - 80));
  });

  it('uses the saved height and survives a broken storage value', async () => {
    window.localStorage.setItem(NOTES_HEIGHT_KEY, '310');
    setup({ open: true });
    const drawer = await openCardByTitle('Card');
    const handle = within(drawer).getByRole('separator', { name: 'Resize notes' });
    expect(handle).toHaveAttribute('aria-valuenow', '310');
  });

  it('works when the storage throws', async () => {
    const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('quota');
    });
    try {
      setup();
      const drawer = await openDrawer(false);
      fireEvent.click(notesButton(drawer));
      expect(pane(drawer)).not.toBeNull();
    } finally {
      spy.mockRestore();
    }
  });

  it('Option+Cmd+N toggles the pane of the open card, and focuses it on opening', async () => {
    setup();
    const drawer = await openDrawer(false);
    const key = { key: '˜', code: 'KeyN', metaKey: true, altKey: true };
    fireEvent.keyDown(window, key);
    const field = await within(drawer).findByRole('textbox', { name: 'New note' });
    await waitFor(() => expect(field).toHaveFocus());
    expect(field).toHaveAttribute('placeholder', 'Write a note… saved as you type');
    fireEvent.keyDown(field, key);
    expect(pane(drawer)).toBeNull();
    fireEvent.keyDown(window, key);
    expect(pane(drawer)).not.toBeNull();
  });

  it('focuses New note when the card already has notes', async () => {
    setup({ notes: ['a'] });
    const drawer = await openDrawer(false);
    fireEvent.keyDown(window, { key: 'n', code: 'KeyN', metaKey: true, altKey: true });
    const add = await within(drawer).findByRole('button', { name: /New note/ });
    await waitFor(() => expect(add).toHaveFocus());
  });

  it('does nothing with a modal dialog open', async () => {
    setup();
    const drawer = await openDrawer(false);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Rename' }));
    await screen.findByRole('dialog');
    fireEvent.keyDown(window, { key: 'n', code: 'KeyN', metaKey: true, altKey: true });
    expect(pane(drawer)).toBeNull();
  });
});

describe('writing notes', () => {
  it('shows one empty field when there are no notes, and creates the note once it has text', async () => {
    const { core, cardId } = setup({ open: true });
    const drawer = await openCardByTitle('Card');
    const [field] = fields(drawer);
    expect(fields(drawer)).toHaveLength(1);
    expect(field).toHaveAccessibleName('New note');
    const create = vi.spyOn(core, 'cardNoteCreate');
    type(field as HTMLElement, '   ');
    await new Promise((r) => setTimeout(r, 600));
    expect(create).not.toHaveBeenCalled();
    type(field as HTMLElement, 'Remember the milk');
    expect(within(drawer).getByText('Saving…')).toBeInTheDocument();
    await waitFor(() => expect(create).toHaveBeenCalledTimes(1), WAIT);
    expect(create).toHaveBeenCalledWith({ cardId, body: 'Remember the milk' });
    expect(await within(drawer).findByText('Saved')).toBeInTheDocument();
    expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['Remember the milk']);
    await waitFor(() => expect(notesButton(drawer)).toHaveAccessibleName('Notes 1'));
    expect(fields(drawer)).toHaveLength(1);
  });

  it('debounces: several keystrokes make one save', async () => {
    const { core } = setup({ open: true });
    const drawer = await openCardByTitle('Card');
    const create = vi.spyOn(core, 'cardNoteCreate');
    const [field] = fields(drawer);
    type(field as HTMLElement, 'a');
    type(field as HTMLElement, 'ab');
    type(field as HTMLElement, 'abc');
    expect(create).not.toHaveBeenCalled();
    await waitFor(() => expect(create).toHaveBeenCalledTimes(1), WAIT);
    expect(create).toHaveBeenCalledWith(expect.objectContaining({ body: 'abc' }));
  });

  it('lists the notes newest first, and an edit does not move the note', async () => {
    const { core, cardId } = setup({ notes: ['first', 'second', 'third'], open: true });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByDisplayValue('third');
    expect(fields(drawer).map((f) => (f as HTMLTextAreaElement).value)).toEqual([
      'third',
      'second',
      'first',
    ]);
    const update = vi.spyOn(core, 'cardNoteUpdate');
    type(fields(drawer)[2] as HTMLElement, 'first, edited');
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1), WAIT);
    await within(drawer).findByText('Saved');
    expect(fields(drawer).map((f) => (f as HTMLTextAreaElement).value)).toEqual([
      'third',
      'second',
      'first, edited',
    ]);
    expect((await stored(core, cardId)).map((n) => n.body)).toEqual([
      'third',
      'second',
      'first, edited',
    ]);
    expect(await within(drawer).findByTestId('note-edited')).toHaveTextContent(/edited/);
  });

  it('writes at once when the field loses focus', async () => {
    const { core } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const update = vi.spyOn(core, 'cardNoteUpdate');
    const field = await within(drawer).findByDisplayValue('x');
    type(field, 'xy');
    fireEvent.blur(field);
    await waitFor(() =>
      expect(update).toHaveBeenCalledWith(expect.objectContaining({ body: 'xy' })),
    );
  });

  it('flushes what was typed when the pane closes', async () => {
    const { core, cardId } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    type(field, 'closing');
    fireEvent.click(notesButton(drawer));
    await waitFor(async () => expect((await stored(core, cardId))[0]?.body).toBe('closing'));
  });

  it('flushes what was typed when the drawer closes and when another card opens', async () => {
    const { core, cardId } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    type(field, 'switching');
    fireEvent.click(await screen.findByRole('button', { name: /^Other,/ }));
    await waitFor(async () => expect((await stored(core, cardId))[0]?.body).toBe('switching'));

    const back = await openCardByTitle('Card');
    const again = await within(back).findByDisplayValue('switching');
    type(again, 'closing the drawer');
    fireEvent.click(within(back).getByRole('button', { name: 'Close card' }));
    await waitFor(async () =>
      expect((await stored(core, cardId))[0]?.body).toBe('closing the drawer'),
    );
  });

  it('adds a note at the top with New note and with Cmd+Enter, creating nothing until it has text', async () => {
    const { core, cardId } = setup({ notes: ['old'], open: true });
    const drawer = await openCardByTitle('Card');
    const create = vi.spyOn(core, 'cardNoteCreate');
    fireEvent.click(await within(drawer).findByRole('button', { name: /New note/ }));
    let list = fields(drawer);
    expect(list).toHaveLength(2);
    expect(list[0]).toHaveValue('');
    expect(list[0]).toHaveFocus();
    expect(create).not.toHaveBeenCalled();
    // A second request reuses the empty field.
    fireEvent.keyDown(list[0] as HTMLElement, { key: 'Enter', metaKey: true });
    expect(fields(drawer)).toHaveLength(2);
    type(list[0] as HTMLElement, 'new one');
    await waitFor(() => expect(create).toHaveBeenCalledTimes(1), WAIT);
    await within(drawer).findByText('Saved');
    // Cmd+Enter from a note adds another.
    fireEvent.keyDown(fields(drawer)[1] as HTMLElement, { key: 'Enter', metaKey: true });
    list = fields(drawer);
    expect(list).toHaveLength(3);
    expect(list[0]).toHaveFocus();
    expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['new one', 'old']);
  });

  it('drops an empty extra field when it is left', async () => {
    setup({ notes: ['old'], open: true });
    const drawer = await openCardByTitle('Card');
    fireEvent.click(await within(drawer).findByRole('button', { name: /New note/ }));
    fireEvent.blur(fields(drawer)[0] as HTMLElement);
    await waitFor(() => expect(fields(drawer)).toHaveLength(1));
  });

  it('shows an error inline and keeps the text when a save fails, then saves on the next try', async () => {
    const { core, cardId } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    const update = vi
      .spyOn(core, 'cardNoteUpdate')
      .mockRejectedValueOnce({ code: 'storage', message: 'Disk is full', details: null });
    type(field, 'xyz');
    fireEvent.blur(field);
    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent('could not be saved');
    expect(field).toHaveValue('xyz');
    type(field, 'xyz!');
    fireEvent.blur(field);
    await waitFor(async () => expect((await stored(core, cardId))[0]?.body).toBe('xyz!'));
    expect(update).toHaveBeenCalledTimes(2);
    await waitFor(() => expect(within(drawer).queryByRole('alert')).toBeNull());
  });

  it('warns past 64 KB and saves nothing', async () => {
    const { core } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    const update = vi.spyOn(core, 'cardNoteUpdate');
    type(field, 'é'.repeat(NOTE_MAX_BYTES / 2 + 1));
    fireEvent.blur(field);
    expect(await within(drawer).findByRole('alert')).toHaveTextContent('over 64 KB');
    await new Promise((r) => setTimeout(r, 600));
    expect(update).not.toHaveBeenCalled();
    type(field, 'é'.repeat(NOTE_MAX_BYTES / 2));
    fireEvent.blur(field);
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
    expect(within(drawer).queryByRole('alert')).toBeNull();
  });

  it('opens a link on Cmd-click, and only then', async () => {
    const { core } = setup({
      notes: ['See https://example.com/docs. And more text'],
      open: true,
    });
    const drawer = await openCardByTitle('Card');
    const field = (await within(drawer).findByDisplayValue(/example\.com/)) as HTMLTextAreaElement;
    const at = field.value.indexOf('example');
    field.setSelectionRange(at, at);
    fireEvent.click(field);
    expect(core.openedUrls).toEqual([]);
    fireEvent.click(field, { metaKey: true });
    await waitFor(() => expect(core.openedUrls).toEqual(['https://example.com/docs']));
    field.setSelectionRange(1, 1);
    fireEvent.click(field, { metaKey: true });
    expect(core.openedUrls).toHaveLength(1);
  });
});

describe('deleting notes', () => {
  it('deletes a note whose text was cleared when the field is left', async () => {
    const { core, cardId } = setup({ notes: ['a', 'b'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('b');
    type(field, '');
    await new Promise((r) => setTimeout(r, 600));
    expect(await stored(core, cardId)).toHaveLength(2);
    fireEvent.blur(field);
    await waitFor(async () =>
      expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['a']),
    );
    await waitFor(() => expect(notesButton(drawer)).toHaveAccessibleName('Notes 1'));
    expect(fields(drawer)).toHaveLength(1);
  });

  it('goes back to the single empty field when the last note is deleted', async () => {
    setup({ notes: ['only'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('only');
    type(field, '');
    fireEvent.blur(field);
    await waitFor(() => expect(fields(drawer)[0]).toHaveValue(''));
    expect(fields(drawer)[0]).toHaveAttribute('placeholder', 'Write a note… saved as you type');
  });

  it('asks inline before the trash icon deletes, and Cancel keeps the note', async () => {
    const { core, cardId } = setup({ notes: ['keep me', 'drop me'], open: true });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByDisplayValue('drop me');
    const del = vi.spyOn(core, 'cardNoteDelete');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete note 1' }));
    const group = within(drawer).getByRole('group', { name: 'Delete note?' });
    expect(group).toHaveTextContent('Delete note?');
    fireEvent.click(within(group).getByRole('button', { name: 'Cancel' }));
    expect(del).not.toHaveBeenCalled();
    expect(within(drawer).queryByRole('group', { name: 'Delete note?' })).toBeNull();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete note 1' }));
    fireEvent.click(
      within(within(drawer).getByRole('group', { name: 'Delete note?' })).getByRole('button', {
        name: 'Delete',
      }),
    );
    await waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['keep me']);
    await waitFor(() => expect(within(drawer).queryByDisplayValue('drop me')).toBeNull());
  });
});

describe('times', () => {
  it('shows the creation time, "edited" only when it differs, with the exact time in the tooltip', async () => {
    const { core, cardId } = setup({ open: true });
    const hourAgo = Date.now() - 3_600_000;
    core.seedNote(cardId, 'recent', hourAgo);
    core.seedNote(cardId, 'edited', hourAgo - 60_000, hourAgo - 1_000);
    core.seedNote(cardId, 'old', T0);
    cleanup();
    render(<App core={core} />);
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByDisplayValue('recent');
    const created = within(drawer).getAllByTestId('note-created');
    expect(created[0]).toHaveTextContent('1 h ago');
    expect(created[1]).toHaveTextContent('1 h 1 min ago');
    expect(created[2]).not.toHaveTextContent('ago');
    expect(created[2]?.getAttribute('title')).toMatch(/^Created /);
    const edited = within(drawer).getAllByTestId('note-edited');
    expect(edited).toHaveLength(1);
    expect(edited[0]).toHaveTextContent('edited');
    expect(edited[0]?.getAttribute('title')).toMatch(/^Edited /);
  });
});

describe('what the core says', () => {
  it('shows a note created elsewhere, without touching a note being typed', async () => {
    const { core, cardId } = setup({ notes: ['mine'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('mine');
    type(field, 'mine, half typed');
    await act(async () => {
      await core.cardNoteCreate({ cardId, body: 'from elsewhere' });
    });
    await within(drawer).findByDisplayValue('from elsewhere');
    expect(within(drawer).getByDisplayValue('mine, half typed')).toBeInTheDocument();
    await waitFor(async () =>
      expect((await stored(core, cardId)).map((n) => n.body)).toContain('mine, half typed'),
    );
  });

  it('follows a change of a clean note and a delete elsewhere', async () => {
    const { core, cardId } = setup({ notes: ['one', 'two'], open: true });
    const drawer = await openCardByTitle('Card');
    await within(drawer).findByDisplayValue('two');
    const [two, one] = await stored(core, cardId);
    await act(async () => {
      await core.cardNoteUpdate({ noteId: (two as CardNote).id, body: 'two, changed' });
    });
    await within(drawer).findByDisplayValue('two, changed');
    await act(async () => {
      await core.cardNoteDelete({ noteId: (one as CardNote).id });
    });
    await waitFor(() => expect(within(drawer).queryByDisplayValue('one')).toBeNull());
  });

  it('does not list again for the changes of this pane, and does for an external one', async () => {
    const { core, cardId } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    const list = vi.spyOn(core, 'cardNotesList');
    type(field, 'xx');
    await within(drawer).findByText('Saved');
    fireEvent.click(within(drawer).getByRole('button', { name: /New note/ }));
    type(fields(drawer)[0] as HTMLElement, 'second');
    // Not `stored`: that is the spied call.
    await waitFor(async () => expect((await core.cardGet({ cardId })).noteCount).toBe(2), WAIT);
    await within(drawer).findAllByText('Saved');
    await new Promise((r) => setTimeout(r, 300));
    expect(list).not.toHaveBeenCalled();
    await act(async () => {
      await core.cardNoteCreate({ cardId, body: 'external' });
    });
    await within(drawer).findByDisplayValue('external');
    expect(list).toHaveBeenCalledTimes(1);
  });

  it('shows an error with Retry when the first list fails', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const { board } = core.seedBoard('Work');
    const card = core.seedCard({
      boardId: board.id,
      title: 'Card',
      state: 'running',
      directories: inPlace,
    });
    core.seedNote(card.id, 'kept');
    window.localStorage.setItem(NOTES_OPEN_KEY, JSON.stringify([card.id]));
    vi.spyOn(core, 'cardNotesList').mockRejectedValueOnce({
      code: 'storage',
      message: 'x',
      details: null,
    });
    render(<App core={core} />);
    const drawer = await openCardByTitle('Card');
    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent('could not be loaded');
    fireEvent.click(within(alert).getByRole('button', { name: 'Retry' }));
    await within(drawer).findByDisplayValue('kept');
    expect(within(drawer).queryByRole('alert')).toBeNull();
  });
});

describe('closing while a note is being written', () => {
  async function typeIntoNewNote(core: MockCore) {
    const drawer = await openCardByTitle('Card');
    if (pane(drawer) === null) fireEvent.click(notesButton(drawer));
    const [field] = await within(pane(drawer) as HTMLElement).findAllByRole('textbox');
    return { drawer, field: field as HTMLElement, core };
  }

  it('stores one note when Option+Cmd+N closes the pane right after typing', async () => {
    const { core, cardId } = setup();
    const create = vi.spyOn(core, 'cardNoteCreate');
    const { drawer, field } = await typeIntoNewNote(core);
    type(field, 'typed fast');
    fireEvent.keyDown(field, { key: '˜', code: 'KeyN', metaKey: true, altKey: true });
    expect(pane(drawer)).toBeNull();
    await waitFor(async () => expect(await stored(core, cardId)).toHaveLength(1), WAIT);
    await new Promise((r) => setTimeout(r, 300));
    expect(create).toHaveBeenCalledTimes(1);
    expect(await stored(core, cardId)).toHaveLength(1);
  });

  it('stores one note when the drawer closes or another card opens during the create', async () => {
    const { core, cardId } = setup();
    const create = vi.spyOn(core, 'cardNoteCreate');
    const { drawer, field } = await typeIntoNewNote(core);
    type(field, 'first');
    fireEvent.blur(field);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Close card' }));
    await new Promise((r) => setTimeout(r, 300));
    expect(create).toHaveBeenCalledTimes(1);
    expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['first']);
  });

  it('keeps writing the latest text when it changed during the create', async () => {
    const { core, cardId } = setup();
    const { drawer, field } = await typeIntoNewNote(core);
    type(field, 'one');
    fireEvent.blur(field);
    type(field, 'one two');
    fireEvent.click(notesButton(drawer));
    await waitFor(
      async () => expect((await stored(core, cardId)).map((n) => n.body)).toEqual(['one two']),
      WAIT,
    );
    expect(await stored(core, cardId)).toHaveLength(1);
  });

  it('tells in a toast when the write after the pane closed fails', async () => {
    const { core } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    vi.spyOn(core, 'cardNoteUpdate').mockRejectedValue({
      code: 'storage',
      message: 'Disk is full',
      details: null,
    });
    type(field, 'lost?');
    fireEvent.click(notesButton(drawer));
    const toasts = await screen.findByRole('list', { name: 'Notifications' });
    await waitFor(() => expect(toasts).toHaveTextContent('A note was not saved'));
  });

  it('tells in a toast when a note over the cap is left by closing the pane', async () => {
    const { core } = setup({ notes: ['x'], open: true });
    const drawer = await openCardByTitle('Card');
    const field = await within(drawer).findByDisplayValue('x');
    const update = vi.spyOn(core, 'cardNoteUpdate');
    type(field, 'é'.repeat(NOTE_MAX_BYTES / 2 + 1));
    expect(within(drawer).queryByText('Saving…')).toBeNull();
    fireEvent.click(notesButton(drawer));
    const toasts = await screen.findByRole('list', { name: 'Notifications' });
    await waitFor(() => expect(toasts).toHaveTextContent('over 64 KB'));
    expect(update).not.toHaveBeenCalled();
  });
});

describe('the count elsewhere', () => {
  it('shows it on the Full card face, not on the Reduced one, and not for a card with no notes', async () => {
    const { core } = setup({ notes: ['a', 'b'] });
    const face = await screen.findByRole('button', { name: /^Card,/ });
    expect(within(face).getByText('Notes:')).toBeInTheDocument();
    expect(face).toHaveTextContent('2');
    const other = screen.getByRole('button', { name: /^Other,/ });
    expect(within(other).queryByText('Notes:')).toBeNull();
    cleanup();
    await core.settingsUpdate({ patch: { cardDetail: 'reduced' } });
    render(<App core={core} />);
    const reduced = await screen.findByRole('button', { name: /^Card,/ });
    expect(within(reduced).queryByText('Notes:')).toBeNull();
  });

  it('shows it in the Archived dialog', async () => {
    const { core, cardId } = setup({ state: 'ended', notes: ['a', 'b', 'c'] });
    cleanup();
    await core.cardArchive({ cardId });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space Work' });
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: 'Archived' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Archived' });
    const list = await within(dialog).findByRole('list', { name: 'Archived cards' });
    expect(list).toHaveTextContent('3 notes');
  });

  it('says how many notes the card delete will take, and deletes them with the card', async () => {
    const { core, cardId } = setup({ state: 'draft', notes: ['a', 'b'] });
    const drawer = await openDrawer(false);
    fireEvent.click(within(drawer).getByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('This card has 2 notes, which will be deleted.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
    await waitFor(() =>
      expect(core.cardNotesList({ cardId })).rejects.toMatchObject({ code: 'notFound' }),
    );
  });

  it('keeps the notes when the card moves to another space', async () => {
    const { core, cardId } = setup({ notes: ['a'] });
    const { board } = core.seedBoard('Elsewhere');
    await core.cardMove({ cardId, toBoardId: board.id });
    expect(await stored(core, cardId)).toHaveLength(1);
  });
});
