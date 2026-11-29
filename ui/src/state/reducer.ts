import { EMPTY_FILTER, type UiFilter } from '../domain/filters';
import type {
  AgentInfo,
  AppSnapshot,
  Board,
  BoardId,
  BoardView,
  CardId,
  CardNoticesEvent,
  CardStatusEvent,
  CardSummary,
  Column,
  ColumnId,
  NotificationEvent,
  QuitRequestedEvent,
  SessionExitedEvent,
  SessionMetadata,
  SessionMetadataEvent,
  Settings,
  Tag,
  View,
  ViewId,
} from '../core/types';

export type Selection =
  { kind: 'board'; boardId: BoardId } | { kind: 'view'; viewId: ViewId } | null;

export interface Toast {
  id: number;
  kind: 'notification' | 'error';
  cardId: CardId | null;
  title: string;
  body: string;
}

export interface AppState {
  ready: boolean;
  /** Events with `seq <= seqFloor` are already in the snapshot (events.md section 2). */
  seqFloor: number;
  boards: Board[];
  views: View[];
  tags: Tag[];
  settings: Settings | null;
  agents: AgentInfo[];
  selection: Selection;
  columns: Column[];
  cards: Record<CardId, CardSummary>;
  /** Card order of the selected view, as returned by the core. */
  viewOrder: CardId[];
  /** Highest seq seen per card, from `liveSeq` of a read or `seq` of a status event. */
  cardSeq: Record<CardId, number>;
  metadata: Record<CardId, SessionMetadata>;
  openCardId: CardId | null;
  filter: UiFilter;
  /** `cards_search` result for the active filter, or null when no filter is active. */
  matchIds: CardId[] | null;
  /** Bumped by every `sy:data-changed`, so open detail panes refetch. */
  dataVersion: number;
  toasts: Toast[];
  nextToastId: number;
  quitRequest: QuitRequestedEvent | null;
}

export const initialState: AppState = {
  ready: false,
  seqFloor: 0,
  boards: [],
  views: [],
  tags: [],
  settings: null,
  agents: [],
  selection: null,
  columns: [],
  cards: {},
  viewOrder: [],
  cardSeq: {},
  metadata: {},
  openCardId: null,
  filter: EMPTY_FILTER,
  matchIds: null,
  dataVersion: 0,
  toasts: [],
  nextToastId: 1,
  quitRequest: null,
};

export type Action =
  | { type: 'snapshot'; snapshot: AppSnapshot }
  | { type: 'boardsLoaded'; boards: Board[] }
  | { type: 'viewsLoaded'; views: View[] }
  | { type: 'tagsLoaded'; tags: Tag[] }
  | { type: 'settingsLoaded'; settings: Settings }
  | { type: 'boardLoaded'; view: BoardView }
  | { type: 'viewLoaded'; cards: CardSummary[] }
  | { type: 'select'; selection: Selection }
  | { type: 'openCard'; cardId: CardId | null }
  | { type: 'setFilter'; filter: UiFilter }
  | { type: 'matches'; ids: CardId[] | null }
  | { type: 'cardRead'; card: CardSummary }
  | { type: 'cardRemoved'; cardId: CardId }
  | { type: 'moveLocal'; cardId: CardId; toColumnId: ColumnId; toIndex: number }
  | { type: 'cardStatus'; event: CardStatusEvent }
  | { type: 'cardNotices'; event: CardNoticesEvent }
  | { type: 'sessionMetadata'; event: SessionMetadataEvent }
  | { type: 'sessionExited'; event: SessionExitedEvent }
  | { type: 'notification'; event: NotificationEvent }
  | { type: 'dataChanged' }
  | { type: 'quitRequested'; event: QuitRequestedEvent }
  | { type: 'quitDismissed' }
  | { type: 'error'; message: string }
  | { type: 'dismissToast'; id: number };

/**
 * UI rule (events.md section 2): an incoming card DTO's status and notices apply only if its
 * `liveSeq` is at least the one we have; every other field comes from the latest read.
 */
export function mergeCardRead(
  existing: CardSummary | undefined,
  incoming: CardSummary,
  have: number,
): CardSummary {
  if (!existing || incoming.liveSeq >= have) return incoming;
  return {
    ...incoming,
    status: existing.status,
    notices: existing.notices,
    liveSeq: existing.liveSeq,
    resumable: existing.resumable,
    restartable: existing.restartable,
  };
}

function withCard(state: AppState, card: CardSummary): AppState {
  const have = state.cardSeq[card.id] ?? 0;
  const merged = mergeCardRead(state.cards[card.id], card, have);
  return {
    ...state,
    cards: { ...state.cards, [card.id]: merged },
    cardSeq: { ...state.cardSeq, [card.id]: Math.max(have, card.liveSeq) },
  };
}

function renumber(cards: Record<CardId, CardSummary>, columnId: ColumnId, ids: CardId[]) {
  const next = { ...cards };
  ids.forEach((id, index) => {
    const c = next[id];
    if (c) next[id] = { ...c, columnId, position: index };
  });
  return next;
}

export function reducer(state: AppState, action: Action): AppState {
  switch (action.type) {
    case 'snapshot': {
      const s = action.snapshot;
      return {
        ...state,
        ready: true,
        seqFloor: s.seq,
        boards: s.boards,
        views: s.views,
        tags: s.tags,
        settings: s.settings,
        agents: s.agents,
      };
    }
    case 'boardsLoaded':
      return { ...state, boards: action.boards };
    case 'viewsLoaded':
      return { ...state, views: action.views };
    case 'tagsLoaded':
      return { ...state, tags: action.tags };
    case 'settingsLoaded':
      return { ...state, settings: action.settings };
    case 'boardLoaded': {
      const { board, columns, cards } = action.view;
      if (state.selection?.kind !== 'board' || state.selection.boardId !== board.id) return state;
      // Cards of other boards stay (the open card, a view). This board's cards that are not in the
      // read are gone, but those that are keep their state so that `mergeCardRead` can refuse an
      // older read (events.md section 2: whichever has the higher sequence wins).
      const present = new Set(cards.map((c) => c.id));
      const keep: Record<CardId, CardSummary> = {};
      for (const [id, c] of Object.entries(state.cards)) {
        if (c.boardId !== board.id || present.has(id)) keep[id] = c;
      }
      let next: AppState = { ...state, columns, cards: keep };
      for (const card of cards) next = withCard(next, card);
      return next;
    }
    case 'viewLoaded': {
      if (state.selection?.kind !== 'view') return state;
      let next: AppState = { ...state, viewOrder: action.cards.map((c) => c.id) };
      for (const card of action.cards) next = withCard(next, card);
      return next;
    }
    case 'select':
      return { ...state, selection: action.selection, columns: [], matchIds: null, viewOrder: [] };
    case 'openCard':
      return { ...state, openCardId: action.cardId };
    case 'setFilter':
      return { ...state, filter: action.filter };
    case 'matches':
      return { ...state, matchIds: action.ids };
    case 'cardRead':
      return withCard(state, action.card);
    case 'cardRemoved': {
      const cards = Object.fromEntries(
        Object.entries(state.cards).filter(([id]) => id !== action.cardId),
      );
      return {
        ...state,
        cards,
        viewOrder: state.viewOrder.filter((id) => id !== action.cardId),
        openCardId: state.openCardId === action.cardId ? null : state.openCardId,
      };
    }
    case 'moveLocal': {
      const card = state.cards[action.cardId];
      if (!card) return state;
      const inColumn = (columnId: ColumnId) =>
        Object.values(state.cards)
          .filter((c) => c.columnId === columnId && c.id !== card.id && c.archivedAt === null)
          .sort((a, b) => a.position - b.position)
          .map((c) => c.id);
      const source = inColumn(card.columnId);
      const dest = action.toColumnId === card.columnId ? source : inColumn(action.toColumnId);
      dest.splice(Math.min(Math.max(action.toIndex, 0), dest.length), 0, card.id);
      let cards = renumber(state.cards, card.columnId, source);
      cards = renumber(cards, action.toColumnId, dest);
      return { ...state, cards };
    }
    case 'cardStatus': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card || e.seq <= (state.cardSeq[e.cardId] ?? 0)) return state;
      return {
        ...state,
        cards: { ...state.cards, [e.cardId]: { ...card, status: e.status, liveSeq: e.seq } },
        cardSeq: { ...state.cardSeq, [e.cardId]: e.seq },
      };
    }
    case 'cardNotices': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card || e.seq <= (state.cardSeq[e.cardId] ?? 0)) return state;
      return {
        ...state,
        cards: { ...state.cards, [e.cardId]: { ...card, notices: e.notices, liveSeq: e.seq } },
        cardSeq: { ...state.cardSeq, [e.cardId]: e.seq },
      };
    }
    case 'sessionMetadata': {
      const { metadata, seq } = action.event;
      if (seq <= state.seqFloor) return state;
      const card = state.cards[metadata.cardId];
      const cards = card
        ? {
            ...state.cards,
            [card.id]: {
              ...card,
              resolvedModel: metadata.model ?? card.resolvedModel,
              costUsd: metadata.cost ? metadata.cost.usd : card.costUsd,
            },
          }
        : state.cards;
      return { ...state, cards, metadata: { ...state.metadata, [metadata.cardId]: metadata } };
    }
    case 'sessionExited': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card) return state;
      return {
        ...state,
        cards: {
          ...state.cards,
          [card.id]: { ...card, resumable: e.resumable, restartable: e.restartable },
        },
      };
    }
    case 'notification': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      return pushToast(state, {
        kind: 'notification',
        cardId: e.cardId,
        title: e.title,
        body: e.body,
      });
    }
    case 'dataChanged':
      return { ...state, dataVersion: state.dataVersion + 1 };
    case 'quitRequested':
      return { ...state, quitRequest: action.event };
    case 'quitDismissed':
      return { ...state, quitRequest: null };
    case 'error':
      return pushToast(state, {
        kind: 'error',
        cardId: null,
        title: 'Error',
        body: action.message,
      });
    case 'dismissToast':
      return { ...state, toasts: state.toasts.filter((t) => t.id !== action.id) };
  }
}

function pushToast(state: AppState, toast: Omit<Toast, 'id'>): AppState {
  const toasts = [...state.toasts, { ...toast, id: state.nextToastId }].slice(-5);
  return { ...state, toasts, nextToastId: state.nextToastId + 1 };
}
