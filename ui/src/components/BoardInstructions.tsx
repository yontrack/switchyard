import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { toCoreError } from '../core/api';
import type { Board, InstructionsPreview } from '../core/types';
import { userMessage } from '../domain/errors';
import {
  formFromInstructions,
  instructionErrorFrom,
  instructionsFromForm,
  sameInstructions,
  sourceNeedsFetch,
  validateInstructionsForm,
  type InstructionsForm,
} from '../domain/instructions';
import { useCore } from '../state/AppProvider';
import {
  InstructionsEditor,
  InstructionsPreviewDialog,
  useInstructionsPreview,
} from './InstructionsEditor';

/** The Instructions section of Board settings (commands.md 4.15), saved with its own button. */
export function BoardInstructionsSection({
  board,
  openPreviewOnMount = false,
  onSaved,
}: {
  board: Board;
  /** Opens the effective instructions preview once, when mounted (the start-up scene). */
  openPreviewOnMount?: boolean;
  /** Gets the board the core returned. */
  onSaved: (board: Board) => void | Promise<void>;
}) {
  const core = useCore();
  const uid = useId();
  const { preview, error: previewError, refreshing, load } = useInstructionsPreview(board.id);
  const [form, setForm] = useState<InstructionsForm>(() =>
    formFromInstructions(board.instructions),
  );
  const [ignore, setIgnore] = useState(board.ignoreGlobalInstructions);
  const [errors, setErrors] = useState<Partial<Record<string, string>>>({});
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState<InstructionsPreview | null>(null);
  const [showError, setShowError] = useState<string | null>(null);

  const typed = instructionsFromForm(form);
  const dirty =
    !sameInstructions(typed, board.instructions) || ignore !== board.ignoreGlobalInstructions;
  const sourceTyped = sameInstructions(
    { text: '', source: typed.source },
    { text: '', source: board.instructions.source },
  );

  async function save(event: FormEvent) {
    event.preventDefault();
    if (busy || !dirty) return;
    const local = validateInstructionsForm(form);
    if (Object.keys(local).length > 0) {
      setErrors(local);
      return;
    }
    setBusy(true);
    setErrors({});
    try {
      const saved = await core.boardSetInstructions({
        boardId: board.id,
        instructions: typed,
        ignoreGlobalInstructions: ignore,
      });
      setForm(formFromInstructions(saved.instructions));
      setIgnore(saved.ignoreGlobalInstructions);
      await onSaved(saved);
      // A new or changed source is fetched on save (4.15); the warnings follow the saved text.
      void load(sourceNeedsFetch(board.instructions, saved.instructions));
    } catch (e) {
      const mapped = instructionErrorFrom(toCoreError(e));
      setErrors(mapped ? { [mapped.field]: mapped.message } : { form: userMessage(e) });
    } finally {
      setBusy(false);
    }
  }

  async function openPreview() {
    setShowError(null);
    const current = await load(false);
    if (current) setShown(current);
    else setShowError('The preview could not be loaded.');
  }

  const previewOpenedOnMount = useRef(false);
  useEffect(() => {
    if (!openPreviewOnMount || previewOpenedOnMount.current) return;
    previewOpenedOnMount.current = true;
    void openPreview();
    // Once, on mount: `openPreview` changes with every render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openPreviewOnMount]);

  return (
    <form
      className="instructions-board"
      aria-label="Board instructions"
      onSubmit={(e) => void save(e)}
    >
      <label className="check">
        <input
          type="checkbox"
          role="switch"
          checked={ignore}
          onChange={(e) => setIgnore(e.target.checked)}
        />
        Ignore global instructions
      </label>
      <InstructionsEditor
        idPrefix={`${uid}-board-instructions`}
        level="board"
        value={form}
        onChange={(next) => {
          setForm(next);
          setErrors({});
        }}
        errors={errors}
        preview={preview}
        previewError={previewError}
        refreshing={refreshing}
        refreshDisabled={!sourceTyped || board.instructions.source === null}
        onRefresh={() => void load(true)}
      />
      {errors.form && (
        <p role="alert" className="form__error">
          {errors.form}
        </p>
      )}
      {showError && (
        <p role="alert" className="form__error">
          {showError}
        </p>
      )}
      <div className="instructions__actions">
        <button type="submit" className="btn btn--primary" disabled={!dirty || busy}>
          Save instructions
        </button>
        <button
          type="button"
          className="btn"
          disabled={dirty}
          title={dirty ? 'Save first: the preview shows the saved instructions.' : undefined}
          onClick={() => void openPreview()}
        >
          Preview effective instructions
        </button>
      </div>
      {shown && (
        <InstructionsPreviewDialog
          title={`Effective instructions: ${board.name}`}
          preview={shown}
          onClose={() => setShown(null)}
        />
      )}
    </form>
  );
}
