type KeyLike = Pick<KeyboardEvent, 'key' | 'code' | 'shiftKey' | 'ctrlKey' | 'altKey' | 'metaKey'>;

/** ⌘\ toggles the left panel. */
export function isPanelToggle(event: KeyLike): boolean {
  return (
    event.metaKey &&
    !event.altKey &&
    !event.ctrlKey &&
    !event.shiftKey &&
    (event.key === '\\' || event.code === 'Backslash')
  );
}

/** ⌥⌘← and ⌥⌘→ switch the column of a space while a card is open: -1 and 1, else null. */
export function columnSwitchDirection(event: KeyLike): -1 | 1 | null {
  if (!event.metaKey || !event.altKey || event.ctrlKey || event.shiftKey) return null;
  if (event.key === 'ArrowLeft' || event.code === 'ArrowLeft') return -1;
  if (event.key === 'ArrowRight' || event.code === 'ArrowRight') return 1;
  return null;
}

/** ⌥⌘N toggles the Notes pane of the open card (issue #32). */
export function isNotesToggle(event: KeyLike): boolean {
  return (
    event.metaKey &&
    event.altKey &&
    !event.ctrlKey &&
    !event.shiftKey &&
    // With Option held the key's text is a symbol on a Mac, so the physical key counts.
    (event.code === 'KeyN' || event.key === 'n' || event.key === 'N')
  );
}

/** The window event the shortcut raises: the drawer of the open card toggles its Notes pane. */
export const NOTES_TOGGLE_EVENT = 'switchyard:toggle-notes';

/**
 * ⌥⌘J starts a new note in the Notes column of the space on screen (commands.md 4.19). Not
 * ⌥⌘M, which macOS takes to minimise every window of the app.
 */
export function isNewBoardNote(event: KeyLike): boolean {
  return (
    event.metaKey &&
    event.altKey &&
    !event.ctrlKey &&
    !event.shiftKey &&
    (event.code === 'KeyJ' || event.key === 'j' || event.key === 'J')
  );
}

/** The window event the shortcut raises: the Notes column of the space adds a note. */
export const NEW_BOARD_NOTE_EVENT = 'switchyard:new-board-note';

/** ⌥⌘T shows or hides the shell pane of the open card (issue #37). */
export function isShellToggle(event: KeyLike): boolean {
  return (
    event.metaKey &&
    event.altKey &&
    !event.ctrlKey &&
    !event.shiftKey &&
    // With Option held the key's text is a symbol on a Mac, so the physical key counts.
    (event.code === 'KeyT' || event.key === 't' || event.key === 'T')
  );
}

/** The window event the shortcut raises: the drawer of the open card shows or hides its shell. */
export const SHELL_TOGGLE_EVENT = 'switchyard:toggle-shell';

/** The keys the app takes even when the terminal has the focus: xterm must not handle them. */
export function isAppShortcut(event: KeyLike): boolean {
  return (
    isPanelToggle(event) ||
    columnSwitchDirection(event) !== null ||
    isNotesToggle(event) ||
    isShellToggle(event) ||
    isNewBoardNote(event)
  );
}

/**
 * A modal dialog is open: the app-wide keys then do nothing, so that they neither change the
 * screen behind the dialog nor steal keys from it.
 */
export function isModalOpen(doc: Document = document): boolean {
  return doc.querySelector('[role="dialog"][aria-modal="true"]') !== null;
}
