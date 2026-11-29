import type { CardDetail, CardFilter, SessionState } from '../types';

/** commands.md section 3: order of cards in a view. */
const STATE_RANK: Record<SessionState, number> = {
  needsPermission: 0,
  stuck: 1,
  failed: 2,
  waitingForMe: 3,
  running: 4,
  starting: 5,
  ended: 6,
  draft: 7,
};

export function viewOrderCompare(a: CardDetail, b: CardDetail): number {
  const byState = STATE_RANK[a.status.state] - STATE_RANK[b.status.state];
  if (byState !== 0) return byState;
  return b.status.since - a.status.since;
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
    if (state !== 'ended' && state !== 'failed') return false;
    if (now - card.status.since > filter.endedWithinMs) return false;
  }
  return true;
}
