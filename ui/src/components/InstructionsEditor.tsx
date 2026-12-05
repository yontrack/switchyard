import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  BoardId,
  InstructionLevel,
  InstructionSourceStatus,
  InstructionsPreview,
} from '../core/types';
import { userMessage } from '../domain/errors';
import { formatAgo } from '../domain/format';
import {
  INSTRUCTIONS_APPLY_NOTE,
  OVER_LIMIT_TEXT,
  OVER_WARNING_TEXT,
  formatBytes,
  shortCommit,
  type InstructionsForm,
} from '../domain/instructions';
import { useCore, useNow } from '../state/AppProvider';
import { Dialog } from './Dialog';

/** The saved state of the instructions: the preview, loaded from the cache, and Refresh. */
export function useInstructionsPreview(boardId: BoardId | null): {
  preview: InstructionsPreview | null;
  error: string | null;
  refreshing: boolean;
  /** `refresh: true` fetches the sources through the core (up to 10 s each). */
  load: (refresh: boolean) => Promise<InstructionsPreview | null>;
} {
  const core = useCore();
  const [preview, setPreview] = useState<InstructionsPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  // Only the latest request's result is applied: a slow earlier answer must not overwrite it.
  const latest = useRef(0);
  const load = useCallback(
    async (refresh: boolean) => {
      const mine = ++latest.current;
      const current = () => alive.current && latest.current === mine;
      if (refresh) setRefreshing(true);
      try {
        const next = await core.instructionsPreview(
          refresh ? { boardId, refresh: true } : { boardId },
        );
        if (current()) {
          setPreview(next);
          setError(null);
        }
        return next;
      } catch (e) {
        if (current()) setError(userMessage(e));
        return null;
      } finally {
        if (current()) setRefreshing(false);
      }
    },
    [core, boardId],
  );
  useEffect(() => {
    const mine = ++latest.current;
    const current = () => alive.current && latest.current === mine;
    core.instructionsPreview({ boardId }).then(
      (first) => {
        if (current()) setPreview(first);
      },
      (e: unknown) => {
        if (current()) setError(userMessage(e));
      },
    );
  }, [core, boardId]);
  return { preview, error, refreshing, load };
}

/** One source's state: its short commit, how long ago it was fetched, and its error. */
export function SourceStatusLine({
  source,
  now,
}: {
  source: InstructionSourceStatus;
  now: number;
}) {
  const never = source.commit === null && source.fetchedAt === null;
  return (
    <span className="instructions__status">
      {source.commit !== null && (
        <span>
          commit <code>{shortCommit(source.commit)}</code>
        </span>
      )}
      {source.fetchedAt !== null && <span>fetched {formatAgo(source.fetchedAt, now)}</span>}
      {never && source.error === null && <span>not fetched yet</span>}
      {source.error !== null && <span className="form__error">error: {source.error}</span>}
    </span>
  );
}

export function SizeWarnings({ preview }: { preview: InstructionsPreview | null }) {
  if (!preview) return null;
  return (
    <>
      {preview.overLimit && (
        <p role="alert" className="form__error instructions__over-limit">
          {OVER_LIMIT_TEXT}
        </p>
      )}
      {preview.overWarning && !preview.overLimit && (
        <p role="note" className="notice instructions__over-warning">
          {OVER_WARNING_TEXT}
        </p>
      )}
    </>
  );
}

/**
 * The editor of one level of instructions (commands.md 4.15): a repository source and inline
 * Markdown. The same component serves Settings (global) and Space settings.
 */
export function InstructionsEditor({
  idPrefix,
  level,
  value,
  onChange,
  errors,
  preview,
  previewError,
  refreshing,
  refreshDisabled,
  onRefresh,
}: {
  idPrefix: string;
  level: InstructionLevel;
  value: InstructionsForm;
  onChange: (next: InstructionsForm) => void;
  /** Messages by core field name, such as `instructions.source.url`. */
  errors: Partial<Record<string, string>>;
  preview: InstructionsPreview | null;
  previewError: string | null;
  refreshing: boolean;
  /** The source on screen is not the saved one: there is nothing to fetch yet. */
  refreshDisabled: boolean;
  onRefresh: () => void;
}) {
  const now = useNow();
  const id = (name: string) => `${idPrefix}-${name}`;
  const set = (change: Partial<InstructionsForm>) => onChange({ ...value, ...change });
  const status = preview?.sources.find((s) => s.level === level && s.url === value.url.trim());
  const field = (name: 'url' | 'ref' | 'path', label: string, placeholder: string) => {
    const error = errors[`instructions.source.${name}`];
    return (
      <div className="setting">
        <label htmlFor={id(name)} className="field__label">
          {label}
        </label>
        <input
          id={id(name)}
          className="input"
          value={value[name]}
          placeholder={placeholder}
          spellCheck={false}
          aria-invalid={error !== undefined}
          aria-describedby={error ? `${id(name)}-error` : undefined}
          onChange={(e) => set({ [name]: e.target.value })}
        />
        {error && (
          <p id={`${id(name)}-error`} role="alert" className="form__error">
            {error}
          </p>
        )}
      </div>
    );
  };
  const textError = errors['instructions.text'];
  return (
    <div className="instructions">
      <section aria-label="Repository source" className="instructions__source">
        {!value.useRepo ? (
          <button type="button" className="btn" onClick={() => set({ useRepo: true })}>
            Use a repository
          </button>
        ) : (
          <>
            {field('url', 'Repository URL', 'https://github.com/acme/rules.git')}
            {field('ref', 'Ref (branch or tag)', 'default branch')}
            {field('path', 'Path in the repository (a file or a folder)', 'repository root')}
            <div className="instructions__actions">
              <button
                type="button"
                className="btn"
                disabled={refreshing || refreshDisabled}
                title={
                  refreshDisabled ? 'Save first: Refresh fetches the saved source.' : undefined
                }
                onClick={onRefresh}
              >
                {refreshing ? 'Refreshing…' : 'Refresh'}
              </button>
              <button
                type="button"
                className="btn btn--ghost"
                onClick={() => set({ useRepo: false })}
              >
                Remove repository
              </button>
              {status && <SourceStatusLine source={status} now={now} />}
            </div>
          </>
        )}
      </section>

      <label htmlFor={id('text')} className="field__label">
        Inline instructions (Markdown)
      </label>
      <textarea
        id={id('text')}
        className="input input--area instructions__text"
        rows={8}
        spellCheck={false}
        value={value.text}
        aria-invalid={textError !== undefined}
        aria-describedby={textError ? `${id('text')}-error` : undefined}
        onChange={(e) => set({ text: e.target.value })}
      />
      {textError && (
        <p id={`${id('text')}-error`} role="alert" className="form__error">
          {textError}
        </p>
      )}
      <p className="muted setting__hint">{INSTRUCTIONS_APPLY_NOTE}</p>
      <SizeWarnings preview={preview} />
      {previewError && (
        <p role="alert" className="form__error">
          {previewError}
        </p>
      )}
    </div>
  );
}

/** A read-only view of what a new session on the board (or the global level) would be given. */
export function InstructionsPreviewDialog({
  preview,
  title,
  onClose,
}: {
  preview: InstructionsPreview;
  title: string;
  onClose: () => void;
}) {
  const now = useNow();
  return (
    <Dialog title={title} onClose={onClose} size="large">
      <div className="dialog__body form">
        <p className="muted">
          {preview.bytes === 0 ? '0 bytes' : formatBytes(preview.bytes)}. The text is sent after the
          CLI&apos;s own system prompt.
        </p>
        <SizeWarnings preview={preview} />
        {preview.text === '' ? (
          <p className="muted instructions__empty">
            No instructions apply: new sessions get none beyond the CLI&apos;s own.
          </p>
        ) : (
          <pre className="instructions__preview" tabIndex={0} aria-label="Effective instructions">
            {preview.text}
          </pre>
        )}
        <h3 className="dialog__subtitle">Sources</h3>
        {preview.sources.length === 0 ? (
          <p className="muted">No repository takes part.</p>
        ) : (
          <ul className="instructions__sources" aria-label="Sources">
            {preview.sources.map((s) => (
              <li key={`${s.level}-${s.url}-${s.ref ?? ''}-${s.path}`}>
                <strong>{s.level === 'global' ? 'Global' : 'Space'}</strong>{' '}
                <code>
                  {s.url} @ {s.ref ?? 'default branch'}
                </code>
                , path <code>{s.path === '' ? '/' : s.path}</code>{' '}
                <SourceStatusLine source={s} now={now} />
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn btn--primary" onClick={onClose} data-autofocus>
          Close
        </button>
      </div>
    </Dialog>
  );
}
