import { REMOTE_CONTROL_BADGE_LABEL } from '../domain/remoteControl';
import { Icon } from './icons';

/** A small badge shown while Remote Control is connected (issue #12). */
export function RemoteBadge() {
  return (
    <span className="remote-badge" title={REMOTE_CONTROL_BADGE_LABEL}>
      <Icon name="remote" />
      <span aria-hidden="true">Remote</span>
      <span className="visually-hidden">{REMOTE_CONTROL_BADGE_LABEL}</span>
    </span>
  );
}
