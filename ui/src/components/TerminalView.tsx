import { RemoteBadge } from './RemoteBadge';
import { useEffect, useRef, useState } from 'react';
import { FitAddon } from '@xterm/addon-fit';
import { Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { userMessage } from '../domain/errors';
import { binaryStringToBase64, textToBase64 } from '../core/base64';
import type { CardId, ExitSummary } from '../core/types';
import { isAppShortcut } from '../domain/shortcuts';
import { NEWLINE_SEQUENCE, shiftEnterAction } from '../terminal/keys';
import { terminalLinks } from '../terminal/links';
import {
  TerminalProtocolClient,
  sessionTarget,
  shellTarget,
  type TerminalClientState,
} from '../terminal/protocolClient';
import { useCore } from '../state/AppProvider';

const STATE_TEXT: Record<TerminalClientState, string> = {
  idle: 'Connecting',
  attaching: 'Connecting',
  attached: 'Live',
  exited: 'Session ended. The last screen is shown read-only.',
  detached: 'Detached. Another view took over this terminal, or the session is gone.',
};

/**
 * The live terminal of one card, or (`kind: 'shell'`) of its shell, which has the same view, the
 * same links and the same flow control through the `shell_*` commands, but no Shift+Enter mapping
 * and no header or status line (its pane has its own). The live terminal of one card. Mounting attaches, unmounting detaches; closing the view
 * never stops the session. Keyboard input, paste and xterm's own replies go through the
 * `session_write` command; the size follows the container.
 */
export function TerminalView({
  cardId,
  label,
  branch,
  remoteActive = false,
  onSize,
  kind = 'session',
}: {
  cardId: CardId;
  label: string;
  /** The card's branch, shown in the header. */
  branch?: string | null;
  /** Remote Control is connected: shows the badge in the header. */
  remoteActive?: boolean;
  /** Called with the fitted size on mount and whenever it changes. */
  onSize?: (cols: number, rows: number) => void;
  /** The session's terminal (the default) or the card's shell (commands.md 4.20). */
  kind?: 'session' | 'shell';
}) {
  const core = useCore();
  const host = useRef<HTMLDivElement>(null);
  const [clientState, setClientState] = useState<TerminalClientState>('idle');
  const [exit, setExit] = useState<ExitSummary | null>(null);
  const [error, setError] = useState<string | null>(null);
  const onSizeRef = useRef(onSize);
  useEffect(() => {
    onSizeRef.current = onSize;
  });

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    // Cmd+click opens a link in the default browser through the core (issue #21).
    const links = terminalLinks((url) => {
      core.urlOpen({ url }).catch((e: unknown) => setError(userMessage(e)));
    });
    const term = new Terminal({
      linkHandler: links.linkHandler,
      cursorBlink: true,
      scrollback: 5000,
      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
      fontSize: 12.5,
      theme: { background: '#0b0d11', foreground: '#d7dae0', cursor: '#d7dae0' },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(links.addon);
    term.open(el);
    const safeFit = () => {
      try {
        fit.fit();
      } catch {
        // Hidden or zero-sized container: keep the previous size.
      }
    };
    safeFit();
    onSizeRef.current?.(term.cols, term.rows);

    const client = new TerminalProtocolClient(
      kind === 'shell' ? shellTarget(core) : sessionTarget(core),
      term,
      cardId,
      {
        onState: setClientState,
        onExit: setExit,
      },
    );
    const data = term.onData((d) => client.sendInput(textToBase64(d)));
    const binary = term.onBinary((d) => client.sendInput(binaryStringToBase64(d)));

    // Copy and paste: xterm copies the selection on Cmd/Ctrl+C natively; add the terminal
    // convention Ctrl+Shift+C / Ctrl+Shift+V for platforms where Ctrl+C must reach the CLI.
    term.attachCustomKeyEventHandler((event) => {
      // Cmd+Backslash and Option+Cmd+Left/Right belong to the app (the panel, the column
      // switch): the terminal ignores them, so they work with the focus in it (issue #26).
      if (isAppShortcut(event)) return false;
      // Shift+Enter inserts a newline in the prompt instead of submitting (issue #7).
      // Keypress and keyup of the same key are swallowed too, so xterm never sends a CR.
      const shiftEnter = kind === 'shell' ? null : shiftEnterAction(event);
      if (shiftEnter === 'newline') {
        event.preventDefault();
        client.sendInput(textToBase64(NEWLINE_SEQUENCE));
        return false;
      }
      if (shiftEnter === 'swallow') return false;
      if (event.type !== 'keydown' || !event.ctrlKey || !event.shiftKey) return true;
      if (event.code === 'KeyC') {
        const selection = term.getSelection();
        if (selection) void navigator.clipboard.writeText(selection);
        return false;
      }
      if (event.code === 'KeyV') {
        void navigator.clipboard.readText().then((text) => term.paste(text));
        return false;
      }
      return true;
    });

    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        safeFit();
        onSizeRef.current?.(term.cols, term.rows);
        client.resize(term.cols, term.rows);
      });
    });
    observer.observe(el);

    client.attach(term.cols, term.rows).catch((e: unknown) => setError(userMessage(e)));

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      data.dispose();
      binary.dispose();
      void client.dispose();
      term.dispose();
    };
  }, [core, cardId, kind]);

  if (kind === 'shell') {
    return (
      <div className="terminal terminal--shell">
        <div
          ref={host}
          className="terminal__host"
          role="group"
          aria-label={`Shell of ${label}`}
          data-state={clientState}
        />
        {error !== null && (
          <p className="terminal__status" role="alert">
            {error}
          </p>
        )}
      </div>
    );
  }
  return (
    <div className="terminal">
      {(branch != null || remoteActive) && (
        <div className="terminal__header">
          {branch != null && (
            <span>
              <span className="muted">Branch</span> <code>{branch}</code>
            </span>
          )}
          {remoteActive && <RemoteBadge />}
        </div>
      )}
      <div ref={host} className="terminal__host" role="group" aria-label={`Terminal of ${label}`} />
      <p className="terminal__status" aria-live="polite">
        {error ?? STATE_TEXT[clientState]}
        {clientState === 'exited' && exit
          ? ` (${exit.code !== null ? `exit ${exit.code}` : exit.signal !== null ? `signal ${exit.signal}` : 'stopped'})`
          : ''}
      </p>
    </div>
  );
}
