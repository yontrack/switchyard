import { useEffect, useId, useRef, useState } from 'react';
import { toCoreError, type CoreApi } from '../core/api';
import { userMessage } from '../domain/errors';
import type {
  CardDetail,
  CardDirectory,
  CardDirectoryInput,
  CardNotice,
  CoreError,
  PermissionMode,
} from '../core/types';
import { NOTICE_TEXT } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { ConfirmDialog } from './Dialog';
import { MODEL_SUGGESTIONS, PERMISSION_MODES } from './NewCardDialog';

// ---------------------------------------------------------------- notices

export function noticeText(notice: CardNotice): string {
  switch (notice.kind) {
    case 'answerPromptInTerminal':
      return NOTICE_TEXT.answerPromptDetail;
    case 'degradedMode':
      return NOTICE_TEXT.degradedMode;
    case 'transcriptUnavailable':
      return NOTICE_TEXT.transcriptUnavailable;
    case 'permissionDenied':
      return `Permission denied for ${notice.toolName}${notice.reason ? `: ${notice.reason}` : ''}.`;
    case 'turnError':
      return `The turn ended with an error: ${notice.error}.`;
    case 'sharedWorkingDirectory':
      return `Shared working directory: ${notice.path} is used in place by ${notice.otherCardIds.length} other active ${notice.otherCardIds.length === 1 ? 'card' : 'cards'}. Use a worktree to keep their changes apart.`;
    case 'cliVersionUntested':
      return `Untested CLI version ${notice.found}. Tested range: ${notice.testedRange}. The session still runs, but some signals may be missing.`;
  }
}

export function NoticeList({
  notices,
  onGoToTerminal,
}: {
  notices: readonly CardNotice[];
  /** Offered next to the answer-in-terminal notice. */
  onGoToTerminal?: () => void;
}) {
  if (notices.length === 0) return null;
  return (
    <ul className="notices" aria-label="Notices">
      {notices.map((n, i) => (
        <li key={`${n.kind}-${i}`} className={`notice notice--${n.kind}`}>
          {noticeText(n)}
          {n.kind === 'answerPromptInTerminal' && onGoToTerminal && (
            <>
              {' '}
              <button type="button" className="btn" onClick={onGoToTerminal}>
                Go to terminal
              </button>
            </>
          )}
        </li>
      ))}
    </ul>
  );
}

// ---------------------------------------------------------------- repositories and worktrees

/** Shown when a removed worktree cannot come back because its kept branch was deleted. */
export function RecreateBranchDialog({
  dir,
  onRecreate,
  onCancel,
}: {
  dir: CardDirectory;
  onRecreate: () => void;
  onCancel: () => void;
}) {
  const worktree = dir.worktree;
  return (
    <ConfirmDialog
      title="Branch no longer exists"
      message={
        <>
          The branch <code>{worktree?.branch ?? dir.branchName}</code> was deleted, so the worktree
          at <code>{worktree?.path ?? dir.path}</code> cannot be recreated on it. Recreate the
          branch at its original base <code>{worktree?.baseRef ?? dir.baseRef ?? 'HEAD'}</code>, or
          cancel and leave everything as it is.
        </>
      }
      confirmLabel="Recreate branch and worktree"
      danger={false}
      onCancel={onCancel}
      onConfirm={onRecreate}
    />
  );
}

export function occupiedMessage(path: string): string {
  return `The folder ${path} already holds something else, so the worktree was not recreated. Nothing was deleted or overwritten. Clear or move that folder, then try again.`;
}

export type RestartBlock =
  | { kind: 'branchNotFound'; dir: CardDirectory }
  | { kind: 'worktreePathOccupied'; dir: CardDirectory; path: string };

/**
 * session_start answers branchNotFound or worktreePathOccupied with `details: { kind: "directory",
 * directoryId }` (contract errata 14), which names the blocked directory. When details is null (an
 * older core), fall back to recreating the removed worktrees one by one, as the restart would, and
 * report the first one that is blocked.
 */
export async function findRestartBlock(
  core: CoreApi,
  card: CardDetail,
  error: CoreError,
): Promise<RestartBlock | null> {
  if (error.code !== 'branchNotFound' && error.code !== 'worktreePathOccupied') return null;
  if (error.details?.kind === 'directory') {
    const directoryId = error.details.directoryId;
    const dir = card.directories.find((d) => d.id === directoryId);
    if (dir) {
      if (error.code === 'branchNotFound') return { kind: 'branchNotFound', dir };
      return { kind: 'worktreePathOccupied', dir, path: dir.worktree?.path ?? dir.path };
    }
  }
  return probeRestartBlock(core, card);
}

async function probeRestartBlock(core: CoreApi, card: CardDetail): Promise<RestartBlock | null> {
  for (const dir of card.directories) {
    if (dir.mode !== 'newWorktree' || dir.worktree === null || dir.worktree.removedAt === null) {
      continue;
    }
    try {
      await core.worktreeCreate({ cardId: card.id, directoryId: dir.id });
    } catch (e) {
      const err = toCoreError(e);
      if (err.code === 'branchNotFound') return { kind: 'branchNotFound', dir };
      if (err.code === 'worktreePathOccupied') {
        return { kind: 'worktreePathOccupied', dir, path: dir.worktree.path };
      }
      throw e;
    }
  }
  return null;
}

type RemovalStep = {
  kind: 'removeWorktree' | 'removeDirtyWorktree';
  token: string;
  changedFiles: number | null;
  path: string | null;
};

function WorktreeRow({
  dir,
  cardId,
  onChanged,
}: {
  dir: CardDirectory;
  cardId: string;
  onChanged: () => void;
}) {
  const core = useCore();
  const [step, setStep] = useState<RemovalStep | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [branchPrompt, setBranchPrompt] = useState(false);
  const worktree = dir.worktree;

  async function remove(confirmation?: { kind: RemovalStep['kind']; token: string }) {
    if (!worktree) return;
    setError(null);
    try {
      await core.worktreeRemove(
        confirmation ? { worktreeId: worktree.id, confirmation } : { worktreeId: worktree.id },
      );
      setStep(null);
      onChanged();
    } catch (e) {
      const err = toCoreError(e);
      const d = err.details;
      if (
        err.code === 'confirmationRequired' &&
        d?.kind === 'confirmation' &&
        d.token !== null &&
        (d.confirmation === 'removeWorktree' || d.confirmation === 'removeDirtyWorktree')
      ) {
        setStep({
          kind: d.confirmation,
          token: d.token,
          changedFiles: d.changedFiles,
          path: d.worktreePath,
        });
      } else {
        setStep(null);
        setError(
          err.code === 'worktreeInUse'
            ? 'Stop the session that uses this worktree first.'
            : userMessage(err),
        );
      }
    }
  }

  async function recreate(recreateBranch = false) {
    setError(null);
    try {
      await core.worktreeCreate(
        recreateBranch
          ? { cardId, directoryId: dir.id, recreateBranch: true }
          : { cardId, directoryId: dir.id },
      );
      setBranchPrompt(false);
      onChanged();
    } catch (e) {
      const err = toCoreError(e);
      setBranchPrompt(false);
      if (err.code === 'branchNotFound' && !recreateBranch) {
        setBranchPrompt(true);
      } else if (err.code === 'worktreePathOccupied') {
        setError(occupiedMessage(worktree?.path ?? dir.path));
      } else {
        setError(userMessage(err));
      }
    }
  }

  if (dir.mode !== 'newWorktree') return null;
  const removed = worktree !== null && worktree.removedAt !== null;
  return (
    <div className="worktree">
      {worktree === null && (
        <span className="muted">New worktree on branch {dir.branchName}, created at start</span>
      )}
      {worktree && !removed && (
        <>
          <span>
            Worktree <code>{worktree.branch}</code> <span className="muted">{worktree.path}</span>
          </span>
          <button type="button" className="btn btn--ghost" onClick={() => void remove()}>
            Remove worktree
          </button>
        </>
      )}
      {removed && (
        <>
          <span className="muted">
            Worktree removed. The branch <code>{worktree.branch}</code> is kept.
          </span>
          <button type="button" className="btn btn--ghost" onClick={() => void recreate()}>
            Recreate worktree
          </button>
        </>
      )}
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
      {branchPrompt && (
        <RecreateBranchDialog
          dir={dir}
          onCancel={() => setBranchPrompt(false)}
          onRecreate={() => void recreate(true)}
        />
      )}
      {step?.kind === 'removeWorktree' && (
        <ConfirmDialog
          title="Remove worktree"
          message={
            <>
              Remove the worktree at <code>{step.path ?? worktree?.path}</code>? The branch{' '}
              <code>{worktree?.branch}</code> is kept.
            </>
          }
          confirmLabel="Remove worktree"
          onCancel={() => setStep(null)}
          onConfirm={() => void remove({ kind: step.kind, token: step.token })}
        />
      )}
      {step?.kind === 'removeDirtyWorktree' && (
        <ConfirmDialog
          title="Uncommitted changes"
          message={
            <>
              This worktree has {step.changedFiles ?? 'some'} uncommitted{' '}
              {step.changedFiles === 1 ? 'change' : 'changes'}. Removing it discards them. Remove it
              anyway?
            </>
          }
          confirmLabel="Discard changes and remove"
          onCancel={() => setStep(null)}
          onConfirm={() => void remove({ kind: step.kind, token: step.token })}
        />
      )}
    </div>
  );
}

export function RepositoriesSection({
  card,
  onChanged,
}: {
  card: CardDetail;
  onChanged: () => void;
}) {
  if (card.directories.length === 0) {
    return <p className="muted">No working directory yet.</p>;
  }
  return (
    <ul className="repos" aria-label="Repositories">
      {card.directories.map((dir) => (
        <li key={dir.id} className="repo">
          <div className="repo__head">
            <span className="repo__role">{dir.role === 'primary' ? 'Primary' : 'Additional'}</span>
            <span className="repo__path" title={dir.effectivePath}>
              {dir.path}
            </span>
            <span className="muted">
              {dir.mode === 'newWorktree' ? 'new worktree' : 'in place'}
            </span>
          </div>
          <WorktreeRow dir={dir} cardId={card.id} onChanged={onChanged} />
        </li>
      ))}
    </ul>
  );
}

// ---------------------------------------------------------------- setup: prompt, model, mode, directories

interface DirRow {
  key: number;
  role: 'primary' | 'additional';
  path: string;
  mode: 'inPlace' | 'newWorktree';
  branchName: string;
}

function rowsFrom(card: CardDetail): DirRow[] {
  const rows: DirRow[] = card.directories.map((d, i) => ({
    key: i,
    role: d.role,
    path: d.path,
    mode: d.mode,
    branchName: d.branchName ?? '',
  }));
  return rows.length > 0
    ? rows
    : [{ key: 0, role: 'primary', path: '', mode: 'inPlace', branchName: '' }];
}

function DirectoriesEditor({ card, onSaved }: { card: CardDetail; onSaved: () => void }) {
  const core = useCore();
  const [rows, setRows] = useState<DirRow[]>(() => rowsFrom(card));
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const nextKey = useRef(100);

  function update(key: number, patch: Partial<DirRow>) {
    setSaved(false);
    setRows((rs) => rs.map((r) => (r.key === key ? { ...r, ...patch } : r)));
  }

  async function browse(key: number) {
    const picked = await core.dialogPickDirectory({ title: 'Choose a directory' });
    if (picked) update(key, { path: picked });
  }

  async function save() {
    setError(null);
    const inputs: CardDirectoryInput[] = rows
      .filter((r) => r.path.trim() !== '')
      .map((r) => ({
        role: r.role,
        path: r.path.trim(),
        mode: r.mode,
        ...(r.mode === 'newWorktree' ? { branchName: r.branchName.trim() } : {}),
      }));
    try {
      await core.cardSetDirectories({ cardId: card.id, directories: inputs });
      setSaved(true);
      onSaved();
    } catch (e) {
      const err = toCoreError(e);
      setError(
        err.code === 'directoryNotFound'
          ? 'A directory does not exist.'
          : err.code === 'notAGitRepository'
            ? 'A worktree needs a directory inside a git repository.'
            : userMessage(err),
      );
    }
  }

  return (
    <fieldset className="dirs">
      <legend>Directories</legend>
      {rows.map((row, index) => (
        <div key={row.key} className="dirs__row">
          <span className="dirs__role">
            {row.role === 'primary' ? 'Primary' : `Additional ${index}`}
          </span>
          <input
            className="input"
            aria-label={`${row.role === 'primary' ? 'Primary' : `Additional ${index}`} directory path`}
            value={row.path}
            onChange={(e) => update(row.key, { path: e.target.value })}
            placeholder="/path/to/repository"
          />
          <button type="button" className="btn" onClick={() => void browse(row.key)}>
            Browse
          </button>
          <select
            className="input"
            aria-label={`${row.role === 'primary' ? 'Primary' : `Additional ${index}`} mode`}
            value={row.mode}
            onChange={(e) =>
              update(row.key, {
                mode: e.target.value === 'newWorktree' ? 'newWorktree' : 'inPlace',
              })
            }
          >
            <option value="inPlace">Work in place</option>
            <option value="newWorktree">New worktree</option>
          </select>
          {row.mode === 'newWorktree' && (
            <input
              className="input"
              aria-label={`${row.role === 'primary' ? 'Primary' : `Additional ${index}`} branch name`}
              value={row.branchName}
              onChange={(e) => update(row.key, { branchName: e.target.value })}
              placeholder="new branch name"
            />
          )}
          {row.role === 'additional' && (
            <button
              type="button"
              className="btn btn--ghost"
              onClick={() => setRows((rs) => rs.filter((r) => r.key !== row.key))}
              aria-label={`Remove additional directory ${index}`}
            >
              Remove
            </button>
          )}
        </div>
      ))}
      <div className="dirs__actions">
        <button
          type="button"
          className="btn"
          onClick={() => {
            nextKey.current += 1;
            const key = nextKey.current;
            setRows((rs) => [
              ...rs,
              { key, role: 'additional', path: '', mode: 'inPlace', branchName: '' },
            ]);
          }}
        >
          Add directory
        </button>
        <button type="button" className="btn btn--primary" onClick={() => void save()}>
          Save directories
        </button>
        {saved && <span className="muted">Saved</span>}
      </div>
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
    </fieldset>
  );
}

function DraftPrompt({ card, onSaved }: { card: CardDetail; onSaved: () => void }) {
  const core = useCore();
  const { actions } = useApp();
  const id = useId();
  const [value, setValue] = useState(card.draftPrompt);
  const [error, setError] = useState<string | null>(null);
  const savedRef = useRef(card.draftPrompt);
  const valueRef = useRef(value);
  const inflight = useRef<Promise<void> | null>(null);

  /** Saves `next`; rejects when the core refuses (the message is shown under the field). */
  function save(next: string): Promise<void> {
    if (next === savedRef.current) return Promise.resolve();
    const run = (async () => {
      try {
        await core.cardUpdate({ cardId: card.id, patch: { draftPrompt: next } });
        savedRef.current = next;
        setError(null);
        onSaved();
      } catch (e) {
        setError(userMessage(e));
        throw e;
      }
    })();
    inflight.current = run;
    const clear = () => {
      if (inflight.current === run) inflight.current = null;
    };
    run.then(clear, clear);
    return run;
  }

  /** What Start, Resume and Restart wait for: any save in flight, then the unsaved text. */
  async function flush(): Promise<void> {
    await inflight.current?.catch(() => undefined);
    await save(valueRef.current);
  }

  const saveRef = useRef(save);
  const flushRef = useRef(flush);
  useEffect(() => {
    saveRef.current = save;
    flushRef.current = flush;
    valueRef.current = value;
  });
  const cardId = card.id;
  const { registerFlush } = actions;
  useEffect(() => registerFlush(cardId, () => flushRef.current()), [registerFlush, cardId]);
  useEffect(() => {
    const timer = setTimeout(() => void saveRef.current(value).catch(() => undefined), 700);
    return () => clearTimeout(timer);
  }, [value]);

  return (
    <div className="form">
      <label htmlFor={id} className="field__label">
        Draft prompt
      </label>
      <textarea
        id={id}
        className="input input--area"
        rows={6}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={() => void save(value).catch(() => undefined)}
        placeholder="Write and refine the prompt here. It is sent when you start the card."
      />
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
    </div>
  );
}

export function SetupSection({ card, onChanged }: { card: CardDetail; onChanged: () => void }) {
  const core = useCore();
  const modelId = useId();
  const permId = useId();
  const agentId = useId();
  const cmdId = useId();
  const modelsId = useId();
  const [model, setModel] = useState(card.model ?? '');
  const [command, setCommand] = useState(card.genericCommand?.join(' ') ?? '');
  const [error, setError] = useState<string | null>(null);
  const state = card.status.state;
  const live = state !== 'draft' && state !== 'ended' && state !== 'failed';
  const promptEditable =
    state === 'draft' || ((state === 'ended' || state === 'failed') && card.restartable);

  async function patch(p: Parameters<typeof core.cardUpdate>[0]['patch']) {
    setError(null);
    try {
      await core.cardUpdate({ cardId: card.id, patch: p });
      onChanged();
    } catch (e) {
      setError(userMessage(e));
    }
  }

  return (
    <div className="setup">
      {promptEditable && card.directories.some((d) => d.role === 'additional') && (
        <p className="muted">{NOTICE_TEXT.additionalDirsHint}</p>
      )}
      {promptEditable && <DraftPrompt card={card} onSaved={onChanged} />}
      {!promptEditable && card.draftPrompt !== '' && (
        <p className="muted">The prompt was sent when the session started.</p>
      )}
      <div className="setup__grid">
        <label htmlFor={agentId} className="field__label">
          Agent
        </label>
        <select
          id={agentId}
          className="input"
          value={card.agent}
          disabled={card.hasSession}
          onChange={(e) =>
            void patch({ agent: e.target.value === 'generic' ? 'generic' : 'claudeCode' })
          }
        >
          <option value="claudeCode">Claude Code</option>
          <option value="generic">Generic terminal</option>
        </select>
        {card.agent === 'generic' ? (
          <>
            <label htmlFor={cmdId} className="field__label">
              Command
            </label>
            <input
              id={cmdId}
              className="input"
              value={command}
              disabled={card.hasSession}
              onChange={(e) => setCommand(e.target.value)}
              onBlur={() => {
                const argv = command.trim().split(/\s+/).filter(Boolean);
                if (argv.length > 0) void patch({ genericCommand: argv });
              }}
            />
          </>
        ) : (
          <>
            <label htmlFor={modelId} className="field__label">
              Model
            </label>
            <input
              id={modelId}
              className="input"
              list={modelsId}
              value={model}
              disabled={live}
              placeholder="CLI default"
              onChange={(e) => setModel(e.target.value)}
              onBlur={() => {
                const next = model.trim() === '' ? null : model.trim();
                if (next !== card.model) void patch({ model: next });
              }}
            />
            <datalist id={modelsId}>
              {MODEL_SUGGESTIONS.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
            <label htmlFor={permId} className="field__label">
              Permission mode
            </label>
            <select
              id={permId}
              className="input"
              value={card.permissionMode ?? ''}
              disabled={live}
              onChange={(e) =>
                void patch({
                  permissionMode: e.target.value === '' ? null : (e.target.value as PermissionMode),
                })
              }
            >
              <option value="">CLI default</option>
              {PERMISSION_MODES.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          </>
        )}
      </div>
      {live && (
        <p className="muted">
          Model and permission mode apply to the next launch, so they are locked while the session
          runs.
        </p>
      )}
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
      {!card.hasSession && <DirectoriesEditor card={card} onSaved={onChanged} />}
    </div>
  );
}
