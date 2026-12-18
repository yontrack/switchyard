import { NOTICE_TEXT } from '../domain/format';
import { EMPTY_FILTER, type UiFilter } from '../domain/filters';
import { groupOf, neighbourGroup } from '../domain/columns';
import type {
  AgentInfo,
  AppSnapshot,
  Board,
  BoardId,
  BoardView,
  CardId,
  CardNotice,
  CardNoticesEvent,
  CardRemoteControlEvent,
  RemoteControlStatus,
  CardStatusEvent,
  StartupDialog,
  CardSummary,
  NotificationEvent,
  QuitRequestedEvent,
  SessionExitedEvent,
  SessionMetadata,
  SessionMetadataEvent,
  SessionStatus,
  ShellEvent,
  ShellInfo,
  Settings,
  SettingsPatch,
  StateGroup,
  ClaudeProfile,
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
  /** A button that undoes what the toast reports; the toast goes away when it is pressed. */
  action?: ToastAction;
}

export interface ToastAction {
  label: string;
  run: () => void;
}

/**
 * Live events that arrived for a card the UI has not read yet (its board is still loading). A
 * read that is older than them must not win when it arrives (events.md section 2).
 */
export interface UnseenLive {
  status?: { value: SessionStatus; seq: number };
  notices?: { value: CardNotice[]; seq: number };
  remoteControl?: { value: RemoteControlStatus; seq: number };
  exited?: { resumable: boolean; restartable: boolean; seq: number };
}

export interface AppState {
  ready: boolean;
  /** Events with `seq <= seqFloor` are already in the snapshot (events.md section 2). */
  seqFloor: number;
  boards: Board[];
  views: View[];
  tags: Tag[];
  settings: Settings | null;
  /** By name; the built-in Default is not listed (commands.md 4.14). */
  claudeProfiles: ClaudeProfile[];
  agents: AgentInfo[];
  selection: Selection;
  cards: Record<CardId, CardSummary>;
  /** Card order of the selected view, as returned by the core. */
  viewOrder: CardId[];
  /** Highest seq seen per card, from `liveSeq` of a read or `seq` of a status event. */
  cardSeq: Record<CardId, number>;
  metadata: Record<CardId, SessionMetadata>;
  unseen: Record<CardId, UnseenLive>;
  openCardId: CardId | null;
  /**
   * The one column a space shows while a card is open: the open card's column when it opened,
   * and it does not follow the card afterwards (issue #26). Null while no card is open, and
   * while the open card's summary is not loaded yet: it is fixed when the summary arrives.
   */
  columnFocus: StateGroup | null;
  /** The recent flag messages, most recent first (commands.md 4.16). */
  flagMessages: string[];
  filter: UiFilter;
  /** `cards_search` result for the active filter, or null when no filter is active. */
  matchIds: CardId[] | null;
  /** Bumped by every `sy:data-changed`, so open detail panes refetch. */
  dataVersion: number;
  /** The card a note just became: shown highlighted for a moment (commands.md 4.19). */
  highlightCardId: CardId | null;
  toasts: Toast[];
  nextToastId: number;
  quitRequest: QuitRequestedEvent | null;
  /** Sessions keeping the computer awake (Settings.keepAwake); 0 while it is off. */
  keepAwakeSessions: number;
  /** The start-up scene's dialog, until the component that shows it has opened it. */
  startupDialog: StartupDialog | null;
  /** The running shells of cards (commands.md 4.20): `shells_list`, then `sy:shell`. */
  shells: Record<CardId, ShellInfo>;
  /**
   * Whether a card's shell pane is shown, for this run only. A running shell with no entry is
   * shown; an entry goes with its shell.
   */
  shellShown: Record<CardId, boolean>;
  /** The card whose shell should take the keyboard focus as soon as its pane is on screen. */
  shellFocus: CardId | null;
}

export const initialState: AppState = {
  ready: false,
  seqFloor: 0,
  boards: [],
  views: [],
  tags: [],
  settings: null,
  claudeProfiles: [],
  agents: [],
  selection: null,
  cards: {},
  viewOrder: [],
  cardSeq: {},
  metadata: {},
  unseen: {},
  openCardId: null,
  columnFocus: null,
  flagMessages: [],
  filter: EMPTY_FILTER,
  matchIds: null,
  dataVersion: 0,
  highlightCardId: null,
  toasts: [],
  nextToastId: 1,
  quitRequest: null,
  keepAwakeSessions: 0,
  startupDialog: null,
  shells: {},
  shellShown: {},
  shellFocus: null,
};

export type Action =
  | { type: 'snapshot'; snapshot: AppSnapshot }
  | { type: 'boardsLoaded'; boards: Board[] }
  | { type: 'viewsLoaded'; views: View[] }
  | { type: 'tagsLoaded'; tags: Tag[] }
  | { type: 'settingsLoaded'; settings: Settings }
  | { type: 'settingsPatched'; patch: SettingsPatch }
  | { type: 'flagMessagesLoaded'; messages: string[] }
  | { type: 'switchColumn'; delta: -1 | 1 }
  | { type: 'setColumnFocus'; group: StateGroup }
  | { type: 'claudeProfilesLoaded'; profiles: ClaudeProfile[] }
  | { type: 'boardLoaded'; view: BoardView }
  | { type: 'viewLoaded'; viewId: ViewId; cards: CardSummary[] }
  | { type: 'select'; selection: Selection }
  | { type: 'openCard'; cardId: CardId | null }
  | { type: 'setFilter'; filter: UiFilter }
  | { type: 'matches'; ids: CardId[] | null }
  | { type: 'cardRead'; card: CardSummary }
  | { type: 'cardRemoved'; cardId: CardId }
  | { type: 'cardStatus'; event: CardStatusEvent }
  | { type: 'cardNotices'; event: CardNoticesEvent }
  | { type: 'cardRemoteControl'; event: CardRemoteControlEvent }
  | { type: 'sessionMetadata'; event: SessionMetadataEvent }
  | { type: 'sessionExited'; event: SessionExitedEvent }
  | { type: 'notification'; event: NotificationEvent }
  | { type: 'dataChanged' }
  | { type: 'quitRequested'; event: QuitRequestedEvent }
  | { type: 'keepAwake'; sessions: number }
  /** `shells_list`: `skip` holds the cards a `sy:shell` event already settled while it ran. */
  | { type: 'shellsLoaded'; shells: ShellInfo[]; skip: ReadonlySet<CardId> }
  | { type: 'shell'; event: ShellEvent }
  | { type: 'shellShown'; cardId: CardId; shown: boolean }
  | { type: 'shellFocus'; cardId: CardId | null }
  | { type: 'startupDialogShown' }
  | { type: 'quitDismissed' }
  | { type: 'error'; message: string }
  | { type: 'info'; title: string; message: string; action?: ToastAction }
  | { type: 'highlightCard'; cardId: CardId | null }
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
    remoteControl: existing.remoteControl,
    liveSeq: existing.liveSeq,
    resumable: existing.resumable,
    restartable: existing.restartable,
  };
}

function withCard(state: AppState, card: CardSummary): AppState {
  const have = state.cardSeq[card.id] ?? 0;
  const existing = state.cards[card.id];
  let merged = mergeCardRead(existing, card, have);
  let seq = Math.max(have, card.liveSeq);
  let unseen = state.unseen;
  const pending = unseen[card.id];
  if (pending) {
    // Events that came in before this card was known: those newer than the read win.
    if (!existing) {
      if (pending.status && pending.status.seq > card.liveSeq) {
        merged = { ...merged, status: pending.status.value };
        seq = Math.max(seq, pending.status.seq);
      }
      if (pending.notices && pending.notices.seq > card.liveSeq) {
        merged = { ...merged, notices: pending.notices.value };
        seq = Math.max(seq, pending.notices.seq);
      }
      if (pending.remoteControl && pending.remoteControl.seq > card.liveSeq) {
        merged = { ...merged, remoteControl: pending.remoteControl.value };
        seq = Math.max(seq, pending.remoteControl.seq);
      }
      if (pending.exited && pending.exited.seq > card.liveSeq) {
        merged = {
          ...merged,
          resumable: pending.exited.resumable,
          restartable: pending.exited.restartable,
        };
      }
      merged = { ...merged, liveSeq: seq };
    }
    unseen = Object.fromEntries(Object.entries(unseen).filter(([id]) => id !== card.id));
  }
  return {
    ...state,
    unseen,
    cards: { ...state.cards, [card.id]: merged },
    cardSeq: { ...state.cardSeq, [card.id]: seq },
  };
}

function remember(state: AppState, cardId: CardId, part: UnseenLive): AppState {
  return { ...state, unseen: { ...state.unseen, [cardId]: { ...state.unseen[cardId], ...part } } };
}

export function reducer(state: AppState, action: Action): AppState {
  return fixColumnFocus(reduceMain(state, action));
}

/**
 * A card opened before its summary was known (a notification, the start-up card, a read still
 * on its way) gets its column as soon as the summary is there; afterwards the column stays.
 */
function fixColumnFocus(state: AppState): AppState {
  if (state.openCardId === null || state.columnFocus !== null) return state;
  const open = state.cards[state.openCardId];
  return open ? { ...state, columnFocus: groupOf(open.status.state) } : state;
}

function reduceMain(state: AppState, action: Action): AppState {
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
        claudeProfiles: s.claudeProfiles,
        agents: s.agents,
        keepAwakeSessions: s.keepAwakeSessions,
        startupDialog: s.startupDialog,
      };
    }
    case 'startupDialogShown':
      return { ...state, startupDialog: null };
    case 'boardsLoaded':
      return { ...state, boards: action.boards };
    case 'viewsLoaded':
      return { ...state, views: action.views };
    case 'tagsLoaded':
      return { ...state, tags: action.tags };
    case 'settingsLoaded':
      return { ...state, settings: action.settings };
    case 'settingsPatched': {
      // Optimistic: the core's answer replaces it (`settingsLoaded`). Notifications merge.
      if (!state.settings) return state;
      const { notifications, ...rest } = action.patch;
      const merged: Settings = { ...state.settings };
      Object.assign(merged, rest);
      if (notifications) merged.notifications = { ...merged.notifications, ...notifications };
      return { ...state, settings: merged };
    }
    case 'flagMessagesLoaded':
      return { ...state, flagMessages: action.messages };
    case 'setColumnFocus':
      return state.openCardId === null ? state : { ...state, columnFocus: action.group };
    case 'switchColumn':
      // Nothing to switch before the open card's column is known.
      return state.openCardId === null || state.columnFocus === null
        ? state
        : { ...state, columnFocus: neighbourGroup(state.columnFocus, action.delta) };
    case 'claudeProfilesLoaded':
      return { ...state, claudeProfiles: action.profiles };
    case 'boardLoaded': {
      const { board, cards } = action.view;
      if (state.selection?.kind !== 'board' || state.selection.boardId !== board.id) return state;
      // Cards of other boards stay (the open card, a view). This space's cards that are not in the
      // read are gone, but those that are keep their state so that `mergeCardRead` can refuse an
      // older read (events.md section 2: whichever has the higher sequence wins).
      const present = new Set(cards.map((c) => c.id));
      const keep: Record<CardId, CardSummary> = {};
      for (const [id, c] of Object.entries(state.cards)) {
        if (c.boardId !== board.id || present.has(id)) keep[id] = c;
      }
      let next: AppState = { ...state, cards: keep };
      for (const card of cards) next = withCard(next, card);
      return next;
    }
    case 'viewLoaded': {
      if (state.selection?.kind !== 'view' || state.selection.viewId !== action.viewId) {
        return state;
      }
      let next: AppState = { ...state, viewOrder: action.cards.map((c) => c.id) };
      for (const card of action.cards) next = withCard(next, card);
      return next;
    }
    case 'select':
      return { ...state, selection: action.selection, matchIds: null, viewOrder: [] };
    case 'openCard': {
      if (action.cardId === null) return { ...state, openCardId: null, columnFocus: null };
      if (action.cardId === state.openCardId) return state;
      const card = state.cards[action.cardId];
      return {
        ...state,
        openCardId: action.cardId,
        columnFocus: card ? groupOf(card.status.state) : null,
      };
    }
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
        columnFocus: state.openCardId === action.cardId ? null : state.columnFocus,
      };
    }
    case 'cardStatus': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card) {
        const known = state.unseen[e.cardId]?.status?.seq ?? 0;
        return e.seq > known
          ? remember(state, e.cardId, { status: { value: e.status, seq: e.seq } })
          : state;
      }
      if (e.seq <= (state.cardSeq[e.cardId] ?? 0)) return state;
      // A launch with another session id starts a new session: the old one's figures are stale.
      const stale = state.metadata[e.cardId];
      const metadata =
        stale && stale.sessionId !== e.sessionId
          ? Object.fromEntries(Object.entries(state.metadata).filter(([id]) => id !== e.cardId))
          : state.metadata;
      return {
        ...state,
        metadata,
        cards: { ...state.cards, [e.cardId]: { ...card, status: e.status, liveSeq: e.seq } },
        cardSeq: { ...state.cardSeq, [e.cardId]: e.seq },
      };
    }
    case 'cardNotices': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card) {
        const known = state.unseen[e.cardId]?.notices?.seq ?? 0;
        return e.seq > known
          ? remember(state, e.cardId, { notices: { value: e.notices, seq: e.seq } })
          : state;
      }
      if (e.seq <= (state.cardSeq[e.cardId] ?? 0)) return state;
      return {
        ...state,
        cards: { ...state.cards, [e.cardId]: { ...card, notices: e.notices, liveSeq: e.seq } },
        cardSeq: { ...state.cardSeq, [e.cardId]: e.seq },
      };
    }
    case 'cardRemoteControl': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card) {
        const known = state.unseen[e.cardId]?.remoteControl?.seq ?? 0;
        return e.seq > known
          ? remember(state, e.cardId, { remoteControl: { value: e.remoteControl, seq: e.seq } })
          : state;
      }
      if (e.seq <= (state.cardSeq[e.cardId] ?? 0)) return state;
      return {
        ...state,
        cards: {
          ...state.cards,
          [e.cardId]: { ...card, remoteControl: e.remoteControl, liveSeq: e.seq },
        },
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
              // `costUsd` stays as read: the event carries this session's cumulative figure,
              // while a card's cost sums its distinct CLI sessions (commands.md 4.10).
            },
          }
        : state.cards;
      return { ...state, cards, metadata: { ...state.metadata, [metadata.cardId]: metadata } };
    }
    case 'sessionExited': {
      const e = action.event;
      if (e.seq <= state.seqFloor) return state;
      const card = state.cards[e.cardId];
      if (!card) {
        return remember(state, e.cardId, {
          exited: { resumable: e.resumable, restartable: e.restartable, seq: e.seq },
        });
      }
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
        body: e.kind === 'answerPrompt' ? NOTICE_TEXT.answerPromptToast : e.body,
      });
    }
    case 'dataChanged':
      return { ...state, dataVersion: state.dataVersion + 1 };
    case 'quitRequested':
      return { ...state, quitRequest: action.event };
    case 'keepAwake':
      return { ...state, keepAwakeSessions: action.sessions };
    case 'quitDismissed':
      return { ...state, quitRequest: null };
    case 'shellsLoaded': {
      const shells = { ...state.shells };
      for (const shell of action.shells) {
        if (!action.skip.has(shell.cardId)) shells[shell.cardId] = shell;
      }
      return { ...state, shells };
    }
    case 'shell': {
      const e = action.event;
      if (e.shell !== null) {
        return { ...state, shells: { ...state.shells, [e.cardId]: e.shell } };
      }
      return {
        ...state,
        shells: Object.fromEntries(Object.entries(state.shells).filter(([id]) => id !== e.cardId)),
        shellShown: Object.fromEntries(
          Object.entries(state.shellShown).filter(([id]) => id !== e.cardId),
        ),
        shellFocus: state.shellFocus === e.cardId ? null : state.shellFocus,
      };
    }
    case 'shellShown':
      return { ...state, shellShown: { ...state.shellShown, [action.cardId]: action.shown } };
    case 'shellFocus':
      return { ...state, shellFocus: action.cardId };
    case 'error':
      return pushToast(state, {
        kind: 'error',
        cardId: null,
        title: 'Error',
        body: action.message,
      });
    case 'info':
      return pushToast(state, {
        kind: 'notification',
        cardId: null,
        title: action.title,
        body: action.message,
        ...(action.action !== undefined ? { action: action.action } : {}),
      });
    case 'highlightCard':
      return { ...state, highlightCardId: action.cardId };
    case 'dismissToast':
      return { ...state, toasts: state.toasts.filter((t) => t.id !== action.id) };
  }
}

function pushToast(state: AppState, toast: Omit<Toast, 'id'>): AppState {
  const toasts = [...state.toasts, { ...toast, id: state.nextToastId }].slice(-5);
  return { ...state, toasts, nextToastId: state.nextToastId + 1 };
}
