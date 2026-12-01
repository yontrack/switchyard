import { useId, useState, type FormEvent } from 'react';
import { toCoreError } from '../core/api';
import type { SessionState, View, ViewDisplay } from '../core/types';
import { userMessage } from '../domain/errors';
import { ALL_STATES, STATE_LABEL } from '../domain/format';
import { toggle } from '../domain/filters';
import {
  FILTER_TEXT_LIMIT,
  filterFromDraft,
  parseEndedWithin,
  type ViewDraft,
} from '../domain/views';
import { useApp, useCore } from '../state/AppProvider';
import { Dialog } from './Dialog';

interface Props {
  /** Set when an existing custom view is edited; absent when a view is created. */
  viewId?: string;
  initial: ViewDraft;
  onClose: () => void;
}

/**
 * Creates or edits a saved view: its name, its display (a list, or a board grouped by state) and
 * every constraint of the contract's `CardFilter`. Built-in views are never edited here: the
 * entry point for one is "Save as custom view", which creates a new view from its filter.
 */
export function ViewEditorDialog({ viewId, initial, onClose }: Props) {
  const core = useCore();
  const { state, actions } = useApp();
  const [draft, setDraft] = useState<ViewDraft>(initial);
  const [nameError, setNameError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ids = {
    name: useId(),
    display: useId(),
    text: useId(),
    mode: useId(),
    models: useId(),
    repos: useId(),
    within: useId(),
  };
  const editing = viewId !== undefined;
  const patch = (change: Partial<ViewDraft>) => setDraft((d) => ({ ...d, ...change }));
  const withinInvalid = parseEndedWithin(draft.endedWithinHours) === null;
  const valid = draft.name.trim() !== '' && !withinInvalid;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    setError(null);
    setNameError(null);
    const name = draft.name.trim();
    const filter = filterFromDraft(draft);
    try {
      let saved: View;
      if (viewId !== undefined) {
        saved = await core.viewUpdate({ viewId, name, filter, display: draft.display });
      } else {
        saved = await core.viewCreate({ name, filter, display: draft.display });
      }
      await actions.refresh();
      if (!editing) actions.selectView(saved.id);
      onClose();
    } catch (e) {
      const err = toCoreError(e);
      if (err.code === 'invalidArgument' && err.details?.kind === 'validation') {
        if (err.details.field === 'name') {
          setNameError('The name must be 1 to 200 characters.');
        } else {
          setError(userMessage(err));
        }
      } else {
        setError(userMessage(err));
      }
      setBusy(false);
    }
  }

  return (
    <Dialog title={editing ? 'Edit view' : 'Save as view'} onClose={onClose} size="wide">
      <form onSubmit={submit}>
        <div className="dialog__body form">
          <label htmlFor={ids.name} className="field__label">
            Name
          </label>
          <input
            id={ids.name}
            className="input"
            value={draft.name}
            maxLength={200}
            aria-invalid={nameError !== null}
            aria-describedby={nameError ? `${ids.name}-error` : undefined}
            onChange={(e) => patch({ name: e.target.value })}
            data-autofocus
          />
          {nameError && (
            <p id={`${ids.name}-error`} role="alert" className="form__error">
              {nameError}
            </p>
          )}

          <label htmlFor={ids.display} className="field__label">
            Display
          </label>
          <select
            id={ids.display}
            className="input"
            value={draft.display}
            onChange={(e) => patch({ display: e.target.value as ViewDisplay })}
          >
            <option value="list">List</option>
            <option value="boardByState">Board grouped by state</option>
          </select>

          <fieldset className="fieldset">
            <legend className="field__label">Keep the cards that match</legend>
            <label htmlFor={ids.text} className="field__label">
              Text in the title or draft prompt
            </label>
            <input
              id={ids.text}
              className="input"
              value={draft.text}
              maxLength={FILTER_TEXT_LIMIT}
              onChange={(e) => patch({ text: e.target.value })}
            />

            <div role="group" aria-label="States" className="checks">
              <span className="field__label">States (none selected: any)</span>
              {ALL_STATES.map((s: SessionState) => (
                <label key={s} className="check">
                  <input
                    type="checkbox"
                    checked={draft.states.includes(s)}
                    onChange={() => patch({ states: toggle(draft.states, s) })}
                  />
                  {STATE_LABEL[s]}
                </label>
              ))}
            </div>

            {state.tags.length > 0 && (
              <div role="group" aria-label="Tags" className="checks">
                <span className="field__label">Tags (none selected: any)</span>
                {state.tags.map((tag) => (
                  <label key={tag.id} className="check">
                    <input
                      type="checkbox"
                      checked={draft.tagIds.includes(tag.id)}
                      onChange={() => patch({ tagIds: toggle(draft.tagIds, tag.id) })}
                    />
                    {tag.name}
                  </label>
                ))}
                <label htmlFor={ids.mode} className="field__label">
                  A card needs
                </label>
                <select
                  id={ids.mode}
                  className="input"
                  value={draft.tagMode}
                  onChange={(e) => patch({ tagMode: e.target.value === 'all' ? 'all' : 'any' })}
                >
                  <option value="any">any of the selected tags</option>
                  <option value="all">all of the selected tags</option>
                </select>
              </div>
            )}

            <div role="group" aria-label="Boards" className="checks">
              <span className="field__label">Boards (none selected: all)</span>
              {state.boards.map((b) => (
                <label key={b.id} className="check">
                  <input
                    type="checkbox"
                    checked={draft.boardIds.includes(b.id)}
                    onChange={() => patch({ boardIds: toggle(draft.boardIds, b.id) })}
                  />
                  {b.name}
                </label>
              ))}
            </div>

            <label htmlFor={ids.models} className="field__label">
              Models, one per line
            </label>
            <textarea
              id={ids.models}
              className="input input--area"
              rows={2}
              value={draft.models}
              onChange={(e) => patch({ models: e.target.value })}
            />
            <label htmlFor={ids.repos} className="field__label">
              Repositories, one path per line
            </label>
            <textarea
              id={ids.repos}
              className="input input--area"
              rows={2}
              value={draft.repositories}
              onChange={(e) => patch({ repositories: e.target.value })}
            />
            <label htmlFor={ids.within} className="field__label">
              Ended or failed within (hours, empty: no limit)
            </label>
            <input
              id={ids.within}
              className="input"
              inputMode="decimal"
              value={draft.endedWithinHours}
              aria-invalid={withinInvalid}
              onChange={(e) => patch({ endedWithinHours: e.target.value })}
            />
            {withinInvalid && (
              <p role="alert" className="form__error">
                Enter a number of hours above zero.
              </p>
            )}
            <label className="check">
              <input
                type="checkbox"
                checked={draft.includeArchived}
                onChange={(e) => patch({ includeArchived: e.target.checked })}
              />
              Include archived cards
            </label>
          </fieldset>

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
            {editing ? 'Save view' : 'Create view'}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
