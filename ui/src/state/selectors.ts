import type { Board, CardSummary, Column, ColumnId, Tag, View } from '../core/types';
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

/** Cards of the selected board, active only. */
export function boardCards(state: AppState): CardSummary[] {
  if (state.selection?.kind !== 'board') return [];
  const id = state.selection.boardId;
  return Object.values(state.cards).filter((c) => c.boardId === id && c.archivedAt === null);
}

/** The cards of one column, by position, narrowed by the active search result. */
export function columnCards(state: AppState, columnId: ColumnId): CardSummary[] {
  const match = state.matchIds === null ? null : new Set(state.matchIds);
  return boardCards(state)
    .filter((c) => c.columnId === columnId && (match === null || match.has(c.id)))
    .sort((a, b) => a.position - b.position);
}

export function viewCardList(state: AppState): CardSummary[] {
  return state.viewOrder
    .map((id) => state.cards[id])
    .filter((c): c is CardSummary => c !== undefined);
}

export function openCard(state: AppState): CardSummary | null {
  return state.openCardId ? (state.cards[state.openCardId] ?? null) : null;
}

export function tagsById(tags: readonly Tag[]): Map<string, Tag> {
  return new Map(tags.map((t) => [t.id, t]));
}

export function visibleColumns(state: AppState): Column[] {
  return [...state.columns].sort((a, b) => a.position - b.position);
}

/** Cards that exist on the board for a column, ignoring the filter (for counts like "2 of 5"). */
export function columnTotal(state: AppState, columnId: ColumnId): number {
  return boardCards(state).filter((c) => c.columnId === columnId).length;
}
