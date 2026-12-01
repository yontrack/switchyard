import { useCallback, useEffect, useState } from 'react';
import type { Board, CardSummary, Column } from '../core/types';
import { toCoreError } from '../core/api';
import { userMessage } from '../domain/errors';
import { STATE_LABEL } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { Dialog } from './Dialog';

/** An archived column and the board it belongs to. */
interface ArchivedColumn {
  column: Column;
  boardName: string;
}

interface Archived {
  boards: Board[];
  columns: ArchivedColumn[];
  cards: CardSummary[];
  /** Every board by id, archived or not, to name the board of a card. */
  allBoards: Board[];
}

/**
 * The way back from Archive: lists archived boards and archived cards (the `includeArchived`
 * options of `boards_list` and `cards_search`) and restores them with `board_unarchive` and
 * `card_unarchive`. Archived columns come from `board_get` with `includeArchived` for each active
 * board and are restored with `column_unarchive` (they come back last).
 */
export function ArchivedDialog({ onClose }: { onClose: () => void }) {
  const core = useCore();
  const { actions } = useApp();
  const [data, setData] = useState<Archived | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [refusal, setRefusal] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    async function load() {
      const [boards, cards] = await Promise.all([
        core.boardsList({ includeArchived: true }),
        core.cardsSearch({ filter: { includeArchived: true } }),
      ]);
      const columns: ArchivedColumn[] = [];
      for (const board of boards.filter((b) => b.archivedAt === null)) {
        const view = await core.boardGet({ boardId: board.id, includeArchived: true });
        for (const column of view.columns) {
          if (column.archivedAt !== null) columns.push({ column, boardName: board.name });
        }
      }
      if (cancelled) return;
      setData({
        allBoards: boards,
        boards: boards.filter((b) => b.archivedAt !== null),
        columns,
        cards: cards.filter((c) => c.archivedAt !== null),
      });
    }
    load().catch((error: unknown) => {
      if (!cancelled) setLoadError(userMessage(error));
    });
    return () => {
      cancelled = true;
    };
  }, [core, version]);

  const restore = useCallback(
    async (key: string, action: () => Promise<unknown>) => {
      setBusy(key);
      setRefusal(null);
      let done: unknown;
      try {
        done = await action();
      } catch (error) {
        const err = toCoreError(error);
        // The core's own sentence says why a restore is refused (for example an archived board).
        if (err.code === 'invalidState' && err.message.trim() !== '') setRefusal(err.message);
        else void actions.guard(Promise.reject(error));
        done = undefined;
      }
      setBusy(null);
      if (done !== undefined) {
        await actions.refresh();
        setVersion((v) => v + 1);
      }
    },
    [actions],
  );

  const boardName = (id: string) =>
    data?.allBoards.find((b) => b.id === id)?.name ?? 'Unknown board';
  const boardArchived = (id: string) =>
    data?.allBoards.find((b) => b.id === id)?.archivedAt != null;

  return (
    <Dialog title="Archived" onClose={onClose} size="wide">
      <div className="dialog__body archived">
        {loadError && (
          <p role="alert" className="form__error">
            {loadError}
          </p>
        )}
        {refusal && (
          <p role="alert" className="form__error">
            {refusal}
          </p>
        )}
        {!data && !loadError && <p className="muted">Loading</p>}
        {data && (
          <>
            <h3 className="archived__heading">Boards</h3>
            {data.boards.length === 0 ? (
              <p className="muted">No archived boards.</p>
            ) : (
              <ul className="archived__list" aria-label="Archived boards">
                {data.boards.map((board) => (
                  <li key={board.id} className="archived__item">
                    <span className="archived__name">{board.name}</span>
                    <button
                      type="button"
                      className="btn"
                      disabled={busy !== null}
                      aria-label={`Restore board ${board.name}`}
                      onClick={() =>
                        void restore(board.id, () => core.boardUnarchive({ boardId: board.id }))
                      }
                    >
                      Restore
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <h3 className="archived__heading">Columns</h3>
            {data.columns.length === 0 ? (
              <p className="muted">No archived columns.</p>
            ) : (
              <ul className="archived__list" aria-label="Archived columns">
                {data.columns.map(({ column, boardName: board }) => (
                  <li key={column.id} className="archived__item">
                    <span className="archived__name">{column.name}</span>
                    <span className="muted archived__meta">{board}</span>
                    <button
                      type="button"
                      className="btn"
                      disabled={busy !== null}
                      aria-label={`Restore column ${column.name}`}
                      onClick={() =>
                        void restore(column.id, () => core.columnUnarchive({ columnId: column.id }))
                      }
                    >
                      Restore
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <h3 className="archived__heading">Cards</h3>
            {data.cards.length === 0 ? (
              <p className="muted">No archived cards.</p>
            ) : (
              <ul className="archived__list" aria-label="Archived cards">
                {data.cards.map((card) => {
                  const blocked = boardArchived(card.boardId);
                  return (
                    <li key={card.id} className="archived__item">
                      <span className="archived__name">{card.title}</span>
                      <span className="muted archived__meta">
                        {boardName(card.boardId)} · {STATE_LABEL[card.status.state]}
                      </span>
                      <button
                        type="button"
                        className="btn"
                        disabled={busy !== null || blocked}
                        title={blocked ? 'Restore its board first' : undefined}
                        aria-label={`Restore card ${card.title}`}
                        onClick={() =>
                          void restore(card.id, () => core.cardUnarchive({ cardId: card.id }))
                        }
                      >
                        Restore
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </>
        )}
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn" onClick={onClose} data-autofocus>
          Close
        </button>
      </div>
    </Dialog>
  );
}
