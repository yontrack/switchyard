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
import { toCoreError, type CoreApi, type Unsubscribe } from '../core/api';
import type { BoardId, CardId, CardSummary, ColumnId } from '../core/types';
import { toCardFilter } from '../domain/filters';
import { initialState, reducer, type Action, type AppState, type Selection } from './reducer';

const CoreContext = createContext<CoreApi | null>(null);

export function useCore(): CoreApi {
  const core = useContext(CoreContext);
  if (!core) throw new Error('useCore outside AppProvider');
  return core;
}

export interface AppActions {
  refresh(): Promise<void>;
  selectBoard(boardId: BoardId): void;
  selectView(viewId: string): void;
  openCard(cardId: CardId | null): void;
  createBoard(name: string): Promise<void>;
  renameBoard(boardId: BoardId, name: string): Promise<void>;
  archiveBoard(boardId: BoardId): Promise<void>;
  moveBoard(boardId: BoardId, toIndex: number): Promise<void>;
  createColumn(boardId: BoardId, name: string): Promise<void>;
  renameColumn(columnId: ColumnId, name: string): Promise<void>;
  archiveColumn(columnId: ColumnId): Promise<void>;
  moveColumn(columnId: ColumnId, toIndex: number): Promise<void>;
  moveCard(
    cardId: CardId,
    toBoardId: BoardId,
    toColumnId: ColumnId,
    toIndex: number,
  ): Promise<void>;
  /** Runs a command, shows a failure as an error toast and returns undefined. */
  guard<T>(promise: Promise<T>): Promise<T | undefined>;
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

  const guard = useCallback(
    async <T,>(promise: Promise<T>): Promise<T | undefined> => {
      try {
        return await promise;
      } catch (error) {
        dispatch({ type: 'error', message: toCoreError(error).message });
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
        const cards = await core.viewCards({ viewId: selection.viewId });
        dispatch({ type: 'viewLoaded', cards });
      }
    },
    [core],
  );

  const refresh = useCallback(async () => {
    try {
      const [boards, views, tags, settings] = await Promise.all([
        core.boardsList({}),
        core.viewsList(),
        core.tagsList(),
        core.settingsGet(),
      ]);
      dispatch({ type: 'boardsLoaded', boards });
      dispatch({ type: 'viewsLoaded', views });
      dispatch({ type: 'tagsLoaded', tags });
      dispatch({ type: 'settingsLoaded', settings });
      const current = stateRef.current;
      await loadSelection(current.selection);
      const open = current.openCardId;
      if (open !== null) {
        try {
          const card = await core.cardGet({ cardId: open });
          dispatch({ type: 'cardRead', card });
        } catch {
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
      dispatch({ type: 'error', message: toCoreError(error).message });
    }
  }, [core, loadSelection]);

  // Start-up protocol (events.md section 2): listeners, then snapshot, then apply the rest.
  useEffect(() => {
    let cancelled = false;
    const unsubs: Unsubscribe[] = [];
    const refreshThrottle = throttle(() => void refresh(), 150);
    const liveThrottle = throttle(() => {
      void core.viewsList().then((views) => dispatch({ type: 'viewsLoaded', views }));
      void core.boardsList({}).then((boards) => dispatch({ type: 'boardsLoaded', boards }));
    }, 300);

    async function start() {
      const subs = await Promise.all([
        core.on('sy:card-status', (event) => {
          dispatch({ type: 'cardStatus', event });
          liveThrottle.call();
        }),
        core.on('sy:card-notices', (event) => dispatch({ type: 'cardNotices', event })),
        core.on('sy:session-metadata', (event) => dispatch({ type: 'sessionMetadata', event })),
        core.on('sy:session-exited', (event) => {
          dispatch({ type: 'sessionExited', event });
          liveThrottle.call();
        }),
        core.on('sy:notification', (event) => dispatch({ type: 'notification', event })),
        core.on('sy:focus-card', (event) => dispatch({ type: 'openCard', cardId: event.cardId })),
        core.on('sy:data-changed', () => {
          dispatch({ type: 'dataChanged' });
          refreshThrottle.call();
        }),
        core.on('sy:quit-requested', (event) => dispatch({ type: 'quitRequested', event })),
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
        const first = snapshot.boards[0];
        dispatch({
          type: 'select',
          selection: first ? { kind: 'board', boardId: first.id } : null,
        });
      } catch (error) {
        dispatch({ type: 'error', message: toCoreError(error).message });
      }
    }
    void start();
    return () => {
      cancelled = true;
      refreshThrottle.cancel();
      liveThrottle.cancel();
      unsubs.forEach((u) => u());
    };
  }, [core, refresh]);

  // Load what the selection shows.
  useEffect(() => {
    if (!state.ready) return;
    void loadSelection(state.selection).catch((error: unknown) =>
      dispatch({ type: 'error', message: toCoreError(error).message }),
    );
  }, [state.ready, state.selection, loadSelection]);

  // Search: the core's `cards_search` is the source of truth for filtering.
  const boardId = state.selection?.kind === 'board' ? state.selection.boardId : null;
  const filter = state.filter;
  const dataVersion = state.dataVersion;
  useEffect(() => {
    if (boardId === null) return;
    const cardFilter = toCardFilter(filter, boardId);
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
        .catch((error: unknown) =>
          dispatch({ type: 'error', message: toCoreError(error).message }),
        );
    }, 200);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [core, boardId, filter, dataVersion]);

  const actions = useMemo<AppActions>(() => {
    const act = {
      refresh,
      guard,
      selectBoard: (id: BoardId) =>
        dispatch({ type: 'select', selection: { kind: 'board', boardId: id } }),
      selectView: (id: string) =>
        dispatch({ type: 'select', selection: { kind: 'view', viewId: id } }),
      openCard: (cardId: CardId | null) => dispatch({ type: 'openCard', cardId }),
      dismissToast: (id: number) => dispatch({ type: 'dismissToast', id }),
      dismissQuit: () => dispatch({ type: 'quitDismissed' }),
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
      async createColumn(id: BoardId, name: string) {
        if (await guard(core.columnCreate({ boardId: id, name }))) await refresh();
      },
      async renameColumn(id: ColumnId, name: string) {
        if (await guard(core.columnRename({ columnId: id, name }))) await refresh();
      },
      async archiveColumn(id: ColumnId) {
        if (await guard(core.columnArchive({ columnId: id }))) await refresh();
      },
      async moveColumn(id: ColumnId, toIndex: number) {
        if (await guard(core.columnReorder({ columnId: id, toIndex }))) await refresh();
      },
      async moveCard(cardId: CardId, toBoardId: BoardId, toColumnId: ColumnId, toIndex: number) {
        // Optimistic for the board that is on screen; the core's answer then wins.
        if (stateRef.current.selection?.kind === 'board') {
          dispatch({ type: 'moveLocal', cardId, toColumnId, toIndex });
        }
        await guard(core.cardMove({ cardId, toBoardId, toColumnId, toIndex }));
        await refresh();
      },
    };
    return act;
  }, [core, guard, refresh]);

  const value = useMemo(() => ({ state, dispatch, actions }), [state, actions]);

  return (
    <CoreContext.Provider value={core}>
      <AppContext.Provider value={value}>{children}</AppContext.Provider>
    </CoreContext.Provider>
  );
}
