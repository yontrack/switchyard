import { useId, useState, type KeyboardEvent } from 'react';
import { toCoreError } from '../core/api';
import type { ClaudeProfile, ClaudeProfilePatch } from '../core/types';
import { userMessage } from '../domain/errors';
import {
  boardProfileOptions,
  defaultProfileOptions,
  inUseMessage,
  profileFieldError,
  type ProfileFieldError,
} from '../domain/profiles';
import { useApp, useCore } from '../state/AppProvider';

/** A directory text field with the directory picker beside it. */
function DirectoryField({
  id,
  value,
  onChange,
  label,
  describedBy,
  invalid,
  onEnter,
}: {
  id: string;
  value: string;
  onChange: (value: string) => void;
  label: string;
  describedBy?: string;
  invalid: boolean;
  onEnter: () => void;
}) {
  const core = useCore();
  const [pickError, setPickError] = useState<string | null>(null);
  async function browse() {
    setPickError(null);
    try {
      const picked = await core.dialogPickDirectory({
        title: 'Choose a Claude configuration directory',
      });
      if (picked !== null) onChange(picked);
    } catch (e) {
      setPickError(userMessage(e));
    }
  }
  return (
    <>
      <div className="setting__control">
        <input
          id={id}
          className="input"
          aria-label={label}
          value={value}
          placeholder="/Users/you/.claude-work"
          aria-invalid={invalid}
          aria-describedby={describedBy}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e: KeyboardEvent) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              onEnter();
            }
          }}
        />
        <button type="button" className="btn" onClick={() => void browse()}>
          Browse…
        </button>
      </div>
      {pickError && (
        <p role="alert" className="form__error">
          {pickError}
        </p>
      )}
    </>
  );
}

type Editing = { id: string; field: 'name' | 'configDir' } | null;

function ProfileRow({
  profile,
  editing,
  setEditing,
}: {
  profile: ClaudeProfile;
  editing: Editing;
  setEditing: (value: Editing) => void;
}) {
  const core = useCore();
  const { state, actions } = useApp();
  const [value, setValue] = useState('');
  const [error, setError] = useState<ProfileFieldError | null>(null);
  const [busy, setBusy] = useState(false);
  const uid = useId();
  const field = editing?.id === profile.id ? editing.field : null;

  function start(next: 'name' | 'configDir') {
    setValue(next === 'name' ? profile.name : profile.configDir);
    setError(null);
    setEditing({ id: profile.id, field: next });
  }

  async function save() {
    if (field === null || busy) return;
    const patch: ClaudeProfilePatch = field === 'name' ? { name: value } : { configDir: value };
    setBusy(true);
    setError(null);
    try {
      await core.claudeProfileUpdate({ profileId: profile.id, patch });
      await actions.refresh();
      setEditing(null);
    } catch (e) {
      setError(profileFieldError(toCoreError(e), userMessage(e)));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    setBusy(true);
    setError(null);
    try {
      await core.claudeProfileDelete({ profileId: profile.id });
      await actions.refresh();
    } catch (e) {
      const err = toCoreError(e);
      const inUse =
        err.code === 'invalidArgument' &&
        err.details?.kind === 'validation' &&
        err.details.reason === 'profileInUse';
      setError({
        field: 'form',
        message: inUse ? inUseMessage(profile, state.boards, state.settings) : userMessage(e),
      });
    } finally {
      setBusy(false);
    }
  }

  return (
    <li className="cprofile" aria-label={`Claude profile ${profile.name}`}>
      <div className="cprofile__main">
        <strong>{profile.name}</strong>
        <span className="cprofile__path muted" title={profile.configDir}>
          <bdi>{profile.configDir}</bdi>
        </span>
      </div>
      <div className="cprofile__actions">
        <button
          type="button"
          className="btn btn--ghost"
          aria-label={`Rename ${profile.name}`}
          onClick={() => start('name')}
        >
          Rename
        </button>
        <button
          type="button"
          className="btn btn--ghost"
          aria-label={`Change the directory of ${profile.name}`}
          onClick={() => start('configDir')}
        >
          Change directory
        </button>
        <button
          type="button"
          className="btn btn--ghost"
          aria-label={`Delete ${profile.name}`}
          disabled={busy}
          onClick={() => void remove()}
        >
          Delete
        </button>
      </div>
      {field !== null && (
        <div className="cprofile__edit">
          {field === 'name' ? (
            <input
              id={`${uid}-name`}
              className="input"
              aria-label={`New name of ${profile.name}`}
              value={value}
              maxLength={100}
              aria-invalid={error?.field === 'name'}
              onChange={(e) => setValue(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void save();
                }
              }}
              data-autofocus
            />
          ) : (
            <DirectoryField
              id={`${uid}-dir`}
              label={`New directory of ${profile.name}`}
              value={value}
              onChange={setValue}
              invalid={error?.field === 'configDir'}
              onEnter={() => void save()}
            />
          )}
          <div className="cprofile__buttons">
            <button type="button" className="btn" onClick={() => setEditing(null)}>
              Cancel
            </button>
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy}
              onClick={() => void save()}
            >
              Save profile
            </button>
          </div>
          {field === 'configDir' && (
            <p className="muted setting__hint">Only sessions launched from now on use it.</p>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="form__error">
          {error.message}
        </p>
      )}
    </li>
  );
}

/**
 * The profiles of issue #20: each is a named Claude configuration directory. Every change is
 * applied at once through its own command, not with the Save button of the settings form.
 */
export function ClaudeProfilesSection({
  defaultProfileId,
  onDefaultChange,
}: {
  defaultProfileId: string;
  onDefaultChange: (id: string) => void;
}) {
  const core = useCore();
  const { state, actions } = useApp();
  const profiles = state.claudeProfiles;
  const uid = useId();
  const [name, setName] = useState('');
  const [dir, setDir] = useState('');
  const [error, setError] = useState<ProfileFieldError | null>(null);
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState<Editing>(null);

  async function add() {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await core.claudeProfileCreate({ name, configDir: dir });
      await actions.refresh();
      setName('');
      setDir('');
    } catch (e) {
      setError(profileFieldError(toCoreError(e), userMessage(e)));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-label="Claude profiles">
      <h3 className="archived__heading">Claude profiles</h3>
      <p className="muted">
        A profile is a Claude configuration directory (CLAUDE_CONFIG_DIR) with its own settings,
        login and transcripts. Each board picks one in Board settings. Switchyard never creates the
        directory or reads what is inside it. A profile that is not logged in yet shows the CLI's
        own login in the card's terminal.
      </p>
      {profiles.length === 0 ? (
        <p className="muted">No profile yet. Sessions use the built-in Default (~/.claude).</p>
      ) : (
        <ul className="cprofiles" aria-label="Claude profiles">
          {profiles.map((p) => (
            <ProfileRow key={p.id} profile={p} editing={editing} setEditing={setEditing} />
          ))}
        </ul>
      )}

      <div className="cprofile__add" role="group" aria-label="Add a Claude profile">
        <label htmlFor={`${uid}-name`} className="field__label">
          Profile name
        </label>
        <input
          id={`${uid}-name`}
          className="input"
          value={name}
          maxLength={100}
          aria-invalid={error?.field === 'name'}
          aria-describedby={error?.field === 'name' ? `${uid}-name-error` : undefined}
          onChange={(e) => {
            setName(e.target.value);
            if (error?.field === 'name') setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              void add();
            }
          }}
        />
        {error?.field === 'name' && (
          <p id={`${uid}-name-error`} role="alert" className="form__error">
            {error.message}
          </p>
        )}
        <label htmlFor={`${uid}-dir`} className="field__label">
          Configuration directory
        </label>
        <DirectoryField
          id={`${uid}-dir`}
          label="Configuration directory"
          value={dir}
          onChange={(v) => {
            setDir(v);
            if (error?.field === 'configDir') setError(null);
          }}
          invalid={error?.field === 'configDir'}
          describedBy={error?.field === 'configDir' ? `${uid}-dir-error` : undefined}
          onEnter={() => void add()}
        />
        {error?.field === 'configDir' && (
          <p id={`${uid}-dir-error`} role="alert" className="form__error">
            {error.message}
          </p>
        )}
        {error?.field === 'form' && (
          <p role="alert" className="form__error">
            {error.message}
          </p>
        )}
        <div>
          <button type="button" className="btn" disabled={busy} onClick={() => void add()}>
            Add profile
          </button>
        </div>
      </div>

      <label htmlFor={`${uid}-default`} className="field__label">
        Default Claude profile
      </label>
      <select
        id={`${uid}-default`}
        className="input"
        value={defaultProfileId}
        onChange={(e) => onDefaultChange(e.target.value)}
      >
        {defaultProfileOptions(profiles).map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <p className="muted setting__hint">
        Used by boards that do not pick a profile. Saved with the other settings.
      </p>
    </section>
  );
}

/** The select of a board's profile: App default (name), Default, then each profile. */
export function BoardProfileSelect({
  value,
  onChange,
  disabled,
}: {
  /** null: the app default. */
  value: string | null;
  onChange: (value: string | null) => void;
  disabled?: boolean;
}) {
  const { state } = useApp();
  const id = useId();
  const options = boardProfileOptions(state.settings, state.claudeProfiles);
  return (
    <>
      <label htmlFor={id} className="field__label">
        Claude profile
      </label>
      <select
        id={id}
        className="input"
        value={value ?? ''}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value === '' ? null : e.target.value)}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <p className="muted setting__hint">
        The CLAUDE_CONFIG_DIR of the sessions started on this board from now on. A card keeps the
        profile it first launched with.
      </p>
    </>
  );
}
