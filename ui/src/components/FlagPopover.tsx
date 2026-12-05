import { useEffect, useId, useRef, useState, type FormEvent, type RefObject } from 'react';
import type { CardSummary } from '../core/types';
import { userMessage } from '../domain/errors';
import { useApp, useCore } from '../state/AppProvider';
import { Icon } from './icons';

/** A flag message is at most 200 characters, counted as the core counts them (commands.md 4.16). */
export const FLAG_MESSAGE_LIMIT = 200;

const WIDTH = 320;

/**
 * The popover that flags a card (commands.md 4.16): the message field with its count, the recent
 * messages (a click fills the field, the cross removes one from the list), Flag and Clear flag.
 * It is placed under `anchor` and closes on Escape, on a click outside and after saving.
 */
export function FlagPopover({
  card,
  anchor,
  onClose,
}: {
  card: CardSummary;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const core = useCore();
  const { state, dispatch } = useApp();
  const [message, setMessage] = useState(card.flagMessage ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const inputId = useId();
  const countId = useId();
  const [position] = useState(() => {
    const rect = anchor.current?.getBoundingClientRect();
    const left = Math.max(
      8,
      Math.min((rect?.right ?? WIDTH) - WIDTH, window.innerWidth - WIDTH - 8),
    );
    return { top: (rect?.bottom ?? 0) + 6, left };
  });

  useEffect(() => {
    function onPointer(event: MouseEvent) {
      const target = event.target as Node;
      if (rootRef.current?.contains(target) || anchor.current?.contains(target)) return;
      onClose();
    }
    document.addEventListener('mousedown', onPointer);
    return () => document.removeEventListener('mousedown', onPointer);
  }, [anchor, onClose]);

  const count = [...message.trim()].length;
  const tooLong = count > FLAG_MESSAGE_LIMIT;

  async function save(flagged: boolean) {
    if (busy || (flagged && tooLong)) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await core.cardSetFlag({
        cardId: card.id,
        flagged,
        ...(flagged ? { message: message.trim() } : {}),
      });
      dispatch({ type: 'cardRead', card: updated });
      onClose();
    } catch (e) {
      setError(userMessage(e));
      setBusy(false);
    }
  }

  async function removeRecent(text: string) {
    try {
      const messages = await core.flagMessageRemove({ message: text });
      dispatch({ type: 'flagMessagesLoaded', messages });
    } catch (e) {
      setError(userMessage(e));
    }
  }

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    void save(true);
  }

  return (
    <div
      ref={rootRef}
      className="flag-popover"
      role="dialog"
      aria-label="Flag card"
      style={{ top: position.top, left: position.left, width: WIDTH }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <form onSubmit={onSubmit}>
        <label htmlFor={inputId} className="field__label">
          Message (optional)
        </label>
        <input
          id={inputId}
          className="input"
          value={message}
          aria-describedby={countId}
          aria-invalid={tooLong}
          onChange={(e) => setMessage(e.target.value)}
          data-autofocus
          autoFocus
        />
        <p
          id={countId}
          className={tooLong ? 'form__error flag-popover__count' : 'muted flag-popover__count'}
        >
          {count} / {FLAG_MESSAGE_LIMIT}
        </p>
        {state.flagMessages.length > 0 && (
          <>
            <h3 className="flag-popover__heading">Recent messages</h3>
            <ul className="flag-popover__recent" aria-label="Recent flag messages">
              {state.flagMessages.map((recent) => (
                <li key={recent} className="flag-popover__item">
                  <button
                    type="button"
                    className="flag-popover__pick"
                    title={recent}
                    onClick={() => setMessage(recent)}
                  >
                    {recent}
                  </button>
                  <button
                    type="button"
                    className="btn btn--icon flag-popover__remove"
                    aria-label={`Remove the message "${recent}" from the recent messages`}
                    title="Remove from the recent messages"
                    onClick={() => void removeRecent(recent)}
                  >
                    <Icon name="close" />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}
        <div className="flag-popover__actions">
          {card.flagged && (
            <button type="button" className="btn" disabled={busy} onClick={() => void save(false)}>
              Clear flag
            </button>
          )}
          <button type="submit" className="btn btn--primary" disabled={busy || tooLong}>
            Flag
          </button>
        </div>
      </form>
    </div>
  );
}
