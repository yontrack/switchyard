import { toCoreError } from '../core/api';
import type { CoreError, ErrorCode, GitHubProblem } from '../core/types';

/**
 * One clear sentence per `ErrorCode` (commands.md section 2). The core's own message is shown
 * only for `internal`, where nothing more specific is known. A few details sharpen a sentence.
 */
export const ERROR_TEXT: Record<Exclude<ErrorCode, 'internal'>, string> = {
  notFound: 'That item no longer exists. It may have been deleted or archived.',
  invalidArgument: 'Some of the values entered are not valid.',
  invalidState: 'The card is not in a state that allows this.',
  confirmationRequired: 'This action needs your confirmation first.',
  sessionActive: 'Stop the session first.',
  sessionNotLive: 'The session is not running.',
  notResumable: 'This session cannot be resumed. Restart it instead.',
  agentUnavailable: 'The agent program was not found. Check that it is installed.',
  spawnFailed: 'The session could not be started.',
  directoryNotFound: 'A directory does not exist.',
  notAGitRepository: 'That folder is not inside a git repository. Choose a git repository.',
  gitFailed: 'Git reported an error.',
  branchExists: 'That branch already exists. Choose another branch name.',
  branchNotFound: 'The branch of this worktree no longer exists.',
  worktreePathOccupied: 'The worktree folder already holds something else.',
  worktreeInUse: 'Stop the session that uses this worktree first.',
  promptTooLong: 'The prompt is too long. Shorten it and try again.',
  tooManyAttachments: 'A card can hold at most 20 attachments.',
  attachmentTooLarge: 'That file is too large to attach. The limit is 20 MiB per file.',
  githubUnavailable: 'GitHub cannot be reached through the GitHub CLI (gh).',
  githubFailed: 'The GitHub CLI (gh) reported an error.',
  pathMissing: 'That folder does not exist on disk.',
  openFailed: 'The terminal could not be opened.',
  storage: 'The data could not be saved. Try again.',
};

/** What to do about each gh problem (commands.md 4.12). */
export const GITHUB_PROBLEM_TEXT: Record<GitHubProblem, string> = {
  ghNotFound:
    'The GitHub CLI (gh) was not found. Install the GitHub CLI from https://cli.github.com, then try again.',
  notAuthenticated:
    'The GitHub CLI (gh) is not logged in. Run gh auth login in a terminal, then try again.',
  notGitHub: 'This repository is not on GitHub.',
  failed: 'The GitHub CLI (gh) reported an error.',
};

/**
 * A board is a space to the user (issue #26): the core's own words, and the field and reason
 * names of a validation error, say "space" wherever they would say "board".
 */
export function spaceWording(text: string): string {
  return text.replace(/boards?/gi, (word) => {
    const space = word.length > 5 ? 'spaces' : 'space';
    return word[0] === 'B' ? `S${space.slice(1)}` : space;
  });
}

export function userMessage(value: unknown): string {
  const error: CoreError = toCoreError(value);
  if (error.code === 'internal') {
    return error.message.trim() === '' ? 'Something went wrong.' : spaceWording(error.message);
  }
  const base = ERROR_TEXT[error.code] ?? 'Something went wrong.';
  const d = error.details;
  if (
    error.code === 'invalidArgument' &&
    d?.kind === 'validation' &&
    d.reason === 'issueAlreadyOnBoard'
  ) {
    return 'That space already has a card for this issue.';
  }
  if (
    error.code === 'invalidArgument' &&
    d?.kind === 'validation' &&
    d.field === 'instructions' &&
    d.reason === 'tooLarge'
  ) {
    return 'The instructions are over 256 KB, so the session cannot start. Shorten the global instructions in Settings or the space instructions in Space settings.';
  }
  if (error.code === 'invalidArgument' && d?.kind === 'validation') {
    return `${base} Check the ${spaceWording(d.field)} (${spaceWording(d.reason)}).`;
  }
  if (error.code === 'gitFailed' && d?.kind === 'git' && d.stderrFirstLine.trim() !== '') {
    return `${base} ${d.stderrFirstLine.trim()}`;
  }
  if (
    (error.code === 'githubUnavailable' || error.code === 'githubFailed') &&
    d?.kind === 'github'
  ) {
    const line = d.stderrFirstLine?.trim() ?? '';
    const text = GITHUB_PROBLEM_TEXT[d.problem];
    return d.problem === 'failed' && line !== '' ? `${text} ${line}` : text;
  }
  if (error.code === 'promptTooLong' && d?.kind === 'limit') {
    return `The prompt is too long: ${d.actual.toLocaleString()} characters, the limit is ${d.limit.toLocaleString()}.`;
  }
  if (error.code === 'tooManyAttachments' && d?.kind === 'limit') {
    return `Too many attachments: the request would leave ${d.actual.toLocaleString()}, the limit is ${d.limit.toLocaleString()} per card.`;
  }
  if (error.code === 'attachmentTooLarge' && d?.kind === 'limit') {
    return `That file is too large to attach: ${mib(d.actual)} MiB, the limit is ${mib(d.limit)} MiB per file.`;
  }
  return base;
}

function mib(bytes: number): string {
  const v = bytes / 1_048_576;
  return Number.isInteger(v) ? String(v) : v.toFixed(1);
}
