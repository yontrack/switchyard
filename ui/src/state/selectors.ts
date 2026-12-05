import type { Board, CardSummary, StateGroup, Tag, View } from '../core/types';
import { byCreation, groupOf } from '../domain/columns';
import type { AppState } from './reducer';

export function currentBoard(state: AppState): Board | null {
  if (state.selection?.kind !== 'board') return null;
  const id = state.selection.boardId;
  return state.boards.find((b) => b.id === id) ?? null;
}

export function currentView(state: AppState): View | null {
  if (state.selection?.kind !== 'view') return null;
  const id = state.selection.viewId;
  return state.views.find((v) => v.id === id) ?? null;
}

/** Cards of the selected board, active only, in card order (creation time, then id). */
export function boardCards(state: AppState): CardSummary[] {
  if (state.selection?.kind !== 'board') return [];
  const id = state.selection.boardId;
  return Object.values(state.cards)
    .filter((c) => c.boardId === id && c.archivedAt === null)
    .sort(byCreation);
}

/** The cards of one column, narrowed by the active search result. */
export function groupCards(state: AppState, group: StateGroup): CardSummary[] {
  const match = state.matchIds === null ? null : new Set(state.matchIds);
  return boardCards(state).filter(
    (c) => groupOf(c.status.state) === group && (match === null || match.has(c.id)),
  );
}

/** Cards of the column on the board, ignoring the filter (for counts like "2 / 5"). */
export function groupTotal(state: AppState, group: StateGroup): number {
  return boardCards(state).filter((c) => groupOf(c.status.state) === group).length;
}

/** The cards of the selected view, as the core listed them, narrowed by the active search. */
export function viewCardList(state: AppState): CardSummary[] {
  const match = state.matchIds === null ? null : new Set(state.matchIds);
  return state.viewOrder
    .filter((id) => match === null || match.has(id))
    .map((id) => state.cards[id])
    .filter((c): c is CardSummary => c !== undefined);
}

export function openCard(state: AppState): CardSummary | null {
  return state.openCardId ? (state.cards[state.openCardId] ?? null) : null;
}

export function tagsById(tags: readonly Tag[]): Map<string, Tag> {
  return new Map(tags.map((t) => [t.id, t]));
}

/**
 * The column a space shows while a card is open, or null while none is open or the open card's
 * summary is not loaded yet (the reducer fixes the column when it arrives, never a default).
 */
export function focusedGroup(state: AppState): StateGroup | null {
  return state.openCardId === null ? null : state.columnFocus;
}
