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

/** The keys the app takes even when the terminal has the focus: xterm must not handle them. */
export function isAppShortcut(event: KeyLike): boolean {
  return isPanelToggle(event) || columnSwitchDirection(event) !== null;
}
