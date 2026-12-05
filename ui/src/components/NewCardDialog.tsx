import { useId, useState, type FormEvent } from 'react';
import { userMessage } from '../domain/errors';
import type {
  AgentKind,
  BoardId,
  Column,
  ColumnId,
  PermissionMode,
  RepositoryId,
} from '../core/types';
import { AGENT_LABEL } from '../domain/format';
import { REMOTE_CONTROL_HELP, agentOffersRemoteControl } from '../domain/remoteControl';
import { useApp, useCore } from '../state/AppProvider';
import { BoardSettingsDialog } from './BoardRepositories';
import { RepositoryChecklist } from './CardRepositories';
import { Dialog } from './Dialog';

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
export const MODEL_SUGGESTIONS = ['haiku', 'sonnet', 'opus', 'fable'];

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
  const [remote, setRemote] = useState(settings?.defaultRemoteControl ?? false);
  const [command, setCommand] = useState('');
  const [prompt, setPrompt] = useState('');
  const repositories = state.boards.find((b) => b.id === boardId)?.repositories ?? [];
  // A new card preselects the board's primary repository (issue #4, decision 7).
  const [checked, setChecked] = useState<ReadonlySet<RepositoryId>>(
    () => new Set(repositories.filter((r) => r.primary).map((r) => r.id)),
  );
  const [settingsOpen, setSettingsOpen] = useState(false);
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
    remote: useId(),
    remoteHelp: useId(),
  };
  const offersRemote = agentOffersRemoteControl(state.agents, agent);

  const commandArgv = command.trim().split(/\s+/).filter(Boolean);
  const valid = title.trim() !== '' && (agent !== 'generic' || commandArgv.length > 0);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    try {
      const card = await core.cardCreate({
        boardId,
        columnId,
        title: title.trim(),
        model: model.trim() === '' ? null : model.trim(),
        permissionMode: permission === '' ? null : permission,
        agent,
        ...(offersRemote ? { remoteControl: remote } : {}),
        repositoryIds: repositories.filter((r) => checked.has(r.id)).map((r) => r.id),
        ...(agent === 'generic' ? { genericCommand: commandArgv } : {}),
        ...(prompt !== '' ? { draftPrompt: prompt } : {}),
      });
      await actions.refresh();
      actions.openCard(card.id);
      onClose();
    } catch (e) {
      setError(userMessage(e));
      setBusy(false);
    }
  }

  return (
    <Dialog title="New card" onClose={onClose}>
      <form onSubmit={submit}>
        <div className="dialog__body form">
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
          {offersRemote && (
            <div className="field__check">
              <label className="check" htmlFor={ids.remote}>
                <input
                  id={ids.remote}
                  type="checkbox"
                  role="switch"
                  checked={remote}
                  aria-describedby={ids.remoteHelp}
                  onChange={(e) => setRemote(e.target.checked)}
                />
                Remote Control
              </label>
              <p id={ids.remoteHelp} className="muted setting__hint">
                {REMOTE_CONTROL_HELP}
              </p>
            </div>
          )}
          <RepositoryChecklist
            repositories={repositories}
            checked={checked}
            onOpenSettings={() => setSettingsOpen(true)}
            onToggle={(id) =>
              setChecked((current) => {
                const next = new Set(current);
                if (!next.delete(id)) next.add(id);
                return next;
              })
            }
          />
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
      {settingsOpen && (
        <BoardSettingsDialog boardId={boardId} onClose={() => setSettingsOpen(false)} />
      )}
    </Dialog>
  );
}
