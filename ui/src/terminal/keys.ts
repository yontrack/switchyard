/**
 * Bytes Claude Code reads as "insert a newline" in its prompt: ESC CR, the same pair a
 * terminal sends for Meta+Enter (documented as Option+Enter). xterm.js 6 has no kitty
 * keyboard protocol, so it sends a plain CR for Shift+Enter and the CLI would submit.
 * Specific to Claude Code; it moves behind the agent adapter when a second agent arrives.
 */
export const NEWLINE_SEQUENCE = '\x1b\r';

type KeyLike = Pick<
  KeyboardEvent,
  'type' | 'key' | 'shiftKey' | 'ctrlKey' | 'altKey' | 'metaKey' | 'isComposing'
>;

/**
 * What the terminal does with a key event for Shift+Enter (issue #7):
 * - `newline`: send {@link NEWLINE_SEQUENCE} instead of xterm's CR (the keydown);
 * - `swallow`: drop it, so xterm never emits a CR (keypress and keyup of the same key);
 * - `default`: not Shift+Enter, or an IME composition is in progress; let xterm handle it.
 */
export function shiftEnterAction(event: KeyLike): 'newline' | 'swallow' | 'default' {
  const shiftEnter =
    event.key === 'Enter' && event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey;
  if (!shiftEnter || event.isComposing) return 'default';
  return event.type === 'keydown' ? 'newline' : 'swallow';
}
