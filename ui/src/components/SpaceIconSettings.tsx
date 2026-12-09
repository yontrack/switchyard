import { useId, useState } from 'react';
import type { Board, Color } from '../core/types';
import { iconTextProblem, monogram, spaceColor } from '../domain/spaces';
import { ColourInput } from './ColourInput';
import { SpaceMonogram } from './SpaceMonogram';

/**
 * Space settings, "Icon": the icon's one or two characters and its colour (commands.md 4.2,
 * "Space icon"). An empty text, or Reset, returns to the values derived from the name and ID.
 * `onSet` runs `board_set_icon`, which always takes both fields, and resolves to an error message.
 */
export function SpaceIconSettings({
  board,
  onSet,
}: {
  board: Board;
  onSet: (text: string | null, color: Color | null) => Promise<string | null>;
}) {
  const textId = useId();
  const [draft, setDraft] = useState(board.iconText ?? '');
  const [seen, setSeen] = useState(board.iconText);
  const [error, setError] = useState<string | null>(null);
  // A new value from outside (the board was read again) replaces the draft.
  if (seen !== board.iconText) {
    setSeen(board.iconText);
    setDraft(board.iconText ?? '');
  }
  const custom = board.iconText !== null || board.iconColor !== null;
  // The preview follows the draft while it is valid.
  const previewText = iconTextProblem(draft) === null ? draft.trim() || null : board.iconText;

  function set(text: string | null, color: Color | null) {
    setError(null);
    void onSet(text, color).then(setError);
  }

  function commitText() {
    const text = draft.trim();
    if (text === (board.iconText ?? '')) return;
    const problem = iconTextProblem(text);
    if (problem !== null) {
      setError(problem);
      return;
    }
    set(text === '' ? null : text, board.iconColor);
  }

  return (
    <div className="space-icon-settings">
      <span className="space-icon-settings__preview">
        <SpaceMonogram space={{ ...board, iconText: previewText }} />
      </span>
      <label htmlFor={textId} className="field__label">
        Letters
      </label>
      <input
        id={textId}
        className="input space-icon-settings__text"
        value={draft}
        placeholder={monogram(board.name)}
        maxLength={8}
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commitText}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            commitText();
          }
        }}
      />
      <ColourInput
        aria-label="Icon colour"
        value={board.iconColor ?? spaceColor(board.id)}
        onCommit={(color) => set(board.iconText, color.toLowerCase())}
      />
      <button
        type="button"
        className="btn btn--ghost"
        disabled={!custom}
        onClick={() => {
          setDraft('');
          set(null, null);
        }}
      >
        Reset
      </button>
      {error && (
        <p role="alert" className="form__error space-icon-settings__error">
          {error}
        </p>
      )}
    </div>
  );
}
