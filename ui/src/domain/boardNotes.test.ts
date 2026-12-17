import { afterEach, describe, expect, it, vi } from 'vitest';
import { dropIndex, reorder, startedToast, StartingNotes, WriteTracker } from './boardNotes';
import type { BoardNoteStartResult } from '../core/types';
import { makeCard } from '../test/factories';

afterEach(() => vi.useRealTimers());

describe('dropIndex', () => {
  it('counts the notes whose centre is above the pointer', () => {
    expect(dropIndex([10, 30, 50], 0)).toBe(0);
    expect(dropIndex([10, 30, 50], 35)).toBe(2);
    expect(dropIndex([10, 30, 50], 99)).toBe(3);
    expect(dropIndex([], 5)).toBe(0);
  });
});

describe('reorder', () => {
  it('moves an item to an index of the result and keeps the input', () => {
    const list = ['a', 'b', 'c', 'd'];
    expect(reorder(list, 0, 2)).toEqual(['b', 'c', 'a', 'd']);
    expect(reorder(list, 3, 0)).toEqual(['d', 'a', 'b', 'c']);
    expect(reorder(list, 1, 99)).toEqual(['a', 'c', 'd', 'b']);
    expect(list).toEqual(['a', 'b', 'c', 'd']);
  });
});

describe('startedToast', () => {
  const result = (titleSource: BoardNoteStartResult['titleSource']): BoardNoteStartResult => ({
    card: makeCard({ title: 'Fix login' }),
    titleSource,
  });
  it('says where the card is, and why the title is plain when Haiku could not name it', () => {
    expect(startedToast(result('agent')).body).toBe('Fix login is in Draft.');
    const fallback = startedToast(result('firstLine')).body;
    expect(fallback).toContain('Haiku could not name it');
    expect(fallback).toContain('first line');
    expect(fallback).toContain('Fix login is in Draft.');
  });
});

describe('WriteTracker, a write that emits nothing', () => {
  it('does not swallow the event of another screen', () => {
    vi.useFakeTimers();
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.end(true, false);
    tracker.event();
    expect(reload).toHaveBeenCalledTimes(1);
  });
});

describe('StartingNotes', () => {
  it('keeps the set, tells its listeners, and one highlight timer replaces the other', () => {
    vi.useFakeTimers();
    const store = new StartingNotes();
    const seen = vi.fn();
    store.subscribe(seen);
    store.add('n1');
    expect(store.has('n1')).toBe(true);
    expect(store.has(null)).toBe(false);
    store.remove('n1');
    expect(store.has('n1')).toBe(false);
    expect(seen).toHaveBeenCalledTimes(2);
    const show = vi.fn();
    store.highlight(show, 'c1', 2000);
    vi.advanceTimersByTime(1500);
    store.highlight(show, 'c2', 2000);
    vi.advanceTimersByTime(1000);
    expect(show).toHaveBeenLastCalledWith('c2');
    vi.advanceTimersByTime(1000);
    expect(show).toHaveBeenLastCalledWith(null);
    expect(show.mock.calls.filter(([id]) => id === null)).toHaveLength(1);
  });
});

describe('WriteTracker', () => {
  it('lists again for a foreign event, not for the event of its own write', () => {
    vi.useFakeTimers();
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.end(true);
    tracker.event();
    expect(reload).not.toHaveBeenCalled();
    tracker.event();
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('takes an event that came while the write ran as its own', () => {
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.event();
    tracker.end(true);
    expect(reload).not.toHaveBeenCalled();
  });

  it('lists again after the writes when more events came than writes', () => {
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.event();
    tracker.event();
    expect(reload).not.toHaveBeenCalled();
    tracker.end(true);
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('forgets an expected event after two seconds and after a failed write', () => {
    vi.useFakeTimers();
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.end(true);
    vi.advanceTimersByTime(2100);
    tracker.event();
    expect(reload).toHaveBeenCalledTimes(1);
    tracker.begin();
    tracker.end(false);
    tracker.event();
    expect(reload).toHaveBeenCalledTimes(2);
  });

  it('runs a read that was asked for during a write once it ends', () => {
    const reload = vi.fn();
    const tracker = new WriteTracker(reload);
    tracker.begin();
    tracker.later();
    expect(tracker.busy).toBe(true);
    tracker.end(false);
    expect(reload).toHaveBeenCalledTimes(1);
    expect(tracker.busy).toBe(false);
  });
});
