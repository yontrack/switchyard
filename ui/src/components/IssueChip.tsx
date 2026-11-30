import type { CardIssue } from '../core/types';

/** `owner/name#N`, the way GitHub writes an issue reference. */
export function issueRef(issue: CardIssue): string {
  return `${issue.repo}#${issue.number}`;
}

interface Props {
  issue: CardIssue;
  /**
   * Opens the issue in the browser (card_issue_open). Without it the chip is plain text: on a card
   * face, inside a control that a nested button would break.
   */
  onOpen?: () => void;
}

/**
 * The GitHub issue a card was imported from (issue #14). As a button it is never placed inside
 * another control: on the board it is a sibling of the draggable card slot (see `SortableCard`).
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
      onClick={onOpen}
    >
      {ref}
    </button>
  );
}
