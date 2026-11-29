import { describe, expect, it } from 'vitest';
import { computeDrop } from './dnd';

const cols = new Map<string, string[]>([
  ['c1', ['a', 'b', 'c']],
  ['c2', ['d', 'e']],
  ['c3', []],
]);

describe('computeDrop', () => {
  it('reorders within a column like an array move', () => {
    expect(computeDrop(cols, 'a', 'c', false)).toEqual({ toColumnId: 'c1', toIndex: 2 });
    expect(computeDrop(cols, 'c', 'a', false)).toEqual({ toColumnId: 'c1', toIndex: 0 });
  });
  it('inserts before or after the card it is over when crossing columns', () => {
    expect(computeDrop(cols, 'a', 'e', false)).toEqual({ toColumnId: 'c2', toIndex: 1 });
    expect(computeDrop(cols, 'a', 'e', true)).toEqual({ toColumnId: 'c2', toIndex: 2 });
    expect(computeDrop(cols, 'a', 'd', false)).toEqual({ toColumnId: 'c2', toIndex: 0 });
  });
  it('drops on a column at its end, also when empty or when it is the source column', () => {
    expect(computeDrop(cols, 'a', 'c3', false)).toEqual({ toColumnId: 'c3', toIndex: 0 });
    expect(computeDrop(cols, 'a', 'c2', false)).toEqual({ toColumnId: 'c2', toIndex: 2 });
    expect(computeDrop(cols, 'a', 'c1', false)).toEqual({ toColumnId: 'c1', toIndex: 2 });
  });
  it('does nothing when dropped on itself or on unknown ids', () => {
    expect(computeDrop(cols, 'a', 'a', false)).toBeNull();
    expect(computeDrop(cols, 'a', 'zzz', false)).toBeNull();
    expect(computeDrop(cols, 'zzz', 'a', false)).toBeNull();
  });
});

describe('computeDrop with a filter or search active (commands.md 4.4: toIndex counts hidden cards)', () => {
  // Visible cards only; h1 to h5 are hidden by the filter.
  const visible = new Map<string, string[]>([
    ['c1', ['a', 'b', 'c']],
    ['c2', ['d', 'e']],
    ['c3', []],
  ]);
  const full = new Map<string, string[]>([
    ['c1', ['a', 'h1', 'b', 'h2', 'c']],
    ['c2', ['d', 'h3', 'e', 'h4']],
    ['c3', ['h5']],
  ]);

  it('drops at the top of a column, on the first visible card', () => {
    expect(computeDrop(visible, 'c', 'a', false, full)).toEqual({ toColumnId: 'c1', toIndex: 0 });
    expect(computeDrop(visible, 'a', 'd', false, full)).toEqual({ toColumnId: 'c2', toIndex: 0 });
  });

  it('drops between visible cards without passing the hidden ones', () => {
    // a down onto b: after b, before h2 (the visible-only answer, 1, would land before b)
    expect(computeDrop(visible, 'a', 'b', false, full)).toEqual({ toColumnId: 'c1', toIndex: 2 });
    // c up onto b: before b, after h1
    expect(computeDrop(visible, 'c', 'b', false, full)).toEqual({ toColumnId: 'c1', toIndex: 2 });
    // across columns: before e, after h3; and after e, before h4
    expect(computeDrop(visible, 'a', 'e', false, full)).toEqual({ toColumnId: 'c2', toIndex: 2 });
    expect(computeDrop(visible, 'a', 'e', true, full)).toEqual({ toColumnId: 'c2', toIndex: 3 });
  });

  it('drops at the end of a column: after every card, hidden ones included', () => {
    expect(computeDrop(visible, 'a', 'c2', false, full)).toEqual({ toColumnId: 'c2', toIndex: 4 });
    expect(computeDrop(visible, 'a', 'c3', false, full)).toEqual({ toColumnId: 'c3', toIndex: 1 });
    // within the source column the moved card leaves first: 5 cards, 4 after removal
    expect(computeDrop(visible, 'a', 'c1', false, full)).toEqual({ toColumnId: 'c1', toIndex: 4 });
  });

  it('gives the same answers as before when nothing is hidden', () => {
    expect(computeDrop(cols, 'a', 'c', false, cols)).toEqual(computeDrop(cols, 'a', 'c', false));
  });
});
