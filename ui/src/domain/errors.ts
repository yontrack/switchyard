import { toCoreError } from '../core/api';
import type { CoreError, ErrorCode } from '../core/types';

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
  columnNotEmpty: 'Move or archive the cards in this column first.',
  promptTooLong: 'The prompt is too long. Shorten it and try again.',
  storage: 'The data could not be saved. Try again.',
};

export function userMessage(value: unknown): string {
  const error: CoreError = toCoreError(value);
  if (error.code === 'internal') {
    return error.message.trim() === '' ? 'Something went wrong.' : error.message;
  }
  const base = ERROR_TEXT[error.code] ?? 'Something went wrong.';
  const d = error.details;
  if (error.code === 'invalidArgument' && d?.kind === 'validation') {
    return `${base} Check the ${d.field} (${d.reason}).`;
  }
  if (error.code === 'gitFailed' && d?.kind === 'git' && d.stderrFirstLine.trim() !== '') {
    return `${base} ${d.stderrFirstLine.trim()}`;
  }
  if (error.code === 'promptTooLong' && d?.kind === 'limit') {
    return `The prompt is too long: ${d.actual.toLocaleString()} characters, the limit is ${d.limit.toLocaleString()}.`;
  }
  return base;
}
