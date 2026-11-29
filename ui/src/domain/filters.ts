import type { BoardId, CardFilter, CardSummary, SessionState, TagId } from '../core/types';

/** The board toolbar's filters. Search itself is the core's `cards_search`. */
export interface UiFilter {
  text: string;
  tagIds: TagId[];
  states: SessionState[];
  models: string[];
  repositories: string[];
}

export const EMPTY_FILTER: UiFilter = {
  text: '',
  tagIds: [],
  states: [],
  models: [],
  repositories: [],
};

export function isFilterActive(filter: UiFilter): boolean {
  return (
    filter.text.trim() !== '' ||
    filter.tagIds.length > 0 ||
    filter.states.length > 0 ||
    filter.models.length > 0 ||
    filter.repositories.length > 0
  );
}

/** The `CardFilter` to send to `cards_search`, or null when nothing is filtered. */
export function toCardFilter(filter: UiFilter, boardId: BoardId): CardFilter | null {
  if (!isFilterActive(filter)) return null;
  const out: CardFilter = { boardIds: [boardId], tagMode: 'any' };
  if (filter.text.trim() !== '') out.text = filter.text.trim();
  if (filter.tagIds.length > 0) out.tagIds = filter.tagIds;
  if (filter.states.length > 0) out.states = filter.states;
  if (filter.models.length > 0) out.models = filter.models;
  if (filter.repositories.length > 0) out.repositories = filter.repositories;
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

/** Group cards of a `boardByState` view, in the contract's state order, skipping empty groups. */
export function groupByState(
  cards: readonly CardSummary[],
  order: readonly SessionState[],
): { state: SessionState; cards: CardSummary[] }[] {
  return order
    .map((state) => ({ state, cards: cards.filter((c) => c.status.state === state) }))
    .filter((g) => g.cards.length > 0);
}
