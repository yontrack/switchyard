import { useEffect, useId, useRef, useState } from 'react';
import { toCoreError, type CoreApi } from '../core/api';
import { userMessage } from '../domain/errors';
import type {
  CardDetail,
  CardDirectory,
  CardIssue,
  CardNotice,
  CoreError,
  PermissionMode,
} from '../core/types';
import { NOTICE_TEXT, formatAgo, isFinishedState } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { shellWarning } from '../domain/shell';
import { ConfirmDialog } from './Dialog';
import { issueRef } from './IssueChip';
import { repositoryLabel } from '../domain/repositories';
import { BoardSettingsDialog } from './BoardRepositories';
import { Icon } from './icons';
import { AttachmentStrip, useAttachmentActions } from './Attachments';
import { agentSupportsAttachments, pastedName } from '../domain/attachments';
import { onFileDrop } from '../core/dragdrop';
import { RepositoryChecklist } from './CardRepositories';
import { MODEL_SUGGESTIONS, PERMISSION_MODES } from './NewCardDialog';

// ---------------------------------------------------------------- notices

export function noticeText(notice: CardNotice, now: number = Date.now()): string {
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
    case 'instructionsStale': {
      const what = notice.level === 'board' ? 'Space instructions' : 'Global instructions';
      if (notice.fetchedAt !== null) {
        return `${what} from ${notice.url}: ${notice.error}. Last successful fetch ${formatAgo(notice.fetchedAt, now)}.`;
      }
      return `${what} from ${notice.url} were skipped: ${notice.error}.`;
    }
    case 'remoteControlInactive':
      return "Remote Control requested but not active. See the CLI's message in the terminal.";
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
              <button
                type="button"
                className="btn"
                title="Focus the terminal to answer there"
                onClick={onGoToTerminal}
              >
                <Icon name="terminal" />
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
  const { state: appState } = useApp();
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
  // The core closes the card's shell only when it started in this worktree (commands.md 4.20).
  const shell = appState.shells[cardId];
  const shellNote =
    shell !== undefined && shell.cwd === (step?.path ?? worktree?.path)
      ? ` ${shellWarning(1, true)}`
      : '';
  return (
    <div className="worktree">
      {worktree === null && (
        <span className="muted">New worktree on branch {dir.branchName}, created at start</span>
      )}
      {worktree && !removed && (
        <>
          <span>
            Worktree <code>{worktree.branch}</code>
          </span>
          <button
            type="button"
            className="btn btn--ghost"
            title="Remove the worktree from disk; the branch is kept"
            onClick={() => void remove()}
          >
            <Icon name="folderMinus" />
            Remove worktree
          </button>
        </>
      )}
      {removed && (
        <>
          <span className="muted">
            Worktree removed. The branch <code>{worktree.branch}</code> is kept.
          </span>
          <button
            type="button"
            className="btn btn--ghost"
            title="Create the worktree again on its branch"
            onClick={() => void recreate()}
          >
            <Icon name="folderPlus" />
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
              <code>{worktree?.branch}</code> is kept.{shellNote}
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
              anyway?{shellNote}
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

/**
 * The branch and the worktree path at the top of the drawer, above the prompt (issue #4, decision
 * 16). The only place the path is shown, with Copy path and Open in terminal (issue #15).
 */
export function BranchHeader({ card }: { card: CardDetail }) {
  const core = useCore();
  const [copied, setCopied] = useState<boolean | null>(null);
  const [openFailed, setOpenFailed] = useState(false);
  const primary = card.directories.find((d) => d.role === 'primary') ?? null;
  if (card.branchName === null && primary === null) return null;
  const path = primary?.effectivePath ?? null;
  const created = primary?.worktree != null && primary.worktree.removedAt === null;
  // The folder is on disk: a created worktree that still exists, or a directory used in place.
  const onDisk = primary?.mode === 'inPlace' || (created && primary?.worktree?.exists === true);

  async function openTerminal() {
    setOpenFailed(false);
    try {
      await core.cardOpenTerminal({ cardId: card.id });
    } catch {
      setOpenFailed(true);
    }
  }

  async function copy() {
    if (path === null) return;
    try {
      if (!navigator.clipboard) throw new Error('no clipboard');
      await navigator.clipboard.writeText(path);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }

  return (
    <div className="branch-header" role="group" aria-label="Branch and worktree">
      {card.branchName !== null && (
        <p className="branch-header__line">
          <span className="branch-header__label">Branch</span> <code>{card.branchName}</code>
        </p>
      )}
      {path !== null && (
        <p className="branch-header__line">
          <span className="branch-header__label">
            {created ? 'Worktree' : primary?.mode === 'inPlace' ? 'Directory' : 'Repository'}
          </span>{' '}
          <code className="branch-header__path" title={path}>
            {path}
          </code>
          <button
            type="button"
            className="btn btn--ghost"
            aria-label="Copy path"
            title="Copy the path to the clipboard"
            onClick={() => void copy()}
          >
            <Icon name="copy" />
            Copy path
          </button>
          {onDisk && (
            <button
              type="button"
              className="btn btn--ghost"
              title="Open this folder in your terminal application (set in Settings)"
              onClick={() => void openTerminal()}
            >
              <Icon name="terminal" />
              Open in terminal
            </button>
          )}
          {copied === true && <span className="muted"> Copied</span>}
          {copied === false && <span className="muted"> The path could not be copied</span>}
          {openFailed && <span className="muted"> The terminal could not be opened</span>}
          {!created && primary?.mode === 'newWorktree' && (
            <span className="muted"> The worktree is created when the card starts.</span>
          )}
        </p>
      )}
    </div>
  );
}

/**
 * The card's directories. A draft that follows its board shows a checkbox per board repository.
 * A card created before board repositories shows its stored directories read-only, with "Use board
 * repositories". Once the card has a session its directories are locked (commands.md 4.4).
 */
export function RepositoriesSection({
  card,
  onChanged,
}: {
  card: CardDetail;
  onChanged: () => void;
}) {
  const core = useCore();
  const { state } = useApp();
  const board = state.boards.find((b) => b.id === card.boardId);
  const repositories = board?.repositories ?? [];
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const editable = !card.hasSession;
  const checked = new Set(
    card.directories.flatMap((d) => (d.boardRepositoryId !== null ? [d.boardRepositoryId] : [])),
  );

  async function setSelection(repositoryIds: string[]) {
    setError(null);
    try {
      await core.cardSetRepositories({ cardId: card.id, repositoryIds });
      onChanged();
    } catch (e) {
      setError(userMessage(e));
    }
  }

  const settings = settingsOpen && (
    <BoardSettingsDialog boardId={card.boardId} onClose={() => setSettingsOpen(false)} />
  );
  const errorLine = error && (
    <p role="alert" className="form__error">
      {error}
    </p>
  );

  if (editable && card.usesBoardRepositories) {
    return (
      <div className="repo-section">
        <RepositoryChecklist
          repositories={repositories}
          checked={checked}
          branchName={card.branchName}
          onOpenSettings={() => setSettingsOpen(true)}
          onToggle={(id) =>
            void setSelection(
              repositories
                .filter((r) => (r.id === id ? !checked.has(r.id) : checked.has(r.id)))
                .map((r) => r.id),
            )
          }
        />
        {errorLine}
        {settings}
      </div>
    );
  }

  const primaryRepository = repositories.find((r) => r.primary);
  return (
    <div className="repo-section">
      {card.directories.length === 0 ? (
        <p className="muted">No working directory.</p>
      ) : (
        <ul className="repos" aria-label="Repositories">
          {card.directories.map((dir) => (
            <li key={dir.id} className="repo">
              <div className="repo__head">
                <span className="repo__role">
                  {dir.role === 'primary' ? 'Primary' : 'Additional'}
                </span>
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
      )}
      {editable && !card.usesBoardRepositories && (
        <div className="repo-section__legacy">
          <p className="muted">
            These directories were set before spaces had repositories. They are kept as they are.
          </p>
          <button
            type="button"
            className="btn"
            title="Stop using these directories and follow the space repositories"
            onClick={() => setConfirming(true)}
          >
            <Icon name="repositories" />
            Use space repositories
          </button>
        </div>
      )}
      {errorLine}
      {confirming && (
        <ConfirmDialog
          title="Use space repositories"
          danger={false}
          message={
            <>
              This card will stop using its own directories and use the repositories of its space
              instead
              {primaryRepository
                ? `, starting with ${repositoryLabel(primaryRepository)}`
                : ', with none selected'}
              . The directories now stored on the card are discarded.
            </>
          }
          confirmLabel="Use space repositories"
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false);
            void setSelection(primaryRepository ? [primaryRepository.id] : []);
          }}
        />
      )}
      {settings}
    </div>
  );
}

// ---------------------------------------------------------------- setup: prompt, model, mode

/** The base64 of a clipboard file, without its data URL prefix. */
function readBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      resolve(result.slice(result.indexOf(',') + 1));
    };
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.readAsDataURL(file);
  });
}

function DraftPrompt({
  card,
  onSaved,
  attachable,
}: {
  card: CardDetail;
  onSaved: () => void;
  /** The card's agent passes attachments on (commands.md 4.13). */
  attachable: boolean;
}) {
  const core = useCore();
  const { actions } = useApp();
  const files = useAttachmentActions(core, card, onSaved);
  const zoneRef = useRef<HTMLDivElement>(null);
  const [dropping, setDropping] = useState(false);
  const addPathsRef = useRef(files.addPaths);
  useEffect(() => {
    addPathsRef.current = files.addPaths;
  });
  useEffect(() => {
    if (!attachable) return undefined;
    const over = (x: number | null, y: number | null): boolean => {
      const rect = zoneRef.current?.getBoundingClientRect();
      if (!rect || x === null || y === null) return false;
      return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
    };
    const off = onFileDrop((e) => {
      if (e.type === 'leave') setDropping(false);
      else if (e.type === 'drop') {
        setDropping(false);
        if (over(e.x, e.y)) void addPathsRef.current(e.paths);
      } else setDropping(over(e.x, e.y));
    });
    return () => {
      off();
      setDropping(false);
    };
  }, [attachable]);

  /** An image on the clipboard becomes an attachment; text paste is left alone. */
  function onPaste(e: React.ClipboardEvent<HTMLTextAreaElement>) {
    if (!attachable) return;
    const image = Array.from(e.clipboardData.files).find((f) => f.type.startsWith('image/'));
    if (!image) return;
    e.preventDefault();
    const name = pastedName(image.type, new Date());
    void readBase64(image).then((data) => files.addBytes(name, data));
  }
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
    <div
      className={
        dropping ? 'form attachments-zone attachments-zone--over' : 'form attachments-zone'
      }
      ref={zoneRef}
    >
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
        onPaste={onPaste}
        placeholder="Write and refine the prompt here. It is sent when you start the card."
      />
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
      {attachable && <AttachmentStrip core={core} card={card} actions={files} />}
      {dropping && (
        <p className="attachments-zone__hint" aria-hidden="true">
          Drop to attach
        </p>
      )}
    </div>
  );
}

/**
 * The line a fresh launch puts above the draft prompt of an imported card (commands.md 4.12),
 * shown read-only so that nothing sent to the agent is hidden.
 */
export function IssueContextLine({ issue }: { issue: CardIssue }) {
  const labelId = useId();
  return (
    <div className="issue-context" role="note" aria-labelledby={labelId}>
      <p className="issue-context__line">
        <span id={labelId} className="field__label">
          Added at start
        </span>{' '}
        <code>
          Issue: {issueRef(issue)} — {issue.url}
        </code>
      </p>
      <p className="muted">
        This line is sent before the prompt when the session starts or restarts, so the agent can
        read the issue. A resumed session does not get it again.
      </p>
    </div>
  );
}

export function SetupSection({ card, onChanged }: { card: CardDetail; onChanged: () => void }) {
  const core = useCore();
  const { state: appState } = useApp();
  const attachable = agentSupportsAttachments(appState.agents, card);
  const modelId = useId();
  const permId = useId();
  const agentId = useId();
  const cmdId = useId();
  const modelsId = useId();
  const [model, setModel] = useState(card.model ?? '');
  const [command, setCommand] = useState(card.genericCommand?.join(' ') ?? '');
  const [error, setError] = useState<string | null>(null);
  const state = card.status.state;
  const live = state !== 'draft' && !isFinishedState(state);
  const promptEditable = state === 'draft' || (isFinishedState(state) && card.restartable);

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
      {promptEditable && card.issue !== null && <IssueContextLine issue={card.issue} />}
      {promptEditable && <DraftPrompt card={card} onSaved={onChanged} attachable={attachable} />}
      {!promptEditable && card.draftPrompt !== '' && (
        <p className="muted">The prompt was sent when the session started.</p>
      )}
      {!promptEditable && attachable && card.attachments.length > 0 && (
        <AttachmentStrip core={core} card={card} actions={null} />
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
    </div>
  );
}
