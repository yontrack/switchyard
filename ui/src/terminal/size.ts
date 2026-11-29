export interface TerminalSize {
  cols: number;
  rows: number;
}

/** Used only when nothing can be measured (no layout yet). The attach then applies the real size. */
export const FALLBACK_SIZE: TerminalSize = { cols: 120, rows: 32 };

// Cell metrics of the monospace font at 12.5 px, and the pane's padding.
const CELL_WIDTH = 7.6;
const CELL_HEIGHT = 15;
const PAD_X = 16;
const PAD_Y = 8;

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

/**
 * The size a terminal would have in a pane of `width` x `height` CSS pixels, for a launch that
 * happens before any terminal view is mounted. `null` when the pane has no layout.
 */
export function estimateTerminalSize(width: number, height: number): TerminalSize | null {
  if (!(width > 0) || !(height > 0)) return null;
  return {
    cols: clamp(Math.floor((width - PAD_X) / CELL_WIDTH), 20, 400),
    rows: clamp(Math.floor((height - PAD_Y) / CELL_HEIGHT), 5, 200),
  };
}
