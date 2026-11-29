import type { CardId, ColumnId } from '../core/types';

export interface DropTarget {
  toColumnId: ColumnId;
  /**
   * Position among all non-archived cards of the destination column, after removal of the moved
   * card (commands.md 4.4). Hidden cards (a filter or search is active) count.
   */
  toIndex: number;
}

type ColumnMap = ReadonlyMap<ColumnId, readonly CardId[]>;

/**
 * Where a dropped card goes. `columns` maps each column to its visible card ids in order;
 * `full` maps each column to all its non-archived card ids in order (default: the same as
 * `columns`, when nothing is filtered). `overId` is a card or a column id; `belowOver` says the
 * dragged card's centre is under the centre of the card it is over (used only when crossing
 * columns).
 *
 * The index is placed relative to the card the user dropped on, a neighbour that is visible, so
 * a filter never shifts the card past cards that are hidden.
 */
export function computeDrop(
  columns: ColumnMap,
  activeId: CardId,
  overId: string,
  belowOver: boolean,
  full: ColumnMap = columns,
): DropTarget | null {
  if (activeId === overId) return null;
  const columnOf = (map: ColumnMap, cardId: string): ColumnId | null => {
    for (const [columnId, ids] of map) if (ids.includes(cardId)) return columnId;
    return null;
  };
  const sourceColumn = columnOf(columns, activeId);
  if (sourceColumn === null) return null;
  const withoutActive = (columnId: ColumnId): CardId[] =>
    (full.get(columnId) ?? columns.get(columnId) ?? []).filter((id) => id !== activeId);

  if (columns.has(overId)) {
    // Dropped on the column itself: the end of the column, hidden cards included.
    return { toColumnId: overId, toIndex: withoutActive(overId).length };
  }
  const targetColumn = columnOf(columns, overId);
  if (targetColumn === null) return null;
  const dest = withoutActive(targetColumn);
  const overIndex = dest.indexOf(overId);
  if (overIndex < 0) return null;
  if (targetColumn === sourceColumn) {
    // Same column: the card takes the place of the one it is dropped on (an array move): it
    // lands after that card when it came from above it, and before it when it came from below.
    const visible = columns.get(targetColumn) ?? [];
    const movesDown = visible.indexOf(activeId) < visible.indexOf(overId);
    return { toColumnId: targetColumn, toIndex: overIndex + (movesDown ? 1 : 0) };
  }
  return { toColumnId: targetColumn, toIndex: overIndex + (belowOver ? 1 : 0) };
}
