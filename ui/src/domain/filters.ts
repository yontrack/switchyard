import type { BoardId, CardFilter, CardSummary, SessionState, TagId } from '../core/types';

/** The filters of a space and of a view. Search itself is the core's `cards_search`. */
export interface UiFilter {
  text: string;
  tagIds: TagId[];
  states: SessionState[];
  models: string[];
  repositories: string[];
  /** true: flagged cards only (`CardFilter.flagged`). */
  flagged: boolean;
  /** true: favourite cards only (`CardFilter.favourite`). */
  favourite: boolean;
}

export const EMPTY_FILTER: UiFilter = {
  text: '',
  tagIds: [],
  states: [],
  models: [],
  repositories: [],
  flagged: false,
  favourite: false,
};

export function isFilterActive(filter: UiFilter): boolean {
  return (
    filter.text.trim() !== '' ||
    filter.tagIds.length > 0 ||
    filter.states.length > 0 ||
    filter.models.length > 0 ||
    filter.repositories.length > 0 ||
    filter.flagged ||
    filter.favourite
  );
}

/**
 * The `CardFilter` to send to `cards_search`, or null when nothing is filtered. `boardIds` is
 * the space, or in a view the spaces of the shared filter (empty: every space).
 */
export function toCardFilter(filter: UiFilter, boardIds: BoardId[]): CardFilter | null {
  if (!isFilterActive(filter)) return null;
  const out: CardFilter = { tagMode: 'any' };
  if (boardIds.length > 0) out.boardIds = boardIds;
  if (filter.text.trim() !== '') out.text = filter.text.trim();
  if (filter.tagIds.length > 0) out.tagIds = filter.tagIds;
  if (filter.states.length > 0) out.states = filter.states;
  if (filter.models.length > 0) out.models = filter.models;
  if (filter.repositories.length > 0) out.repositories = filter.repositories;
  if (filter.flagged) out.flagged = true;
  if (filter.favourite) out.favourite = true;
  return out;
}

export function toggle<T>(list: readonly T[], value: T): T[] {
  return list.includes(value) ? list.filter((v) => v !== value) : [...list, value];
}

/** Distinct model ids on a set of cards, for the model filter. */
export function distinctModels(cards: readonly CardSummary[]): string[] {
  const set = new Set<string>();
  for (const c of cards) {
    const id = c.resolvedModel?.id ?? c.model;
    if (id) set.add(id);
  }
  return [...set].sort((a, b) => a.localeCompare(b));
}

export function distinctRepositories(cards: readonly CardSummary[]): string[] {
  const set = new Set<string>();
  for (const c of cards) for (const p of c.repositoryPaths) set.add(p);
  return [...set].sort((a, b) => a.localeCompare(b));
}
