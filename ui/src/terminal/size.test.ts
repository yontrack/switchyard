import { describe, expect, it } from 'vitest';
import { estimateTerminalSize } from './size';

describe('estimateTerminalSize (N2)', () => {
  it('derives columns and rows from the pane size', () => {
    expect(estimateTerminalSize(760, 480)).toEqual({ cols: 97, rows: 31 });
  });
  it('stays within sane bounds', () => {
    expect(estimateTerminalSize(30, 20)).toEqual({ cols: 20, rows: 5 });
    expect(estimateTerminalSize(9000, 9000)).toEqual({ cols: 400, rows: 200 });
  });
  it('has no answer for a pane without layout', () => {
    expect(estimateTerminalSize(0, 0)).toBeNull();
    expect(estimateTerminalSize(500, 0)).toBeNull();
    expect(estimateTerminalSize(Number.NaN, 400)).toBeNull();
  });
});
