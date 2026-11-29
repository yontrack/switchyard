import { useEffect, useState } from 'react';
import type { CostTotal } from '../core/types';
import { groupByState } from '../domain/filters';
import { COST_LABEL, STATE_LABEL, VIEW_STATE_ORDER, formatCost } from '../domain/format';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { currentView, viewCardList } from '../state/selectors';
import { CardFace } from './CardFace';

/** A cross-board view: built-in ones are lists; a custom view may group by state (Phase 4 UI to create them). */
export function ViewPanel() {
  const core = useCore();
  const { state, actions } = useApp();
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
            <span className="cost-total">
              {formatCost(total.usd)}
              {total.incomplete ? '+' : ''} <span className="muted">{COST_LABEL}</span>
            </span>
          )}
        </div>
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
    </main>
  );
}
