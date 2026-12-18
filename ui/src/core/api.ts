import type {
  AgentInfo,
  AppQuitRequest,
  AppSnapshot,
  Board,
  BoardArchiveRequest,
  BoardCreateRequest,
  BoardGetRequest,
  BoardRenameRequest,
  BoardRepositoryAddRequest,
  BoardRepositoryRemoveRequest,
  BoardRepositoryReorderRequest,
  BoardRepositorySetPrimaryRequest,
  BoardRepositoryUpdateRequest,
  BoardReorderRequest,
  BoardUnarchiveRequest,
  BoardView,
  BoardsListRequest,
  CardArchiveRequest,
  CardCreateRequest,
  CardDeleteRequest,
  CardDetail,
  CardGetRequest,
  CardMoveRequest,
  CardSetColorRequest,
  CardSetDirectoriesRequest,
  CardSetRepositoriesRequest,
  CardSetTagsRequest,
  CardSummary,
  CardUnarchiveRequest,
  CardsArchiveRequest,
  CardSetFavouriteRequest,
  CardSetFlagRequest,
  FlagMessageRemoveRequest,
  CardUpdateRequest,
  CardsSearchRequest,
  CoreError,
  CoreEventMap,
  CoreEventName,
  CostTotal,
  CostsTotalsRequest,
  DialogPickDirectoryRequest,
  DialogPickFilesRequest,
  UrlOpenRequest,
  CardAttachment,
  CardNote,
  CardNotesListRequest,
  CardNoteCreateRequest,
  CardNoteUpdateRequest,
  CardNoteDeleteRequest,
  CardNoteMoveToBoardRequest,
  BoardNote,
  BoardNotesListRequest,
  BoardNoteCreateRequest,
  BoardNoteUpdateRequest,
  BoardNoteDeleteRequest,
  BoardNoteMoveRequest,
  BoardNoteStartRequest,
  BoardNoteStartResult,
  CardAttachmentsAddRequest,
  CardAttachmentRemoveRequest,
  CardAttachmentPreviewRequest,
  AttachmentPreview,
  DirectoryInfo,
  DirectoryInspectRequest,
  ErrorCode,
  ErrorDetails,
  SessionHistoryRequest,
  SessionMetadata,
  SessionMetadataRequest,
  SessionRecord,
  SessionResizeRequest,
  SessionResumeRequest,
  SessionStartRequest,
  SessionStartResult,
  SessionStopRequest,
  SessionWriteRequest,
  Settings,
  ClaudeProfile,
  ClaudeProfileCreateRequest,
  ClaudeProfileDeleteRequest,
  ClaudeProfileUpdateRequest,
  BoardSetClaudeProfileRequest,
  BoardSetIconRequest,
  BoardSetInstructionsRequest,
  InstructionsPreview,
  InstructionsPreviewRequest,
  SettingsUpdateRequest,
  Tag,
  TagCreateRequest,
  TagDeleteRequest,
  TagUpdateRequest,
  TerminalAckRequest,
  TerminalAttachRequest,
  TerminalAttachResult,
  TerminalDetachRequest,
  TerminalFrame,
  View,
  ViewCardsRequest,
  WorktreeCreateRequest,
  WorktreeInfo,
  WorktreeListRequest,
  WorktreeRemoveRequest,
  WorktreesRemoveRequest,
  WorktreesRemoveResult,
  WorktreeStatus,
  WorktreeStatusRequest,
  CardDirectory,
  CardIssueOpenRequest,
  CardOpenTerminalRequest,
  ShellAckRequest,
  ShellAttachRequest,
  ShellAttachResult,
  ShellCloseRequest,
  ShellDetachRequest,
  ShellInfo,
  ShellOpenRequest,
  ShellResizeRequest,
  ShellWriteRequest,
  GitHubIssuePage,
  GitHubMilestone,
  GitHubRepository,
  GithubIssuesListRequest,
  GithubLabelsListRequest,
  GithubMilestonesListRequest,
  GithubRepositoriesListRequest,
  IssuesImportOptions,
  IssuesImportOptionsRequest,
  IssuesImportRequest,
  IssuesImportResult,
} from './types';

export type Unsubscribe = () => void;

/**
 * The only door from the UI to the core (docs/contracts/README.md section 5). One method per
 * command of commands.md section 4 (camelCase of the snake_case name) and one subscription
 * per event of events.md section 3. Every method rejects with a `CoreError`.
 */
export interface CoreApi {
  // 4.1 App
  appSnapshot(): Promise<AppSnapshot>;
  appQuit(req: AppQuitRequest): Promise<void>;
  dialogPickDirectory(req: DialogPickDirectoryRequest): Promise<string | null>;
  dialogPickFiles(req: DialogPickFilesRequest): Promise<string[]>;
  urlOpen(req: UrlOpenRequest): Promise<void>;
  // 4.2 Boards
  boardsList(req: BoardsListRequest): Promise<Board[]>;
  boardGet(req: BoardGetRequest): Promise<BoardView>;
  boardCreate(req: BoardCreateRequest): Promise<Board>;
  boardRename(req: BoardRenameRequest): Promise<Board>;
  boardReorder(req: BoardReorderRequest): Promise<Board[]>;
  boardArchive(req: BoardArchiveRequest): Promise<Board>;
  boardUnarchive(req: BoardUnarchiveRequest): Promise<Board>;
  boardRepositoryAdd(req: BoardRepositoryAddRequest): Promise<Board>;
  boardRepositoryUpdate(req: BoardRepositoryUpdateRequest): Promise<Board>;
  boardRepositoryRemove(req: BoardRepositoryRemoveRequest): Promise<Board>;
  boardRepositoryReorder(req: BoardRepositoryReorderRequest): Promise<Board>;
  boardRepositorySetPrimary(req: BoardRepositorySetPrimaryRequest): Promise<Board>;
  boardSetClaudeProfile(req: BoardSetClaudeProfileRequest): Promise<Board>;
  boardSetIcon(req: BoardSetIconRequest): Promise<Board>;
  boardSetInstructions(req: BoardSetInstructionsRequest): Promise<Board>;
  // 4.4 Cards
  cardGet(req: CardGetRequest): Promise<CardDetail>;
  cardCreate(req: CardCreateRequest): Promise<CardDetail>;
  cardUpdate(req: CardUpdateRequest): Promise<CardDetail>;
  cardSetRepositories(req: CardSetRepositoriesRequest): Promise<CardDetail>;
  /** Legacy: the UI no longer edits directories with it. */
  cardSetDirectories(req: CardSetDirectoriesRequest): Promise<CardDetail>;
  cardMove(req: CardMoveRequest): Promise<CardSummary>;
  cardArchive(req: CardArchiveRequest): Promise<CardSummary>;
  cardsArchive(req: CardsArchiveRequest): Promise<CardSummary[]>;
  cardSetFlag(req: CardSetFlagRequest): Promise<CardSummary>;
  /** commands.md 4.18. */
  cardSetFavourite(req: CardSetFavouriteRequest): Promise<CardSummary>;
  cardUnarchive(req: CardUnarchiveRequest): Promise<CardSummary>;
  cardDelete(req: CardDeleteRequest): Promise<void>;
  cardSetTags(req: CardSetTagsRequest): Promise<CardSummary>;
  cardSetColor(req: CardSetColorRequest): Promise<CardSummary>;
  cardsSearch(req: CardsSearchRequest): Promise<CardSummary[]>;
  // 4.5 Tags
  tagsList(): Promise<Tag[]>;
  tagCreate(req: TagCreateRequest): Promise<Tag>;
  tagUpdate(req: TagUpdateRequest): Promise<Tag>;
  tagDelete(req: TagDeleteRequest): Promise<void>;
  // 4.6 Views
  viewsList(): Promise<View[]>;
  viewCards(req: ViewCardsRequest): Promise<CardSummary[]>;
  // 4.7 Sessions
  agentsList(): Promise<AgentInfo[]>;
  sessionStart(req: SessionStartRequest): Promise<SessionStartResult>;
  sessionResume(req: SessionResumeRequest): Promise<SessionStartResult>;
  sessionStop(req: SessionStopRequest): Promise<void>;
  sessionWrite(req: SessionWriteRequest): Promise<void>;
  sessionResize(req: SessionResizeRequest): Promise<void>;
  sessionMetadata(req: SessionMetadataRequest): Promise<SessionMetadata | null>;
  sessionHistory(req: SessionHistoryRequest): Promise<SessionRecord[]>;
  // 4.8 Terminal view. The Tauri Channel is hidden behind `onFrame`.
  terminalAttach(
    req: TerminalAttachRequest,
    onFrame: (frame: TerminalFrame) => void,
  ): Promise<TerminalAttachResult>;
  terminalDetach(req: TerminalDetachRequest): Promise<void>;
  terminalAck(req: TerminalAckRequest): Promise<void>;
  // 4.9 Repositories and worktrees
  directoryInspect(req: DirectoryInspectRequest): Promise<DirectoryInfo>;
  worktreeList(req: WorktreeListRequest): Promise<WorktreeInfo[]>;
  worktreeStatus(req: WorktreeStatusRequest): Promise<WorktreeStatus>;
  worktreeCreate(req: WorktreeCreateRequest): Promise<CardDirectory>;
  worktreeRemove(req: WorktreeRemoveRequest): Promise<void>;
  worktreesRemove(req: WorktreesRemoveRequest): Promise<WorktreesRemoveResult>;
  cardOpenTerminal(req: CardOpenTerminalRequest): Promise<void>;
  // 4.20 A shell in a card's worktree. Same frames as the terminal view.
  shellsList(): Promise<ShellInfo[]>;
  shellOpen(req: ShellOpenRequest): Promise<ShellInfo>;
  shellAttach(
    req: ShellAttachRequest,
    onFrame: (frame: TerminalFrame) => void,
  ): Promise<ShellAttachResult>;
  shellDetach(req: ShellDetachRequest): Promise<void>;
  shellAck(req: ShellAckRequest): Promise<void>;
  shellWrite(req: ShellWriteRequest): Promise<void>;
  shellResize(req: ShellResizeRequest): Promise<void>;
  shellClose(req: ShellCloseRequest): Promise<void>;
  // 4.10 Cost
  costsTotals(req: CostsTotalsRequest): Promise<CostTotal>;
  // 4.11 Settings
  settingsGet(): Promise<Settings>;
  settingsUpdate(req: SettingsUpdateRequest): Promise<Settings>;
  // 4.14 Claude profiles
  claudeProfilesList(): Promise<ClaudeProfile[]>;
  claudeProfileCreate(req: ClaudeProfileCreateRequest): Promise<ClaudeProfile>;
  claudeProfileUpdate(req: ClaudeProfileUpdateRequest): Promise<ClaudeProfile>;
  claudeProfileDelete(req: ClaudeProfileDeleteRequest): Promise<void>;
  // 4.15 Instructions
  instructionsPreview(req: InstructionsPreviewRequest): Promise<InstructionsPreview>;
  // 4.16 Flags
  flagMessagesList(): Promise<string[]>;
  flagMessageRemove(req: FlagMessageRemoveRequest): Promise<string[]>;
  // 4.17 Notes on a card
  cardNotesList(req: CardNotesListRequest): Promise<CardNote[]>;
  cardNoteCreate(req: CardNoteCreateRequest): Promise<CardNote>;
  cardNoteUpdate(req: CardNoteUpdateRequest): Promise<CardNote>;
  cardNoteDelete(req: CardNoteDeleteRequest): Promise<void>;
  cardNoteMoveToBoard(req: CardNoteMoveToBoardRequest): Promise<BoardNote>;
  // 4.19 Notes on a space
  boardNotesList(req: BoardNotesListRequest): Promise<BoardNote[]>;
  boardNoteCreate(req: BoardNoteCreateRequest): Promise<BoardNote>;
  boardNoteUpdate(req: BoardNoteUpdateRequest): Promise<BoardNote>;
  boardNoteDelete(req: BoardNoteDeleteRequest): Promise<void>;
  boardNoteMove(req: BoardNoteMoveRequest): Promise<BoardNote[]>;
  boardNoteStart(req: BoardNoteStartRequest): Promise<BoardNoteStartResult>;
  // 4.12 GitHub issues imported as cards
  githubRepositoriesList(req: GithubRepositoriesListRequest): Promise<GitHubRepository[]>;
  githubLabelsList(req: GithubLabelsListRequest): Promise<string[]>;
  githubMilestonesList(req: GithubMilestonesListRequest): Promise<GitHubMilestone[]>;
  githubIssuesList(req: GithubIssuesListRequest): Promise<GitHubIssuePage>;
  issuesImportOptions(req: IssuesImportOptionsRequest): Promise<IssuesImportOptions>;
  cardIssueOpen(req: CardIssueOpenRequest): Promise<void>;
  issuesImport(req: IssuesImportRequest): Promise<IssuesImportResult>;
  // 4.13 Attachments on the draft prompt
  cardAttachmentsAdd(req: CardAttachmentsAddRequest): Promise<CardAttachment[]>;
  cardAttachmentRemove(req: CardAttachmentRemoveRequest): Promise<CardAttachment[]>;
  cardAttachmentPreview(req: CardAttachmentPreviewRequest): Promise<AttachmentPreview>;
  // Events. Resolves once the listener is registered (start-up protocol, events.md section 2).
  on<K extends CoreEventName>(
    name: K,
    handler: (payload: CoreEventMap[K]) => void,
  ): Promise<Unsubscribe>;
}

export function isCoreError(value: unknown): value is CoreError {
  if (typeof value !== 'object' || value === null) return false;
  const v = value as Record<string, unknown>;
  return typeof v.code === 'string' && typeof v.message === 'string';
}

export function makeError(
  code: ErrorCode,
  message: string,
  details: ErrorDetails | null = null,
): CoreError {
  return { code, message, details };
}

/** Normalises anything a rejected command may carry into a `CoreError`. */
export function toCoreError(value: unknown): CoreError {
  if (isCoreError(value)) return value;
  return makeError('internal', 'Unexpected error');
}

export type CoreMode = 'mock' | 'tauri';

/** Flag: `VITE_SWITCHYARD_CORE`. Unset means mock in dev and tests, tauri in production builds. */
export function resolveCoreMode(flag: string | undefined, production: boolean): CoreMode {
  if (flag === 'mock' || flag === 'tauri') return flag;
  return production ? 'tauri' : 'mock';
}

export async function createCore(): Promise<CoreApi> {
  const mode = resolveCoreMode(import.meta.env.VITE_SWITCHYARD_CORE, import.meta.env.PROD);
  if (mode === 'tauri') {
    const { createTauriCore } = await import('./tauri');
    return createTauriCore();
  }
  const { createMockCore } = await import('./mock');
  return createMockCore();
}
