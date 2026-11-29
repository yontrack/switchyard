import { useEffect, useState } from 'react';
import type { CostTotal } from '../core/types';
import { userMessage } from '../domain/errors';
import { groupByState } from '../domain/filters';
import { COST_LABEL, STATE_LABEL, VIEW_STATE_ORDER, formatCost } from '../domain/format';
import { customViews, describeFilter, draftFromView } from '../domain/views';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { currentView, viewCardList } from '../state/selectors';
import { CardFace } from './CardFace';
import { ConfirmDialog } from './Dialog';
import { Menu } from './Menu';
import { ViewEditorDialog } from './ViewEditorDialog';

/**
 * A cross-board view. Built-in views are lists and cannot be changed; a custom view is shown as a
 * list or as a board grouped by state, and can be edited, moved and deleted from its menu.
 */
export function ViewPanel() {
  const core = useCore();
  const { state, dispatch, actions } = useApp();
  const [editing, setEditing] = useState<'edit' | 'copy' | null>(null);
  const [deleting, setDeleting] = useState(false);
  const now = useNow();
  const view = currentView(state);
  const cards = viewCardList(state);
  const [total, setTotal] = useState<CostTotal | null>(null);
  const viewId = view?.id ?? null;
  const costKey = cards.reduce((sum, c) => sum + (c.costUsd ?? 0), 0);
  useEffect(() => {
    if (viewId === null) return;
    let cancelled = false;
    core
      .costsTotals({ scope: { kind: 'view', viewId } })
      .then((t) => {
        if (!cancelled) setTotal(t);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, viewId, costKey, cards.length]);

  if (!view) return <main className="board board--empty">Select a view.</main>;
  const custom = customViews(state.views);
  const customIndex = custom.findIndex((v) => v.id === view.id);
  const viewNow = view;
  async function reorder(toIndex: number) {
    if (await actions.guard(core.viewReorder({ viewId: viewNow.id, toIndex }))) {
      await actions.refresh();
    }
  }
  async function remove() {
    try {
      await core.viewDelete({ viewId: viewNow.id });
    } catch (error) {
      dispatch({ type: 'error', message: userMessage(error) });
      return;
    }
    // The refresh sees that the selected view is gone and falls back to the first board.
    await actions.refresh();
  }
  const boardName = (id: string) => state.boards.find((b) => b.id === id)?.name;

  function renderCard(card: (typeof cards)[number]) {
    return (
      <li key={card.id}>
        <button
          type="button"
          className="view-card"
          data-card-id={card.id}
          aria-label={`${card.title}, ${STATE_LABEL[card.status.state]}`}
          onClick={() => actions.openCard(card.id)}
        >
          <CardFace
            card={card}
            tags={state.tags}
            now={now}
            selected={state.openCardId === card.id}
            boardName={boardName(card.boardId)}
          />
        </button>
      </li>
    );
  }

  return (
    <main className="board" aria-label={`View ${view.name}`} tabIndex={-1}>
      <header className="board__top">
        <div className="board__row">
          <h1 className="board__title">{view.name}</h1>
          <span className="muted">{cards.length} cards</span>
          <div className="board__spacer" />
          {total && total.cardsWithCost > 0 && (
            <span
              className="cost-total"
              title={`${total.cardsWithCost} of ${total.cardCount} cards report a cost`}
            >
              {formatCost(total.usd)}
              {total.incomplete ? '+' : ''} <span className="muted">{COST_LABEL}</span>
            </span>
          )}
          <Menu
            label="View actions"
            trigger="⋯"
            items={
              view.builtIn
                ? [{ label: 'Save as custom view…', onSelect: () => setEditing('copy') }]
                : [
                    { label: 'Edit view…', onSelect: () => setEditing('edit') },
                    { label: 'Save as new view…', onSelect: () => setEditing('copy') },
                    {
                      label: 'Move up in sidebar',
                      disabled: customIndex <= 0,
                      onSelect: () => void reorder(customIndex - 1),
                    },
                    {
                      label: 'Move down in sidebar',
                      disabled: customIndex < 0 || customIndex >= custom.length - 1,
                      onSelect: () => void reorder(customIndex + 1),
                    },
                    { label: 'Delete view', danger: true, onSelect: () => setDeleting(true) },
                  ]
            }
          />
        </div>
        <p className="muted view__filter">
          {view.builtIn ? 'Built-in view. ' : ''}
          {describeFilter(view.filter, state.tags, state.boards)}
        </p>
      </header>
      {cards.length === 0 && <p className="muted view__empty">Nothing here right now.</p>}
      {view.display === 'list' ? (
        <ul className="view-list">{cards.map(renderCard)}</ul>
      ) : (
        <div className="columns">
          {groupByState(cards, VIEW_STATE_ORDER).map((group) => (
            <section key={group.state} className="column" aria-label={STATE_LABEL[group.state]}>
              <header className="column__header">
                <h2 className="column__name">{STATE_LABEL[group.state]}</h2>
                <span className="column__count">{group.cards.length}</span>
              </header>
              <ul className="view-list">{group.cards.map(renderCard)}</ul>
            </section>
          ))}
        </div>
      )}
      {editing && (
        <ViewEditorDialog
          {...(editing === 'edit' ? { viewId: view.id } : {})}
          initial={draftFromView(
            editing === 'copy' ? `${view.name} copy` : view.name,
            view.display,
            view.filter,
          )}
          onClose={() => setEditing(null)}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title="Delete view"
          message={`Delete the view "${view.name}"? The cards in it are not affected.`}
          confirmLabel="Delete view"
          onCancel={() => setDeleting(false)}
          onConfirm={() => {
            setDeleting(false);
            void remove();
          }}
        />
      )}
    </main>
  );
}
