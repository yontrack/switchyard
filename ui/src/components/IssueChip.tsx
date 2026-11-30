import type { CardIssue } from '../core/types';

/** `owner/name#N`, the way GitHub writes an issue reference. */
export function issueRef(issue: CardIssue): string {
  return `${issue.repo}#${issue.number}`;
}

interface Props {
  issue: CardIssue;
  /**
   * Opens the issue in the browser (card_issue_open). Without it the chip is plain text: inside a
   * view's card button, where a nested button is not allowed, and on the dragged copy of a card.
   */
  onOpen?: () => void;
}

/**
 * The GitHub issue a card was imported from (issue #14). On the board the chip sits inside the
 * card slot, which opens the card on click and Enter and drags it on pointer down and Space: the
 * chip keeps those events to itself so that it only opens the issue.
 */
export function IssueChip({ issue, onOpen }: Props) {
  const ref = issueRef(issue);
  if (!onOpen) {
    return (
      <span className="chip chip--issue" title={issue.url}>
        {ref}
      </span>
    );
  }
  return (
    <button
      type="button"
      className="chip chip--issue chip--button"
      title={issue.url}
      aria-label={`Issue ${ref}, open on GitHub`}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        e.stopPropagation();
        onOpen();
      }}
    >
      {ref}
    </button>
  );
}
