import { REMOTE_CONTROL_HELP } from '../domain/remoteControl';
import { useEffect, useId, useState, type FormEvent, type ReactNode } from 'react';
import { toCoreError } from '../core/api';
import type { AgentInfo, AgentKind, NotificationKind, PermissionMode } from '../core/types';
import { userMessage } from '../domain/errors';
import { AGENT_LABEL } from '../domain/format';
import {
  NOTIFICATION_FIELDS,
  NUMERIC_FIELDS,
  buildPatch,
  fieldErrorFrom,
  formFromSettings,
  rangeText,
  validateNumbers,
  type FieldErrors,
  type NumericKey,
  type SettingsForm,
} from '../domain/settings';
import {
  sameInstructions,
  instructionsFromForm,
  sourceNeedsFetch,
  validateInstructionsForm,
} from '../domain/instructions';
import {
  SETTINGS_TABS,
  loadSettingsTab,
  saveSettingsTab,
  tabOfField,
  type SettingsTabId,
} from '../domain/settingsTabs';
import { useApp, useCore } from '../state/AppProvider';
import { ClaudeProfilesSection } from './ClaudeProfiles';
import { Dialog } from './Dialog';
import { InstructionsEditor, useInstructionsPreview } from './InstructionsEditor';
import { Tabs } from './Tabs';
import { MODEL_SUGGESTIONS, PERMISSION_MODES } from './NewCardDialog';

function AgentRow({ agent }: { agent: AgentInfo }) {
  return (
    <li className="agent">
      <strong>{AGENT_LABEL[agent.kind]}</strong>
      {agent.available ? (
        <span className="muted">
          {' '}
          found{agent.programPath ? ` at ${agent.programPath}` : ''}
          {agent.version ? `, version ${agent.version}` : ''}
        </span>
      ) : (
        <span className="form__error"> not found. Check that it is installed.</span>
      )}
      {agent.available && !agent.versionTested && (
        <p role="note" className="notice">
          Untested version{agent.version ? ` ${agent.version}` : ''}.
          {agent.testedRange ? ` Switchyard was tested with ${agent.testedRange}.` : ''} It may
          still work; some signals could be missing.
        </p>
      )}
    </li>
  );
}

/** Every field of the contract's `Settings`, saved with patch semantics through `settings_update`. */
export function SettingsDialog({
  initialTab,
  onClose,
}: {
  /** The tab to show first; by default the last one used. */
  initialTab?: SettingsTabId;
  onClose: () => void;
}) {
  const core = useCore();
  const { state, dispatch } = useApp();
  const initial = state.settings;
  const [form, setForm] = useState<SettingsForm | null>(initial ? formFromSettings(initial) : null);
  const [errors, setErrors] = useState<FieldErrors>({});
  const [busy, setBusy] = useState(false);
  const [agents, setAgents] = useState<AgentInfo[] | null>(null);
  const [agentsError, setAgentsError] = useState<string | null>(null);
  const [probing, setProbing] = useState(false);
  const [tab, setTabState] = useState<SettingsTabId>(() => initialTab ?? loadSettingsTab());
  const globalPreview = useInstructionsPreview(null);
  const uid = useId();
  const fieldId = (name: string) => `${uid}-${name}`;

  // `agents_list` probes again each time; the button asks for another probe.
  const [probeTick, setProbeTick] = useState(0);
  useEffect(() => {
    let cancelled = false;
    core.agentsList().then(
      (list) => {
        if (cancelled) return;
        setAgents(list);
        setAgentsError(null);
        setProbing(false);
      },
      (error: unknown) => {
        if (cancelled) return;
        setAgentsError(userMessage(error));
        setProbing(false);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [core, probeTick]);

  if (!initial || !form) {
    return (
      <Dialog title="Settings" onClose={onClose}>
        <div className="dialog__body">
          <p className="muted">Settings are not loaded yet.</p>
        </div>
        <div className="dialog__actions">
          <button type="button" className="btn" onClick={onClose} data-autofocus>
            Close
          </button>
        </div>
      </Dialog>
    );
  }

  const setTab = (next: SettingsTabId) => {
    setTabState(next);
    saveSettingsTab(next);
  };
  const patch = buildPatch(initial, form);
  const changed = Object.keys(patch).length > 0;
  const set = (change: Partial<SettingsForm>) => setForm({ ...form, ...change });
  const setNumber = (key: NumericKey, value: string) => {
    setForm({ ...form, numbers: { ...form.numbers, [key]: value } });
    setErrors((e) => ({ ...e, [key]: undefined }));
  };
  const setSwitch = (kind: NotificationKind, on: boolean) =>
    setForm({ ...form, notifications: { ...form.notifications, [kind]: on } });

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!initial || !form || busy) return;
    const local = {
      ...validateNumbers(form.numbers),
      ...validateInstructionsForm(form.instructions),
    };
    const firstBad = Object.keys(local)[0];
    if (firstBad !== undefined) {
      setErrors(local);
      const owner = tabOfField(firstBad);
      if (owner) setTab(owner);
      return;
    }
    const toSend = buildPatch(initial, form);
    if (Object.keys(toSend).length === 0) return;
    setBusy(true);
    setErrors({});
    try {
      const saved = await core.settingsUpdate({ patch: toSend });
      dispatch({ type: 'settingsLoaded', settings: saved });
      // A new or changed source is fetched on save (commands.md 4.15); a failure shows at launch.
      if (sourceNeedsFetch(initial.instructions, saved.instructions)) {
        void core.instructionsPreview({ boardId: null, refresh: true }).catch(() => undefined);
      }
      onClose();
    } catch (e) {
      const err = toCoreError(e);
      const mapped = fieldErrorFrom(err);
      setErrors(mapped ? { [mapped.field]: mapped.message } : { form: userMessage(err) });
      const owner = tabOfField(mapped?.field ?? 'form');
      if (owner) setTab(owner);
      setBusy(false);
    }
  }

  function describe(name: string, hint: boolean) {
    const ids = [
      errors[name] ? `${fieldId(name)}-error` : null,
      hint ? `${fieldId(name)}-hint` : null,
    ];
    return ids.filter((i): i is string => i !== null).join(' ') || undefined;
  }

  const tabContent: Record<SettingsTabId, ReactNode> = {
    general: (
      <>
        <p className="muted">
          Repositories are set per board, in Board settings. Each card checks which of them it uses.
        </p>
        <section aria-label="Agents">
          <h3 className="archived__heading">Detected agents</h3>
          {agentsError && (
            <p role="alert" className="form__error">
              {agentsError}
            </p>
          )}
          {agents === null && !agentsError && <p className="muted">Looking for agents.</p>}
          {agents && (
            <ul className="agents" aria-label="Detected agents">
              {agents.map((a) => (
                <AgentRow key={a.kind} agent={a} />
              ))}
            </ul>
          )}
          <button
            type="button"
            className="btn"
            disabled={probing}
            onClick={() => {
              setProbing(true);
              setProbeTick((t) => t + 1);
            }}
          >
            Check again
          </button>
        </section>

        <section aria-label="Defaults">
          <h3 className="archived__heading">Defaults for new cards</h3>
          <label htmlFor={fieldId('agent')} className="field__label">
            Default agent
          </label>
          <select
            id={fieldId('agent')}
            className="input"
            value={form.defaultAgent}
            onChange={(e) => set({ defaultAgent: e.target.value as AgentKind })}
          >
            {(['claudeCode', 'generic'] as const).map((k) => (
              <option key={k} value={k}>
                {AGENT_LABEL[k]}
              </option>
            ))}
          </select>

          <label htmlFor={fieldId('defaultModel')} className="field__label">
            Default model (empty: CLI default)
          </label>
          <input
            id={fieldId('defaultModel')}
            className="input"
            list={fieldId('models')}
            value={form.defaultModel}
            aria-invalid={errors.defaultModel !== undefined}
            aria-describedby={describe('defaultModel', false)}
            onChange={(e) => set({ defaultModel: e.target.value })}
          />
          <datalist id={fieldId('models')}>
            {MODEL_SUGGESTIONS.map((m) => (
              <option key={m} value={m} />
            ))}
          </datalist>
          {errors.defaultModel && (
            <p id={`${fieldId('defaultModel')}-error`} role="alert" className="form__error">
              {errors.defaultModel}
            </p>
          )}

          <label htmlFor={fieldId('mode')} className="field__label">
            Default permission mode
          </label>
          <select
            id={fieldId('mode')}
            className="input"
            value={form.defaultPermissionMode}
            onChange={(e) => set({ defaultPermissionMode: e.target.value as PermissionMode | '' })}
          >
            <option value="">CLI default</option>
            {PERMISSION_MODES.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
          <p className="muted setting__hint">
            Prefills new cards only; existing cards keep theirs.
          </p>

          <label htmlFor={fieldId('claudePath')} className="field__label">
            Path of the claude program (empty: find it on the PATH)
          </label>
          <input
            id={fieldId('claudePath')}
            className="input"
            value={form.claudePath}
            aria-invalid={errors.claudePath !== undefined}
            aria-describedby={describe('claudePath', false)}
            onChange={(e) => {
              set({ claudePath: e.target.value });
              setErrors((x) => ({ ...x, claudePath: undefined }));
            }}
          />
          {errors.claudePath && (
            <p id={`${fieldId('claudePath')}-error`} role="alert" className="form__error">
              {errors.claudePath}
            </p>
          )}
        </section>
      </>
    ),
    profiles: (
      <ClaudeProfilesSection
        defaultProfileId={form.defaultClaudeProfileId}
        onDefaultChange={(id) => set({ defaultClaudeProfileId: id })}
      />
    ),
    instructions: (
      <section aria-label="Instructions">
        <h3 className="archived__heading">Global instructions</h3>
        <p className="muted">
          Added to the system prompt of every Claude Code session Switchyard starts or resumes,
          before the board&apos;s own instructions.
        </p>
        <InstructionsEditor
          idPrefix={fieldId('instructions')}
          level="global"
          value={form.instructions}
          onChange={(instructions) => {
            set({ instructions });
            setErrors((e) => ({
              ...e,
              'instructions.text': undefined,
              'instructions.source.url': undefined,
              'instructions.source.ref': undefined,
              'instructions.source.path': undefined,
            }));
          }}
          errors={errors}
          preview={globalPreview.preview}
          previewError={globalPreview.error}
          refreshing={globalPreview.refreshing}
          refreshDisabled={
            initial.instructions.source === null ||
            !sameInstructions(
              { text: '', source: instructionsFromForm(form.instructions).source },
              { text: '', source: initial.instructions.source },
            )
          }
          onRefresh={() => void globalPreview.load(true)}
        />
      </section>
    ),
    notifications: (
      <>
        <section aria-label="Timers">
          <h3 className="archived__heading">Timers and thresholds</h3>
          <p className="muted">New values apply to timers started after the change.</p>
          {NUMERIC_FIELDS.map((f) => {
            const id = fieldId(f.key);
            const error = errors[f.key];
            return (
              <div key={f.key} className="setting">
                <label htmlFor={id} className="field__label">
                  {f.label}
                </label>
                <div className="setting__control">
                  <input
                    id={id}
                    className="input input--short"
                    inputMode="numeric"
                    value={form.numbers[f.key]}
                    aria-invalid={error !== undefined}
                    aria-describedby={describe(f.key, true)}
                    onChange={(e) => setNumber(f.key, e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn btn--ghost"
                    aria-label={`Reset ${f.label} to ${f.def}`}
                    disabled={form.numbers[f.key] === String(f.def)}
                    onClick={() => setNumber(f.key, String(f.def))}
                  >
                    Default ({f.def})
                  </button>
                </div>
                <p id={`${id}-hint`} className="muted setting__hint">
                  {f.help} {rangeText(f)}
                </p>
                {error && (
                  <p id={`${id}-error`} role="alert" className="form__error">
                    {error}
                  </p>
                )}
              </div>
            );
          })}
        </section>

        <fieldset className="fieldset">
          <legend className="archived__heading">Desktop notifications</legend>
          <p className="muted">
            The core shows a system notification, and an in-app one, only for the kinds that are on.
          </p>
          {NOTIFICATION_FIELDS.map(({ kind, label }) => (
            <label key={kind} className="check">
              <input
                type="checkbox"
                checked={form.notifications[kind]}
                onChange={(e) => setSwitch(kind, e.target.checked)}
              />
              {label}
            </label>
          ))}
        </fieldset>

        <fieldset className="fieldset">
          <legend className="archived__heading">Remote Control</legend>
          <label className="check">
            <input
              type="checkbox"
              checked={form.defaultRemoteControl}
              onChange={(e) => set({ defaultRemoteControl: e.target.checked })}
            />
            Turn on Remote Control for new cards
          </label>
          <p className="muted setting__hint">
            {REMOTE_CONTROL_HELP} Needs a claude.ai subscription login. It only sets the default of
            the switch on a new card.
          </p>
        </fieldset>

        <fieldset className="fieldset">
          <legend className="archived__heading">Power</legend>
          <label className="check">
            <input
              type="checkbox"
              checked={form.keepAwake}
              onChange={(e) => set({ keepAwake: e.target.checked })}
            />
            Keep the computer awake while a session is working
          </label>
          <p className="muted setting__hint">
            While a session is starting, running or stuck, the Mac does not go to sleep when idle.
            The display still turns off, and closing the lid still puts it to sleep.
          </p>
        </fieldset>
      </>
    ),
    tools: (
      <section aria-label="External tools">
        <h3 className="archived__heading">External tools</h3>
        <div className="setting">
          <label htmlFor={fieldId('terminalApp')} className="field__label">
            Terminal application (empty: Terminal)
          </label>
          <div className="setting__control">
            <input
              id={fieldId('terminalApp')}
              className="input"
              value={form.terminalApp}
              placeholder="Terminal"
              aria-invalid={errors.terminalApp !== undefined}
              aria-describedby={describe('terminalApp', true)}
              onChange={(e) => {
                set({ terminalApp: e.target.value });
                setErrors((x) => ({ ...x, terminalApp: undefined }));
              }}
            />
            <button
              type="button"
              className="btn btn--ghost"
              aria-label="Reset Terminal application to Terminal"
              disabled={form.terminalApp === ''}
              onClick={() => {
                set({ terminalApp: '' });
                setErrors((x) => ({ ...x, terminalApp: undefined }));
              }}
            >
              Default (Terminal)
            </button>
          </div>
          <p id={`${fieldId('terminalApp')}-hint`} className="muted setting__hint">
            Open in terminal, in a card&apos;s details, opens its folder with this app. An
            application name, such as iTerm or Ghostty, or a bundle ID.
          </p>
          {errors.terminalApp && (
            <p id={`${fieldId('terminalApp')}-error`} role="alert" className="form__error">
              {errors.terminalApp}
            </p>
          )}
        </div>
      </section>
    ),
  };

  return (
    <Dialog title="Settings" onClose={onClose} size="large">
      <form onSubmit={submit}>
        <div className="dialog__body form settings">
          <Tabs
            label="Settings sections"
            tabs={SETTINGS_TABS.map((t) => ({ ...t, content: tabContent[t.id] }))}
            selected={tab}
            onSelect={(id) => setTab(id as SettingsTabId)}
          />
          {errors.form && (
            <p role="alert" className="form__error">
              {errors.form}
            </p>
          )}
        </div>
        <div className="dialog__actions">
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn btn--primary" disabled={!changed || busy}>
            Save settings
          </button>
        </div>
      </form>
    </Dialog>
  );
}
