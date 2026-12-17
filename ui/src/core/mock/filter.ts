import type { CardDetail, CardFilter } from '../types';

/** commands.md section 3, card order: creation time, oldest first, then id. */
export function cardOrderCompare(a: CardDetail, b: CardDetail): number {
  return a.createdAt - b.createdAt || a.id.localeCompare(b.id);
}

/** `CardFilter` semantics of commands.md section 3. */
export function matchesFilter(
  card: CardDetail,
  boardArchived: boolean,
  filter: CardFilter,
  now: number,
): boolean {
  const archived = card.archivedAt !== null || boardArchived;
  if (archived && filter.includeArchived !== true) return false;
  if (filter.boardIds && filter.boardIds.length > 0 && !filter.boardIds.includes(card.boardId)) {
    return false;
  }
  if (filter.text !== undefined && filter.text.trim() !== '') {
    const needle = filter.text.trim().toLowerCase();
    const hay = `${card.title}\n${card.draftPrompt}`.toLowerCase();
    if (!hay.includes(needle)) return false;
  }
  if (filter.tagIds && filter.tagIds.length > 0) {
    const wanted = filter.tagIds;
    const ok =
      filter.tagMode === 'all'
        ? wanted.every((t) => card.tagIds.includes(t))
        : wanted.some((t) => card.tagIds.includes(t));
    if (!ok) return false;
  }
  if (filter.states && filter.states.length > 0 && !filter.states.includes(card.status.state)) {
    return false;
  }
  if (filter.models && filter.models.length > 0) {
    const wanted = filter.models.map((m) => m.toLowerCase());
    const have = [card.model, card.resolvedModel?.id]
      .filter((m): m is string => m !== null && m !== undefined)
      .map((m) => m.toLowerCase());
    if (!have.some((m) => wanted.includes(m))) return false;
  }
  if (filter.repositories && filter.repositories.length > 0) {
    if (!card.repositoryPaths.some((p) => filter.repositories?.includes(p))) return false;
  }
  if (filter.endedWithinMs !== undefined) {
    const state = card.status.state;
    if (state !== 'ended' && state !== 'stopped' && state !== 'failed') return false;
    if (now - card.status.since > filter.endedWithinMs) return false;
  }
  if (filter.flagged !== undefined && card.flagged !== filter.flagged) return false;
  if (filter.favourite !== undefined && card.favourite !== filter.favourite) return false;
  return true;
}
