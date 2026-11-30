import { describe, expect, it } from 'vitest';
import { importBlocker, importSummary } from './issues';

describe('importSummary (issue #14)', () => {
  it('names the skipped issues only when there are some', () => {
    expect(importSummary(2, 0)).toBe('2 imported');
    expect(importSummary(1, 1)).toBe('1 imported, 1 already on this board');
    expect(importSummary(0, 3)).toBe('0 imported, 3 already on this board');
  });
});

describe('importBlocker', () => {
  it('says why the Import issues button is disabled, columns first', () => {
    expect(importBlocker(0, 0)).toBe('Add a column to import issues.');
    expect(importBlocker(1, 0)).toBe('Add a repository in Board settings to import issues.');
    expect(importBlocker(2, 1)).toBeNull();
  });
});
