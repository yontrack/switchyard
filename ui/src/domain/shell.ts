import type { CardId, SessionState } from '../core/types';

/** The states in which a shell can be started (commands.md 4.20): Working and Needs me. */
const ACTIVE_STATES: readonly SessionState[] = [
  'starting',
  'running',
  'needsPermission',
  'waitingForMe',
  'stuck',
  'failed',
];

export function canOpenShell(state: SessionState): boolean {
  return ACTIVE_STATES.includes(state);
}

export const SHELL_HEIGHT_KEY = 'switchyard.shellHeight';
export const SHELL_DEFAULT_HEIGHT = 240;
export const SHELL_MIN_HEIGHT = 96;
/** The session terminal keeps at least this much of the drawer. */
export const SHELL_MAX_SHARE = 0.7;

export function loadShellHeight(): number {
  try {
    const raw = Number(window.localStorage.getItem(SHELL_HEIGHT_KEY));
    return Number.isFinite(raw) && raw >= SHELL_MIN_HEIGHT ? raw : SHELL_DEFAULT_HEIGHT;
  } catch {
    return SHELL_DEFAULT_HEIGHT;
  }
}

export function saveShellHeight(height: number): void {
  try {
    window.localStorage.setItem(SHELL_HEIGHT_KEY, String(Math.round(height)));
  } catch {
    // Not remembered.
  }
}

/** The height the pane shows: the saved one kept between the minimum and 70% of the drawer. */
export function clampShellHeight(height: number, drawerHeight: number): number {
  const max = drawerHeight > 0 ? Math.floor(drawerHeight * SHELL_MAX_SHARE) : Infinity;
  return Math.max(Math.min(height, Math.max(max, SHELL_MIN_HEIGHT)), SHELL_MIN_HEIGHT);
}

/**
 * The sentence a confirmation adds when shells would end with it (commands.md 4.20, Ending):
 * `oneCard` for the confirmation of a single card, else the count.
 */
export function shellWarning(count: number, oneCard: boolean): string {
  if (count <= 0) return '';
  if (oneCard) return 'Its shell will be closed.';
  return count === 1 ? '1 shell will be closed.' : `${count} shells will be closed.`;
}

/** How many of the cards have a running shell. */
export function shellsAmong(
  shells: Readonly<Record<CardId, unknown>>,
  cardIds: readonly CardId[],
): number {
  return new Set(cardIds).size === 0
    ? 0
    : [...new Set(cardIds)].filter((id) => shells[id] !== undefined).length;
}

/** The text of the confirmation of a busy shell (commands.md 4.20, `closeBusyShell`). */
export const CLOSE_BUSY_SHELL_MESSAGE = 'A command is running in this shell. Close it anyway?';
