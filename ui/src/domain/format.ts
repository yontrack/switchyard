import type { AgentKind, CardSummary, SessionState } from '../core/types';

export const STATE_LABEL: Record<SessionState, string> = {
  draft: 'Draft',
  starting: 'Starting',
  running: 'Running',
  needsPermission: 'Needs permission',
  waitingForMe: 'Waiting for me',
  stuck: 'Stuck',
  failed: 'Failed',
  ended: 'Ended',
};

/** The badge label: a running card waiting on background agents counts them (issue #25). */
export function stateLabel(state: SessionState, backgroundAgents = 0): string {
  if (state !== 'running' || backgroundAgents <= 0) return STATE_LABEL[state];
  const noun = backgroundAgents === 1 ? 'background agent' : 'background agents';
  return `${STATE_LABEL[state]} · ${backgroundAgents} ${noun}`;
}

export const ALL_STATES: readonly SessionState[] = [
  'draft',
  'starting',
  'running',
  'needsPermission',
  'waitingForMe',
  'stuck',
  'failed',
  'ended',
];

/** Order of the groups of a `boardByState` view (commands.md section 3, card order in a view). */
export const VIEW_STATE_ORDER: readonly SessionState[] = [
  'needsPermission',
  'stuck',
  'failed',
  'waitingForMe',
  'running',
  'starting',
  'ended',
  'draft',
];

const LIVE_STATES: readonly SessionState[] = [
  'starting',
  'running',
  'needsPermission',
  'waitingForMe',
  'stuck',
];
export const isLiveState = (state: SessionState): boolean => LIVE_STATES.includes(state);

export const AGENT_LABEL: Record<AgentKind, string> = {
  claudeCode: 'Claude Code',
  generic: 'Generic terminal',
};

/** The label for cost. Never "bill", "charge" or "price". */
export const COST_LABEL = 'API-equivalent estimate';

export function formatElapsed(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return '<1 min';
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    const rest = minutes % 60;
    return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
  }
  return `${Math.floor(hours / 24)} d`;
}

/** "2 h ago", "<1 min ago". */
export function formatAgo(then: number, now: number): string {
  return `${formatElapsed(now - then)} ago`;
}

export function formatCost(usd: number): string {
  if (usd > 0 && usd < 0.01) return '<$0.01';
  return `$${usd.toFixed(2)}`;
}

export function formatClock(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Same day: HH:MM. Otherwise the date and the time. */
export function formatStarted(ms: number, now: number): string {
  const d = new Date(ms);
  const n = new Date(now);
  if (d.toDateString() === n.toDateString()) return formatClock(ms);
  return `${d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} ${formatClock(ms)}`;
}

export function modelLabel(card: Pick<CardSummary, 'model' | 'resolvedModel'>): string | null {
  return card.resolvedModel?.displayName ?? card.resolvedModel?.id ?? card.model;
}

/** Time the session has run: since the first launch while live, until the exit once over. */
export function cardElapsed(card: CardSummary, now: number): string | null {
  if (card.status.state === 'draft' || card.sessionStartedAt === null) return null;
  const end =
    (card.status.state === 'ended' || card.status.state === 'failed') && card.status.exit
      ? card.status.exit.at
      : now;
  return formatElapsed(end - card.sessionStartedAt);
}

/** The UI shows "silent for N min" only after 60 s (events.md `sy:card-status`). */
export function silentFor(card: CardSummary, now: number): string | null {
  const { state, lastSignalAt, stuckReason } = card.status;
  if (state !== 'running' && state !== 'stuck') return null;
  const since =
    stuckReason?.kind === 'silence' && stuckReason.since !== null
      ? stuckReason.since
      : lastSignalAt;
  if (since === null || now - since < 60_000) return null;
  return formatElapsed(now - since);
}

export const NOTICE_TEXT = {
  answerPromptInTerminal: 'Waiting for your answer in the terminal.',
  answerPromptDetail:
    'This session is waiting for an answer in its terminal before it can start. Usually the CLI is asking whether to trust a folder, once for each additional directory. Answer in the terminal below. The default choice of that dialog exits the session, so choose the option that accepts instead of just pressing Enter.',
  answerPromptToast:
    'Waiting for an answer in its terminal. Open the card and choose the option that accepts; the default exits.',
  additionalDirsHint:
    'The CLI will ask to trust each additional directory at every start. Answer each question in the terminal.',
  failedBeforeStart:
    'The session exited before it started, usually because the trust question was answered with its default "no". Restart it and choose the option that accepts.',
  degradedMode:
    'Degraded mode: no start event arrived from the CLI, so the state follows terminal activity until a hook arrives.',
  transcriptUnavailable: 'The session transcript is unavailable, so some signals are missing.',
} as const;

/**
 * A session that exited before the CLI started it (usually the folder trust question answered with
 * its default "no"). Read from the core's exit summary, so it holds after a restart of the app.
 */
export function failedBeforeStart(card: CardSummary): boolean {
  const state = card.status.state;
  return (
    (state === 'failed' || state === 'ended') &&
    card.restartable &&
    card.status.exit?.reachedSessionStart === false
  );
}
