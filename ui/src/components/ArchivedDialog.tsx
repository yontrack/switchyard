import { useCallback, useEffect, useState } from 'react';
import type { Board, CardSummary } from '../core/types';
import { userMessage } from '../domain/errors';
import { STATE_LABEL } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { Dialog } from './Dialog';

interface Archived {
  boards: Board[];
  cards: CardSummary[];
  /** Every board by id, archived or not, to name the board of a card. */
  allBoards: Board[];
}

/**
 * The way back from Archive: lists archived boards and archived cards (the `includeArchived`
 * options of `boards_list` and `cards_search`) and restores them with `board_unarchive` and
 * `card_unarchive`. The contract has no command that lists archived columns, so a column cannot
 * be restored from here (see the open questions of the UI report).
 */
export function ArchivedDialog({ onClose }: { onClose: () => void }) {
  const core = useCore();
  const { actions } = useApp();
  const [data, setData] = useState<Archived | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      core.boardsList({ includeArchived: true }),
      core.cardsSearch({ filter: { includeArchived: true } }),
    ]).then(
      ([boards, cards]) => {
        if (cancelled) return;
        setData({
          allBoards: boards,
          boards: boards.filter((b) => b.archivedAt !== null),
          cards: cards.filter((c) => c.archivedAt !== null),
        });
      },
      (error: unknown) => {
        if (!cancelled) setLoadError(userMessage(error));
      },
    );
    return () => {
      cancelled = true;
    };
  }, [core, version]);

  const restore = useCallback(
    async (key: string, action: () => Promise<unknown>) => {
      setBusy(key);
      const done = await actions.guard(action());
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
    <Dialog title="Archived" onClose={onClose} wide>
      <div className="dialog__body archived">
        {loadError && (
          <p role="alert" className="form__error">
            {loadError}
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
            {/*
              CONTRACT-GAP: no command lists archived columns (docs/contracts/README.md section 10,
              errata 33; `board_get` has no `includeArchived` yet), so archived columns are not
              listed here and `column_unarchive` has nothing to be called with. When the contract
              adds the option, list them under "Columns" here with a Restore button.
            */}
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
