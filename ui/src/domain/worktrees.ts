import { makeError, toCoreError, type CoreApi } from '../core/api';
import type {
  CardDirectory,
  CoreError,
  WorktreeRemovalItem,
  WorktreesRemoveResult,
  WorktreesScope,
} from '../core/types';

/** The user's answer to the second confirmation, which lists the worktrees with changes. */
export type DirtyAnswer = 'anyway' | 'keep' | 'cancel';

/** What the first call of `worktrees_remove` found (commands.md 4.9). */
export type RemovalPreview =
  | { kind: 'nothing'; result: WorktreesRemoveResult }
  | {
      kind: 'ready';
      token: string;
      worktrees: WorktreeRemovalItem[];
      skippedCardIds: string[];
    };

/** True when a directory of the card has a worktree that is not removed. */
export function hasLiveWorktree(directories: readonly CardDirectory[]): boolean {
  return directories.some((d) => d.worktree !== null && d.worktree.removedAt === null);
}

function confirmationOf(error: CoreError, kind: 'removeWorktrees' | 'removeDirtyWorktrees') {
  const d = error.details;
  if (
    error.code === 'confirmationRequired' &&
    d?.kind === 'confirmation' &&
    d.confirmation === kind &&
    d.token !== null
  ) {
    return { token: d.token, worktrees: d.worktrees ?? [], cardIds: d.cardIds ?? [] };
  }
  return null;
}

/**
 * The first call, without a token. Returns the list to confirm, or the result when nothing is to
 * be removed. Any other error is thrown.
 */
export async function previewRemoval(
  core: CoreApi,
  scope: WorktreesScope,
): Promise<RemovalPreview> {
  try {
    const result = await core.worktreesRemove({ scope });
    return { kind: 'nothing', result };
  } catch (e) {
    const err = toCoreError(e);
    const step = confirmationOf(err, 'removeWorktrees');
    if (!step) throw e;
    return {
      kind: 'ready',
      token: step.token,
      worktrees: step.worktrees,
      skippedCardIds: step.cardIds,
    };
  }
}

/**
 * Presents the first token (the caller holds the user's first confirmation) and, when the core
 * asks again because some worktrees have changes, asks the user through `askDirty`. Returns null
 * when the user cancels at that second step; nothing has then been removed.
 */
export async function confirmRemoval(
  core: CoreApi,
  scope: WorktreesScope,
  token: string,
  askDirty: (dirty: WorktreeRemovalItem[]) => Promise<DirtyAnswer>,
): Promise<WorktreesRemoveResult | null> {
  try {
    return await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token },
    });
  } catch (e) {
    const step = confirmationOf(toCoreError(e), 'removeDirtyWorktrees');
    if (!step) throw e;
    const answer = await askDirty(step.worktrees);
    if (answer === 'cancel') return null;
    return core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeDirtyWorktrees', token: step.token },
      ...(answer === 'keep' ? { keepDirty: true } : {}),
    });
  }
}

/** The full flow for a card: preview, then the first token at once. Null when cancelled. */
export async function removeCardWorktrees(
  core: CoreApi,
  cardId: string,
  askDirty: (dirty: WorktreeRemovalItem[]) => Promise<DirtyAnswer>,
): Promise<WorktreesRemoveResult | null> {
  const scope: WorktreesScope = { kind: 'card', cardId };
  const preview = await previewRemoval(core, scope);
  if (preview.kind === 'nothing') return preview.result;
  return confirmRemoval(core, scope, preview.token, askDirty);
}

/** An error to show when a removal failed, so the card or board is left as it was. */
export function failureError(result: WorktreesRemoveResult, what: string): CoreError | null {
  if (result.failed.length === 0) return null;
  const lines = result.failed.map((f) => `${f.path}: ${f.message}`).join('; ');
  return makeError(
    'internal',
    `Could not remove ${result.failed.length === 1 ? 'a worktree' : 'worktrees'} (${lines}). ${what} was not changed.`,
  );
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** One sentence for the toast that follows a bulk removal. */
export function summarise(result: WorktreesRemoveResult): string {
  const parts = [`Removed ${plural(result.removed.length, 'worktree', 'worktrees')}`];
  if (result.keptDirty.length > 0) parts.push(`kept ${result.keptDirty.length} with changes`);
  if (result.skippedCardIds.length > 0) {
    parts.push(`skipped ${plural(result.skippedCardIds.length, 'running card', 'running cards')}`);
  }
  if (result.failed.length > 0) parts.push(`${result.failed.length} failed`);
  return `${parts.join(', ')}.`;
}

/** The outcome of removing a board's worktrees before archiving it. */
export type BoardRemoval = { ok: true } | { ok: false; error: CoreError | null };

/**
 * Archive board with "Also remove its worktrees" ticked: stops, before anything is removed, when
 * a card of the board is live (`board_archive` would refuse afterwards), and stops when a removal
 * fails or the user cancels. `error: null` means the user cancelled.
 */
export async function removeBoardWorktrees(
  core: CoreApi,
  boardId: string,
  askDirty: (dirty: WorktreeRemovalItem[]) => Promise<DirtyAnswer>,
): Promise<BoardRemoval> {
  const scope: WorktreesScope = { kind: 'board', boardId };
  const live = makeError('sessionActive', 'A card in this space has a live process');
  const preview = await previewRemoval(core, scope);
  const skipped =
    preview.kind === 'nothing' ? preview.result.skippedCardIds : preview.skippedCardIds;
  if (skipped.length > 0) return { ok: false, error: live };
  if (preview.kind === 'nothing') return { ok: true };
  const result = await confirmRemoval(core, scope, preview.token, askDirty);
  if (result === null) return { ok: false, error: null };
  const failure = failureError(result, 'The space');
  if (failure) return { ok: false, error: failure };
  if (result.skippedCardIds.length > 0) return { ok: false, error: live };
  return { ok: true };
}
