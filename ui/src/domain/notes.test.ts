import { describe, expect, it } from 'vitest';
import {
  clampNotesHeight,
  formatNoteTime,
  loadNotesHeight,
  loadNotesOpen,
  NOTES_DEFAULT_HEIGHT,
  NOTES_HEIGHT_KEY,
  NOTES_OPEN_KEY,
  noteBytes,
  noteCountWarning,
  saveNotesOpen,
  urlAt,
} from './notes';
import { isAppShortcut, isNotesToggle, isShellToggle } from './shortcuts';

describe('notes helpers', () => {
  it('counts UTF-8 bytes', () => {
    expect(noteBytes('abc')).toBe(3);
    expect(noteBytes('é')).toBe(2);
  });

  it('finds the URL under the caret, without trailing punctuation', () => {
    const text = 'see https://example.com/a?b=1, then http://x.org/y). done';
    expect(urlAt(text, text.indexOf('example'))).toBe('https://example.com/a?b=1');
    expect(urlAt(text, text.indexOf('x.org'))).toBe('http://x.org/y');
    expect(urlAt(text, 1)).toBeNull();
    expect(urlAt('https://', 3)).toBeNull();
    expect(urlAt('ftp://example.com', 8)).toBeNull();
  });

  it('formats relative under a day and absolute beyond', () => {
    const now = new Date(2026, 11, 11, 12, 0).getTime();
    expect(formatNoteTime(now - 5 * 60_000, now)).toBe('5 min ago');
    expect(formatNoteTime(now - 30_000, now)).toBe('<1 min ago');
    expect(formatNoteTime(now - 3 * 86_400_000, now)).not.toContain('ago');
  });

  it('words the delete warning', () => {
    expect(noteCountWarning(1)).toBe('This card has 1 note, which will be deleted.');
    expect(noteCountWarning(4)).toBe('This card has 4 notes, which will be deleted.');
  });

  it('keeps the pane between its minimum and 40% of the drawer', () => {
    expect(clampNotesHeight(500, 1000)).toBe(400);
    expect(clampNotesHeight(10, 1000)).toBe(96);
    expect(clampNotesHeight(500, 0)).toBe(500);
  });

  it('reads the storage defensively', () => {
    window.localStorage.setItem(NOTES_OPEN_KEY, '{oops');
    expect(loadNotesOpen()).toEqual([]);
    window.localStorage.setItem(NOTES_OPEN_KEY, '["a",3,"b"]');
    expect(loadNotesOpen()).toEqual(['a', 'b']);
    saveNotesOpen('c', true);
    saveNotesOpen('a', false);
    expect(loadNotesOpen()).toEqual(['b', 'c']);
    window.localStorage.setItem(NOTES_HEIGHT_KEY, 'wide');
    expect(loadNotesHeight()).toBe(NOTES_DEFAULT_HEIGHT);
  });
});

describe('the notes shortcut', () => {
  const base = {
    key: 'n',
    code: 'KeyN',
    shiftKey: false,
    ctrlKey: false,
    altKey: true,
    metaKey: true,
  };
  it('is Option+Cmd+N, taken from the terminal too', () => {
    expect(isNotesToggle(base)).toBe(true);
    expect(isNotesToggle({ ...base, key: '˜' })).toBe(true);
    expect(isAppShortcut(base)).toBe(true);
    expect(isNotesToggle({ ...base, altKey: false })).toBe(false);
    expect(isNotesToggle({ ...base, shiftKey: true })).toBe(false);
    expect(isNotesToggle({ ...base, key: 'm', code: 'KeyM' })).toBe(false);
  });
});

describe('the shell shortcut', () => {
  const base = {
    key: 't',
    code: 'KeyT',
    shiftKey: false,
    ctrlKey: false,
    altKey: true,
    metaKey: true,
  };
  it('is Option+Cmd+T, taken from the terminal too', () => {
    expect(isShellToggle(base)).toBe(true);
    expect(isShellToggle({ ...base, key: '†' })).toBe(true);
    expect(isAppShortcut(base)).toBe(true);
    expect(isShellToggle({ ...base, altKey: false })).toBe(false);
    expect(isShellToggle({ ...base, shiftKey: true })).toBe(false);
    expect(isShellToggle({ ...base, key: 'n', code: 'KeyN' })).toBe(false);
  });
});
