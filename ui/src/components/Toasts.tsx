import { useEffect } from 'react';
import { useApp, useCore } from '../state/AppProvider';
import type { Toast } from '../state/reducer';
import { ConfirmDialog } from './Dialog';

function ToastItem({ toast }: { toast: Toast }) {
  const { actions } = useApp();
  const { id, kind } = toast;
  useEffect(() => {
    if (kind !== 'notification') return;
    const timer = setTimeout(() => actions.dismissToast(id), 10_000);
    return () => clearTimeout(timer);
  }, [actions, id, kind]);
  const cardId = toast.cardId;
  return (
    <li className={`toast toast--${toast.kind}`} role={toast.kind === 'error' ? 'alert' : 'status'}>
      {cardId !== null ? (
        <button
          type="button"
          className="toast__main"
          onClick={() => {
            actions.openCard(cardId);
            actions.dismissToast(toast.id);
          }}
        >
          <strong>{toast.title}</strong>
          <span>{toast.body}</span>
        </button>
      ) : (
        <div className="toast__main">
          <strong>{toast.title}</strong>
          <span>{toast.body}</span>
        </div>
      )}
      {toast.action !== undefined && (
        <button
          type="button"
          className="btn toast__action"
          onClick={() => {
            const run = toast.action?.run;
            actions.dismissToast(toast.id);
            run?.();
          }}
        >
          {toast.action.label}
        </button>
      )}
      <button
        type="button"
        className="btn btn--icon"
        aria-label="Dismiss"
        onClick={() => actions.dismissToast(toast.id)}
      >
        ✕
      </button>
    </li>
  );
}

/** In-app notifications (sy:notification) and error messages. Clicking a notification opens its card. */
export function Toasts() {
  const { state } = useApp();
  return (
    <ul className="toasts" aria-label="Notifications">
      {state.toasts.map((t) => (
        <ToastItem key={t.id} toast={t} />
      ))}
    </ul>
  );
}

/** Quit with live sessions: asks, then calls app_quit with confirmed true. */
export function QuitDialog() {
  const core = useCore();
  const { state, actions } = useApp();
  const request = state.quitRequest;
  if (!request) return null;
  const n = request.liveSessionCount;
  const busy = request.busyShellCardIds.length;
  const sessions =
    n > 0
      ? `${n} ${n === 1 ? 'session is' : 'sessions are'} still running. Quitting stops ${n === 1 ? 'it' : 'them'}. You can resume ${n === 1 ? 'it' : 'them'} when you reopen the app.`
      : '';
  const shells =
    busy > 0
      ? `${busy} ${busy === 1 ? 'shell is' : 'shells are'} running a command. Quitting closes ${busy === 1 ? 'it' : 'them'}, and the command ends.`
      : '';
  return (
    <ConfirmDialog
      title="Quit Switchyard"
      message={[sessions, shells].filter((m) => m !== '').join(' ')}
      confirmLabel={n > 0 ? 'Stop sessions and quit' : 'Close shells and quit'}
      onCancel={actions.dismissQuit}
      onConfirm={() => {
        actions.dismissQuit();
        void actions.guard(core.appQuit({ confirmed: true }));
      }}
    />
  );
}
