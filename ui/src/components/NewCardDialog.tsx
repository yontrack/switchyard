import { useId, useState, type FormEvent } from 'react';
import { toCoreError } from '../core/api';
import { userMessage } from '../domain/errors';
import type { AgentKind, BoardId, Column, ColumnId, PermissionMode } from '../core/types';
import { AGENT_LABEL } from '../domain/format';
import { useApp, useCore } from '../state/AppProvider';
import { lastDirectory, rememberDirectory } from '../domain/lastDirectory';
import { Dialog } from './Dialog';
import {
  DirectoryRows,
  emptyPrimary,
  rowsBlocked,
  rowsToInputs,
  useInspections,
  type DirRow,
} from './DirectoriesEditor';

export const PERMISSION_MODES: readonly PermissionMode[] = [
  'default',
  'acceptEdits',
  'auto',
  'plan',
  'dontAsk',
  'bypassPermissions',
];

/**
 * CONTRACT-GAP (commands.md section 4.7, `ModelInfo`): no command lists the models the CLI
 * offers, so the model is free text. These are suggestions only, not a model list.
 */
export const MODEL_SUGGESTIONS = ['sonnet', 'opus', 'haiku'];

interface Props {
  boardId: BoardId;
  columns: Column[];
  initialColumnId: ColumnId;
  onClose: () => void;
}

export function NewCardDialog({ boardId, columns, initialColumnId, onClose }: Props) {
  const core = useCore();
  const { state, actions } = useApp();
  const settings = state.settings;
  const [title, setTitle] = useState('');
  const [columnId, setColumnId] = useState(initialColumnId);
  const [agent, setAgent] = useState<AgentKind>(settings?.defaultAgent ?? 'claudeCode');
  const [model, setModel] = useState(settings?.defaultModel ?? '');
  const [permission, setPermission] = useState<PermissionMode | ''>(
    settings?.defaultPermissionMode ?? '',
  );
  const [command, setCommand] = useState('');
  const [prompt, setPrompt] = useState('');
  const [rows, setRows] = useState<DirRow[]>(() => [emptyPrimary(lastDirectory(boardId))]);
  const infos = useInspections(rows);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ids = {
    title: useId(),
    column: useId(),
    agent: useId(),
    model: useId(),
    perm: useId(),
    cmd: useId(),
    prompt: useId(),
    models: useId(),
  };

  const commandArgv = command.trim().split(/\s+/).filter(Boolean);
  const valid =
    title.trim() !== '' &&
    (agent !== 'generic' || commandArgv.length > 0) &&
    !rowsBlocked(rows, infos);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    setError(null);
    const directories = rowsToInputs(rows);
    try {
      // The contract's `CardCreateRequest.directories` is validated before anything is created, so
      // a directory error leaves no card behind and the dialog stays open to fix it.
      const card = await core.cardCreate({
        boardId,
        columnId,
        title: title.trim(),
        model: model.trim() === '' ? null : model.trim(),
        permissionMode: permission === '' ? null : permission,
        agent,
        ...(agent === 'generic' ? { genericCommand: commandArgv } : {}),
        ...(prompt !== '' ? { draftPrompt: prompt } : {}),
        ...(directories.length > 0 ? { directories } : {}),
      });
      const primary = directories.find((d) => d.role === 'primary');
      if (primary) rememberDirectory(boardId, primary.path);
      await actions.refresh();
      actions.openCard(card.id);
      onClose();
    } catch (e) {
      const err = toCoreError(e);
      setError(
        err.code === 'directoryNotFound'
          ? 'A directory does not exist. Fix the path, or clear it and set it later from the card.'
          : err.code === 'notAGitRepository'
            ? 'A new worktree needs a folder inside a git repository. Choose "Work in place" or another folder.'
            : userMessage(err),
      );
      setBusy(false);
    }
  }

  return (
    <Dialog title="New card" onClose={onClose}>
      <form onSubmit={submit}>
        <div className="dialog__body form">
          <ol className="first-steps muted" aria-label="First steps">
            <li>Name the card.</li>
            <li>Choose the folder the agent works in.</li>
            <li>Write the prompt.</li>
            <li>Press Start on the card.</li>
          </ol>
          <label htmlFor={ids.title} className="field__label">
            Title
          </label>
          <input
            id={ids.title}
            className="input"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            maxLength={200}
            data-autofocus
          />
          <label htmlFor={ids.column} className="field__label">
            Column
          </label>
          <select
            id={ids.column}
            className="input"
            value={columnId}
            onChange={(e) => setColumnId(e.target.value)}
          >
            {columns.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
          <label htmlFor={ids.agent} className="field__label">
            Agent
          </label>
          <select
            id={ids.agent}
            className="input"
            value={agent}
            onChange={(e) => setAgent(e.target.value as AgentKind)}
          >
            {(['claudeCode', 'generic'] as const).map((k) => (
              <option key={k} value={k}>
                {AGENT_LABEL[k]}
              </option>
            ))}
          </select>
          {agent === 'generic' ? (
            <>
              <label htmlFor={ids.cmd} className="field__label">
                Command
              </label>
              <input
                id={ids.cmd}
                className="input"
                value={command}
                onChange={(e) => setCommand(e.target.value)}
                placeholder="e.g. bash"
              />
            </>
          ) : (
            <>
              <label htmlFor={ids.model} className="field__label">
                Model (empty: CLI default)
              </label>
              <input
                id={ids.model}
                className="input"
                list={ids.models}
                value={model}
                onChange={(e) => setModel(e.target.value)}
              />
              <datalist id={ids.models}>
                {MODEL_SUGGESTIONS.map((m) => (
                  <option key={m} value={m} />
                ))}
              </datalist>
              <label htmlFor={ids.perm} className="field__label">
                Permission mode
              </label>
              <select
                id={ids.perm}
                className="input"
                value={permission}
                onChange={(e) => setPermission(e.target.value as PermissionMode | '')}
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
          <fieldset className="dirs">
            <legend>Working directory</legend>
            <DirectoryRows rows={rows} infos={infos} onChange={setRows} />
            <p className="muted">
              The agent starts in the primary directory. Clear it to choose later; a card cannot
              start without one. Directories are locked once the card has started.
            </p>
          </fieldset>
          <label htmlFor={ids.prompt} className="field__label">
            Draft prompt
          </label>
          <textarea
            id={ids.prompt}
            className="input input--area"
            rows={4}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
          />
          {error && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}
        </div>
        <div className="dialog__actions">
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn btn--primary" disabled={!valid || busy}>
            Create card
          </button>
        </div>
      </form>
    </Dialog>
  );
}
