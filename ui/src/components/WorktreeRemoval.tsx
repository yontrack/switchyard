import { useEffect, useRef, useState, type ReactNode } from 'react';
import { shellWarning } from '../domain/shell';
import type { WorktreeRemovalItem, WorktreesScope } from '../core/types';
import { userMessage } from '../domain/errors';
import {
  confirmRemoval,
  previewRemoval,
  summarise,
  type DirtyAnswer,
  type RemovalPreview,
} from '../domain/worktrees';
import { useApp, useCore } from '../state/AppProvider';
import { Dialog } from './Dialog';

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** The second confirmation: the worktrees with uncommitted changes, and what to do about them. */
export function DirtyWorktreesDialog({
  worktrees,
  onAnswer,
}: {
  worktrees: WorktreeRemovalItem[];
  onAnswer: (answer: DirtyAnswer) => void;
}) {
  return (
    <Dialog title="Uncommitted changes" onClose={() => onAnswer('cancel')} size="wide">
      <div className="dialog__body">
        <p>
          {plural(worktrees.length, 'worktree has', 'worktrees have')} uncommitted changes. Removing{' '}
          {worktrees.length === 1 ? 'it' : 'them'} discards those changes. The branches are kept.
        </p>
        <ul className="archived__list" aria-label="Worktrees with uncommitted changes">
          {worktrees.map((w) => (
            <li key={w.worktreeId} className="archived__item">
              <code className="archived__name">{w.path}</code>
              <span className="muted archived__meta">
                {plural(w.changedFiles, 'changed file', 'changed files')}
              </span>
            </li>
          ))}
        </ul>
      </div>
      <div className="dialog__actions">
        <button
          type="button"
          className="btn"
          title="Stop here and leave everything as it is"
          onClick={() => onAnswer('cancel')}
          data-autofocus
        >
          Cancel
        </button>
        <button
          type="button"
          className="btn"
          title="Remove the clean worktrees and leave the ones with changes in place"
          onClick={() => onAnswer('keep')}
        >
          Keep them
        </button>
        <button
          type="button"
          className="btn btn--danger"
          title="Remove every worktree and discard the uncommitted changes"
          onClick={() => onAnswer('anyway')}
        >
          Remove anyway
        </button>
      </div>
    </Dialog>
  );
}

/** Gives a flow `ask`, which shows the second confirmation, and the `dialog` to render. */
export function useDirtyPrompt(): {
  ask: (worktrees: WorktreeRemovalItem[]) => Promise<DirtyAnswer>;
  dialog: ReactNode;
} {
  const [pending, setPending] = useState<{
    worktrees: WorktreeRemovalItem[];
    resolve: (answer: DirtyAnswer) => void;
  } | null>(null);
  const ask = (worktrees: WorktreeRemovalItem[]) =>
    new Promise<DirtyAnswer>((resolve) => setPending({ worktrees, resolve }));
  const dialog = pending ? (
    <DirtyWorktreesDialog
      worktrees={pending.worktrees}
      onAnswer={(answer) => {
        setPending(null);
        pending.resolve(answer);
      }}
    />
  ) : null;
  return { ask, dialog };
}

interface ClearDialogProps {
  title: string;
  message: ReactNode;
  confirmLabel: string;
  /** The checkbox is shown only when there is something to remove (a card) or to ask about (a board). */
  showCheckbox: boolean;
  /** Ticked by default on Delete, unticked on Archive. */
  defaultChecked: boolean;
  danger?: boolean;
  onConfirm: (removeWorktrees: boolean) => void;
  onCancel: () => void;
}

/** Archive or Delete with the "Also remove its worktrees" checkbox. */
export function ClearDialog({
  title,
  message,
  confirmLabel,
  showCheckbox,
  defaultChecked,
  danger = true,
  onConfirm,
  onCancel,
}: ClearDialogProps) {
  const [checked, setChecked] = useState(defaultChecked);
  return (
    <Dialog title={title} onClose={onCancel}>
      <div className="dialog__body">
        <p>{message}</p>
        {showCheckbox && (
          <label
            className="check"
            title="Remove the worktree folders from disk; the branches are kept"
          >
            <input
              type="checkbox"
              checked={checked}
              onChange={(e) => setChecked(e.target.checked)}
            />
            Also remove its worktrees
          </label>
        )}
      </div>
      <div className="dialog__actions">
        <button
          type="button"
          className="btn"
          onClick={onCancel}
          data-autofocus
          title="Close without changing anything"
        >
          Cancel
        </button>
        <button
          type="button"
          className={danger ? 'btn btn--danger' : 'btn btn--primary'}
          onClick={() => onConfirm(showCheckbox && checked)}
          title={confirmLabel}
        >
          {confirmLabel}
        </button>
      </div>
    </Dialog>
  );
}

/**
 * "Remove worktrees…" of a board or a column. Mounted when the menu entry is chosen: it asks the
 * core for the list, tells the user when there is nothing to remove, otherwise shows the list,
 * and after the confirmation removes the worktrees and reports what happened in a toast.
 */
export function RemoveWorktreesFlow({
  scope: requestedScope,
  subject,
  onDone,
}: {
  scope: WorktreesScope;
  /** Names the scope in sentences, for example `the column "Doing"`. */
  subject: string;
  onDone: () => void;
}) {
  const core = useCore();
  const { state, actions, dispatch } = useApp();
  // The scope is read once, when the flow opens: a new object on each render must not repeat it.
  const [scope] = useState(requestedScope);
  const [preview, setPreview] = useState<Extract<RemovalPreview, { kind: 'ready' }> | null>(null);
  const [working, setWorking] = useState(false);
  const dirty = useDirtyPrompt();
  const actionsRef = useRef(actions);
  const doneRef = useRef(onDone);
  useEffect(() => {
    actionsRef.current = actions;
    doneRef.current = onDone;
  });

  useEffect(() => {
    let cancelled = false;
    previewRemoval(core, scope)
      .then((p) => {
        if (cancelled) return;
        if (p.kind === 'ready') {
          setPreview(p);
          return;
        }
        const skipped = p.result.skippedCardIds.length;
        actionsRef.current.info(
          'Worktrees',
          skipped > 0
            ? `No worktrees to remove. ${plural(skipped, 'card with a running session was', 'cards with a running session were')} skipped.`
            : 'No worktrees to remove.',
        );
        doneRef.current();
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        void actionsRef.current.guard(Promise.reject(error));
        doneRef.current();
      });
    return () => {
      cancelled = true;
    };
  }, [core, scope]);

  async function confirm(ready: Extract<RemovalPreview, { kind: 'ready' }>) {
    setWorking(true);
    try {
      const result = await confirmRemoval(core, scope, ready.token, dirty.ask);
      if (result !== null) {
        if (result.failed.length > 0) {
          const lines = result.failed.map((f) => `${f.path}: ${f.message}`).join('; ');
          dispatch({ type: 'error', message: `${summarise(result)} ${lines}` });
        } else {
          actions.info('Worktrees', summarise(result));
        }
      }
    } catch (error) {
      dispatch({ type: 'error', message: userMessage(error) });
    }
    await actions.refresh();
    onDone();
  }

  if (!preview) return null;
  const dirtyCount = preview.worktrees.filter((w) => w.dirty).length;
  // The core closes only the shell that started in a worktree being removed (commands.md 4.20).
  const removedPaths = new Set(preview.worktrees.map((w) => w.path));
  const shellCount = new Set(
    preview.worktrees
      .map((w) => w.cardId)
      .filter((id) => {
        const shell = state.shells[id];
        return shell !== undefined && removedPaths.has(shell.cwd);
      }),
  ).size;
  return (
    <>
      {!working && (
        <Dialog title="Remove worktrees" onClose={onDone} size="wide">
          <div className="dialog__body">
            <p>
              Remove {plural(preview.worktrees.length, 'worktree', 'worktrees')} of {subject}?
              {dirtyCount > 0 &&
                ` ${dirtyCount} of them ${dirtyCount === 1 ? 'has' : 'have'} uncommitted changes.`}{' '}
              The branches are kept, and nothing is archived.
              {shellCount > 0 && ` ${shellWarning(shellCount, false)}`}
            </p>
            {preview.skippedCardIds.length > 0 && (
              <p className="muted">
                {plural(
                  preview.skippedCardIds.length,
                  'card with a running session is',
                  'cards with a running session are',
                )}{' '}
                skipped.
              </p>
            )}
            <ul className="archived__list" aria-label="Worktrees to remove">
              {preview.worktrees.map((w) => (
                <li key={w.worktreeId} className="archived__item">
                  <code className="archived__name">{w.path}</code>
                  {w.dirty && (
                    <span className="muted archived__meta">
                      {plural(w.changedFiles, 'changed file', 'changed files')}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          </div>
          <div className="dialog__actions">
            <button
              type="button"
              className="btn"
              title="Close without removing anything"
              onClick={onDone}
              data-autofocus
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn btn--danger"
              title="Remove these worktrees from disk; the branches are kept"
              onClick={() => void confirm(preview)}
            >
              Remove worktrees
            </button>
          </div>
        </Dialog>
      )}
      {dirty.dialog}
    </>
  );
}
