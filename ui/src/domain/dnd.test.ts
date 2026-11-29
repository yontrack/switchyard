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
