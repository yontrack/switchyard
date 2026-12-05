import type { BoardRepository, RepositoryId } from '../core/types';

/** The folder name of a path: what is shown when a repository has no display name. */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/** The display name, else the folder name (commands.md 4.2). */
export function repositoryLabel(repo: { displayName: string | null; path: string }): string {
  const name = repo.displayName?.trim() ?? '';
  return name === '' ? folderName(repo.path) : name;
}

/**
 * Rule 8 of issue #4 (commands.md 4.4): the card's primary directory is the space's primary
 * repository if it is checked, else the first checked repository in board order.
 */
export function primaryOfSelection(
  repositories: readonly BoardRepository[],
  checked: ReadonlySet<RepositoryId>,
): BoardRepository | null {
  const selected = repositories.filter((r) => checked.has(r.id));
  return selected.find((r) => r.primary) ?? selected[0] ?? null;
}

/**
 * The index a drag-and-drop or a move button gives `board_repository_reorder`: the position the
 * repository takes in the list once it is removed from its old place (the core's `toIndex`).
 * `null` when nothing moves.
 */
export function reorderTarget(
  ids: readonly RepositoryId[],
  activeId: RepositoryId,
  overId: RepositoryId,
): number | null {
  const from = ids.indexOf(activeId);
  const to = ids.indexOf(overId);
  if (from < 0 || to < 0 || from === to) return null;
  return to;
}
