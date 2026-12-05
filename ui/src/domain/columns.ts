import type { CardSummary, SessionState, StateGroup } from '../core/types';

/** The five columns of a space, in order (commands.md section 3, state groups). */
export const STATE_GROUPS: readonly { id: StateGroup; label: string; states: SessionState[] }[] = [
  { id: 'draft', label: 'Draft', states: ['draft'] },
  { id: 'working', label: 'Working', states: ['starting', 'running'] },
  {
    id: 'needsMe',
    label: 'Needs me',
    states: ['needsPermission', 'waitingForMe', 'stuck', 'failed'],
  },
  { id: 'stopped', label: 'Stopped', states: ['stopped'] },
  { id: 'ended', label: 'Ended', states: ['ended'] },
];

export const GROUP_LABEL: Record<StateGroup, string> = {
  draft: 'Draft',
  working: 'Working',
  needsMe: 'Needs me',
  stopped: 'Stopped',
  ended: 'Ended',
};

const GROUP_OF: Record<SessionState, StateGroup> = {
  draft: 'draft',
  starting: 'working',
  running: 'working',
  needsPermission: 'needsMe',
  waitingForMe: 'needsMe',
  stuck: 'needsMe',
  failed: 'needsMe',
  stopped: 'stopped',
  ended: 'ended',
};

/** The column a card sits in, from its session state. */
export function groupOf(state: SessionState): StateGroup {
  return GROUP_OF[state];
}

/** The group `delta` columns away from `from`, stopping at the first and the last. */
export function neighbourGroup(from: StateGroup, delta: -1 | 1): StateGroup {
  const index = STATE_GROUPS.findIndex((g) => g.id === from);
  const next = Math.min(STATE_GROUPS.length - 1, Math.max(0, index + delta));
  return STATE_GROUPS[next]?.id ?? from;
}

/** Card order, everywhere (commands.md section 3): creation time, oldest first, then id. */
export function byCreation(a: CardSummary, b: CardSummary): number {
  return a.createdAt - b.createdAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}
