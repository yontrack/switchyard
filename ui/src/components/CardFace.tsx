import type { CSSProperties } from 'react';
import {
  AGENT_LABEL,
  NOTICE_TEXT,
  cardElapsed,
  failedBeforeStart,
  modelLabel,
  silentFor,
} from '../domain/format';
import type { CardDetailMode, CardNotice, CardSummary, Tag } from '../core/types';
import { notesLabel } from '../domain/notes';
import { Icon } from './icons';
import { IssueChip } from './IssueChip';
import { RemoteBadge } from './RemoteBadge';
import { SpaceMonogram } from './SpaceMonogram';
import type { SpaceIconSource } from '../domain/spaces';
import { StateBadge } from './StateBadge';

export function TagChip({ tag }: { tag: Tag }) {
  const style = { '--tag': tag.color } as CSSProperties;
  return (
    <span className="tag" style={style}>
      {tag.name}
    </span>
  );
}

/** One short line for the notices that matter on the card face. */
export function noticeLine(notices: readonly CardNotice[]): string | null {
  for (const n of notices) {
    if (n.kind === 'answerPromptInTerminal') return NOTICE_TEXT.answerPromptInTerminal;
    if (n.kind === 'degradedMode') return 'Degraded mode';
    if (n.kind === 'sharedWorkingDirectory') return 'Shared working directory';
  }
  return null;
}

interface CardFaceProps {
  card: CardSummary;
  tags: readonly Tag[];
  now: number;
  selected?: boolean;
  /** The card's space, for cards shown outside it (views): its icon and name. */
  space?: SpaceIconSource;
  /**
   * 'full' (the default) is the whole face; 'reduced' keeps the title, the space name in views,
   * the state badge, the Remote Control badge while connected, and the favourite and flag icons
   * (Settings.cardDetail).
   */
  detail?: CardDetailMode;
  /**
   * The space lays the issue's button over this card, outside the card's own button, so that it
   * is not nested in another control: the face then keeps only the chip's room, hidden.
   */
  issueSlot?: boolean;
  /** The board lays the card's shell button over its top right corner: the heading keeps clear. */
  shellSlot?: boolean;
}

/** The flag icon of a flagged card, in the accent colour; its tooltip carries the message. */
export function FlagIcon({ message }: { message: string | null }) {
  const label = message === null ? 'Flagged' : `Flagged: ${message}`;
  return (
    <span className="card__flag" role="img" aria-label={label} title={label}>
      <Icon name="flag" />
    </span>
  );
}

/** The filled star of a favourite card (commands.md 4.18). */
export function FavouriteIcon() {
  return (
    <span className="card__favourite" role="img" aria-label="Favourite" title="Favourite">
      <Icon name="starFilled" />
    </span>
  );
}

/** The face of a card: title, state badge, agent, model, tags, elapsed time, issue and flag. */
export function CardFace({
  card,
  tags,
  now,
  selected,
  space,
  detail = 'full',
  issueSlot,
  shellSlot,
}: CardFaceProps) {
  const cardTags = card.tagIds
    .map((id) => tags.find((t) => t.id === id))
    .filter((t): t is Tag => t !== undefined);
  const elapsed = cardElapsed(card, now);
  const silent = silentFor(card, now);
  const model = modelLabel(card);
  const notice = failedBeforeStart(card) ? 'Failed before it started' : noticeLine(card.notices);
  const meta = [
    AGENT_LABEL[card.agent],
    model,
    elapsed,
    silent ? `silent for ${silent}` : null,
  ].filter((m): m is string => m !== null);
  const style = card.color ? ({ '--card-color': card.color } as CSSProperties) : undefined;
  const classes = ['card'];
  if (selected) classes.push('card--selected');
  if (card.color) classes.push('card--colored');
  if (shellSlot) classes.push('card--shell-slot');
  const spaceLine = space && (
    <p className="card__meta card__space">
      <SpaceMonogram space={space} small />
      <span>{space.name}</span>
    </p>
  );
  const heading = (
    <div className="card__heading">
      <h3 className="card__title">{card.title}</h3>
      {card.favourite && <FavouriteIcon />}
      {card.flagged && <FlagIcon message={card.flagMessage} />}
    </div>
  );
  const status = (
    <div className="card__status">
      <StateBadge state={card.status.state} backgroundTasks={card.status.backgroundTasks} />
      {card.remoteControl.active && <RemoteBadge />}
    </div>
  );
  if (detail === 'reduced') {
    classes.push('card--reduced');
    return (
      <article className={classes.join(' ')} style={style} data-state={card.status.state}>
        {heading}
        {spaceLine}
        {status}
      </article>
    );
  }
  return (
    <article className={classes.join(' ')} style={style} data-state={card.status.state}>
      {heading}
      {card.flagged && card.flagMessage !== null && (
        <p className="card__flag-message" title={card.flagMessage}>
          {card.flagMessage}
        </p>
      )}
      {status}
      {card.branchName !== null && (
        <p className="card__branch" title={`Branch ${card.branchName}`}>
          <span className="chip chip--branch">
            <span aria-hidden="true">⎇</span> <span>{card.branchName}</span>
          </span>
        </p>
      )}
      {notice && <p className="card__notice">{notice}</p>}
      {card.status.state === 'draft' && card.agent === 'claudeCode' && model === null && (
        <p className="card__meta">Prompt in progress</p>
      )}
      {meta.length > 0 && <p className="card__meta">{meta.join(' · ')}</p>}
      {spaceLine}
      {card.attachmentCount > 0 && (
        <p
          className="card__attachments"
          title={`${card.attachmentCount} ${card.attachmentCount === 1 ? 'attachment' : 'attachments'}`}
        >
          <Icon name="paperclip" />
          <span className="visually-hidden">Attachments: </span>
          {card.attachmentCount}
        </p>
      )}
      {card.noteCount > 0 && (
        <p className="card__notes" title={notesLabel(card.noteCount)}>
          <Icon name="note" />
          <span className="visually-hidden">Notes: </span>
          {card.noteCount}
        </p>
      )}
      {cardTags.length > 0 && (
        <div className="card__tags">
          {cardTags.map((t) => (
            <TagChip key={t.id} tag={t} />
          ))}
        </div>
      )}
      {/* Last, so that the board can lay the chip's button over this line at a known place. */}
      {card.issue !== null && (
        <p
          className={issueSlot ? 'card__issue card__issue--slot' : 'card__issue'}
          aria-hidden={issueSlot ? true : undefined}
        >
          <IssueChip issue={card.issue} />
        </p>
      )}
    </article>
  );
}
