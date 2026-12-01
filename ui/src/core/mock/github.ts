/**
 * The GitHub side of issue #14 for the mock core (commands.md section 4.12): what `gh` would answer
 * for a repository folder, and the pure rules the core applies on top of it.
 */

/** The first template of the history, before any import (commands.md 4.12). */
export const DEFAULT_ISSUE_TEMPLATE = 'Work on issue #{{number}}: {{title}}';
/** The history keeps the last 20 distinct templates. */
export const TEMPLATE_HISTORY_LIMIT = 20;

/** One issue as gh lists it. `closed` and `pullRequest` stand for what `--state open` leaves out. */
export interface MockGitHubIssue {
  number: number;
  title: string;
  labels?: string[];
  /** The number of one of the repository's milestones. */
  milestone?: number;
  createdAt: number;
  closed?: boolean;
  pullRequest?: boolean;
}

/** What `gh repo view` and friends answer in a repository folder. */
export interface MockGitHubRepository {
  /** `nameWithOwner`. */
  repo: string;
  labels: string[];
  /** Open milestones, in GitHub's order. */
  milestones?: { number: number; title: string }[];
  issues: MockGitHubIssue[];
}

export function issueUrl(repo: string, number: number): string {
  return `https://github.com/${repo}/issues/${number}`;
}

/**
 * Expands the four placeholders in one pass: a value that itself contains `{{…}}` is not expanded
 * again, and any other `{{…}}` is left as it is.
 */
export function expandIssueTemplate(
  template: string,
  issue: { number: number; title: string; url: string },
  repo: string,
): string {
  const values: Record<string, string> = {
    number: String(issue.number),
    title: issue.title,
    url: issue.url,
    repo,
  };
  return template.replace(
    /\{\{(number|title|url|repo)\}\}/g,
    (_m, key: string) => values[key] ?? '',
  );
}

/** Moves `template` to the front of the history, without duplicates, capped at 20. */
export function pushTemplate(history: readonly string[], template: string): string[] {
  return [template, ...history.filter((t) => t !== template)].slice(0, TEMPLATE_HISTORY_LIMIT);
}

/** `#<number> <title trimmed>`, cut to 500 characters. */
export function importedCardTitle(number: number, title: string): string {
  return [...`#${number} ${title.trim()}`].slice(0, 500).join('');
}

export const REPO_RE = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;
