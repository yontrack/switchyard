import { describe, expect, it } from 'vitest';
import { NEWLINE_SEQUENCE, shiftEnterAction } from './keys';

const key = (overrides: Partial<KeyboardEvent> = {}) => ({
  type: 'keydown',
  key: 'Enter',
  shiftKey: false,
  ctrlKey: false,
  altKey: false,
  metaKey: false,
  isComposing: false,
  ...overrides,
});

describe('shiftEnterAction (issue #7)', () => {
  it('turns a Shift+Enter keydown into a newline', () => {
    expect(shiftEnterAction(key({ shiftKey: true }))).toBe('newline');
  });
  it('swallows the keypress and keyup of Shift+Enter', () => {
    expect(shiftEnterAction(key({ shiftKey: true, type: 'keypress' }))).toBe('swallow');
    expect(shiftEnterAction(key({ shiftKey: true, type: 'keyup' }))).toBe('swallow');
  });
  it('leaves plain Enter to xterm', () => {
    expect(shiftEnterAction(key())).toBe('default');
  });
  it('leaves other modifiers, other keys and IME composition to xterm', () => {
    expect(shiftEnterAction(key({ shiftKey: true, ctrlKey: true }))).toBe('default');
    expect(shiftEnterAction(key({ shiftKey: true, altKey: true }))).toBe('default');
    expect(shiftEnterAction(key({ shiftKey: true, metaKey: true }))).toBe('default');
    expect(shiftEnterAction(key({ shiftKey: true, key: 'a' }))).toBe('default');
    expect(shiftEnterAction(key({ shiftKey: true, isComposing: true }))).toBe('default');
  });
  it('sends ESC CR, not CR', () => {
    expect(NEWLINE_SEQUENCE).toBe('\x1b\r');
  });
});
