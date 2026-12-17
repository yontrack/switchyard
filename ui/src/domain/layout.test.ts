import { describe, expect, it } from 'vitest';
import cssModule from '../styles.css?raw';
import {
  BOARD_PADDING,
  COLUMN_GAP,
  COLUMN_MIN_WIDTH,
  COLUMN_MIN_WIDTH_WITH_NOTES,
  columnsMinWidth,
  NOTES_COLUMN_MIN_WIDTH,
  clampDrawerWidth,
  drawerMaxWidth,
  DRAWER_MIN_WIDTH,
  PANEL_WIDTH,
  RAIL_WIDTH,
  STRIP_MIN_WIDTH,
} from './layout';

const css: string = cssModule;

/** The declarations of every top-level rule whose selector is exactly `selector`, in order. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const matches = [...css.matchAll(new RegExp(`(?:^|\\n)${escaped} \\{([^}]*)\\}`, 'g'))];
  if (matches.length === 0) throw new Error(`no rule ${selector} in styles.css`);
  return matches.map((m) => m[1] ?? '').join(';');
}

function px(declarations: string, property: string): number {
  const match = new RegExp(`(?:^|[;\\s])${property}:\\s*[^;]*?(\\d+)px`).exec(declarations);
  if (!match?.[1]) throw new Error(`no ${property} in px`);
  return Number(match[1]);
}

describe('the card panel width keeps the single column strip readable (issue #26)', () => {
  it('leaves the strip 300 px beside the expanded panel or the rail', () => {
    // 1280 - 248 (panel) - 300 (strip) - 40 (padding) = 692; with the 56 px rail, 884.
    expect(drawerMaxWidth(1280, false)).toBe(692);
    expect(drawerMaxWidth(1280, true)).toBe(884);
  });

  it('clamps a saved width that is too wide, on load and when the window narrows', () => {
    expect(clampDrawerWidth(920, 1280, false)).toBe(692);
    expect(clampDrawerWidth(920, 1280, true)).toBe(884);
    expect(clampDrawerWidth(920, 1600, false)).toBe(920);
    expect(clampDrawerWidth(920, 1000, false)).toBe(412);
  });

  it('never goes under the card panel least width, even in a narrow window', () => {
    expect(drawerMaxWidth(800, false)).toBe(DRAWER_MIN_WIDTH);
    expect(clampDrawerWidth(100, 1600, false)).toBe(DRAWER_MIN_WIDTH);
  });
});

describe('the space layout in styles.css matches these widths', () => {
  it('uses the panel, rail and strip widths of domain/layout.ts', () => {
    expect(px(rule('.sidebar'), 'flex')).toBe(PANEL_WIDTH);
    expect(px(rule('.sidebar--collapsed'), 'flex')).toBe(RAIL_WIDTH);
    expect(px(rule('.board'), 'min-width')).toBe(STRIP_MIN_WIDTH + BOARD_PADDING);
    expect(rule('.board')).toContain('padding: 18px 20px 0');
  });

  it('fits five fluid columns at 1280 px beside the expanded panel', () => {
    const columns = rule('.columns');
    const track = /grid-template-columns:\s*repeat\(5, minmax\((\d+)px, 1fr\)\)/.exec(columns);
    expect(track).not.toBeNull();
    const min = Number(track?.[1]);
    expect(min).toBeGreaterThanOrEqual(170);
    const gap = px(columns, 'gap');
    expect(5 * min + 4 * gap).toBeLessThanOrEqual(1280 - PANEL_WIDTH - BOARD_PADDING);
    expect(min).toBe(COLUMN_MIN_WIDTH);
    expect(gap).toBe(COLUMN_GAP);
    // Not a fixed width per column any more.
    expect(rule('.column')).not.toMatch(/flex:\s*0 0/);
  });

  it('fits the Notes column and the five columns at 1280 px beside the expanded panel', () => {
    const track =
      /grid-template-columns:\s*minmax\((\d+)px, [\d.]+fr\) repeat\(5, minmax\((\d+)px, 1fr\)\)/.exec(
        rule('.columns--notes'),
      );
    expect(track).not.toBeNull();
    expect(Number(track?.[1])).toBe(NOTES_COLUMN_MIN_WIDTH);
    expect(Number(track?.[2])).toBe(COLUMN_MIN_WIDTH_WITH_NOTES);
    expect(columnsMinWidth(true)).toBeLessThanOrEqual(1280 - PANEL_WIDTH - BOARD_PADDING);
    expect(columnsMinWidth(false)).toBeLessThanOrEqual(1280 - PANEL_WIDTH - BOARD_PADDING);
    // A card is still readable in a column that narrow (the narrow-column rules start at 200 px).
    expect(COLUMN_MIN_WIDTH_WITH_NOTES).toBeGreaterThanOrEqual(140);
  });
});

describe('the flag message in the card panel (issue #26)', () => {
  it('wraps under the title within a set height, beside buttons that give way', () => {
    expect(rule('.drawer__header')).toContain('flex-wrap: wrap');
    expect(rule('.drawer__header > div:first-child')).toMatch(/flex: 1 1 \d+px/);
    expect(rule('.drawer__buttons')).toContain('flex-wrap: wrap');
    const message = rule('.drawer__flag-message');
    expect(message).toContain('min-width: 0');
    expect(message).toMatch(/max-height: [\d.]+em/);
    expect(message).toContain('overflow-y: auto');
  });
});
