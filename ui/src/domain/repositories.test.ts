import { describe, expect, it } from 'vitest';
import type { BoardRepository } from '../core/types';
import { folderName, primaryOfSelection, reorderTarget, repositoryLabel } from './repositories';

const repo = (id: string, primary = false): BoardRepository => ({
  id,
  boardId: 'b',
  position: 0,
  path: `/work/${id}`,
  displayName: null,
  baseRef: null,
  branchPrefix: 'sy/',
  primary,
});

describe('repository helpers', () => {
  it('shows the folder name when the display name is empty', () => {
    expect(folderName('/Users/x/shop-web/')).toBe('shop-web');
    expect(repositoryLabel({ displayName: null, path: '/a/shop-web' })).toBe('shop-web');
    expect(repositoryLabel({ displayName: '  ', path: '/a/shop-web' })).toBe('shop-web');
    expect(repositoryLabel({ displayName: 'Shop', path: '/a/shop-web' })).toBe('Shop');
  });

  it('resolves the primary directory by rule 8', () => {
    const list = [repo('a'), repo('b', true), repo('c')];
    expect(primaryOfSelection(list, new Set(['a', 'b']))?.id).toBe('b');
    expect(primaryOfSelection(list, new Set(['c', 'a']))?.id).toBe('a');
    expect(primaryOfSelection(list, new Set())).toBeNull();
  });

  it('gives the reorder index of a drop', () => {
    expect(reorderTarget(['a', 'b', 'c'], 'a', 'c')).toBe(2);
    expect(reorderTarget(['a', 'b', 'c'], 'c', 'a')).toBe(0);
    expect(reorderTarget(['a', 'b', 'c'], 'b', 'b')).toBeNull();
    expect(reorderTarget(['a', 'b', 'c'], 'x', 'b')).toBeNull();
  });
});
