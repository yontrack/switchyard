/**
 * Widths of the main window's parts, in CSS pixels (styles.css uses the same figures): the left
 * panel, expanded or collapsed to a rail, the space or view next to the card panel, and the card
 * panel itself.
 */
export const PANEL_WIDTH = 248;
export const RAIL_WIDTH = 56;
/** The least width of the single column strip while a card is open (issue #26). */
export const STRIP_MIN_WIDTH = 300;
/** The space's horizontal padding around the strip (`.board`). */
export const BOARD_PADDING = 40;
export const DRAWER_MIN_WIDTH = 380;

/**
 * The widest the card panel may be in a window this wide: what leaves the strip its least
 * width beside the left panel, and never less than the card panel's own least width.
 */
export function drawerMaxWidth(windowWidth: number, panelCollapsed: boolean): number {
  const panel = panelCollapsed ? RAIL_WIDTH : PANEL_WIDTH;
  return Math.max(DRAWER_MIN_WIDTH, windowWidth - panel - STRIP_MIN_WIDTH - BOARD_PADDING);
}

/** A card panel width kept between its least width and `drawerMaxWidth`. */
export function clampDrawerWidth(
  width: number,
  windowWidth: number,
  panelCollapsed: boolean,
): number {
  return Math.min(
    drawerMaxWidth(windowWidth, panelCollapsed),
    Math.max(DRAWER_MIN_WIDTH, Math.round(width)),
  );
}
