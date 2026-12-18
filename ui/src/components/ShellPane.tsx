import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { toCoreError } from '../core/api';
import type { CardId, ShellInfo } from '../core/types';
import { CLOSE_BUSY_SHELL_MESSAGE, SHELL_MIN_HEIGHT } from '../domain/shell';
import { userMessage } from '../domain/errors';
import { useApp, useCore } from '../state/AppProvider';
import { ConfirmDialog } from './Dialog';
import { Icon } from './icons';
import { TerminalView } from './TerminalView';

/** The drag handle between the session terminal and the shell, and the pane itself (issue #37). */
export function ShellPane({
  cardId,
  label,
  shell,
  height,
  maxHeight,
  maximised,
  onResize,
  onMaximise,
  onHide,
}: {
  cardId: CardId;
  /** The card's title, for the terminal's name. */
  label: string;
  shell: ShellInfo;
  /** The height of the pane while it shares the drawer. */
  height: number;
  /** The tallest the pane may be while it shares the drawer. */
  maxHeight: () => number;
  maximised: boolean;
  /** `final` once the drag ends: that is when the height is remembered. */
  onResize: (height: number, final: boolean) => void;
  onMaximise: (maximised: boolean) => void;
  onHide: () => void;
}) {
  const core = useCore();
  const { state, dispatch, actions } = useApp();
  const pane = useRef<HTMLElement>(null);
  const drag = useRef<{ startY: number; startHeight: number } | null>(null);
  const [asking, setAsking] = useState(false);
  const [openFailed, setOpenFailed] = useState(false);

  // Clicking the card's shell button, or Shell in the toolbar, hands the keyboard to the shell.
  // The terminal's own effect has run by now (children first), so xterm's textarea exists.
  const focusRequested = state.shellFocus === cardId;
  useEffect(() => {
    if (!focusRequested) return;
    pane.current?.querySelector<HTMLElement>('textarea')?.focus();
    dispatch({ type: 'shellFocus', cardId: null });
  }, [focusRequested, dispatch]);

  async function close(confirmed: boolean) {
    try {
      await core.shellClose({ cardId, confirmed });
      setAsking(false);
    } catch (e) {
      const err = toCoreError(e);
      if (
        err.code === 'confirmationRequired' &&
        err.details?.kind === 'confirmation' &&
        err.details.confirmation === 'closeBusyShell'
      ) {
        setAsking(true);
        return;
      }
      setAsking(false);
      actions.error(userMessage(err));
    }
  }

  async function openTerminalApp() {
    setOpenFailed(false);
    try {
      await core.cardOpenTerminal({ cardId });
    } catch {
      setOpenFailed(true);
    }
  }

  function clamp(startHeight: number, clientY: number, startY: number): number {
    // Dragging up makes the pane taller.
    return Math.max(SHELL_MIN_HEIGHT, Math.min(maxHeight(), startHeight + (startY - clientY)));
  }
  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.current = { startY: event.clientY, startHeight: height };
  }
  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (d) onResize(clamp(d.startHeight, event.clientY, d.startY), false);
  }
  function onPointerUp(event: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    drag.current = null;
    if (d) onResize(clamp(d.startHeight, event.clientY, d.startY), true);
  }
  function onHandleKey(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    const step = event.shiftKey ? 80 : 24;
    onResize(
      Math.max(
        SHELL_MIN_HEIGHT,
        Math.min(maxHeight(), height + (event.key === 'ArrowUp' ? step : -step)),
      ),
      true,
    );
  }

  return (
    <>
      {!maximised && (
        <div
          className="shell__handle"
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize shell"
          aria-valuenow={height}
          aria-valuemin={SHELL_MIN_HEIGHT}
          aria-valuemax={maxHeight()}
          aria-valuetext={`${height} pixels tall`}
          tabIndex={0}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onKeyDown={onHandleKey}
        />
      )}
      <section
        ref={pane}
        className={maximised ? 'shell shell--maximised' : 'shell'}
        role="region"
        aria-label="Shell"
        style={maximised ? undefined : { height }}
      >
        <header className="shell__header">
          <span className="shell__name">
            <Icon name="terminal" />
            <strong>{shell.program}</strong>
          </span>
          <code className="shell__cwd" title={shell.cwd}>
            {shell.cwd}
          </code>
          {openFailed && <span className="muted">The terminal could not be opened</span>}
          <span className="shell__spacer" />
          <button
            type="button"
            className="btn btn--ghost"
            title="Open this folder in your terminal application (set in Settings)"
            onClick={() => void openTerminalApp()}
          >
            Terminal app
          </button>
          <button
            type="button"
            className="btn btn--ghost shell__glyph"
            aria-pressed={maximised}
            aria-label={maximised ? 'Restore the split' : 'Give the shell the full height'}
            title={maximised ? 'Restore the split' : 'Give the shell the full height'}
            onClick={() => onMaximise(!maximised)}
          >
            <span aria-hidden="true">{maximised ? '⇲' : '⇱'}</span>
          </button>
          <button
            type="button"
            className="btn btn--ghost"
            aria-label="Hide the shell"
            title="Hide the pane; the shell keeps running (⌥⌘T)"
            onClick={onHide}
          >
            <Icon name="chevronDown" />
          </button>
          <button
            type="button"
            className="btn btn--ghost"
            aria-label="End the shell"
            title="End the shell"
            onClick={() => void close(false)}
          >
            <Icon name="close" />
          </button>
        </header>
        <TerminalView key={cardId} cardId={cardId} label={label} kind="shell" />
      </section>
      {asking && (
        <ConfirmDialog
          title="Close the shell"
          message={CLOSE_BUSY_SHELL_MESSAGE}
          confirmLabel="Close shell"
          onCancel={() => setAsking(false)}
          onConfirm={() => void close(true)}
        />
      )}
    </>
  );
}
