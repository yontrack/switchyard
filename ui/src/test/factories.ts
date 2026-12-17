import type { CardDetail, CardSummary, SessionState, SessionStatus } from '../core/types';

export function makeStatus(state: SessionState, extra: Partial<SessionStatus> = {}): SessionStatus {
  return {
    state,
    since: 1_000,
    toolInFlight: null,
    stuckReason: null,
    mode: 'hooks',
    lastSignalAt: null,
    stopRequestedBy: null,
    exit: null,
    backgroundTasks: 0,
    ...extra,
  };
}

let counter = 0;

export function makeCard(overrides: Partial<CardSummary> = {}): CardSummary {
  counter += 1;
  return {
    id: `card-${counter}`,
    boardId: 'board-1',
    flagged: false,
    flagMessage: null,
    favourite: false,
    title: `Card ${counter}`,
    color: null,
    tagIds: [],
    agent: 'claudeCode',
    model: null,
    resolvedModel: null,
    status: makeStatus('draft'),
    notices: [],
    sessionStartedAt: null,
    primaryPath: null,
    branchName: null,
    issue: null,
    attachmentCount: 0,
    noteCount: 0,
    remoteControl: { requested: false, active: false, pending: null },
    repositoryPaths: [],
    costUsd: null,
    hasSession: false,
    resumable: false,
    restartable: false,
    liveSeq: 0,
    archivedAt: null,
    createdAt: 1_000,
    updatedAt: 1_000,
    ...overrides,
  };
}

export function makeDetail(overrides: Partial<CardDetail> = {}): CardDetail {
  return {
    ...makeCard(),
    draftPrompt: '',
    permissionMode: null,
    genericCommand: null,
    directories: [],
    usesBoardRepositories: true,
    claudeConfigDir: null,
    attachments: [],
    ...overrides,
  };
}
