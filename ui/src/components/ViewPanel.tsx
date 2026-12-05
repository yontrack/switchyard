import { useEffect, useState } from 'react';
import type { CostTotal } from '../core/types';
import { toggle } from '../domain/filters';
import { COST_LABEL, formatCost } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { currentView, viewCardList } from '../state/selectors';
import { CardCell } from './CardCell';
import { DetailSwitch, FilterRow, TagFilter } from './CardFilters';
import { CheckMenu } from './Menu';

/**
 * One of the six built-in views: a list of the cards of every space in card order, narrowed to
 * the spaces of the filter shared by every view (`Settings.viewSpaceFilter`).
 */
export function ViewPanel() {
  const core = useCore();
  const { state, actions } = useApp();
  const view = currentView(state);
  const cards = viewCardList(state);
  const allCards = state.viewOrder.flatMap((id) => {
    const c = state.cards[id];
    return c ? [c] : [];
  });
  const [total, setTotal] = useState<CostTotal | null>(null);
  const viewId = view?.id ?? null;
  const spaces = state.settings?.viewSpaceFilter ?? [];
  const spacesKey = spaces.join(',');
  const costKey = cards.reduce((sum, c) => sum + (c.costUsd ?? 0), 0);
  useEffect(() => {
    if (viewId === null) return;
    let cancelled = false;
    core
      .costsTotals({
        scope: {
          kind: 'view',
          viewId,
          ...(spacesKey !== '' ? { boardIds: spacesKey.split(',') } : {}),
        },
      })
      .then((t) => {
        if (!cancelled) setTotal(t);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, viewId, costKey, cards.length, spacesKey]);

  if (!view) return <main className="board board--empty">Select a view.</main>;
  const detail = state.settings?.cardDetail ?? 'full';
  const boardName = (id: string) => state.boards.find((b) => b.id === id)?.name;

  return (
    <main className="board" aria-label={`View ${view.name}`} tabIndex={-1}>
      <header className="board__top">
        <div className="board__row">
          <h1 className="board__title">{view.name}</h1>
          <span className="muted">{cards.length} cards</span>
          <TagFilter />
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
          <CheckMenu
            label="Spaces"
            options={state.boards.map((b) => ({ value: b.id, label: b.name }))}
            selected={spaces}
            onToggle={(id) => void actions.updateSettings({ viewSpaceFilter: toggle(spaces, id) })}
          />
          <DetailSwitch />
        </div>
        <FilterRow cards={allCards} />
      </header>
      {cards.length === 0 && <p className="muted view__empty">Nothing here right now.</p>}
      <ul className="view-list">
        {cards.map((card) => (
          <li key={card.id}>
            <CardCell card={card} detail={detail} {...optional(boardName(card.boardId))} />
          </li>
        ))}
      </ul>
    </main>
  );
}

function optional(boardName: string | undefined): { boardName?: string } {
  return boardName === undefined ? {} : { boardName };
}
