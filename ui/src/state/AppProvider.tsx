import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
} from 'react';
import { FALLBACK_SIZE } from '../terminal/size';
import { toCoreError, type CoreApi, type Unsubscribe } from '../core/api';
import { StartingNotes } from '../domain/boardNotes';
import { userMessage } from '../domain/errors';
import type { BoardId, CardId, CardSummary, SettingsPatch } from '../core/types';
import { toCardFilter } from '../domain/filters';
import {
  initialState,
  reducer,
  type Action,
  type AppState,
  type Selection,
  type ToastAction,
} from './reducer';

const CoreContext = createContext<CoreApi | null>(null);

const StartingNotesContext = createContext<StartingNotes | null>(null);

/** The notes being started, which outlive the Notes column. */
export function useStartingNotes(): StartingNotes {
  const store = useContext(StartingNotesContext);
  if (!store) throw new Error('useStartingNotes outside AppProvider');
  return store;
}

export function useCore(): CoreApi {
  const core = useContext(CoreContext);
  if (!core) throw new Error('useCore outside AppProvider');
  return core;
}

export interface AppActions {
  refresh(): Promise<void>;
  selectBoard(boardId: BoardId): void;
  selectView(viewId: string): void;
  /** Opens the card's drawer; a card on a board that is not loaded is read and its board selected first. */
  openCard(cardId: CardId | null): void;
  /**
   * Resolves once every unsaved edit of the card (the draft prompt) has reached the core. Start,
   * Resume and Restart wait for it so the launch never uses a stale prompt. Rejects if saving fails.
   */
  flushPending(cardId: CardId): Promise<void>;
  /** An editor registers how to flush its unsaved edit for a card; returns the unregister function. */
  registerFlush(cardId: CardId, flush: () => Promise<void>): () => void;
  createBoard(name: string): Promise<void>;
  renameBoard(boardId: BoardId, name: string): Promise<void>;
  archiveBoard(boardId: BoardId): Promise<void>;
  moveBoard(boardId: BoardId, toIndex: number): Promise<void>;
  /** Moves a card to another space (card_move); it lands in the column of its state. */
  moveCard(cardId: CardId, toBoardId: BoardId): Promise<void>;
  /** Adds a card to the favourites or removes it (card_set_favourite, commands.md 4.18). */
  setFavourite(cardId: CardId, favourite: boolean): Promise<void>;
  /**
   * Opens the card's drawer with its shell shown and focused, starting the shell when none is
   * running (shell_open, active states only). A failure is an error toast.
   */
  showShell(cardId: CardId): Promise<void>;
  /** Saves a setting (the panel, the card detail, the view space filter) and shows it at once. */
  updateSettings(patch: SettingsPatch): Promise<void>;
  /** Runs a command, shows a failure as an error toast and returns undefined. */
  guard<T>(promise: Promise<T>): Promise<T | undefined>;
  /** Shows a message that is not an error as a toast. */
  info(title: string, message: string, action?: ToastAction): void;
  /** Shows a message as an error toast. */
  error(message: string): void;
  /** The card a note became is shown highlighted for a moment. */
  highlightCard(cardId: CardId | null): void;
  dismissToast(id: number): void;
  dismissQuit(): void;
}

interface AppContextValue {
  state: AppState;
  dispatch: Dispatch<Action>;
  actions: AppActions;
}
const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const value = useContext(AppContext);
  if (!value) throw new Error('useApp outside AppProvider');
  return value;
}

/** A clock that re-renders every `intervalMs`, for elapsed times. */
export function useNow(intervalMs = 15_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}

function throttle(fn: () => void, ms: number): { call: () => void; cancel: () => void } {
  let timer: ReturnType<typeof setTimeout> | null = null;
  return {
    call() {
      if (timer !== null) return;
      timer = setTimeout(() => {
        timer = null;
        fn();
      }, ms);
    },
    cancel() {
      if (timer !== null) clearTimeout(timer);
      timer = null;
    },
  };
}

export function AppProvider({ core, children }: { core: CoreApi; children: ReactNode }) {
  const [state, dispatch] = useReducer(reducer, initialState);
  const stateRef = useRef(state);
  useEffect(() => {
    stateRef.current = state;
  });

  const [startingNotes] = useState(() => new StartingNotes());

  const flushers = useRef(new Map<CardId, Set<() => Promise<void>>>());

  const guard = useCallback(
    async <T,>(promise: Promise<T>): Promise<T | undefined> => {
      try {
        return await promise;
      } catch (error) {
        dispatch({ type: 'error', message: userMessage(error) });
        return undefined;
      }
    },
    [dispatch],
  );

  const loadSelection = useCallback(
    async (selection: Selection) => {
      if (selection?.kind === 'board') {
        const view = await core.boardGet({ boardId: selection.boardId });
        dispatch({ type: 'boardLoaded', view });
      } else if (selection?.kind === 'view') {
        const cards = await core.viewCards({
          viewId: selection.viewId,
          boardIds: stateRef.current.settings?.viewSpaceFilter ?? [],
        });
        dispatch({ type: 'viewLoaded', viewId: selection.viewId, cards });
      }
    },
    [core],
  );

  const refresh = useCallback(async () => {
    try {
      const [boards, views, tags, settings, profiles] = await Promise.all([
        core.boardsList({}),
        core.viewsList(),
        core.tagsList(),
        core.settingsGet(),
        core.claudeProfilesList(),
      ]);
      dispatch({ type: 'boardsLoaded', boards });
      dispatch({ type: 'viewsLoaded', views });
      dispatch({ type: 'tagsLoaded', tags });
      dispatch({ type: 'settingsLoaded', settings });
      dispatch({ type: 'claudeProfilesLoaded', profiles });
      const current = stateRef.current;
      // A view the core does not know: leave it for the first board instead of reading it.
      const viewSel = current.selection?.kind === 'view' ? current.selection : null;
      if (viewSel && !views.some((v) => v.id === viewSel.viewId)) {
        const first = boards[0];
        dispatch({
          type: 'select',
          selection: first ? { kind: 'board', boardId: first.id } : null,
        });
        return;
      }
      await loadSelection(current.selection);
      const open = current.openCardId;
      if (open !== null) {
        try {
          const card = await core.cardGet({ cardId: open });
          dispatch({ type: 'cardRead', card });
        } catch (error) {
          // Only a card that is gone closes the drawer; a failed read of a card that exists
          // (a busy core, a storage error) leaves what is on screen alone.
          if (toCoreError(error).code === 'notFound')
            dispatch({ type: 'cardRemoved', cardId: open });
        }
      }
      // A board that disappeared (archived elsewhere): fall back to the first one.
      const sel = stateRef.current.selection;
      if (sel?.kind === 'board' && !boards.some((b) => b.id === sel.boardId)) {
        const first = boards[0];
        dispatch({
          type: 'select',
          selection: first ? { kind: 'board', boardId: first.id } : null,
        });
      }
    } catch (error) {
      dispatch({ type: 'error', message: userMessage(error) });
    }
  }, [core, loadSelection]);

  const openCard = useCallback(
    async (cardId: CardId | null) => {
      if (cardId === null) {
        dispatch({ type: 'openCard', cardId });
        return;
      }
      const current = stateRef.current;
      const known = current.cards[cardId];
      const sel = current.selection;
      const onScreen =
        known !== undefined &&
        ((sel?.kind === 'board' && sel.boardId === known.boardId && !known.archivedAt) ||
          (sel?.kind === 'view' && current.viewOrder.includes(cardId)));
      if (onScreen) {
        dispatch({ type: 'openCard', cardId });
        return;
      }
      // A card on a board that is not loaded (a notification, sy:focus-card): read it, show its
      // board, then open it.
      try {
        const card = await core.cardGet({ cardId });
        dispatch({ type: 'cardRead', card });
        const board = stateRef.current.boards.find((b) => b.id === card.boardId);
        if (board && card.archivedAt === null) {
          const now = stateRef.current.selection;
          if (!(now?.kind === 'board' && now.boardId === board.id)) {
            dispatch({ type: 'select', selection: { kind: 'board', boardId: board.id } });
          }
        }
        dispatch({ type: 'openCard', cardId });
      } catch (error) {
        dispatch({ type: 'error', message: userMessage(error) });
      }
    },
    [core],
  );

  // Start-up protocol (events.md section 2): listeners, then snapshot, then apply the rest.
  useEffect(() => {
    let cancelled = false;
    const unsubs: Unsubscribe[] = [];
    const refreshThrottle = throttle(() => void refresh(), 150);
    const liveThrottle = throttle(() => {
      void core.viewsList().then((views) => dispatch({ type: 'viewsLoaded', views }));
      void core.boardsList({}).then((boards) => dispatch({ type: 'boardsLoaded', boards }));
    }, 300);
    // A card state change emits no sy:data-changed (events.md section 3), so an open view list
    // is re-read after status events, throttled like the counts.
    const viewThrottle = throttle(() => {
      const sel = stateRef.current.selection;
      if (sel?.kind !== 'view') return;
      void core
        .viewCards({
          viewId: sel.viewId,
          boardIds: stateRef.current.settings?.viewSpaceFilter ?? [],
        })
        .then((cards) => dispatch({ type: 'viewLoaded', viewId: sel.viewId, cards }))
        .catch(() => undefined);
    }, 200);
    // The metadata event carries the current session's cumulative cost only. A card's cost sums
    // its distinct CLI sessions (commands.md 4.10), so the card is read again instead.
    const cardReads = new Map<CardId, ReturnType<typeof setTimeout>>();
    const scheduleCardRead = (cardId: CardId) => {
      if (cardReads.has(cardId) || stateRef.current.cards[cardId] === undefined) return;
      cardReads.set(
        cardId,
        setTimeout(() => {
          cardReads.delete(cardId);
          core
            .cardGet({ cardId })
            .then((card) => dispatch({ type: 'cardRead', card }))
            .catch(() => undefined);
        }, 500),
      );
    };

    // Events that arrive before app_snapshot resolves wait here; then those with seq above the
    // snapshot's are applied in order and the others are dropped (events.md section 2).
    // The cards a `sy:shell` event settled: a `shells_list` read that started earlier is stale
    // for them.
    const shellEvents = new Set<CardId>();
    let floor: number | null = null;
    const waiting: { seq: number; apply: () => void }[] = [];
    function deliver<E extends { seq: number }>(event: E, apply: (event: E) => void) {
      if (floor === null) waiting.push({ seq: event.seq, apply: () => apply(event) });
      else if (event.seq > floor) apply(event);
    }
    function release(snapshotSeq: number) {
      floor = snapshotSeq;
      for (const item of waiting.splice(0, waiting.length)) {
        if (item.seq > snapshotSeq) item.apply();
      }
    }

    async function start() {
      const subs = await Promise.all([
        core.on('sy:card-status', (event) =>
          deliver(event, (e) => {
            dispatch({ type: 'cardStatus', event: e });
            liveThrottle.call();
            viewThrottle.call();
          }),
        ),
        core.on('sy:card-notices', (event) =>
          deliver(event, (e) => dispatch({ type: 'cardNotices', event: e })),
        ),
        core.on('sy:card-remote-control', (event) =>
          deliver(event, (e) => dispatch({ type: 'cardRemoteControl', event: e })),
        ),
        core.on('sy:session-metadata', (event) =>
          deliver(event, (e) => {
            dispatch({ type: 'sessionMetadata', event: e });
            scheduleCardRead(e.metadata.cardId);
          }),
        ),
        core.on('sy:session-exited', (event) =>
          deliver(event, (e) => {
            dispatch({ type: 'sessionExited', event: e });
            liveThrottle.call();
            viewThrottle.call();
          }),
        ),
        core.on('sy:notification', (event) =>
          deliver(event, (e) => dispatch({ type: 'notification', event: e })),
        ),
        core.on('sy:focus-card', (event) => deliver(event, (e) => void openCard(e.cardId))),
        core.on('sy:data-changed', (event) =>
          deliver(event, (e) => {
            dispatch({ type: 'dataChanged' });
            refreshThrottle.call();
            if (e.changes.some((c) => c.entity === 'flagMessages')) {
              void core
                .flagMessagesList()
                .then((messages) => dispatch({ type: 'flagMessagesLoaded', messages }))
                .catch(() => undefined);
            }
          }),
        ),
        core.on('sy:quit-requested', (event) =>
          deliver(event, (e) => dispatch({ type: 'quitRequested', event: e })),
        ),
        core.on('sy:keep-awake', (event) =>
          deliver(event, (e) => dispatch({ type: 'keepAwake', sessions: e.sessions })),
        ),
        core.on('sy:shell', (event) =>
          deliver(event, (e) => {
            shellEvents.add(e.cardId);
            dispatch({ type: 'shell', event: e });
          }),
        ),
      ]);
      if (cancelled) {
        subs.forEach((u) => u());
        return;
      }
      unsubs.push(...subs);
      try {
        const snapshot = await core.appSnapshot();
        if (cancelled) return;
        dispatch({ type: 'snapshot', snapshot });
        void core
          .flagMessagesList()
          .then((messages) => dispatch({ type: 'flagMessagesLoaded', messages }))
          .catch(() => undefined);
        // A start-up dialog of a board shows that board; otherwise the first one.
        const dialog = snapshot.startupDialog;
        const named =
          dialog && dialog.kind !== 'settings'
            ? snapshot.boards.find((b) => b.id === dialog.boardId)
            : undefined;
        const first = named ?? snapshot.boards[0];
        dispatch({
          type: 'select',
          selection: first ? { kind: 'board', boardId: first.id } : null,
        });
        void core
          .shellsList()
          .then((shells) => {
            if (!cancelled) dispatch({ type: 'shellsLoaded', shells, skip: new Set(shellEvents) });
          })
          .catch(() => undefined);
        if (snapshot.startupCard !== null) void openCard(snapshot.startupCard);
        release(snapshot.seq);
      } catch (error) {
        dispatch({ type: 'error', message: userMessage(error) });
        release(0);
      }
    }
    void start();
    return () => {
      cancelled = true;
      refreshThrottle.cancel();
      liveThrottle.cancel();
      viewThrottle.cancel();
      cardReads.forEach((timer) => clearTimeout(timer));
      cardReads.clear();
      unsubs.forEach((u) => u());
    };
  }, [core, refresh, openCard]);

  // The spaces the views list (Settings.viewSpaceFilter), as one key: a new list reads them again.
  const spaceFilterKey = (state.settings?.viewSpaceFilter ?? []).join(',');

  // Load what the selection shows.
  useEffect(() => {
    if (!state.ready) return;
    void loadSelection(state.selection).catch((error: unknown) =>
      dispatch({ type: 'error', message: userMessage(error) }),
    );
    // `spaceFilterKey`: a view is read again when the shared space filter changes.
  }, [state.ready, state.selection, loadSelection, spaceFilterKey]);

  // Search: the core's `cards_search` is the source of truth for filtering. In a space it is
  // narrowed to that space; in a view, to the spaces of the shared filter, and the result is
  // intersected with the view's own cards.
  const selection = state.selection;
  const filter = state.filter;
  const dataVersion = state.dataVersion;
  useEffect(() => {
    if (selection === null) return;
    const boardIds =
      selection.kind === 'board'
        ? [selection.boardId]
        : spaceFilterKey === ''
          ? []
          : spaceFilterKey.split(',');
    const cardFilter = toCardFilter(filter, boardIds);
    if (cardFilter === null) {
      dispatch({ type: 'matches', ids: null });
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      core
        .cardsSearch({ filter: cardFilter })
        .then((cards: CardSummary[]) => {
          if (!cancelled) dispatch({ type: 'matches', ids: cards.map((c) => c.id) });
        })
        .catch((error: unknown) => dispatch({ type: 'error', message: userMessage(error) }));
    }, 200);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [core, selection, filter, dataVersion, spaceFilterKey]);

  const actions = useMemo<AppActions>(() => {
    const act = {
      refresh,
      guard,
      selectBoard: (id: BoardId) =>
        dispatch({ type: 'select', selection: { kind: 'board', boardId: id } }),
      selectView: (id: string) =>
        dispatch({ type: 'select', selection: { kind: 'view', viewId: id } }),
      openCard: (cardId: CardId | null) => void openCard(cardId),
      registerFlush(cardId: CardId, flush: () => Promise<void>) {
        const set = flushers.current.get(cardId) ?? new Set();
        set.add(flush);
        flushers.current.set(cardId, set);
        return () => {
          set.delete(flush);
        };
      },
      async flushPending(cardId: CardId) {
        for (const flush of [...(flushers.current.get(cardId) ?? [])]) await flush();
      },
      info: (title: string, message: string, action?: ToastAction) =>
        dispatch({ type: 'info', title, message, ...(action !== undefined ? { action } : {}) }),
      error: (message: string) => dispatch({ type: 'error', message }),
      highlightCard: (cardId: CardId | null) => dispatch({ type: 'highlightCard', cardId }),
      dismissToast: (id: number) => dispatch({ type: 'dismissToast', id }),
      dismissQuit: () => dispatch({ type: 'quitDismissed' }),
      async showShell(cardId: CardId) {
        void openCard(cardId);
        dispatch({ type: 'shellShown', cardId, shown: true });
        dispatch({ type: 'shellFocus', cardId });
        if (stateRef.current.shells[cardId] !== undefined) return;
        // The pane appears with the `sy:shell` event the core emits when it starts the shell.
        const started = await guard(
          core.shellOpen({ cardId, cols: FALLBACK_SIZE.cols, rows: FALLBACK_SIZE.rows }),
        );
        if (started === undefined) {
          dispatch({ type: 'shellShown', cardId, shown: false });
          dispatch({ type: 'shellFocus', cardId: null });
        }
      },
      async createBoard(name: string) {
        const board = await guard(core.boardCreate({ name }));
        if (!board) return;
        await refresh();
        dispatch({ type: 'select', selection: { kind: 'board', boardId: board.id } });
      },
      async renameBoard(id: BoardId, name: string) {
        if (await guard(core.boardRename({ boardId: id, name }))) await refresh();
      },
      async archiveBoard(id: BoardId) {
        if (await guard(core.boardArchive({ boardId: id }))) await refresh();
      },
      async moveBoard(id: BoardId, toIndex: number) {
        if (await guard(core.boardReorder({ boardId: id, toIndex }))) await refresh();
      },
      async moveCard(cardId: CardId, toBoardId: BoardId) {
        await guard(core.cardMove({ cardId, toBoardId }));
        await refresh();
      },
      async setFavourite(cardId: CardId, favourite: boolean) {
        const card = await guard(core.cardSetFavourite({ cardId, favourite }));
        if (card) dispatch({ type: 'cardRead', card });
      },
      async updateSettings(patch: SettingsPatch) {
        dispatch({ type: 'settingsPatched', patch });
        const settings = await guard(core.settingsUpdate({ patch }));
        if (settings) dispatch({ type: 'settingsLoaded', settings });
        else await refresh();
      },
    };
    return act;
  }, [core, guard, refresh, openCard]);

  const value = useMemo(() => ({ state, dispatch, actions }), [state, actions]);

  return (
    <CoreContext.Provider value={core}>
      <StartingNotesContext.Provider value={startingNotes}>
        <AppContext.Provider value={value}>{children}</AppContext.Provider>
      </StartingNotesContext.Provider>
    </CoreContext.Provider>
  );
}
