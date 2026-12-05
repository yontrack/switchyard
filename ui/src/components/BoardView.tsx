import { useEffect, useId, useState, type KeyboardEvent } from 'react';
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  closestCorners,
  useDroppable,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
} from '@dnd-kit/core';
import {
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { CardSummary, Column, CostTotal } from '../core/types';
import { computeDrop } from '../domain/dnd';
import {
  toggle,
  distinctModels,
  distinctRepositories,
  isFilterActive,
  EMPTY_FILTER,
} from '../domain/filters';
import { draftFromView, toViewFilter } from '../domain/views';
import { ALL_STATES, COST_LABEL, STATE_LABEL, formatCost } from '../domain/format';
import { useApp, useCore, useNow } from '../state/AppProvider';
import {
  boardCards,
  columnCards,
  columnTotal,
  currentBoard,
  visibleColumns,
} from '../state/selectors';
import { CardFace } from './CardFace';
import { boardProfileChip } from '../domain/profiles';
import { BoardSettingsDialog } from './BoardRepositories';
import { ConfirmDialog, PromptDialog } from './Dialog';
import { ClearDialog, RemoveWorktreesFlow, useDirtyPrompt } from './WorktreeRemoval';
import { removeBoardWorktrees } from '../domain/worktrees';
import { userMessage } from '../domain/errors';
import { CheckMenu, Menu } from './Menu';
import { NewCardDialog } from './NewCardDialog';
import { ImportIssuesDialog } from './ImportIssuesDialog';
import { IssueChip } from './IssueChip';
import { importBlocker } from '../domain/issues';
import { TagChip } from './CardFace';
import { TagManager } from './TagManager';
import { ViewEditorDialog } from './ViewEditorDialog';

/**
 * Enter opens the card; dnd-kit keeps Space to lift it (see the KeyboardSensor below). The slot
 * carries dnd-kit's role and listeners; an imported card's issue button is its sibling in a plain
 * wrapper, laid over the card's last line, so that no control is nested in another one.
 */
function SortableCard({ card }: { card: CardSummary }) {
  const { state, actions } = useApp();
  const core = useCore();
  const now = useNow();
  const {
    attributes,
    listeners,
    setNodeRef,
    setActivatorNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: card.id });
  const style = { transform: CSS.Transform.toString(transform), transition };
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Enter') {
      event.preventDefault();
      actions.openCard(card.id);
      return;
    }
    listeners?.onKeyDown?.(event);
  }
  const issue = card.issue;
  return (
    <div ref={setNodeRef} style={style} className="card-cell">
      <div
        ref={setActivatorNodeRef}
        className="card-slot"
        data-card-id={card.id}
        {...attributes}
        {...listeners}
        onKeyDown={onKeyDown}
        onClick={() => actions.openCard(card.id)}
        aria-label={`${card.title}, ${STATE_LABEL[card.status.state]}`}
      >
        <CardFace
          card={card}
          tags={state.tags}
          now={now}
          selected={state.openCardId === card.id}
          dragging={isDragging}
          issueSlot={issue !== null}
        />
      </div>
      {issue !== null && !isDragging && (
        <div className="card-cell__issue">
          <IssueChip
            issue={issue}
            onOpen={() => void actions.guard(core.cardIssueOpen({ cardId: card.id }))}
          />
        </div>
      )}
    </div>
  );
}

interface ColumnViewProps {
  column: Column;
  index: number;
  count: number;
  isOver: boolean;
  onAddCard: (columnId: string) => void;
}

function ColumnView({ column, index, count, isOver, onAddCard }: ColumnViewProps) {
  const { state, actions } = useApp();
  const { setNodeRef } = useDroppable({ id: column.id });
  const [renaming, setRenaming] = useState(false);
  const [archiving, setArchiving] = useState(false);
  const [removingWorktrees, setRemovingWorktrees] = useState(false);
  const cards = columnCards(state, column.id);
  const total = columnTotal(state, column.id);
  const filtered = state.matchIds !== null;
  return (
    <section
      className={isOver ? 'column column--over' : 'column'}
      aria-label={`Column ${column.name}`}
    >
      <header className="column__header">
        <h2 className="column__name">{column.name}</h2>
        <span className="column__count" aria-label={`${cards.length} cards`}>
          {filtered ? `${cards.length} / ${total}` : total}
        </span>
        <Menu
          label={`Column ${column.name} actions`}
          trigger="⋯"
          items={[
            { label: 'Rename', onSelect: () => setRenaming(true) },
            {
              label: 'Move left',
              disabled: index === 0,
              onSelect: () => void actions.moveColumn(column.id, index - 1),
            },
            {
              label: 'Move right',
              disabled: index === count - 1,
              onSelect: () => void actions.moveColumn(column.id, index + 1),
            },
            {
              label: 'Remove worktrees…',
              title: 'Remove the worktrees of the cards in this column; the branches are kept',
              onSelect: () => setRemovingWorktrees(true),
            },
            { label: 'Archive', danger: true, onSelect: () => setArchiving(true) },
          ]}
        />
      </header>
      <div ref={setNodeRef} className="column__cards">
        <SortableContext items={cards.map((c) => c.id)} strategy={verticalListSortingStrategy}>
          {cards.map((card) => (
            <SortableCard key={card.id} card={card} />
          ))}
        </SortableContext>
      </div>
      <button type="button" className="column__add" onClick={() => onAddCard(column.id)}>
        + Add card
      </button>
      {renaming && (
        <PromptDialog
          title="Rename column"
          label="Column name"
          initial={column.name}
          submitLabel="Rename"
          onCancel={() => setRenaming(false)}
          onSubmit={(name) => {
            setRenaming(false);
            void actions.renameColumn(column.id, name);
          }}
        />
      )}
      {removingWorktrees && (
        <RemoveWorktreesFlow
          scope={{ kind: 'column', columnId: column.id }}
          subject={`the column "${column.name}"`}
          onDone={() => setRemovingWorktrees(false)}
        />
      )}
      {archiving && (
        <ConfirmDialog
          title="Archive column"
          message={`Archive the column "${column.name}"? A column that still holds cards cannot be archived.`}
          confirmLabel="Archive column"
          onCancel={() => setArchiving(false)}
          onConfirm={() => {
            setArchiving(false);
            void actions.archiveColumn(column.id);
          }}
        />
      )}
    </section>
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

export function BoardView() {
  const { state, dispatch, actions } = useApp();
  const now = useNow();
  const board = currentBoard(state);
  const columns = visibleColumns(state);
  const profileChip = board ? boardProfileChip(board, state.settings, state.claudeProfiles) : null;
  const all = boardCards(state);
  const [addingIn, setAddingIn] = useState<string | null>(null);
  const [newColumn, setNewColumn] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [archiving, setArchiving] = useState(false);
  const [removingWorktrees, setRemovingWorktrees] = useState(false);
  const dirtyPrompt = useDirtyPrompt();
  const core = useCore();
  const [tagsOpen, setTagsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [importing, setImporting] = useState(false);
  const importReasonId = useId();
  const [savingView, setSavingView] = useState(false);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [overColumn, setOverColumn] = useState<string | null>(null);

  // The start-up scene's Board settings of this board, with its instructions preview open for
  // `instructionsPreview`, show until closed (commands.md 4.1, issue #10).
  const startup =
    state.startupDialog &&
    state.startupDialog.kind !== 'settings' &&
    state.startupDialog.boardId === board?.id
      ? state.startupDialog
      : null;

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
      // Enter opens a card, so only Space lifts and drops by keyboard.
      keyboardCodes: { start: ['Space'], cancel: ['Escape'], end: ['Space'] },
    }),
  );

  const byColumn = new Map<string, string[]>();
  const fullByColumn = new Map<string, string[]>();
  for (const column of columns) {
    byColumn.set(
      column.id,
      columnCards(state, column.id).map((c) => c.id),
    );
    // Every non-archived card of the column: the core's toIndex counts the hidden ones too.
    fullByColumn.set(
      column.id,
      all
        .filter((c) => c.columnId === column.id)
        .sort((a, b) => a.position - b.position)
        .map((c) => c.id),
    );
  }

  if (!board) return <main className="board board--empty">Create a board to get started.</main>;

  const activeCard = activeId ? state.cards[activeId] : undefined;
  const columnOf = (id: string | null): string | null => {
    if (id === null) return null;
    if (byColumn.has(id)) return id;
    return state.cards[id]?.columnId ?? null;
  };

  function onDragStart(event: DragStartEvent) {
    setActiveId(String(event.active.id));
  }
  function onDragOver(event: DragOverEvent) {
    setOverColumn(columnOf(event.over ? String(event.over.id) : null));
  }
  function onDragEnd(event: DragEndEvent) {
    setActiveId(null);
    setOverColumn(null);
    const { active, over } = event;
    if (!over || !board) return;
    const translated = active.rect.current.translated;
    const belowOver =
      translated !== null &&
      translated.top + translated.height / 2 > over.rect.top + over.rect.height / 2;
    const target = computeDrop(
      byColumn,
      String(active.id),
      String(over.id),
      belowOver,
      fullByColumn,
    );
    if (!target) return;
    void actions.moveCard(String(active.id), board.id, target.toColumnId, target.toIndex);
  }

  /** Archive board; with the checkbox ticked its worktrees are removed first. */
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

  const filter = state.filter;
  const stateOptions = ALL_STATES.map((s) => ({ value: s, label: STATE_LABEL[s] }));
  const modelOptions = distinctModels(all).map((m) => ({ value: m, label: m }));
  const repoOptions = distinctRepositories(all).map((r) => ({
    value: r,
    label: r.split('/').filter(Boolean).pop() ?? r,
  }));
  const boardIndex = state.boards.findIndex((b) => b.id === board.id);
  const blocker = importBlocker(columns.length, board.repositories.length);

  return (
    <main className="board" aria-label={`Board ${board.name}`} tabIndex={-1}>
      <header className="board__top">
        <div className="board__row">
          <h1 className="board__title">{board.name}</h1>
          {profileChip !== null && (
            <span
              className="chip chip--profile"
              title="The Claude profile of the sessions started on this board"
              aria-label={`Claude profile ${profileChip}`}
            >
              {profileChip}
            </span>
          )}
          <div className="board__tags" role="group" aria-label="Filter by tag">
            {state.tags.map((tag) => (
              <button
                key={tag.id}
                type="button"
                className={
                  filter.tagIds.includes(tag.id) ? 'tag-filter tag-filter--on' : 'tag-filter'
                }
                aria-pressed={filter.tagIds.includes(tag.id)}
                onClick={() =>
                  dispatch({
                    type: 'setFilter',
                    filter: { ...filter, tagIds: toggle(filter.tagIds, tag.id) },
                  })
                }
              >
                <TagChip tag={tag} />
              </button>
            ))}
            <button type="button" className="btn btn--ghost" onClick={() => setTagsOpen(true)}>
              Tags
            </button>
          </div>
          <div className="board__spacer" />
          <Menu
            label="Board actions"
            trigger="⋯"
            items={[
              { label: 'Rename board', onSelect: () => setRenaming(true) },
              { label: 'Add column', onSelect: () => setNewColumn(true) },
              {
                label: 'Move up in sidebar',
                disabled: boardIndex <= 0,
                onSelect: () => void actions.moveBoard(board.id, boardIndex - 1),
              },
              {
                label: 'Move down in sidebar',
                disabled: boardIndex < 0 || boardIndex >= state.boards.length - 1,
                onSelect: () => void actions.moveBoard(board.id, boardIndex + 1),
              },
              {
                label: 'Remove worktrees…',
                title: 'Remove the worktrees of every card on this board; the branches are kept',
                onSelect: () => setRemovingWorktrees(true),
              },
              { label: 'Archive board', danger: true, onSelect: () => setArchiving(true) },
            ]}
          />
          <button type="button" className="btn" onClick={() => setSettingsOpen(true)}>
            Board settings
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
          <button
            type="button"
            className="btn btn--primary"
            disabled={columns.length === 0}
            onClick={() => setAddingIn(columns[0]?.id ?? null)}
          >
            New card
          </button>
        </div>
        <div className="board__row board__row--filters">
          <input
            type="search"
            className="input input--search"
            placeholder="Search cards"
            aria-label="Search cards"
            value={filter.text}
            onChange={(e) =>
              dispatch({ type: 'setFilter', filter: { ...filter, text: e.target.value } })
            }
          />
          <CheckMenu
            label="State"
            options={stateOptions}
            selected={filter.states}
            onToggle={(v) =>
              dispatch({
                type: 'setFilter',
                filter: {
                  ...filter,
                  states: toggle(filter.states, ALL_STATES.find((s) => s === v) ?? 'draft'),
                },
              })
            }
          />
          <CheckMenu
            label="Model"
            options={modelOptions}
            selected={filter.models}
            onToggle={(v) =>
              dispatch({
                type: 'setFilter',
                filter: { ...filter, models: toggle(filter.models, v) },
              })
            }
          />
          <CheckMenu
            label="Repository"
            options={repoOptions}
            selected={filter.repositories}
            onToggle={(v) =>
              dispatch({
                type: 'setFilter',
                filter: { ...filter, repositories: toggle(filter.repositories, v) },
              })
            }
          />
          {isFilterActive(filter) && (
            <button
              type="button"
              className="btn btn--ghost"
              onClick={() => dispatch({ type: 'setFilter', filter: EMPTY_FILTER })}
            >
              Clear filters
            </button>
          )}
          {isFilterActive(filter) && (
            <button type="button" className="btn btn--ghost" onClick={() => setSavingView(true)}>
              Save as view
            </button>
          )}
          <div className="board__spacer" />
          <BoardCost boardId={board.id} />
        </div>
      </header>

      {all.length === 0 && (
        <section className="board__welcome" aria-label="First steps">
          <h2>This board has no cards yet</h2>
          <p className="muted">
            Add the board's repositories in Board settings. Then press New card, name it, check its
            repositories, write the prompt, and press Start on the card.
          </p>
        </section>
      )}

      <DndContext
        sensors={sensors}
        collisionDetection={closestCorners}
        onDragStart={onDragStart}
        onDragOver={onDragOver}
        onDragEnd={onDragEnd}
        onDragCancel={() => {
          setActiveId(null);
          setOverColumn(null);
        }}
      >
        <div className="columns">
          {columns.map((column, index) => (
            <ColumnView
              key={column.id}
              column={column}
              index={index}
              count={columns.length}
              isOver={overColumn === column.id && activeId !== null}
              onAddCard={setAddingIn}
            />
          ))}
          <button type="button" className="column column--new" onClick={() => setNewColumn(true)}>
            + New column
          </button>
        </div>
        <DragOverlay>
          {activeCard ? <CardFace card={activeCard} tags={state.tags} now={now} dragging /> : null}
        </DragOverlay>
      </DndContext>

      {addingIn && (
        <NewCardDialog
          boardId={board.id}
          columns={columns}
          initialColumnId={addingIn}
          onClose={() => setAddingIn(null)}
        />
      )}
      {savingView && (
        <ViewEditorDialog
          initial={draftFromView('', 'list', toViewFilter(filter, board.id))}
          onClose={() => setSavingView(false)}
        />
      )}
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
      {importing && (
        <ImportIssuesDialog
          boardId={board.id}
          columns={columns}
          onClose={() => setImporting(false)}
        />
      )}
      {tagsOpen && <TagManager onClose={() => setTagsOpen(false)} />}
      {newColumn && (
        <PromptDialog
          title="New column"
          label="Column name"
          submitLabel="Add column"
          onCancel={() => setNewColumn(false)}
          onSubmit={(name) => {
            setNewColumn(false);
            void actions.createColumn(board.id, name);
          }}
        />
      )}
      {renaming && (
        <PromptDialog
          title="Rename board"
          label="Board name"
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
          subject={`the board "${board.name}"`}
          onDone={() => setRemovingWorktrees(false)}
        />
      )}
      {archiving && (
        <ClearDialog
          title="Archive board"
          message={`Archive the board "${board.name}"? A board with a live session cannot be archived.`}
          confirmLabel="Archive board"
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
