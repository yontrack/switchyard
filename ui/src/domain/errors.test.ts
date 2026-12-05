import { describe, expect, it } from 'vitest';
import { makeError } from '../core/api';
import type { ErrorCode, GitHubProblem } from '../core/types';
import { ERROR_TEXT, userMessage } from './errors';

// Every code of commands.md section 2. A new code in the contract has to be added here and in
// ERROR_TEXT (the compiler checks the second).
const CODES: ErrorCode[] = [
  'notFound',
  'invalidArgument',
  'invalidState',
  'confirmationRequired',
  'sessionActive',
  'sessionNotLive',
  'notResumable',
  'agentUnavailable',
  'spawnFailed',
  'directoryNotFound',
  'notAGitRepository',
  'gitFailed',
  'branchExists',
  'branchNotFound',
  'worktreePathOccupied',
  'worktreeInUse',
  'promptTooLong',
  'tooManyAttachments',
  'attachmentTooLarge',
  'githubUnavailable',
  'githubFailed',
  'pathMissing',
  'openFailed',
  'storage',
  'internal',
];

describe('attachment errors (issue #6)', () => {
  it('names the limits, the size in MiB', () => {
    expect(
      userMessage(
        makeError('attachmentTooLarge', 'x', {
          kind: 'limit',
          limit: 20_971_520,
          actual: 31_457_280,
        }),
      ),
    ).toBe('That file is too large to attach: 30 MiB, the limit is 20 MiB per file.');
    expect(
      userMessage(makeError('tooManyAttachments', 'x', { kind: 'limit', limit: 20, actual: 22 })),
    ).toBe('Too many attachments: the request would leave 22, the limit is 20 per card.');
    expect(userMessage(makeError('tooManyAttachments', 'x'))).toBe(
      'A card can hold at most 20 attachments.',
    );
  });
});

describe('userMessage (N8)', () => {
  it('has a sentence for every error code, and never echoes the core message but for internal', () => {
    expect(Object.keys(ERROR_TEXT).sort()).toEqual(CODES.filter((c) => c !== 'internal').sort());
    for (const code of CODES) {
      const text = userMessage(makeError(code, 'RAW core message'));
      if (code === 'internal') expect(text).toBe('RAW core message');
      else {
        expect(text, code).not.toContain('RAW');
        expect(text.length, code).toBeGreaterThan(10);
        expect(text.endsWith('.'), code).toBe(true);
      }
    }
  });

  it('falls back to a generic sentence for something that is not a CoreError', () => {
    expect(userMessage('boom')).toBe('Unexpected error');
    expect(userMessage(makeError('internal', '  '))).toBe('Something went wrong.');
  });

  it('sharpens a sentence with the details when it is safe to', () => {
    expect(
      userMessage(
        makeError('invalidArgument', 'x', { kind: 'validation', field: 'name', reason: 'tooLong' }),
      ),
    ).toContain('name');
    expect(
      userMessage(makeError('promptTooLong', 'x', { kind: 'limit', limit: 1000, actual: 2500 })),
    ).toContain('2,500');
    expect(
      userMessage(
        makeError('gitFailed', 'x', { kind: 'git', exitCode: 128, stderrFirstLine: 'fatal: nope' }),
      ),
    ).toContain('fatal: nope');
  });

  it('explains each GitHub problem with what to do next (commands.md 4.12)', () => {
    const gh = (
      code: 'githubUnavailable' | 'githubFailed',
      problem: GitHubProblem,
      line: string | null = null,
    ) => userMessage(makeError(code, 'x', { kind: 'github', problem, stderrFirstLine: line }));
    expect(gh('githubUnavailable', 'ghNotFound')).toContain('Install the GitHub CLI');
    expect(gh('githubUnavailable', 'notAuthenticated')).toContain('gh auth login');
    expect(gh('githubUnavailable', 'notGitHub')).toContain('not on GitHub');
    expect(gh('githubFailed', 'failed', 'HTTP 502: bad gateway')).toContain('HTTP 502');
  });

  it('says why a card cannot move to a space that already has its issue', () => {
    expect(
      userMessage(
        makeError('invalidArgument', 'x', {
          kind: 'validation',
          field: 'toBoardId',
          reason: 'issueAlreadyOnBoard',
        }),
      ),
    ).toBe('That space already has a card for this issue.');
  });
});

describe('the instructions size error at launch (issue #10)', () => {
  it('says what to shorten when a session cannot start', () => {
    const message = userMessage(
      makeError('invalidArgument', 'x', {
        kind: 'validation',
        field: 'instructions',
        reason: 'tooLarge',
      }),
    );
    expect(message).toContain('over 256 KB');
    expect(message).toContain('cannot start');
    expect(message).toContain('Space settings');
    expect(message).not.toContain('(tooLarge)');
  });
});

describe('a board is a space to the user (issue #26)', () => {
  it("rewords the core's own sentence of an internal error", () => {
    expect(userMessage(makeError('internal', 'Board not found in the boards table', null))).toBe(
      'Space not found in the spaces table',
    );
  });

  it('rewords the field and the reason of a validation error', () => {
    const message = userMessage(
      makeError('invalidArgument', 'x', {
        kind: 'validation',
        field: 'viewSpaceFilter',
        reason: 'unknownBoard',
      }),
    );
    expect(message).toContain('(unknownSpace)');
    expect(
      userMessage(
        makeError('invalidArgument', 'x', {
          kind: 'validation',
          field: 'boardIds',
          reason: 'tooLong',
        }),
      ),
    ).toContain('Check the spaceIds (tooLong)');
  });

  it('never says board in the fixed sentences', () => {
    for (const text of Object.values(ERROR_TEXT)) expect(text).not.toMatch(/board/i);
  });
});
