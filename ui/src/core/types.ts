/**
 * Wire types transcribed from docs/contracts/commands.md (sections 2 to 4) and
 * docs/contracts/events.md (sections 3 and 4). Names, optionality and unions follow the
 * contract exactly. Do not add UI-only types here.
 */

export type EpochMs = number;
export type BoardId = string;
export type CardId = string;
export type TagId = string;
/** One of the seven built-ins: 'builtin:needsMe', 'working', 'stopped', 'recentlyEnded', 'drafts', 'flagged', 'favourites'. */
export type ViewId = string;
export type SessionId = string;
export type LaunchId = string;
export type WorktreeId = string;
/** A board repository (commands.md section 4.2). */
export type RepositoryId = string;
export type DirectoryId = string;
/** A UUID, or the built-in 'builtin:default' (commands.md 4.14). */
export type ClaudeProfileId = string;
/** '#rrggbb', lowercase hex. */
export type Color = string;

export type SessionState =
  | 'draft'
  | 'starting'
  | 'running'
  | 'needsPermission'
  | 'waitingForMe'
  | 'stuck'
  | 'failed'
  | 'ended'
  | 'stopped';
/** The five columns of a space (commands.md section 3); not on the wire. */
export type StateGroup = 'draft' | 'working' | 'needsMe' | 'stopped' | 'ended';
export type AgentKind = 'claudeCode' | 'generic';
export type PermissionMode =
  'default' | 'acceptEdits' | 'auto' | 'bypassPermissions' | 'dontAsk' | 'plan';
export type NotificationKind =
  'needsPermission' | 'waitingForMe' | 'stuck' | 'failed' | 'answerPrompt';
export type StopRequester = 'user' | 'appQuit';
export type SignalMode = 'hooks' | 'activity';

// ---- Errors (commands.md section 2) ----

export type ErrorCode =
  | 'notFound'
  | 'invalidArgument'
  | 'invalidState'
  | 'confirmationRequired'
  | 'sessionActive'
  | 'sessionNotLive'
  | 'notResumable'
  | 'agentUnavailable'
  | 'spawnFailed'
  | 'directoryNotFound'
  | 'notAGitRepository'
  | 'gitFailed'
  | 'branchExists'
  | 'branchNotFound'
  | 'worktreePathOccupied'
  | 'worktreeInUse'
  | 'promptTooLong'
  /** A card would hold more than 20 attachments; details.kind = 'limit' (commands.md 4.13). */
  | 'tooManyAttachments'
  /** A file is over 20 MiB; details.kind = 'limit' (commands.md 4.13). */
  | 'attachmentTooLarge'
  /** gh is missing or not logged in, or the repository is not on GitHub (commands.md 4.12). */
  | 'githubUnavailable'
  /** gh returned any other error (commands.md 4.12). */
  | 'githubFailed'
  /** card_open_terminal: the card's primary directory does not exist on disk (commands.md 4.9). */
  | 'pathMissing'
  /** card_open_terminal: the terminal application could not open it (commands.md 4.9). */
  | 'openFailed'
  | 'storage'
  | 'internal';

export type ConfirmationKind =
  | 'deleteCardWithSession'
  | 'removeWorktree'
  | 'removeDirtyWorktree'
  /** worktrees_remove, first step (commands.md 4.9). */
  | 'removeWorktrees'
  /** worktrees_remove, second step: some have uncommitted changes. */
  | 'removeDirtyWorktrees'
  | 'quitWithLiveSessions'
  /** shell_close on a shell running a command (commands.md 4.20). */
  | 'closeBusyShell';

export type ErrorDetails =
  | { kind: 'validation'; field: string; reason: string }
  | {
      kind: 'confirmation';
      confirmation: ConfirmationKind;
      liveSessionCount: number | null;
      cardIds: CardId[] | null;
      changedFiles: number | null;
      worktreePath: string | null;
      /** Worktree removal only (commands.md 4.9); null otherwise. */
      token: string | null;
      /** worktrees_remove only (commands.md 4.9); null otherwise. */
      worktrees: WorktreeRemovalItem[] | null;
    }
  | { kind: 'git'; exitCode: number | null; stderrFirstLine: string }
  | { kind: 'limit'; limit: number; actual: number }
  | { kind: 'directory'; directoryId: DirectoryId }
  | { kind: 'github'; problem: GitHubProblem; stderrFirstLine: string | null };

/** What went wrong with gh (commands.md section 2 and 4.12). */
export type GitHubProblem = 'ghNotFound' | 'notAuthenticated' | 'notGitHub' | 'failed';

export interface CoreError {
  code: ErrorCode;
  message: string;
  details: ErrorDetails | null;
}

// ---- Shared types (commands.md section 3) ----

export type StuckReason =
  | { kind: 'silence'; since: EpochMs | null }
  | { kind: 'toolTimeout'; toolName: string | null; since: EpochMs }
  | { kind: 'repeatedToolFailures'; count: number }
  | { kind: 'rateLimit' };

export interface ExitSummary {
  code: number | null;
  signal: number | null;
  stopRequestedBy: StopRequester | null;
  sessionEndReason: string | null;
  reachedSessionStart: boolean;
  at: EpochMs;
}

export interface SessionStatus {
  state: SessionState;
  since: EpochMs;
  toolInFlight: { toolName: string | null; since: EpochMs } | null;
  stuckReason: StuckReason | null;
  mode: SignalMode;
  lastSignalAt: EpochMs | null;
  stopRequestedBy: StopRequester | null;
  exit: ExitSummary | null;
  /** Background tasks (subagents, workflows, shells) still running after the main agent stopped; 0 outside running (issue #25). */
  backgroundTasks: number;
}

export type CardNotice =
  | { kind: 'answerPromptInTerminal' }
  | { kind: 'degradedMode' }
  | { kind: 'permissionDenied'; toolName: string; reason: string | null; at: EpochMs }
  | { kind: 'turnError'; error: string; at: EpochMs }
  | { kind: 'sharedWorkingDirectory'; path: string; otherCardIds: CardId[] }
  | { kind: 'cliVersionUntested'; found: string; testedRange: string }
  | { kind: 'transcriptUnavailable' }
  | InstructionsStaleNotice
  /** Remote Control requested but not active (commands.md 4.7 "Remote Control"). */
  | { kind: 'remoteControlInactive' };

/** A repo source's fetch failed at launch (commands.md 4.15). `fetchedAt` null: no cached copy, skipped. */
export interface InstructionsStaleNotice {
  kind: 'instructionsStale';
  level: InstructionLevel;
  url: string;
  fetchedAt: EpochMs | null;
  error: string;
}

export interface Board {
  id: BoardId;
  name: string;
  position: number;
  archivedAt: EpochMs | null;
  createdAt: EpochMs;
  updatedAt: EpochMs;
  cardCount: number;
  /** By position (commands.md section 4.2). */
  repositories: BoardRepository[];
  /** null: the app default (Settings.defaultClaudeProfileId), commands.md 4.14. */
  claudeProfileId: ClaudeProfileId | null;
  /** commands.md 4.15. */
  instructions: Instructions;
  /** true: Settings.instructions is not used for this board's sessions (4.15). */
  ignoreGlobalInstructions: boolean;
  /** One or two characters on the icon; null: derived from the name (4.2, "Space icon"). */
  iconText: string | null;
  /** The icon's colour, lowercase #rrggbb; null: derived from the ID. */
  iconColor: Color | null;
}

export interface BoardRepository {
  id: RepositoryId;
  boardId: BoardId;
  /** Dense from 0 within the board. */
  position: number;
  /** Repository top level (git rev-parse --show-toplevel). */
  path: string;
  /** null: the UI shows the folder name. */
  displayName: string | null;
  /** null: the repository HEAD when the worktree is created. */
  baseRef: string | null;
  /** Default 'sy/'; may be ''. */
  branchPrefix: string;
  /** At most one per board. */
  primary: boolean;
}

export interface Tag {
  id: TagId;
  name: string;
  color: Color;
}

export interface ModelInfo {
  id: string;
  displayName: string | null;
}

export interface CardSummary {
  id: CardId;
  boardId: BoardId;
  /** commands.md 4.16; never changed by the state machine, archive or move. */
  flagged: boolean;
  /** null when not flagged, or flagged without a message. */
  flagMessage: string | null;
  /** commands.md 4.18; never changed by the state machine, archive or move. */
  favourite: boolean;
  title: string;
  color: Color | null;
  tagIds: TagId[];
  agent: AgentKind;
  model: string | null;
  resolvedModel: ModelInfo | null;
  status: SessionStatus;
  notices: CardNotice[];
  sessionStartedAt: EpochMs | null;
  primaryPath: string | null;
  /** The primary directory's branch (commands.md 4.4 branch rule); null when it has none. */
  branchName: string | null;
  /** The GitHub issue the card was imported from (commands.md 4.12); null for cards created by hand. */
  issue: CardIssue | null;
  /** Attachments on the draft prompt (commands.md 4.13). */
  attachmentCount: number;
  /** Private notes on the card, archived cards included (commands.md 4.17). */
  noteCount: number;
  /** Remote Control (commands.md 4.7); always requested false for a Generic card. */
  remoteControl: RemoteControlStatus;
  repositoryPaths: string[];
  costUsd: number | null;
  hasSession: boolean;
  resumable: boolean;
  restartable: boolean;
  liveSeq: number;
  archivedAt: EpochMs | null;
  /** The card's order key (commands.md section 3, card order); never changes. */
  createdAt: EpochMs;
  updatedAt: EpochMs;
}

/** Set by issues_import only, never changed afterwards (commands.md 4.12). */
export interface CardIssue {
  /** 'owner/name', as gh returned it. */
  repo: string;
  number: number;
  url: string;
}

export type DirectoryMode = 'inPlace' | 'newWorktree';

export interface WorktreeInfo {
  id: WorktreeId;
  repoPath: string;
  path: string;
  branch: string;
  baseRef: string;
  createdByCardId: CardId | null;
  createdAt: EpochMs;
  removedAt: EpochMs | null;
  exists: boolean;
}

export interface CardDirectory {
  id: DirectoryId;
  role: 'primary' | 'additional';
  position: number;
  path: string;
  mode: DirectoryMode;
  branchName: string | null;
  baseRef: string | null;
  worktree: WorktreeInfo | null;
  effectivePath: string;
  /** The board repository it comes from; null for explicit directories (commands.md 4.4). */
  boardRepositoryId: RepositoryId | null;
}

/** Explicit directories: legacy, not offered by the UI (commands.md 4.4). */
export interface CardDirectoryInput {
  role: 'primary' | 'additional';
  path: string;
  mode: DirectoryMode;
  branchName?: string;
  baseRef?: string;
}

export interface CardDetail extends CardSummary {
  draftPrompt: string;
  permissionMode: PermissionMode | null;
  genericCommand: string[] | null;
  /** Board-selection draft: computed from the board (commands.md 4.4). */
  directories: CardDirectory[];
  /** false: explicit directories (cards created before revision 4). */
  usesBoardRepositories: boolean;
  /** The current session's recorded profile directory (4.14); null: no session, or the Default profile. */
  claudeConfigDir: string | null;
  /** In the order they were added (commands.md 4.13). */
  attachments: CardAttachment[];
}

export type AttachmentId = string;
export type AttachmentKind = 'image' | 'pdf' | 'other';
export type AttachmentWarning = 'unreadableFormat' | 'textTooLarge';

export interface CardAttachment {
  id: AttachmentId;
  name: string;
  path: string;
  sizeBytes: number;
  kind: AttachmentKind;
  warning: AttachmentWarning | null;
  createdAt: EpochMs;
}

export type AttachmentSource =
  { kind: 'path'; path: string } | { kind: 'bytes'; name: string; data: string };

export interface AttachmentPreview {
  mimeType: string;
  /** Base64 bytes of the image. */
  data: string;
}

export interface WorktreeStatus {
  worktreeId: WorktreeId;
  exists: boolean;
  dirty: boolean;
  changedFiles: number;
  branch: string | null;
}

export interface TokenCounts {
  input: number;
  output: number;
  cacheRead: number;
  cacheCreation: number;
  thinking: number | null;
  source: 'costState' | 'transcript' | 'costStatePlusTranscript';
}

export interface CostEstimate {
  usd: number;
  source: 'statusLine' | 'costState';
  final: boolean;
  incomplete: boolean;
}

export interface SessionMetadata {
  cardId: CardId;
  sessionId: SessionId;
  model: ModelInfo | null;
  startedAt: EpochMs | null;
  activeDurationMs: number;
  cost: CostEstimate | null;
  tokens: TokenCounts | null;
  context: { windowSize: number | null; usedPercentage: number | null } | null;
  rateLimits: {
    fiveHourUsedPercentage: number | null;
    sevenDayUsedPercentage: number | null;
  } | null;
  cliVersion: string | null;
  observedPermissionMode: PermissionMode | null;
  updatedAt: EpochMs;
}

export interface LaunchRecord {
  id: LaunchId;
  kind: 'fresh' | 'resume';
  spawnedAt: EpochMs;
  sessionStartAt: EpochMs | null;
  exitedAt: EpochMs | null;
  exit: ExitSummary | null;
  degraded: boolean;
  cliVersion: string | null;
  /** 4.15; null: no instructions were passed (or a launch before revision 13). */
  instructions: LaunchInstructions | null;
}

export interface SessionRecord {
  id: SessionId;
  cardId: CardId;
  agent: AgentKind;
  cliSessionId: string | null;
  cliSessionConfirmedBy: 'sessionStart' | 'hook' | 'statusLine' | 'transcript' | null;
  /** Recorded at creation (4.14); null: the Default profile, or a Generic session. */
  claudeConfigDir: string | null;
  createdAt: EpochMs;
  endedAt: EpochMs | null;
  launches: LaunchRecord[];
}

export interface CardFilter {
  text?: string;
  tagIds?: TagId[];
  tagMode?: 'any' | 'all';
  states?: SessionState[];
  models?: string[];
  repositories?: string[];
  boardIds?: BoardId[];
  endedWithinMs?: number;
  includeArchived?: boolean;
  /** true: flagged only; false: unflagged only; absent: both (commands.md 4.16). */
  flagged?: boolean;
  /** true: favourites only; false: the others only; absent: both (commands.md 4.18). */
  favourite?: boolean;
}

/** Every view is built in and shown as a list (commands.md 4.6). */
export interface View {
  id: ViewId;
  name: string;
  filter: CardFilter;
  position: number;
  count: number;
  highlight: boolean;
}

/** commands.md 4.7 "Remote Control". */
export interface RemoteControlStatus {
  /** The card's switch; applies to the next launch or resume, and to a live card through `pending`. */
  requested: boolean;
  /** The CLI says Remote Control is connected for the current live launch; false when not live. */
  active: boolean;
  /** A command the core types once the card is waitingForMe; null when not live. */
  pending: 'connect' | 'openPanel' | null;
}

export interface AdapterCapabilities {
  hooks: boolean;
  resume: boolean;
  modelSelection: boolean;
  permissionModes: boolean;
  additionalDirs: boolean;
  initialPrompt: boolean;
  cost: boolean;
  transcript: boolean;
  /** Files attached to the draft prompt reach the agent (commands.md 4.13). */
  attachments: boolean;
  /** Claude Code true, Generic false. */
  remoteControl: boolean;
}

export interface AgentInfo {
  kind: AgentKind;
  displayName: string;
  available: boolean;
  programPath: string | null;
  version: string | null;
  versionTested: boolean;
  testedRange: string | null;
  capabilities: AdapterCapabilities;
}

export interface Settings {
  stuckSilenceMinutes: number;
  toolTimeoutMinutes: number;
  toolFailureThreshold: number;
  startupNoticeSeconds: number;
  degradedAfterSeconds: number;
  notifications: Record<NotificationKind, boolean>;
  defaultAgent: AgentKind;
  defaultModel: string | null;
  defaultPermissionMode: PermissionMode | null;
  claudePath: string | null;
  /** Default 'builtin:default'; the profile of boards whose claudeProfileId is null (4.14). */
  defaultClaudeProfileId: ClaudeProfileId;
  /** The terminal application for card_open_terminal, a name or a bundle ID; null is Terminal. */
  terminalApp: string | null;
  /** Default false: keep the computer awake while a session is starting, running or stuck. */
  keepAwake: boolean;
  /** Global instructions (4.15); default { text: '', source: null }. */
  instructions: Instructions;
  /** Default false; prefills new Claude Code cards only. */
  defaultRemoteControl: boolean;
  /** Default 'full'; the card face in spaces and views. */
  cardDetail: CardDetailMode;
  /** Default false; the left panel shown as the icon rail. */
  panelCollapsed: boolean;
  /** Default []: every board. The boards the views list, shared by every view (4.6). */
  viewSpaceFilter: BoardId[];
}

export type CardDetailMode = 'full' | 'reduced';

export interface CostTotal {
  usd: number;
  cardCount: number;
  cardsWithCost: number;
  incomplete: boolean;
}

export interface SettingsPatch {
  stuckSilenceMinutes?: number;
  toolTimeoutMinutes?: number;
  toolFailureThreshold?: number;
  startupNoticeSeconds?: number;
  degradedAfterSeconds?: number;
  notifications?: Partial<Record<NotificationKind, boolean>>;
  defaultAgent?: AgentKind;
  defaultModel?: string | null;
  defaultPermissionMode?: PermissionMode | null;
  claudePath?: string | null;
  defaultClaudeProfileId?: ClaudeProfileId;
  terminalApp?: string | null;
  keepAwake?: boolean;
  /** Replaces the whole value (4.15). */
  instructions?: Instructions;
  defaultRemoteControl?: boolean;
  cardDetail?: CardDetailMode;
  panelCollapsed?: boolean;
  /** Replaces the whole list; [] is every board. */
  viewSpaceFilter?: BoardId[];
}

/** A named Claude configuration directory (commands.md 4.14). */
export interface ClaudeProfile {
  id: ClaudeProfileId;
  name: string;
  configDir: string;
  createdAt: EpochMs;
  updatedAt: EpochMs;
}

export interface ClaudeProfilePatch {
  name?: string;
  configDir?: string;
}

export type DataEntity =
  | 'board'
  | 'card'
  | 'tag'
  | 'settings'
  | 'worktree'
  | 'claudeProfile'
  /** The recent flag messages changed; ids is [] (events.md 3). */
  | 'flagMessages'
  /** That card's notes changed; ids is [cardId] (commands.md 4.17). */
  | 'cardNotes'
  /** That space's notes changed; ids is [boardId] (commands.md 4.19). */
  | 'boardNotes';

// ---- Commands (commands.md section 4) ----

/** A tab of the Settings dialog, as the start-up scene names it (commands.md 4.1). */
export type StartupSettingsTab =
  'general' | 'profiles' | 'instructions' | 'notifications' | 'tools';

/** The dialog the UI opens once the snapshot is applied (commands.md 4.1, issue #10). */
export type StartupDialog =
  | { kind: 'settings'; tab: StartupSettingsTab }
  | { kind: 'boardSettings'; boardId: BoardId }
  /** Board settings with its "Preview effective instructions" open. */
  | { kind: 'instructionsPreview'; boardId: BoardId };

export interface AppSnapshot {
  seq: number;
  boards: Board[];
  views: View[];
  tags: Tag[];
  settings: Settings;
  /** By name; the built-in Default is not listed (4.14). */
  claudeProfiles: ClaudeProfile[];
  agents: AgentInfo[];
  /** The card to open once the snapshot is applied. Null except in test mode with a scene. */
  startupCard: CardId | null;
  /** The dialog to open after `startupCard`. Null except in test mode with a scene. */
  startupDialog: StartupDialog | null;
  /** Sessions keeping the computer awake now (Settings.keepAwake); 0 while it is off. */
  keepAwakeSessions: number;
}

export interface BoardView {
  seq: number;
  board: Board;
  cards: CardSummary[];
}

export interface CardCreateRequest {
  boardId: BoardId;
  title: string;
  model: string | null;
  permissionMode: PermissionMode | null;
  draftPrompt?: string;
  agent?: AgentKind;
  genericCommand?: string[];
  color?: Color;
  tagIds?: TagId[];
  /** Default: the board's primary repository, if any. */
  repositoryIds?: RepositoryId[];
  /** Legacy explicit directories, not offered by the UI; with it, repositoryIds must be absent. */
  directories?: CardDirectoryInput[];
  /** Default settings.defaultRemoteControl for claudeCode, false for generic; true with generic: invalidArgument. */
  remoteControl?: boolean;
}

export interface CardPatch {
  title?: string;
  draftPrompt?: string;
  agent?: AgentKind;
  genericCommand?: string[] | null;
  model?: string | null;
  permissionMode?: PermissionMode | null;
  /** Any time; true on a Generic card: invalidArgument. */
  remoteControl?: boolean;
}

export interface SessionStartResult {
  sessionId: SessionId;
  launchId: LaunchId;
  status: SessionStatus;
  warnings: CardNotice[];
}

export interface TerminalAttachRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface TerminalAttachResult {
  attachmentId: string;
  launchId: LaunchId;
}

// ---- A shell in a card's worktree (commands.md section 4.20) ----

export interface ShellInfo {
  cardId: CardId;
  /** Absolute path of the directory the shell started in. */
  cwd: string;
  /** The shell's file name, for display. */
  program: string;
  startedAt: EpochMs;
}
export interface ShellOpenRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface ShellAttachRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface ShellAttachResult {
  attachmentId: string;
}
export interface ShellDetachRequest {
  attachmentId: string;
}
export interface ShellAckRequest {
  attachmentId: string;
  seq: number;
}
export interface ShellWriteRequest {
  cardId: CardId;
  /** Base64. */
  data: string;
}
export interface ShellResizeRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface ShellCloseRequest {
  cardId: CardId;
  confirmed: boolean;
}

export interface DirectoryInfo {
  path: string;
  exists: boolean;
  isDirectory: boolean;
  gitRoot: string | null;
  currentBranch: string | null;
  isWorktree: boolean;
}
export interface WorktreeRemoveConfirmation {
  kind: 'removeWorktree' | 'removeDirtyWorktree';
  token: string;
}
export type WorktreesScope =
  | { kind: 'card'; cardId: CardId }
  | { kind: 'cards'; cardIds: CardId[] }
  | { kind: 'board'; boardId: BoardId };
export interface WorktreesRemoveConfirmation {
  kind: 'removeWorktrees' | 'removeDirtyWorktrees';
  token: string;
}
export interface WorktreeRemovalItem {
  worktreeId: WorktreeId;
  cardId: CardId;
  path: string;
  branch: string;
  dirty: boolean;
  changedFiles: number;
}
export interface WorktreeRemovalFailure {
  worktreeId: WorktreeId;
  path: string;
  message: string;
}
export interface WorktreesRemoveResult {
  /** Removed by this call. */
  removed: WorktreeId[];
  /** Left in place: uncommitted changes and keepDirty, or found dirty at removal time without the second step. */
  keptDirty: WorktreeId[];
  /** Cards with a live process, whose worktrees were not touched. */
  skippedCardIds: CardId[];
  failed: WorktreeRemovalFailure[];
}

export type CostScope =
  { kind: 'board'; boardId: BoardId } | { kind: 'view'; viewId: ViewId; boardIds?: BoardId[] };

// Request types: `<Command>Request` per commands.md section 1.
export interface AppQuitRequest {
  confirmed: boolean;
}
export interface DialogPickDirectoryRequest {
  title?: string;
}
export interface DialogPickFilesRequest {
  title?: string;
}
export interface UrlOpenRequest {
  url: string;
}
export interface CardAttachmentsAddRequest {
  cardId: CardId;
  files: AttachmentSource[];
}
export interface CardAttachmentRemoveRequest {
  cardId: CardId;
  attachmentId: AttachmentId;
}
export interface CardAttachmentPreviewRequest {
  cardId: CardId;
  attachmentId: AttachmentId;
}
export interface BoardsListRequest {
  includeArchived?: boolean;
}
export interface BoardGetRequest {
  boardId: BoardId;
}
export interface BoardRepositoryInput {
  /** Any folder inside a git repository; stored as its top level. */
  path: string;
  displayName?: string;
  baseRef?: string;
  branchPrefix?: string;
  /** Default false; true moves the flag to this repository. */
  primary?: boolean;
}
export interface BoardRepositoryPatch {
  displayName?: string | null;
  baseRef?: string | null;
  branchPrefix?: string;
}
export interface BoardCreateRequest {
  name: string;
  repositories?: BoardRepositoryInput[];
}
export interface BoardRepositoryAddRequest {
  boardId: BoardId;
  repository: BoardRepositoryInput;
}
export interface BoardRepositoryUpdateRequest {
  repositoryId: RepositoryId;
  patch: BoardRepositoryPatch;
}
export interface BoardRepositoryRemoveRequest {
  repositoryId: RepositoryId;
}
export interface BoardRepositoryReorderRequest {
  repositoryId: RepositoryId;
  toIndex: number;
}
export interface BoardRepositorySetPrimaryRequest {
  boardId: BoardId;
  /** null: no primary. */
  repositoryId: RepositoryId | null;
}
export interface BoardRenameRequest {
  boardId: BoardId;
  name: string;
}
export interface BoardReorderRequest {
  boardId: BoardId;
  toIndex: number;
}
export interface BoardArchiveRequest {
  boardId: BoardId;
}
export interface BoardUnarchiveRequest {
  boardId: BoardId;
}
export interface CardGetRequest {
  cardId: CardId;
}
export interface CardUpdateRequest {
  cardId: CardId;
  patch: CardPatch;
}
export interface CardSetRepositoriesRequest {
  cardId: CardId;
  repositoryIds: RepositoryId[];
}
/** Legacy, not offered by the UI. */
export interface CardSetDirectoriesRequest {
  cardId: CardId;
  directories: CardDirectoryInput[];
}
export interface CardMoveRequest {
  cardId: CardId;
  toBoardId: BoardId;
}
export interface CardArchiveRequest {
  cardId: CardId;
}
export interface CardsArchiveRequest {
  /** 1 to 1,000 IDs. */
  cardIds: CardId[];
}
export interface CardUnarchiveRequest {
  cardId: CardId;
}
export interface CardSetFavouriteRequest {
  cardId: CardId;
  favourite: boolean;
}
export interface CardSetFlagRequest {
  cardId: CardId;
  flagged: boolean;
  /** Trimmed, at most 200 characters; absent and null mean no message. */
  message?: string | null;
}
export type NoteId = string;

/** A private note on a card (commands.md 4.17). The body is as typed, not trimmed. */
export interface CardNote {
  id: NoteId;
  cardId: CardId;
  body: string;
  createdAt: EpochMs;
  /** Equal to createdAt until the body changes. */
  updatedAt: EpochMs;
}
export interface CardNotesListRequest {
  cardId: CardId;
}
export interface CardNoteCreateRequest {
  cardId: CardId;
  body: string;
}
export interface CardNoteUpdateRequest {
  noteId: NoteId;
  body: string;
}
export interface CardNoteDeleteRequest {
  noteId: NoteId;
}
export interface CardNoteMoveToBoardRequest {
  noteId: NoteId;
}

export type BoardNoteId = string;

/** A note on a space (commands.md 4.19). The body is as typed, not trimmed. */
export interface BoardNote {
  id: BoardNoteId;
  boardId: BoardId;
  body: string;
  /** Dense from 0 within the space. */
  position: number;
  createdAt: EpochMs;
  /** Equal to createdAt until the body changes. */
  updatedAt: EpochMs;
}
export interface BoardNotesListRequest {
  boardId: BoardId;
}
export interface BoardNoteCreateRequest {
  boardId: BoardId;
  body: string;
  /** Default 0, the top; above the count means last. */
  toIndex?: number;
}
export interface BoardNoteUpdateRequest {
  noteId: BoardNoteId;
  body: string;
}
export interface BoardNoteDeleteRequest {
  noteId: BoardNoteId;
}
export interface BoardNoteMoveRequest {
  noteId: BoardNoteId;
  toIndex: number;
}
export interface BoardNoteStartRequest {
  noteId: BoardNoteId;
}
/** Where a started card's title came from: 'firstLine' when the one-shot run gave nothing usable. */
export type TitleSource = 'agent' | 'firstLine';
export interface BoardNoteStartResult {
  /** The new card, in draft. */
  card: CardSummary;
  titleSource: TitleSource;
}
export interface FlagMessageRemoveRequest {
  message: string;
}
export interface CardDeleteRequest {
  cardId: CardId;
  confirmed: boolean;
}
export interface CardSetTagsRequest {
  cardId: CardId;
  tagIds: TagId[];
}
export interface CardSetColorRequest {
  cardId: CardId;
  color: Color | null;
}
export interface CardsSearchRequest {
  filter: CardFilter;
}
export interface TagCreateRequest {
  name: string;
  color: Color;
}
export interface TagUpdateRequest {
  tagId: TagId;
  name?: string;
  color?: Color;
}
export interface TagDeleteRequest {
  tagId: TagId;
}
export interface ViewCardsRequest {
  viewId: ViewId;
  /** Absent or empty: every board (4.6). */
  boardIds?: BoardId[];
}
export interface SessionStartRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface SessionResumeRequest {
  cardId: CardId;
  cols: number;
  rows: number;
  prompt?: string;
}
export interface SessionStopRequest {
  cardId: CardId;
}
export interface SessionWriteRequest {
  cardId: CardId;
  /** base64 bytes */
  data: string;
}
export interface SessionResizeRequest {
  cardId: CardId;
  cols: number;
  rows: number;
}
export interface SessionMetadataRequest {
  cardId: CardId;
}
export interface SessionHistoryRequest {
  cardId: CardId;
}
export interface TerminalDetachRequest {
  attachmentId: string;
}
export interface TerminalAckRequest {
  attachmentId: string;
  seq: number;
}
export interface DirectoryInspectRequest {
  path: string;
}
export interface WorktreeListRequest {
  repoPath?: string;
  cardId?: CardId;
  includeRemoved?: boolean;
}
export interface WorktreeStatusRequest {
  worktreeId: WorktreeId;
}
export interface WorktreeCreateRequest {
  cardId: CardId;
  directoryId: DirectoryId;
  /** Recreate a deleted kept branch at the worktree's base ref (commands.md 4.9). */
  recreateBranch?: boolean;
}
export interface WorktreeRemoveRequest {
  worktreeId: WorktreeId;
  confirmation?: WorktreeRemoveConfirmation;
}
export interface WorktreesRemoveRequest {
  scope: WorktreesScope;
  confirmation?: WorktreesRemoveConfirmation;
  keepDirty?: boolean;
}
export interface CostsTotalsRequest {
  scope: CostScope;
}
export interface SettingsUpdateRequest {
  patch: SettingsPatch;
}

// ---- GitHub issues imported as cards (commands.md section 4.12) ----

export interface GitHubRepository {
  repositoryId: RepositoryId;
  /** 'owner/name'; null when it does not resolve. */
  repo: string | null;
  /** Non-null iff repo is null: 'notGitHub' or 'failed'. */
  problem: GitHubProblem | null;
}
export interface GitHubIssuePage {
  /** 'owner/name'. */
  repo: string;
  /** Open issues only, never pull requests, newest first. */
  issues: GitHubIssue[];
  /** More issues match than `limit`. */
  hasMore: boolean;
}
export interface GitHubIssue {
  number: number;
  title: string;
  url: string;
  labels: string[];
  /** The milestone title; null without one. */
  milestone: string | null;
  createdAt: EpochMs;
  /** A card of the repository's board, archived included, has this issue. */
  onBoard: boolean;
}
export interface GitHubMilestone {
  /** What github_issues_list takes as `milestone`. */
  number: number;
  title: string;
}
export interface IssuesImportOptions {
  /** The template history, most recent first; never empty. */
  templates: string[];
}
export interface IssueToImport {
  number: number;
  title: string;
  url: string;
}
export interface IssuesImportRequest {
  boardId: BoardId;
  /** The board repository the issues come from. */
  repositoryId: RepositoryId;
  /** 'owner/name' from github_repositories_list. */
  repo: string;
  /** 1..100, in the order the cards are created. */
  issues: IssueToImport[];
  template: string;
}
export interface IssuesImportResult {
  /** Created, in request order. */
  cards: CardSummary[];
  /** Issue numbers already on the board, in request order. */
  skipped: number[];
}
export interface GithubRepositoriesListRequest {
  boardId: BoardId;
}
export interface GithubLabelsListRequest {
  repositoryId: RepositoryId;
}
export interface GithubMilestonesListRequest {
  repositoryId: RepositoryId;
}
export interface GithubIssuesListRequest {
  repositoryId: RepositoryId;
  labels?: string[];
  /** A milestone number; excludes `noMilestone: true`. */
  milestone?: number;
  /** Only issues without a milestone. */
  noMilestone?: boolean;
  search?: string;
  /** 1..1000, default 100. */
  limit?: number;
}
export interface IssuesImportOptionsRequest {
  boardId: BoardId;
}
export interface CardIssueOpenRequest {
  cardId: CardId;
}
export interface CardOpenTerminalRequest {
  cardId: CardId;
}

// ---- Events (events.md sections 3 and 4) ----

export type MachineEventType =
  | 'launched'
  | 'sessionStarted'
  | 'promptSubmitted'
  | 'toolStarted'
  | 'toolSucceeded'
  | 'toolFailed'
  | 'toolBatchFinished'
  | 'permissionRequested'
  | 'permissionDenied'
  | 'turnStopped'
  | 'turnFailed'
  | 'idlePrompt'
  | 'quotaAutoResumed'
  | 'sessionEnded'
  | 'otherHook'
  | 'statusLine'
  | 'transcriptRejected'
  | 'transcriptInterrupted'
  | 'terminalBusy'
  | 'terminalQuiet'
  | 'stopRequested'
  | 'processExited'
  | 'processLost'
  | 'timerFired'
  | 'transcriptActivity';

export interface CardStatusEvent {
  seq: number;
  cardId: CardId;
  sessionId: SessionId;
  launchId: LaunchId;
  previousState: SessionState;
  status: SessionStatus;
  cause: {
    event: MachineEventType;
    source: 'hook' | 'statusLine' | 'transcript' | 'terminal' | 'process' | 'timer' | 'app';
  };
  at: EpochMs;
}
export interface CardNoticesEvent {
  seq: number;
  cardId: CardId;
  notices: CardNotice[];
  at: EpochMs;
}
export interface CardRemoteControlEvent {
  seq: number;
  cardId: CardId;
  remoteControl: RemoteControlStatus;
  at: EpochMs;
}
export interface SessionMetadataEvent {
  seq: number;
  metadata: SessionMetadata;
}
export interface SessionExitedEvent {
  seq: number;
  cardId: CardId;
  sessionId: SessionId;
  launchId: LaunchId;
  outcome: 'ended' | 'stopped' | 'failed';
  exit: ExitSummary;
  resumable: boolean;
  restartable: boolean;
}
export interface NotificationEvent {
  seq: number;
  cardId: CardId;
  kind: NotificationKind;
  title: string;
  body: string;
  shownBySystem: boolean;
  at: EpochMs;
}
export interface FocusCardEvent {
  seq: number;
  cardId: CardId;
  reason: 'notificationActivated';
  at: EpochMs;
}
export interface DataChange {
  entity: DataEntity;
  ids: string[];
  op: 'upsert' | 'delete';
}
export interface DataChangedEvent {
  seq: number;
  changes: DataChange[];
}
/** The number of sessions keeping the computer awake changed; 0 while the setting is off. */
export interface KeepAwakeEvent {
  seq: number;
  sessions: number;
}
export interface QuitRequestedEvent {
  seq: number;
  liveSessionCount: number;
  /** The cards with a live session. */
  cardIds: CardId[];
  /** The cards whose shell is running a command (commands.md 4.20), possibly also in `cardIds`. */
  busyShellCardIds: CardId[];
}
/** A card's shell (commands.md 4.20) started, or (`shell: null`) ended. */
export interface ShellEvent {
  seq: number;
  cardId: CardId;
  shell: ShellInfo | null;
}

/** Event name (`sy:` prefix) to payload. */
export interface CoreEventMap {
  'sy:card-status': CardStatusEvent;
  'sy:card-notices': CardNoticesEvent;
  'sy:card-remote-control': CardRemoteControlEvent;
  'sy:session-metadata': SessionMetadataEvent;
  'sy:session-exited': SessionExitedEvent;
  'sy:notification': NotificationEvent;
  'sy:focus-card': FocusCardEvent;
  'sy:data-changed': DataChangedEvent;
  'sy:quit-requested': QuitRequestedEvent;
  'sy:keep-awake': KeepAwakeEvent;
  'sy:shell': ShellEvent;
}
export type CoreEventName = keyof CoreEventMap;

export type DetachReason = 'replaced' | 'requested' | 'sessionGone';
export type TerminalFrame =
  | { kind: 'snapshot'; seq: number; cols: number; rows: number; data: string }
  | { kind: 'output'; seq: number; data: string }
  | { kind: 'resized'; seq: number; cols: number; rows: number }
  | { kind: 'exited'; seq: number; exit: ExitSummary }
  | { kind: 'detached'; seq: number; reason: DetachReason };

export interface ClaudeProfileCreateRequest {
  name: string;
  configDir: string;
}
export interface ClaudeProfileUpdateRequest {
  profileId: ClaudeProfileId;
  patch: ClaudeProfilePatch;
}
export interface ClaudeProfileDeleteRequest {
  profileId: ClaudeProfileId;
}
export interface BoardSetIconRequest {
  boardId: BoardId;
  /** null or blank: derived from the name. */
  text: string | null;
  /** null: derived from the ID. */
  color: Color | null;
}
export interface BoardSetClaudeProfileRequest {
  boardId: BoardId;
  /** null: follow the app default. */
  profileId: ClaudeProfileId | null;
}

// ---- Instructions (commands.md section 4.15) ----

export type InstructionLevel = 'global' | 'board';

export interface InstructionSource {
  /** Trimmed: https://, ssh://, scp-style or file:///. */
  url: string;
  /** null: the remote's default branch. */
  ref: string | null;
  /** Relative to the repository root, '/'-separated; '' is the root. */
  path: string;
}

export interface Instructions {
  /** Inline Markdown, '' when none; at most 262144 UTF-8 bytes. */
  text: string;
  source: InstructionSource | null;
}

export interface InstructionSourceStatus {
  level: InstructionLevel;
  url: string;
  ref: string | null;
  path: string;
  /** Full SHA of the cached copy used; null: no cached copy. */
  commit: string | null;
  fetchedAt: EpochMs | null;
  /** The last fetch's error, or a content error of the cached copy. */
  error: string | null;
}

export interface InstructionsPreview {
  text: string;
  bytes: number;
  overWarning: boolean;
  overLimit: boolean;
  sources: InstructionSourceStatus[];
}

export interface LaunchInstructions {
  sha256: string;
  bytes: number;
  sources: {
    level: InstructionLevel;
    url: string;
    ref: string | null;
    path: string;
    commit: string | null;
  }[];
}

export interface InstructionsPreviewRequest {
  /** null: the global level alone. */
  boardId: BoardId | null;
  refresh?: boolean;
}
export interface BoardSetInstructionsRequest {
  boardId: BoardId;
  instructions: Instructions;
  ignoreGlobalInstructions: boolean;
}
