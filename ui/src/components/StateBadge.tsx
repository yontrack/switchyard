import { stateLabel } from '../domain/format';
import type { SessionState } from '../core/types';

/** The session state badge. It is the machine's state, separate from the column. */
export function StateBadge({
  state,
  backgroundAgents = 0,
}: {
  state: SessionState;
  backgroundAgents?: number;
}) {
  return (
    <span className={`badge badge--${state}`} data-state={state}>
      <span className="badge__icon" aria-hidden="true" />
      <span className="badge__label">{stateLabel(state, backgroundAgents)}</span>
    </span>
  );
}
