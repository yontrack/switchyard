import { stateLabel } from '../domain/format';
import type { SessionState } from '../core/types';

/** The session state badge. It is the machine's state, separate from the column. */
export function StateBadge({
  state,
  backgroundTasks = 0,
}: {
  state: SessionState;
  backgroundTasks?: number;
}) {
  return (
    <span className={`badge badge--${state}`} data-state={state}>
      <span className="badge__icon" aria-hidden="true" />
      <span className="badge__label">{stateLabel(state, backgroundTasks)}</span>
    </span>
  );
}
