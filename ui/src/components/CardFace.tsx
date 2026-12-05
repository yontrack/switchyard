import type { CSSProperties } from 'react';
import {
  AGENT_LABEL,
  NOTICE_TEXT,
  cardElapsed,
  failedBeforeStart,
  modelLabel,
  silentFor,
} from '../domain/format';
import type { CardNotice, CardSummary, Tag } from '../core/types';
import { Icon } from './icons';
import { IssueChip } from './IssueChip';
import { RemoteBadge } from './RemoteBadge';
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
  dragging?: boolean;
  /** Board name, for cards shown outside their board (views). */
  boardName?: string;
  /**
   * The board lays the issue's button over this card, outside the draggable slot, so that it is
   * not nested in another control: the face then keeps only the chip's room, hidden.
   */
  issueSlot?: boolean;
}

/** The face of a card: title, state badge, agent, model, tags, elapsed time and issue. */
export function CardFace({
  card,
  tags,
  now,
  selected,
  dragging,
  boardName,
  issueSlot,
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
  if (dragging) classes.push('card--dragging');
  if (card.color) classes.push('card--colored');
  return (
    <article className={classes.join(' ')} style={style} data-state={card.status.state}>
      <h3 className="card__title">{card.title}</h3>
      <div className="card__status">
        <StateBadge state={card.status.state} backgroundTasks={card.status.backgroundTasks} />
        {card.remoteControl.active && <RemoteBadge />}
      </div>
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
      {boardName && <p className="card__meta">{boardName}</p>}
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
