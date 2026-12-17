import { useRef, useState, type KeyboardEvent } from 'react';
import type { Board, CardDetailMode, CardSummary } from '../core/types';
import { STATE_LABEL } from '../domain/format';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { CardFace } from './CardFace';
import { FlagPopover } from './FlagPopover';
import { IssueChip } from './IssueChip';
import { Menu } from './Menu';

/**
 * One card in a column or in a view's list. The card is a button that opens it; an imported
 * card's issue button and the card menu (Flag…) are its siblings, laid over the card, so that no
 * control is nested in another one.
 */
export function CardCell({
  card,
  detail,
  space,
}: {
  card: CardSummary;
  detail: CardDetailMode;
  /** The card's space, for cards shown outside it (views). */
  space?: Board | undefined;
}) {
  const { state, actions } = useApp();
  const core = useCore();
  const now = useNow();
  const [flagging, setFlagging] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      actions.openCard(card.id);
    }
  }
  const issue = card.issue;
  const showIssue = issue !== null && detail === 'full';
  return (
    <div className={state.highlightCardId === card.id ? 'card-cell card-cell--new' : 'card-cell'}>
      <div
        role="button"
        tabIndex={0}
        className="card-slot"
        data-card-id={card.id}
        onKeyDown={onKeyDown}
        onClick={() => actions.openCard(card.id)}
        aria-label={`${card.title}, ${STATE_LABEL[card.status.state]}${card.favourite ? ', favourite' : ''}${card.flagged ? ', flagged' : ''}`}
      >
        <CardFace
          card={card}
          tags={state.tags}
          now={now}
          selected={state.openCardId === card.id}
          detail={detail}
          issueSlot={showIssue}
          {...(space !== undefined ? { space } : {})}
        />
      </div>
      {showIssue && (
        <div className="card-cell__issue">
          <IssueChip
            issue={issue}
            onOpen={() => void actions.guard(core.cardIssueOpen({ cardId: card.id }))}
          />
        </div>
      )}
      <div className="card-cell__menu" ref={menuRef}>
        <Menu
          label={`Card ${card.title} actions`}
          trigger="⋯"
          items={[
            {
              label: card.favourite ? 'Remove from favourites' : 'Add to favourites',
              onSelect: () => void actions.setFavourite(card.id, !card.favourite),
            },
            { label: 'Flag…', onSelect: () => setFlagging(true) },
          ]}
        />
      </div>
      {flagging && <FlagPopover card={card} anchor={menuRef} onClose={() => setFlagging(false)} />}
    </div>
  );
}
