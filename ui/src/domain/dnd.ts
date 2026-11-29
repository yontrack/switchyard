import type { CardId, ColumnId } from '../core/types';

export interface DropTarget {
  toColumnId: ColumnId;
  /** Position among the destination column's cards after removal of the moved card (commands.md 4.4). */
  toIndex: number;
}

/**
 * Where a dropped card goes. `columns` maps each column to its visible card ids in order.
 * `overId` is a card or a column id; `belowOver` says the dragged card's centre is under the
 * centre of the card it is over (used only when crossing columns).
 */
export function computeDrop(
  columns: ReadonlyMap<ColumnId, readonly CardId[]>,
  activeId: CardId,
  overId: string,
  belowOver: boolean,
): DropTarget | null {
  if (activeId === overId) return null;
  let sourceColumn: ColumnId | null = null;
  for (const [columnId, ids] of columns) {
    if (ids.includes(activeId)) sourceColumn = columnId;
  }
  if (sourceColumn === null) return null;

  const overColumn = columns.has(overId) ? overId : null;
  if (overColumn !== null) {
    const dest = (columns.get(overColumn) ?? []).filter((id) => id !== activeId);
    return { toColumnId: overColumn, toIndex: dest.length };
  }
  let targetColumn: ColumnId | null = null;
  for (const [columnId, ids] of columns) {
    if (ids.includes(overId)) targetColumn = columnId;
  }
  if (targetColumn === null) return null;
  const original = columns.get(targetColumn) ?? [];
  const overIndex = original.indexOf(overId);
  if (targetColumn === sourceColumn) {
    // Same column: the card takes the place of the one it is dropped on (array move).
    return { toColumnId: targetColumn, toIndex: overIndex };
  }
  return { toColumnId: targetColumn, toIndex: overIndex + (belowOver ? 1 : 0) };
}
