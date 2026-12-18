import { beforeEach, describe, expect, it } from 'vitest';
import {
  SHELL_DEFAULT_HEIGHT,
  SHELL_HEIGHT_KEY,
  SHELL_MIN_HEIGHT,
  canOpenShell,
  clampShellHeight,
  loadShellHeight,
  saveShellHeight,
  shellWarning,
  shellsAmong,
} from './shell';

beforeEach(() => window.localStorage.clear());

describe('canOpenShell', () => {
  it('is true in Working and Needs me, false elsewhere', () => {
    for (const s of ['starting', 'running', 'needsPermission', 'waitingForMe', 'stuck', 'failed']) {
      expect(canOpenShell(s as never)).toBe(true);
    }
    for (const s of ['draft', 'ended', 'stopped']) expect(canOpenShell(s as never)).toBe(false);
  });
});

describe('the shell pane height', () => {
  it('defaults, saves and loads, and ignores a value below the minimum', () => {
    expect(loadShellHeight()).toBe(SHELL_DEFAULT_HEIGHT);
    saveShellHeight(300.4);
    expect(window.localStorage.getItem(SHELL_HEIGHT_KEY)).toBe('300');
    expect(loadShellHeight()).toBe(300);
    window.localStorage.setItem(SHELL_HEIGHT_KEY, '10');
    expect(loadShellHeight()).toBe(SHELL_DEFAULT_HEIGHT);
  });
  it('is kept between the minimum and 70% of the drawer', () => {
    expect(clampShellHeight(10, 1000)).toBe(SHELL_MIN_HEIGHT);
    expect(clampShellHeight(900, 1000)).toBe(700);
    expect(clampShellHeight(300, 1000)).toBe(300);
    expect(clampShellHeight(300, 0)).toBe(300);
  });
});

describe('shell warnings', () => {
  it('says it for one card, or counts', () => {
    expect(shellWarning(0, true)).toBe('');
    expect(shellWarning(1, true)).toBe('Its shell will be closed.');
    expect(shellWarning(1, false)).toBe('1 shell will be closed.');
    expect(shellWarning(3, false)).toBe('3 shells will be closed.');
  });
  it('counts the distinct cards that have a shell', () => {
    expect(shellsAmong({ a: {}, b: {} }, ['a', 'a', 'c'])).toBe(1);
    expect(shellsAmong({}, [])).toBe(0);
  });
});
