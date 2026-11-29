import type {
  Board,
  BoardId,
  CardFilter,
  SessionState,
  Tag,
  TagId,
  View,
  ViewDisplay,
} from '../core/types';
import { STATE_LABEL } from './format';
import type { UiFilter } from './filters';

/** `CardFilter.text` is rejected over 1,000 characters (README.md section 10, errata 32). */
export const FILTER_TEXT_LIMIT = 1_000;
const HOUR_MS = 3_600_000;

/** The board toolbar's filter as a saved view's filter. `boardId` narrows it to one board. */
export function toViewFilter(filter: UiFilter, boardId: BoardId | null): CardFilter {
  const out: CardFilter = {};
  const text = filter.text.trim();
  if (text !== '') out.text = text.slice(0, FILTER_TEXT_LIMIT);
  if (filter.tagIds.length > 0) {
    out.tagIds = [...filter.tagIds];
    out.tagMode = 'any';
  }
  if (filter.states.length > 0) out.states = [...filter.states];
  if (filter.models.length > 0) out.models = [...filter.models];
  if (filter.repositories.length > 0) out.repositories = [...filter.repositories];
  if (boardId !== null) out.boardIds = [boardId];
  return out;
}

/** The editable form of a saved view. Lists of free text are one entry per line. */
export interface ViewDraft {
  name: string;
  display: ViewDisplay;
  text: string;
  tagIds: TagId[];
  tagMode: 'any' | 'all';
  states: SessionState[];
  models: string;
  repositories: string;
  boardIds: BoardId[];
  /** Hours as typed; empty means no limit. */
  endedWithinHours: string;
  includeArchived: boolean;
}

export function draftFromView(name: string, display: ViewDisplay, filter: CardFilter): ViewDraft {
  return {
    name,
    display,
    text: filter.text ?? '',
    tagIds: [...(filter.tagIds ?? [])],
    tagMode: filter.tagMode ?? 'any',
    states: [...(filter.states ?? [])],
    models: (filter.models ?? []).join('\n'),
    repositories: (filter.repositories ?? []).join('\n'),
    boardIds: [...(filter.boardIds ?? [])],
    endedWithinHours:
      filter.endedWithinMs === undefined ? '' : String(filter.endedWithinMs / HOUR_MS),
    includeArchived: filter.includeArchived === true,
  };
}

function lines(value: string): string[] {
  return value
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l !== '');
}

/** The hours field as milliseconds, `undefined` for empty, `null` for an invalid entry. */
export function parseEndedWithin(value: string): number | undefined | null {
  if (value.trim() === '') return undefined;
  const hours = Number(value);
  if (!Number.isFinite(hours) || hours <= 0) return null;
  const ms = Math.round(hours * HOUR_MS);
  return ms >= 1 ? ms : null;
}

/** Only the constraints that are set are sent; an empty list means no constraint. */
export function filterFromDraft(draft: ViewDraft): CardFilter {
  const out: CardFilter = {};
  const text = draft.text.trim();
  if (text !== '') out.text = text.slice(0, FILTER_TEXT_LIMIT);
  if (draft.tagIds.length > 0) {
    out.tagIds = draft.tagIds;
    out.tagMode = draft.tagMode;
  }
  if (draft.states.length > 0) out.states = draft.states;
  const models = lines(draft.models);
  if (models.length > 0) out.models = models;
  const repositories = lines(draft.repositories);
  if (repositories.length > 0) out.repositories = repositories;
  if (draft.boardIds.length > 0) out.boardIds = draft.boardIds;
  const within = parseEndedWithin(draft.endedWithinHours);
  if (typeof within === 'number') out.endedWithinMs = within;
  if (draft.includeArchived) out.includeArchived = true;
  return out;
}

/** One line for the view header: what the filter keeps. */
export function describeFilter(
  filter: CardFilter,
  tags: readonly Tag[],
  boards: readonly Board[],
): string {
  const parts: string[] = [];
  if (filter.text) parts.push(`text "${filter.text}"`);
  if (filter.tagIds && filter.tagIds.length > 0) {
    const names = filter.tagIds.map((id) => tags.find((t) => t.id === id)?.name ?? 'removed tag');
    parts.push(`tags ${filter.tagMode === 'all' ? 'all of' : 'any of'} ${names.join(', ')}`);
  }
  if (filter.states && filter.states.length > 0) {
    parts.push(`states ${filter.states.map((s) => STATE_LABEL[s]).join(', ')}`);
  }
  if (filter.models && filter.models.length > 0) parts.push(`models ${filter.models.join(', ')}`);
  if (filter.repositories && filter.repositories.length > 0) {
    parts.push(`repositories ${filter.repositories.join(', ')}`);
  }
  if (filter.boardIds && filter.boardIds.length > 0) {
    const names = filter.boardIds.map(
      (id) => boards.find((b) => b.id === id)?.name ?? 'other board',
    );
    parts.push(`boards ${names.join(', ')}`);
  }
  if (filter.endedWithinMs !== undefined) {
    parts.push(`ended within ${filter.endedWithinMs / HOUR_MS} h`);
  }
  if (filter.includeArchived) parts.push('including archived');
  return parts.length === 0 ? 'All cards' : parts.join(' · ');
}

/** The custom views, by position. */
export function customViews(views: readonly View[]): View[] {
  return views.filter((v) => !v.builtIn).sort((a, b) => a.position - b.position);
}
