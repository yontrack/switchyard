import type { AgentInfo, AgentKind, RemoteControlStatus } from '../core/types';

/** Whether the agent's capabilities offer the Remote Control switch (commands.md 4.7). */
export function agentOffersRemoteControl(agents: readonly AgentInfo[], kind: AgentKind): boolean {
  return agents.find((a) => a.kind === kind)?.capabilities.remoteControl ?? false;
}

export const REMOTE_CONTROL_HELP = 'Watch and drive this session from claude.ai or the Claude app.';
export const REMOTE_CONTROL_BADGE_LABEL = 'Remote Control connected';

/** The helper text under the card details switch, by situation. */
export function remoteControlHint(status: RemoteControlStatus, live: boolean): string {
  if (!live) return 'Applies when the session starts or resumes.';
  if (status.pending === 'connect') return 'Will turn on when the card is waiting for you.';
  if (status.pending === 'openPanel') {
    return 'Will open the Remote Control panel when the card is waiting for you; disconnect there.';
  }
  return 'Applies when the session starts or resumes.';
}
