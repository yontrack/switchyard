import { useEffect, useId, useState } from 'react';
import type { CostTotal, StateGroup } from '../core/types';
import { GROUP_LABEL, STATE_GROUPS } from '../domain/columns';
import { COST_LABEL, formatCost } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { boardCards, currentBoard, focusedGroup, groupCards, groupTotal } from '../state/selectors';
import { CardCell } from './CardCell';
import { DetailSwitch, FilterRow, TagFilter } from './CardFilters';
import { boardProfileChip } from '../domain/profiles';
import { BoardSettingsDialog } from './BoardRepositories';
import { ConfirmDialog, PromptDialog } from './Dialog';
import { Icon } from './icons';
import { ClearDialog, RemoveWorktreesFlow, useDirtyPrompt } from './WorktreeRemoval';
import { removeBoardWorktrees } from '../domain/worktrees';
import { userMessage } from '../domain/errors';
import { Menu } from './Menu';
import { NewCardDialog } from './NewCardDialog';
import { ImportIssuesDialog } from './ImportIssuesDialog';
import { importBlocker } from '../domain/issues';
import { TagManager } from './TagManager';
import { NotesColumn } from './BoardNotes';
import { shellsAmong, shellWarning } from '../domain/shell';

const cardsText = (n: number) => `${n} ${n === 1 ? 'card' : 'cards'}`;

function ColumnView({ group, onAddCard }: { group: StateGroup; onAddCard: () => void }) {
  const { state, actions } = useApp();
  const core = useCore();
  const [archiving, setArchiving] = useState(false);
  const [removingWorktrees, setRemovingWorktrees] = useState(false);
  const label = GROUP_LABEL[group];
  const cards = groupCards(state, group);
  const total = groupTotal(state, group);
  const filtered = state.matchIds !== null;
  const detail = state.settings?.cardDetail ?? 'full';
  const count = cards.length;
  const shellCount = shellsAmong(
    state.shells,
    cards.map((c) => c.id),
  );

  async function archiveAll() {
    const archived = await actions.guard(core.cardsArchive({ cardIds: cards.map((c) => c.id) }));
    if (archived) {
      actions.info('Archived', `${cardsText(archived.length)} archived.`);
    }
    await actions.refresh();
  }

  return (
    <section className="column" aria-label={`Column ${label}`} data-group={group}>
      <header className="column__header">
        <h2 className="column__name">{label}</h2>
        <span className="column__count" aria-hidden="true">
          {filtered ? `${count} / ${total}` : total}
        </span>
        <span className="visually-hidden">
          {filtered ? `${count} of ${cardsText(total)}` : cardsText(total)}
        </span>
        {group === 'ended' && (
          <Menu
            label="Column Ended actions"
            trigger="⋯"
            items={[
              {
                label: 'Archive all',
                disabled: count === 0,
                title: 'Archive every card in this column',
                onSelect: () => setArchiving(true),
              },
              {
                label: 'Remove worktrees…',
                disabled: count === 0,
                title: 'Remove the worktrees of the cards in this column; the branches are kept',
                onSelect: () => setRemovingWorktrees(true),
              },
            ]}
          />
        )}
      </header>
      <div className="column__cards">
        {cards.map((card) => (
          <CardCell key={card.id} card={card} detail={detail} />
        ))}
      </div>
      {group === 'draft' && (
        <button type="button" className="column__add" onClick={onAddCard}>
          + Add card
        </button>
      )}
      {archiving && (
        <ConfirmDialog
          title="Archive all"
          message={`Archive all ${cardsText(count)} in the ${label} column${filtered ? ' that match the filters' : ''}? You can restore them from Archived.${shellCount > 0 ? ` ${shellWarning(shellCount, false)}` : ''}`}
          confirmLabel={`Archive ${cardsText(count)}`}
          onCancel={() => setArchiving(false)}
          onConfirm={() => {
            setArchiving(false);
            void archiveAll();
          }}
        />
      )}
      {removingWorktrees && (
        <RemoveWorktreesFlow
          scope={{ kind: 'cards', cardIds: cards.map((c) => c.id) }}
          subject={`the ${label} column`}
          onDone={() => setRemovingWorktrees(false)}
        />
      )}
    </section>
  );
}

/** The switch shown while a card is open: `‹ Draft 2 · Needs me 3 · … ›`, one column at a time. */
function ColumnSwitch({ current }: { current: StateGroup }) {
  const { state, dispatch } = useApp();
  const index = STATE_GROUPS.findIndex((g) => g.id === current);
  return (
    <nav className="column-switch" aria-label="Columns">
      <button
        type="button"
        className="btn btn--icon"
        aria-label="Previous column"
        title="Previous column (⌥⌘←)"
        disabled={index <= 0}
        onClick={() => dispatch({ type: 'switchColumn', delta: -1 })}
      >
        <Icon name="chevronLeft" />
      </button>
      {STATE_GROUPS.map((g) => {
        const here = g.id === current;
        const count = groupCards(state, g.id).length;
        return (
          <button
            key={g.id}
            type="button"
            className={
              here ? 'column-switch__item column-switch__item--current' : 'column-switch__item'
            }
            aria-current={here ? 'true' : undefined}
            onClick={() => dispatch({ type: 'setColumnFocus', group: g.id })}
          >
            {g.label} <span className="column-switch__count">{count}</span>
          </button>
        );
      })}
      <button
        type="button"
        className="btn btn--icon"
        aria-label="Next column"
        title="Next column (⌥⌘→)"
        disabled={index >= STATE_GROUPS.length - 1}
        onClick={() => dispatch({ type: 'switchColumn', delta: 1 })}
      >
        <Icon name="chevronRight" />
      </button>
    </nav>
  );
}

function BoardCost({ boardId }: { boardId: string }) {
  const core = useCore();
  const { state } = useApp();
  const [total, setTotal] = useState<CostTotal | null>(null);
  const costKey = boardCards(state)
    .map((c) => c.costUsd ?? 0)
    .reduce((a, b) => a + b, 0);
  useEffect(() => {
    let cancelled = false;
    void core
      .costsTotals({ scope: { kind: 'board', boardId } })
      .then((t) => {
        if (!cancelled) setTotal(t);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, boardId, costKey, state.dataVersion]);
  if (!total || total.cardsWithCost === 0) return null;
  return (
    <span
      className="cost-total"
      title={`${total.cardsWithCost} of ${total.cardCount} cards report a cost`}
    >
      {formatCost(total.usd)}
      {total.incomplete ? '+' : ''} <span className="muted">{COST_LABEL}</span>
    </span>
  );
}

/** A space: its five state columns, or one of them while a card is open. */
export function BoardView() {
  const { state, dispatch, actions } = useApp();
  const board = currentBoard(state);
  const profileChip = board ? boardProfileChip(board, state.settings, state.claudeProfiles) : null;
  const all = boardCards(state);
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [archiving, setArchiving] = useState(false);
  const [removingWorktrees, setRemovingWorktrees] = useState(false);
  const dirtyPrompt = useDirtyPrompt();
  const core = useCore();
  const [tagsOpen, setTagsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [importing, setImporting] = useState(false);
  const importReasonId = useId();

  // The start-up scene's Space settings of this space, with its instructions preview open for
  // `instructionsPreview`, show until closed (commands.md 4.1, issue #10).
  const startup =
    state.startupDialog &&
    state.startupDialog.kind !== 'settings' &&
    state.startupDialog.boardId === board?.id
      ? state.startupDialog
      : null;

  if (!board) return <main className="board board--empty">Create a space to get started.</main>;

  /** Archive space; with the checkbox ticked its worktrees are removed first. */
  async function archiveBoard(boardId: string, removeWorktrees: boolean) {
    if (removeWorktrees) {
      try {
        const outcome = await removeBoardWorktrees(core, boardId, dirtyPrompt.ask);
        if (!outcome.ok) {
          if (outcome.error) dispatch({ type: 'error', message: userMessage(outcome.error) });
          await actions.refresh();
          return;
        }
      } catch (error) {
        dispatch({ type: 'error', message: userMessage(error) });
        return;
      }
    }
    await actions.archiveBoard(boardId);
  }

  const spaceShells = shellsAmong(
    state.shells,
    Object.values(state.cards)
      .filter((c) => c.boardId === board.id)
      .map((c) => c.id),
  );
  const boardIndex = state.boards.findIndex((b) => b.id === board.id);
  const blocker = importBlocker(board.repositories.length);
  const focus = focusedGroup(state);
  // The Notes column belongs to the space's own board with no card open.
  const showNotes = state.openCardId === null && focus === null;

  return (
    <main className="board" aria-label={`Space ${board.name}`} tabIndex={-1}>
      <header className="board__top">
        <div className="board__row">
          <h1 className="board__title" title={board.name}>
            {state.openCardId !== null ? (
              <button
                type="button"
                className="board__title-button"
                title={`Close the card and show all of ${board.name}`}
                onClick={() => {
                  actions.openCard(null);
                  setTimeout(() => document.querySelector<HTMLElement>('main.board')?.focus(), 0);
                }}
              >
                {board.name}
              </button>
            ) : (
              board.name
            )}
          </h1>
          {profileChip !== null && (
            <span
              className="chip chip--profile"
              title="The Claude profile of the sessions started in this space"
            >
              <span className="visually-hidden">Claude profile </span>
              {profileChip}
            </span>
          )}
          <TagFilter>
            <button type="button" className="btn btn--ghost" onClick={() => setTagsOpen(true)}>
              Tags
            </button>
          </TagFilter>
          <div className="board__spacer" />
          <Menu
            label="Space actions"
            trigger="⋯"
            items={[
              { label: 'Rename space', onSelect: () => setRenaming(true) },
              {
                label: 'Move up in the panel',
                disabled: boardIndex <= 0,
                onSelect: () => void actions.moveBoard(board.id, boardIndex - 1),
              },
              {
                label: 'Move down in the panel',
                disabled: boardIndex < 0 || boardIndex >= state.boards.length - 1,
                onSelect: () => void actions.moveBoard(board.id, boardIndex + 1),
              },
              {
                label: 'Remove worktrees…',
                title: 'Remove the worktrees of every card in this space; the branches are kept',
                onSelect: () => setRemovingWorktrees(true),
              },
              { label: 'Archive space', danger: true, onSelect: () => setArchiving(true) },
            ]}
          />
          <button type="button" className="btn" onClick={() => setSettingsOpen(true)}>
            Space settings
          </button>
          {/* aria-disabled, not disabled: the button stays focusable so its reason can be read. */}
          <button
            type="button"
            className="btn"
            aria-disabled={blocker !== null}
            aria-describedby={blocker !== null ? importReasonId : undefined}
            title={blocker ?? undefined}
            onClick={() => {
              if (blocker === null) setImporting(true);
            }}
          >
            Import issues
          </button>
          {blocker !== null && (
            <span id={importReasonId} className="visually-hidden">
              {blocker}
            </span>
          )}
          <button type="button" className="btn btn--primary" onClick={() => setAdding(true)}>
            New card
          </button>
        </div>
        <FilterRow
          cards={all}
          withState
          trailing={
            <>
              <DetailSwitch />
              <BoardCost boardId={board.id} />
            </>
          }
        />
      </header>

      {all.length === 0 && (
        <section className="board__welcome" aria-label="First steps">
          <h2>This space has no cards yet</h2>
          <p className="muted">
            Add the space's repositories in Space settings. Then press New card, name it, check its
            repositories, write the prompt, and press Start on the card.
          </p>
        </section>
      )}

      {focus !== null && <ColumnSwitch current={focus} />}
      <div
        className={
          focus !== null
            ? 'columns columns--single'
            : showNotes
              ? 'columns columns--notes'
              : 'columns'
        }
      >
        {/* The Notes column is the space's own: not in the views, not beside an open card. */}
        {showNotes && <NotesColumn key={board.id} boardId={board.id} />}
        {STATE_GROUPS.filter((g) => focus === null || g.id === focus).map((g) => (
          <ColumnView key={g.id} group={g.id} onAddCard={() => setAdding(true)} />
        ))}
      </div>

      {adding && <NewCardDialog boardId={board.id} onClose={() => setAdding(false)} />}
      {(settingsOpen || startup) && (
        <BoardSettingsDialog
          boardId={board.id}
          openPreview={startup?.kind === 'instructionsPreview'}
          onClose={() => {
            setSettingsOpen(false);
            if (startup) dispatch({ type: 'startupDialogShown' });
          }}
        />
      )}
      {importing && <ImportIssuesDialog boardId={board.id} onClose={() => setImporting(false)} />}
      {tagsOpen && <TagManager onClose={() => setTagsOpen(false)} />}
      {renaming && (
        <PromptDialog
          title="Rename space"
          label="Space name"
          initial={board.name}
          submitLabel="Rename"
          onCancel={() => setRenaming(false)}
          onSubmit={(name) => {
            setRenaming(false);
            void actions.renameBoard(board.id, name);
          }}
        />
      )}
      {removingWorktrees && (
        <RemoveWorktreesFlow
          scope={{ kind: 'board', boardId: board.id }}
          subject={`the space "${board.name}"`}
          onDone={() => setRemovingWorktrees(false)}
        />
      )}
      {archiving && (
        <ClearDialog
          title="Archive space"
          message={`Archive the space "${board.name}"? A space with a live session cannot be archived.${spaceShells > 0 ? ` ${shellWarning(spaceShells, false)}` : ''}`}
          confirmLabel="Archive space"
          showCheckbox
          defaultChecked={false}
          onCancel={() => setArchiving(false)}
          onConfirm={(remove) => {
            setArchiving(false);
            void archiveBoard(board.id, remove);
          }}
        />
      )}
      {dirtyPrompt.dialog}
    </main>
  );
}
