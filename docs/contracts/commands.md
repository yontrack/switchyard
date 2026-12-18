# Contract: UI-to-core command API

Status: revision 25 (a shell in a card's worktree, issue #37, 2026-12-18: §4.20, `ShellInfo`, `shells_list`, `shell_open`, `shell_attach`, `shell_detach`, `shell_ack`, `shell_write`, `shell_resize`, `shell_close`, the `closeBusyShell` confirmation, busy shells in the quit flow and `app_quit`, `AppCoreConfig.shell_program`); revision 24 (notes on a space, 2026-12-17: §4.19, `BoardNote`, `BoardNoteId`, `board_notes_list`, `board_note_create`, `board_note_update`, `board_note_delete`, `board_note_move`, `board_note_start`, `BoardNoteStartResult`, `card_note_move_to_board`, the `boardNotes` data entity); revision 23 (favourite cards, 2026-12-17: §4.18, `CardSummary.favourite`, `CardFilter.favourite`, `card_set_favourite`, the view `builtin:favourites`); revision 22 (notes on a card, issue #32, 2026-12-11: §4.17, `CardNote`, `NoteId`, `CardSummary.noteCount`, `card_notes_list`, `card_note_create`, `card_note_update`, `card_note_delete`, the `cardNotes` data entity); revision 21 (space icon, 2026-12-09: `Board.iconText`, `Board.iconColor`, `board_set_icon`, §4.2 "Space icon"); revision 20 (spaces with fixed state columns, issue #26, 2026-12-05: the `stopped` state, `StateGroup`, creation order for cards; removed: §4.3 Columns, `Column`, `BoardView.columns`, `columnId`, `position` and `toIndex` on cards, the issue import column, custom views, `ViewDisplay`, `builtin:allRunning`, the `columnNotEmpty` error, `BoardGetRequest.includeArchived`; added: `cards_archive`, the `cards` scope of `worktrees_remove` (replacing `column`), `view_cards.boardIds`, the views `working`, `stopped`, `drafts` and `flagged`, `Settings.cardDetail`, `panelCollapsed` and `viewSpaceFilter`, flags: `CardSummary.flagged` and `flagMessage`, `CardSummary.createdAt`, `CardFilter.flagged`, `card_set_flag`, `flag_messages_list`, `flag_message_remove`, §4.16); revision 19 (Remote Control per card, issue #12, 2026-12-05: `RemoteControlStatus`, `CardSummary.remoteControl`, `remoteControl` on card create and patch, `AdapterCapabilities.remoteControl`, `Settings.defaultRemoteControl`, the `remoteControlInactive` notice, §4.7 "Remote Control"); revision 18 (`AppSnapshot.startupDialog` and the scene's `openDialog`, for the instructions screenshots, issue #10, 2026-12-05); revision 17 (`SessionStatus.backgroundAgents` renamed `backgroundTasks`, background shells count, issue #25, 2026-12-05); revision 16 (`worktrees_remove`, bulk removal of the worktrees of a card, a column or a board, the `removeWorktrees` and `removeDirtyWorktrees` confirmations and `ErrorDetails.worktrees`, issue #17, 2026-12-05); revision 15 (instructions, issue #10, 2026-12-05, amended after review: https ports, the per-URL fetch lock; §4.15, `board_set_instructions`, `instructions_preview`, `Board.instructions`, `Board.ignoreGlobalInstructions`, `Settings.instructions`, `LaunchRecord.instructions`, the `instructionsStale` notice); revision 14 (`SessionStatus.backgroundAgents`, issue #25, 2026-12-05); revision 13 (`Settings.keepAwake`, `AppSnapshot.keepAwakeSessions`, `AppCoreConfig.power` and the `PowerControl` trait, issue #11, 2026-12-05); revision 12 (the scene's `snapshot` and `webStorage`, and the non-persistent web storage in test mode, issue #23, 2026-12-05); revision 11 (`card_open_terminal`, `Settings.terminalApp`, the `pathMissing` and `openFailed` error codes and two `Dialogs` methods, issue #15, 2026-12-04; revision 10: Claude profiles, issue #20, 2026-12-04: §4.14, `board_set_claude_profile`, `Board.claudeProfileId`, `CardDetail.claudeConfigDir`, `SessionRecord.claudeConfigDir`, `Settings.defaultClaudeProfileId`, `AppSnapshot.claudeProfiles`; revision 9: `url_open` for links clicked in a terminal, issue #21, 2026-12-04; revision 8: milestones in the issue import: `github_milestones_list`, the milestone filter of `github_issues_list` and `GitHubIssue.milestone`, 2026-12-01; revision 7: attachments on the draft prompt, issue #6, 2026-11-30; revision 6: the start-up scene for README screenshots and SIGTERM as a clean quit, issue #13, 2026-11-30; revision 5: GitHub issues imported as cards, issue #14; revision 4: board repositories, issue #4). Owner of the code: core-engineer (`core/crates/app` for the behaviour, `core/src/commands/` for the Tauri wrappers, `core/crates/model` for the types). Consumer: ui-engineer (`ui/src/core/`). End-to-end tests drive the same API without Tauri (§5).

## 1. Conventions

These apply to every command, event and type in `commands.md` and `events.md`.

- **Transport.** Tauri 2 commands (`#[tauri::command]`), called from the UI with `invoke` from `@tauri-apps/api/core`.
- **Command names** are `snake_case`, `<noun>_<verb>` (`card_create`). The list in section 4 is exhaustive: the core registers exactly these and the mock core implements exactly these.
- **Board and space** (issue #26). The UI calls a board a **space**, everywhere the user sees it. Commands, types, fields, events and database names keep `board` (`board_get`, `BoardId`, `boardIds`, `boards`); there is no `space` identifier in the contracts.
- **One request object.** Every command with input takes a single argument named `req`. JS: `invoke('card_create', { req: {...} })`. Rust: `fn card_create(req: CardCreateRequest, ...)`. The only exceptions are `terminal_attach` and `shell_attach`, which also take the channel `onFrame` (sections 4.8 and 4.20). Commands without input take no argument.
- **Type names, derivable for every command.** The request type of a command with input is the command name in PascalCase plus `Request`: `board_get` → `BoardGetRequest`, `cards_search` → `CardsSearchRequest`, `session_start` → `SessionStartRequest`, `worktree_status` → `WorktreeStatusRequest`, `costs_totals` → `CostsTotalsRequest`. Its fields are the request column of section 4, in that order. The result type is the one named in the result column, mapped as: `void` → `()` (serialised `null`), `T[]` → `Vec<T>`, `T | null` → `Option<T>`, `string` → `String`. The one inline result, of `terminal_attach`, is named `TerminalAttachResult`. Commands without input (`app_snapshot`, `tags_list`, `views_list`, `agents_list`, `settings_get`, `claude_profiles_list`, `flag_messages_list`) have no request type.
- **Names of inline types.** A TypeScript field typed inline gets this Rust name, defined in the same crate as the type holding it:

  | Field | Rust type |
  | --- | --- |
  | `SessionStatus.toolInFlight` | `ToolInFlight` (`switchyard-state`) |
  | `CardDirectory.role`, `CardDirectoryInput.role` | `DirectoryRole` |
  | `TokenCounts.source` | `TokenSource` |
  | `CostEstimate.source` | `CostSource` |
  | `SessionMetadata.context`, `.rateLimits` | `ContextUsage`, `RateLimitUsage` |
  | `SessionRecord.cliSessionConfirmedBy` | `EvidenceKind` |
  | `LaunchRecord.kind` | `LaunchRecordKind` |
  | `CardFilter.tagMode` | `TagMode` |
  | `Settings.cardDetail`, `SettingsPatch.cardDetail` | `CardDetailMode` |
  | `Settings.notifications`, `SettingsPatch.notifications` | `NotificationSwitches`, `NotificationSwitchesPatch` (§4.11) |
  | `WorktreeRemoveConfirmation.kind` | `WorktreeConfirmationKind` |
  | `WorktreesRemoveConfirmation.kind` | `WorktreesConfirmationKind` |
  | `CardStatusEvent.cause`, its `source` | `StatusCause`, `CauseSource` (events.md) |
  | `SessionExitedEvent.outcome` | `ExitOutcome` |
  | `DataChange.op` | `DataChangeOp` |
  | `FocusCardEvent.reason` | `FocusReason` |
  | `TerminalFrame` `detached` `reason` | `DetachReason` |
  | `CardAttachment.kind` | `AttachmentKind` |
  | `CardAttachment.warning` | `AttachmentWarning` |

  ID aliases (`BoardId`, `CardId`, …) are `pub type X = String;` in `switchyard-model`.
- **Both directions.** Every wire type, request or response, derives both `Serialize` and `Deserialize`, so the contract fixtures round-trip (`README.md` §5).
- **Field names on the wire are camelCase.** Every Rust struct is `#[serde(rename_all = "camelCase")]`. Every Rust enum of plain values is `#[serde(rename_all = "camelCase")]` and serialises to a string. Every tagged union is `#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]` (TypeScript: a discriminated union on `kind`). The state-machine input enum uses `type` as its tag instead (`state-machine.md` §4).
- **Optional fields.** TS `field?: T` ⇔ Rust `#[serde(default, skip_serializing_if = "Option::is_none")] field: Option<T>`. TS `field: T | null` ⇔ Rust `Option<T>` always serialised (as `null`). Responses use `T | null`, never `?`. Requests use `?: T` (absent = the stated default) or `: T | null` (required, null meaningful), never both on one field. **The only tri-state fields** (`?: T | null`: absent = unchanged, `null` = clear, value = set) are in types whose name ends in `Patch` (`CardPatch`, `SettingsPatch`, `BoardRepositoryPatch`); Rust uses `Option<Option<T>>` with `#[serde(default, with = "::serde_with::rust::double_option")]` or an equivalent.
- **Unknown fields** in requests are rejected (`#[serde(deny_unknown_fields)]`) with `invalidArgument`.
- **IDs** are lowercase UUID strings generated by the core (UUID v7 for entities, so they sort by creation). The generator is monotonic within the process: an ID created later, also in the same millisecond, sorts after every earlier one, so (`createdAt`, `id`) follows creation order (§3, card order). The CLI session ID is a UUID v4 (`--session-id` "must be a valid UUID", spike report §6).
- **Time** is `EpochMs`: integer milliseconds since the Unix epoch, UTC (`i64` in Rust, `number` in TS). Durations are integer milliseconds, suffixed `Ms`.
- **Money** is `number` USD (`f64`). Every cost value is an API-equivalent estimate; the UI must label it "API-equivalent estimate" and never as a bill.
- **Bytes** (terminal input and output) are base64 strings (RFC 4648, with padding).
- **Errors.** Every command returns `Result<T, CoreError>`. The promise rejects with a `CoreError` object (section 2). No command panics across the boundary.
- **Results reflect committed state**, except live status. A command resolves after its database transaction commits. The matching `sy:data-changed` event may arrive before or after the promise resolves; the UI must tolerate both orders. Every card DTO's `status`, `notices` and `liveSeq` come from the core's in-memory copy of the session machine output, read under the same lock that emits `sy:card-status` and `sy:card-notices`, never from the database (events.md §2).

## 2. Error envelope

```ts
interface CoreError {
  code: ErrorCode;
  message: string;            // English, for display. Never contains prompts, terminal content or tokens.
  details: ErrorDetails | null;
}

type ErrorCode =
  | 'notFound'               // an ID does not exist (or is archived when the command needs it active)
  | 'invalidArgument'        // validation failed; details.kind = 'validation'
  | 'invalidState'           // the card's state does not allow the command (e.g. start a running card)
  | 'confirmationRequired'   // a destructive action needs (another) confirmation; details.kind = 'confirmation'
  | 'sessionActive'          // the action needs no live process on the card
  | 'sessionNotLive'         // the action needs a live process (write, resize, stop)
  | 'notResumable'           // the card is not resumable (§4.7)
  | 'agentUnavailable'       // the agent program was not found, or was refused by the test-mode guard (§5)
  | 'spawnFailed'            // the pseudo-terminal or process could not start
  | 'directoryNotFound'      // a working directory does not exist or is not a directory
  | 'notAGitRepository'      // a worktree was requested outside a git repository
  | 'gitFailed'              // git returned an error; details.kind = 'git'
  | 'branchExists'           // the requested worktree branch already exists
  | 'branchNotFound'         // recreating a removed worktree: its kept branch no longer exists (§4.9)
  | 'worktreePathOccupied'   // recreating a removed worktree: its folder holds something else (§4.9)
  | 'worktreeInUse'          // the worktree belongs to a card with a live process
  | 'promptTooLong'          // the draft prompt exceeds the platform's command-line limit
  | 'tooManyAttachments'     // a card would hold more than 20 attachments; details.kind = 'limit' (§4.13)
  | 'attachmentTooLarge'     // a file is over 20 MiB; details.kind = 'limit' (§4.13)
  | 'githubUnavailable'      // gh is missing or not logged in, or the repository is not on GitHub; details.kind = 'github' (§4.12)
  | 'githubFailed'           // gh returned any other error; details.kind = 'github' (§4.12)
  | 'pathMissing'            // card_open_terminal: the card's primary directory is not on disk (§4.9)
  | 'openFailed'             // card_open_terminal: the terminal application could not open it (§4.9)
  | 'storage'                // SQLite error
  | 'internal';              // anything else; a bug

type ErrorDetails =
  | { kind: 'validation'; field: string; reason: string }
  | { kind: 'confirmation'; confirmation: ConfirmationKind; liveSessionCount: number | null;
      cardIds: CardId[] | null; changedFiles: number | null; worktreePath: string | null;
      token: string | null;     // worktree removal only (§4.9); null otherwise
      worktrees: WorktreeRemovalItem[] | null }  // worktrees_remove only (§4.9); null otherwise
  | { kind: 'git'; exitCode: number | null; stderrFirstLine: string }
  | { kind: 'limit'; limit: number; actual: number }
  | { kind: 'github'; problem: GitHubProblem; stderrFirstLine: string | null };

type GitHubProblem =
  | 'ghNotFound'             // no gh program on the PATH the core uses (§4.12); githubUnavailable
  | 'notAuthenticated'       // gh auth status fails; githubUnavailable
  | 'notGitHub'              // the repository resolves to no GitHub repository; githubUnavailable
  | 'failed';                // anything else gh reports; githubFailed

type ConfirmationKind =
  | 'deleteCardWithSession'
  | 'removeWorktree'
  | 'removeDirtyWorktree'
  | 'removeWorktrees'          // worktrees_remove, first step (§4.9)
  | 'removeDirtyWorktrees'     // worktrees_remove, second step: some have uncommitted changes
  | 'quitWithLiveSessions'     // live sessions, busy shells (§4.20), or both
  | 'closeBusyShell';          // shell_close on a shell running a command (§4.20)
```

Rust: `pub struct CoreError { pub code: ErrorCode, pub message: String, pub details: Option<ErrorDetails> }` with `impl Serialize` per section 1. `ErrorCode` serialises to the strings above.

## 3. Shared types

TypeScript is canonical for shape. The Rust type has the same name and the same fields in `snake_case`, with the serde attributes of section 1.

```ts
type EpochMs = number;
type BoardId = string; type CardId = string; type TagId = string;
type ViewId = string;     // one of the seven built-in IDs below ('builtin:needsMe', …); any other value is notFound
type SessionId = string;  // Switchyard's session record
type LaunchId = string;   // one process run
type WorktreeId = string;
type RepositoryId = string; // a board repository (§4.2)
type DirectoryId = string;
type AttachmentId = string;
type NoteId = string;                                  // §4.17
type BoardNoteId = string;                             // §4.19
type ClaudeProfileId = string; // a UUID, or the built-in 'builtin:default' (§4.14)
type Color = string;      // '#rrggbb', lowercase hex

type SessionState = 'draft' | 'starting' | 'running' | 'needsPermission' | 'waitingForMe' | 'stuck' | 'failed' | 'ended' | 'stopped';
                          // stopped: Switchyard caused the end (app quit, or the process found gone after a crash); state-machine.md §2
type StateGroup = 'draft' | 'working' | 'needsMe' | 'stopped' | 'ended'; // the five columns of a space, table below; not on the wire
type AgentKind = 'claudeCode' | 'generic';
type PermissionMode = 'default' | 'acceptEdits' | 'auto' | 'bypassPermissions' | 'dontAsk' | 'plan';
type NotificationKind = 'needsPermission' | 'waitingForMe' | 'stuck' | 'failed' | 'answerPrompt';
type StopRequester = 'user' | 'appQuit';
type SignalMode = 'hooks' | 'activity';

type StuckReason =
  | { kind: 'silence'; since: EpochMs | null }
  | { kind: 'toolTimeout'; toolName: string | null; since: EpochMs }
  | { kind: 'repeatedToolFailures'; count: number }
  | { kind: 'rateLimit' };

interface SessionStatus {
  state: SessionState;
  since: EpochMs;                                      // last state change; card creation for draft
  toolInFlight: { toolName: string | null; since: EpochMs } | null;
  stuckReason: StuckReason | null;                     // non-null iff state === 'stuck'
  mode: SignalMode;
  lastSignalAt: EpochMs | null;                        // last hook, status line or transcript signal: "silent for N min"
  stopRequestedBy: StopRequester | null;
  exit: ExitSummary | null;                            // non-null iff state is 'ended', 'stopped' or 'failed' after a launch
  backgroundTasks: number;                            // background tasks (subagents, workflows, shells) still running after the main agent stopped; 0 outside 'running' (issue #25)
}

interface ExitSummary {
  code: number | null;
  signal: number | null;                               // POSIX signal number; always null on Windows
  stopRequestedBy: StopRequester | null;
  sessionEndReason: string | null;                     // CLI SessionEnd reason, e.g. 'prompt_input_exit', 'other', 'appExited'
  reachedSessionStart: boolean;                        // false: the launch exited before it produced session evidence (typically the trust question answered "No"); true otherwise. Statuses persisted before this field read as true
  at: EpochMs;
}

type CardNotice =
  | { kind: 'answerPromptInTerminal' }                                 // machine, T05
  | { kind: 'degradedMode' }                                           // machine, T06
  | { kind: 'permissionDenied'; toolName: string; reason: string | null; at: EpochMs } // machine, T16
  | { kind: 'turnError'; error: string; at: EpochMs }                  // machine, T19
  | { kind: 'sharedWorkingDirectory'; path: string; otherCardIds: CardId[] } // core
  | { kind: 'cliVersionUntested'; found: string; testedRange: string } // core, from the adapter probe
  | { kind: 'transcriptUnavailable' }                                  // core, from the adapter
  | { kind: 'instructionsStale'; level: 'global' | 'board'; url: string;  // core, §4.15: a repo source's fetch failed at launch;
      fetchedAt: EpochMs | null; error: string };                      // fetchedAt null: no cached copy, the source was skipped
  | { kind: 'remoteControlInactive' };                                 // core, §4.7 "Remote Control"

interface Board {
  id: BoardId; name: string; position: number;
  archivedAt: EpochMs | null; createdAt: EpochMs; updatedAt: EpochMs;
  cardCount: number;                                   // non-archived cards
  repositories: BoardRepository[];                     // by position (§4.2)
  claudeProfileId: ClaudeProfileId | null;             // null: the app default (Settings.defaultClaudeProfileId), §4.14
  instructions: Instructions;                          // §4.15
  ignoreGlobalInstructions: boolean;                   // §4.15; true: Settings.instructions is not used for this board's sessions
  iconText: string | null;                             // §4.2 "Space icon"; null: derived from the name by the UI
  iconColor: Color | null;                             // §4.2 "Space icon"; null: derived from the ID by the UI
}

interface BoardRepository {
  id: RepositoryId; boardId: BoardId;
  position: number;                                    // dense from 0 within the board
  path: string;                                        // repository top level (git rev-parse --show-toplevel)
  displayName: string | null;                          // null: the UI shows the folder name
  baseRef: string | null;                              // null: the repository HEAD when the worktree is created
  branchPrefix: string;                                // default 'sy/'; may be ''
  primary: boolean;                                    // at most one per board
}

interface Tag { id: TagId; name: string; color: Color }

interface ModelInfo { id: string; displayName: string | null }   // from CLI data; never hard-coded

interface CardSummary {                                // everything the card face and filters need
  id: CardId; boardId: BoardId;
  title: string; color: Color | null; tagIds: TagId[];
  flagged: boolean;                                    // §4.16; never changed by the state machine, archive, unarchive or move
  flagMessage: string | null;                          // §4.16; null when not flagged or flagged without a message
  favourite: boolean;                                  // §4.18; never changed by the state machine, archive, unarchive or move
  agent: AgentKind;
  model: string | null;                                // requested alias or ID; null = CLI default
  resolvedModel: ModelInfo | null;                     // last seen from the CLI
  status: SessionStatus;
  notices: CardNotice[];                               // machine notices + core notices
  sessionStartedAt: EpochMs | null;                    // first launch of the current session
  primaryPath: string | null;                          // effective working directory
  branchName: string | null;                           // the primary directory's branch (§4.4 branch rule); null when it has none
  issue: CardIssue | null;                             // the GitHub issue the card was imported from (§4.12); null for cards created by hand
  attachmentCount: number;                             // §4.13
  noteCount: number;                                   // §4.17
  remoteControl: RemoteControlStatus;                  // §4.7; always requested false for a Generic card
  repositoryPaths: string[];                           // repo roots or dirs of all card directories
  costUsd: number | null;                              // API-equivalent estimate (section 4.10 rule)
  hasSession: boolean;
  resumable: boolean;                                  // §4.7
  restartable: boolean;                                // §4.7; for an ended, stopped or failed card, resumable || restartable
  liveSeq: number;                                     // seq of the last sy:card-status or sy:card-notices for this card in this app run; 0 if none (events.md §2)
  archivedAt: EpochMs | null;
  createdAt: EpochMs;                                  // the card's order key (card order, below); never changes
  updatedAt: EpochMs;
}

interface RemoteControlStatus {                        // §4.7 "Remote Control"
  requested: boolean;                                  // the card's switch; applies to the next launch or resume, and to a live card through `pending`
  active: boolean;                                     // the last hook or status line of the current live launch said Remote Control is connected; false when not live
  pending: 'connect' | 'openPanel' | null;             // a command the core will type into the terminal once the card is waitingForMe; null when not live
}

interface CardIssue {                                  // set by issues_import only, never changed afterwards (§4.12)
  repo: string;                                        // 'owner/name', as gh returned it
  number: number;
  url: string;
}

type DirectoryMode = 'inPlace' | 'newWorktree';

interface CardDirectory {
  id: DirectoryId;
  role: 'primary' | 'additional';
  position: number;                                    // 0 for primary; additional from 0 in order
  path: string;                                        // what the user chose (a directory or repository)
  mode: DirectoryMode;
  branchName: string | null;                           // newWorktree only
  baseRef: string | null;                              // newWorktree only; null = repository HEAD at creation
  worktree: WorktreeInfo | null;                       // set once created
  effectivePath: string;                               // worktree path if created, else path
  boardRepositoryId: RepositoryId | null;              // the board repository it comes from; null for explicit directories (§4.4)
}

interface CardDirectoryInput {                       // explicit directories: legacy, not offered by the UI (§4.4)
  role: 'primary' | 'additional';
  path: string;
  mode: DirectoryMode;
  branchName?: string;                                 // required for newWorktree; validated with git check-ref-format
  baseRef?: string;
}

interface CardDetail extends CardSummary {
  draftPrompt: string;
  permissionMode: PermissionMode | null;               // null = CLI default (decision 2026-11-29)
  genericCommand: string[] | null;                     // argv for the Generic adapter
  directories: CardDirectory[];                        // board-selection draft: computed from the board (§4.4)
  usesBoardRepositories: boolean;                      // false: explicit directories (cards created before revision 4)
  attachments: CardAttachment[];                       // §4.13, in the order they were added
  claudeConfigDir: string | null;                      // the current session's recorded profile directory (§4.14); null: no session, or the Default profile
}

interface WorktreeInfo {
  id: WorktreeId;
  repoPath: string;                                    // repository root
  path: string;                                        // worktree folder
  branch: string;
  baseRef: string;
  createdByCardId: CardId | null;
  createdAt: EpochMs;
  removedAt: EpochMs | null;
  exists: boolean;                                     // folder present on disk at query time
}

interface WorktreeStatus {                             // the one wire definition; built from the worktree crate's GitStatus (adapter.md §8)
  worktreeId: WorktreeId; exists: boolean; dirty: boolean; changedFiles: number; branch: string | null;
}

interface TokenCounts {
  input: number; output: number; cacheRead: number; cacheCreation: number;
  thinking: number | null;
  source: 'costState' | 'transcript' | 'costStatePlusTranscript';
}

interface CostEstimate {
  usd: number;
  source: 'statusLine' | 'costState';
  final: boolean;                                      // true when from a cost-state record at exit
  incomplete: boolean;                                 // CLI reported hasUnknownModelCost
}

interface SessionMetadata {
  cardId: CardId; sessionId: SessionId;
  model: ModelInfo | null;
  startedAt: EpochMs | null;                           // first spawn of this session
  activeDurationMs: number;                            // time spent in running, needsPermission, stuck (from the event log)
  cost: CostEstimate | null;
  tokens: TokenCounts | null;
  context: { windowSize: number | null; usedPercentage: number | null } | null;
  rateLimits: { fiveHourUsedPercentage: number | null; sevenDayUsedPercentage: number | null } | null;
  cliVersion: string | null;
  observedPermissionMode: PermissionMode | null;
  updatedAt: EpochMs;
}

interface SessionRecord {
  id: SessionId; cardId: CardId; agent: AgentKind;
  cliSessionId: string | null;
  cliSessionConfirmedBy: 'sessionStart' | 'hook' | 'statusLine' | 'transcript' | null; // first session evidence (§4.7)
  claudeConfigDir: string | null;                      // recorded at creation (§4.14); null: Default profile, or a Generic session
  createdAt: EpochMs; endedAt: EpochMs | null;
  launches: LaunchRecord[];
}

interface LaunchRecord {
  id: LaunchId; kind: 'fresh' | 'resume';
  spawnedAt: EpochMs; sessionStartAt: EpochMs | null; exitedAt: EpochMs | null;
  exit: ExitSummary | null; degraded: boolean; cliVersion: string | null;
  instructions: LaunchInstructions | null;             // §4.15; null: no instructions were passed (or a launch before revision 13)
}

interface CardFilter {
  text?: string;                 // case-insensitive substring of title or draft prompt
  tagIds?: TagId[];
  tagMode?: 'any' | 'all';       // default 'any'
  states?: SessionState[];
  models?: string[];             // matches card.model or resolvedModel.id, exact, case-insensitive
  repositories?: string[];       // matches any of card.repositoryPaths, exact path
  boardIds?: BoardId[];
  endedWithinMs?: number;        // only ended, stopped or failed cards whose status.since is within this window
  flagged?: boolean;             // true: flagged cards only; false: unflagged cards only; absent: both (§4.16)
  favourite?: boolean;           // true: favourite cards only; false: the others only; absent: both (§4.18)
  includeArchived?: boolean;     // default false; archived boards' cards count as archived
}

interface View {                 // every view is built in and shown as a list (§4.6)
  id: ViewId; name: string;
  filter: CardFilter; position: number;
  count: number;                 // cards matching now, over every board (never limited by Settings.viewSpaceFilter)
  highlight: boolean;            // true for builtin:needsMe when count > 0; false otherwise
}

interface AgentInfo {
  kind: AgentKind; displayName: string;
  available: boolean;            // program found
  programPath: string | null;
  version: string | null;
  versionTested: boolean;
  testedRange: string | null;    // e.g. '2.1.273 – 2.1.326'
  capabilities: AdapterCapabilities;
}

interface AdapterCapabilities {   // used by adapter.md §2 and §5.1
  hooks: boolean; resume: boolean; modelSelection: boolean; permissionModes: boolean;
  additionalDirs: boolean; initialPrompt: boolean; cost: boolean; transcript: boolean;
  attachments: boolean;            // files attached to the draft prompt reach the agent (§4.13)
  remoteControl: boolean;                                 // Claude Code true, Generic false (adapter.md §5.9)
}

interface Settings {
  stuckSilenceMinutes: number;         // default 5, 1..240
  toolTimeoutMinutes: number;          // default 15, 1..1440
  toolFailureThreshold: number;        // default 5, 2..20: consecutive failed tool calls in one turn before Stuck
  startupNoticeSeconds: number;        // default 10, 3..120
  degradedAfterSeconds: number;        // default 60, 10..600; must be ≥ startupNoticeSeconds
  notifications: Record<NotificationKind, boolean>; // all default true
  defaultAgent: AgentKind;             // default 'claudeCode'
  defaultModel: string | null;         // default null (CLI default)
  defaultPermissionMode: PermissionMode | null; // default null (CLI default); prefills new cards only
  claudePath: string | null;           // override for the claude program; default null (resolve on PATH)
  defaultClaudeProfileId: ClaudeProfileId; // default 'builtin:default'; the profile of boards whose claudeProfileId is null (§4.14)
  terminalApp: string | null;          // card_open_terminal's application, a name or a bundle ID; default null (Terminal)
  keepAwake: boolean;                  // default false; true: the computer does not sleep when idle while a session is
                                       // starting, running or stuck (§5 PowerControl, events.md sy:keep-awake); never for stopped
  instructions: Instructions;          // global instructions, §4.15; default { text: '', source: null }
  defaultRemoteControl: boolean;       // default false; prefills new Claude Code cards only
  cardDetail: 'full' | 'reduced';      // default 'full'; the card face in spaces and views (issue #26)
  panelCollapsed: boolean;             // default false; the left panel shown as the icon rail (issue #26)
  viewSpaceFilter: BoardId[];          // default [] (every board); the boards the views list, shared by every view (§4.6).
                                       // Read: IDs that name no non-archived board are left out, so [] can result
}

interface CostTotal { usd: number; cardCount: number; cardsWithCost: number; incomplete: boolean }

interface SettingsPatch {             // tri-state per §1 for the nullable fields
  stuckSilenceMinutes?: number; toolTimeoutMinutes?: number; toolFailureThreshold?: number;
  startupNoticeSeconds?: number; degradedAfterSeconds?: number;
  notifications?: Partial<Record<NotificationKind, boolean>>;  // only the kinds present change
  defaultAgent?: AgentKind;
  defaultModel?: string | null; defaultPermissionMode?: PermissionMode | null; claudePath?: string | null;
  defaultClaudeProfileId?: ClaudeProfileId;
  terminalApp?: string | null;
  keepAwake?: boolean;
  instructions?: Instructions;         // replaces the whole value (§4.15)
  defaultRemoteControl?: boolean;
  cardDetail?: 'full' | 'reduced';
  panelCollapsed?: boolean;
  viewSpaceFilter?: BoardId[];         // replaces the whole list; [] = every board
}

type DataEntity = 'board' | 'card' | 'tag' | 'settings' | 'worktree' | 'claudeProfile' | 'flagMessages' | 'cardNotes' | 'boardNotes';
```

`settings_update` validates `viewSpaceFilter`: at most 1,000 entries, each the ID of an existing non-archived board (`invalidArgument`, `field: 'viewSpaceFilter'`, `reason: 'unknownBoard'`); duplicates are dropped, the first occurrence kept. A board archived later stays in the stored list but is left out of every read; unarchiving it brings it back. Because reads leave archived boards out, a write keeps the stored IDs of archived boards: the new list is the request's list followed by the previously stored archived IDs, so a filter changed while a space is archived never loses it.

**State groups** (issue #26). A space (a board, §1) shows exactly five columns, always in this order, and every non-archived card sits in the column of its `status.state`. The UI does the grouping from `BoardView.cards`; the core never stores a column. Rust: `StateGroup` in `switchyard-state` (`#[serde(rename_all = "camelCase")]`), with `SessionState::group()`.

| Order | `StateGroup` | Label | States |
| --- | --- | --- | --- |
| 0 | `draft` | Draft | `draft` |
| 1 | `working` | Working | `starting`, `running` |
| 2 | `needsMe` | Needs me | `needsPermission`, `waitingForMe`, `stuck`, `failed` |
| 3 | `stopped` | Stopped | `stopped` |
| 4 | `ended` | Ended | `ended` |

Built-in views (fixed IDs, not stored, positions 0 to 6, in this order; there are no other views). Each spans every board; `view_cards` narrows it to the boards of `Settings.viewSpaceFilter` when the UI passes them (§4.6):

| Position | ID | Name | Filter | Highlight |
| --- | --- | --- | --- | --- |
| 0 | `builtin:needsMe` | Needs me | `states: ['needsPermission','waitingForMe','stuck','failed']` | count > 0 |
| 1 | `builtin:working` | Working | `states: ['starting','running']` | never |
| 2 | `builtin:stopped` | Stopped | `states: ['stopped']` | never |
| 3 | `builtin:recentlyEnded` | Recently ended | `states: ['ended']`, `endedWithinMs: 86_400_000` | never |
| 4 | `builtin:drafts` | Drafts | `states: ['draft']` | never |
| 5 | `builtin:flagged` | Flagged | `flagged: true` (any state) | never |
| 6 | `builtin:favourites` | Favourites | `favourite: true` (any state) | never |

**Card order, everywhere** (issue #26): `createdAt` ascending (oldest first), then `id` ascending. It applies to `BoardView.cards`, `view_cards`, `cards_search`, `issues_import` results and every other card list, and replaces the earlier view order by state then `status.since`. Inside a column of a space and inside a view, a card never changes place: a state change only moves it to another column, at its creation-time place. There is no manual order.

## 4. Commands

`→` gives the result type. `void` means `null`. Errors list the codes the command can return besides `storage` and `internal`, which any command can return.

### 4.1 App

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `app_snapshot` | none | `AppSnapshot` | |
| `app_quit` | `{ confirmed: boolean }` | `void` (resolves once every session has stopped and every shell has ended; the Tauri wrapper then exits the process) | `confirmationRequired` (`quitWithLiveSessions`, with `liveSessionCount` and `cardIds`: the cards with a live session, then those with a busy shell (§4.20) and no live session) when live sessions or busy shells exist and `confirmed` is false |
| `dialog_pick_directory` | `{ title?: string }` | `string \| null` | |
| `dialog_pick_files` | `{ title?: string }` | `string[]` (absolute paths, several allowed; empty when cancelled) | |
| `url_open` | `{ url: string }` | `void` (the URL is opened in the default browser through `Dialogs::open_url`, §5; the UI calls it when a link in a terminal is Cmd+clicked, issue #21) | `invalidArgument` (`url` longer than 8192 bytes, not `https://` or `http://` followed by at least one character, or containing whitespace or a control character), `internal` (the opener failed) |

```ts
type StartupDialog =
  | { kind: 'settings'; tab: 'general' | 'profiles' | 'instructions' | 'notifications' | 'tools' }
  | { kind: 'boardSettings'; boardId: BoardId }
  | { kind: 'instructionsPreview'; boardId: BoardId }; // Board settings with its "Preview effective instructions" open

interface AppSnapshot {
  seq: number;                 // last event seq assigned before the snapshot (events.md §2)
  boards: Board[];             // non-archived, by position
  views: View[];               // the seven built-ins of §3, by position, counts over every board
  tags: Tag[];
  settings: Settings;
  agents: AgentInfo[];
  claudeProfiles: ClaudeProfile[]; // §4.14, by name; the built-in Default is not listed
  startupCard: CardId | null;  // the card the UI opens once the snapshot is applied. Always null,
                               // except in test mode with a start-up scene that names one (§5)
  startupDialog: StartupDialog | null; // the dialog the UI opens once the snapshot is applied (after startupCard).
                               // Always null, except in test mode with a scene whose `openDialog` names one (§5)
  keepAwakeSessions: number;   // sessions keeping the computer awake at `seq` (Settings.keepAwake); 0 while it is off.
                               // Later changes arrive as sy:keep-awake (events.md §3)
}
```

Quit flow: closing the main window or the platform quit action (Cmd-Q) is intercepted by the core (`WindowEvent::CloseRequested` with `prevent_close`, `RunEvent::ExitRequested` with `prevent_exit`). With no live session and no busy shell (§4.20), the app closes the shells and exits. Otherwise the core emits `sy:quit-requested` (events.md) and the UI asks, then calls `app_quit { confirmed: true }`. The core then feeds `stopRequested{by:'appQuit'}` to every live session, stops them (`adapter.md` §9), closes every shell (§4.20, in parallel with the sessions), waits up to 6 s in total, and exits. Sessions stopped this way end as `stopped` (T28e; a card whose user had already pressed Stop ends `ended`, T27) and are resumable when they have session evidence (§4.7), restartable otherwise. In `AppCore` this flow is `request_quit` and `app_quit` (§5); the Tauri wrapper exits the process after `app_quit` resolves.

### 4.2 Boards

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `boards_list` | `{ includeArchived?: boolean }` | `Board[]` | |
| `board_get` | `{ boardId }` | `BoardView` | `notFound` (also when the board is archived) |
| `board_create` | `{ name: string, repositories?: BoardRepositoryInput[] }` | `Board` (appended last) | `invalidArgument`, `directoryNotFound`, `notAGitRepository` |
| `board_rename` | `{ boardId, name }` | `Board` | `notFound`, `invalidArgument` |
| `board_reorder` | `{ boardId, toIndex: number }` | `Board[]` | `notFound`, `invalidArgument` |
| `board_archive` | `{ boardId }` | `Board` | `notFound`, `sessionActive` (a card on it has a live process) |
| `board_unarchive` | `{ boardId }` | `Board` (appended last) | `notFound` |
| `board_repository_add` | `{ boardId, repository: BoardRepositoryInput }` | `Board` (the repository appended last) | `notFound`, `invalidArgument`, `directoryNotFound`, `notAGitRepository` |
| `board_repository_update` | `{ repositoryId, patch: BoardRepositoryPatch }` | `Board` | `notFound`, `invalidArgument` |
| `board_repository_remove` | `{ repositoryId }` | `Board` | `notFound` |
| `board_repository_reorder` | `{ repositoryId, toIndex: number }` | `Board` | `notFound` |
| `board_set_claude_profile` | `{ boardId, profileId: ClaudeProfileId \| null }` (null: follow the app default) | `Board` | `notFound` (the board, or a profile ID that is neither `builtin:default` nor a stored profile) |
| `board_repository_set_primary` | `{ boardId, repositoryId: RepositoryId \| null }` (null: no primary) | `Board` | `notFound` (also: the repository is not on the board) |
| `board_set_instructions` | `{ boardId, instructions: Instructions, ignoreGlobalInstructions: boolean }` | `Board` | `notFound`, `invalidArgument` (§4.15 validation) |
| `board_set_icon` | `{ boardId, text: string \| null, color: Color \| null }` (both required; null: the derived value) | `Board` | `notFound`, `invalidArgument` (`field: 'text'` or `'color'`) |

```ts
interface BoardView { seq: number; board: Board; cards: CardSummary[] } // cards: the board's non-archived cards, in card order (§3)
```

The UI groups `cards` into the five columns of §3 (state groups), keeping their order.

Names: trimmed, 1 to 200 characters, any Unicode. Duplicates allowed.

```ts
interface BoardRepositoryInput {       // no tri-state field (§1)
  path: string;                        // any folder inside a git repository; stored as its top level
  displayName?: string;                // default none; trimmed, empty = none, at most 200 characters
  baseRef?: string;                    // default none (HEAD at creation); trimmed, empty = none
  branchPrefix?: string;               // default 'sy/'
  primary?: boolean;                   // default false; true moves the flag to this repository
}
interface BoardRepositoryPatch {       // tri-state per §1
  displayName?: string | null; baseRef?: string | null; branchPrefix?: string;
}
```

**Board repositories** (decided 2026-11-29, issue #4). Each board has an ordered list of repositories, configured once. `path` must exist (`directoryNotFound`) and be inside a git repository (`notAGitRepository`); it is stored as the repository's top level. A folder that is not a git repository is refused: there is no in-place mode. The same folder may appear on several boards, and twice on one board, as independent entries. `branchPrefix` is valid when `branchPrefix + 'x'` passes `git check-ref-format --branch` (`invalidArgument`, `field: 'branchPrefix'`). At most one repository per board is `primary`; `board_repository_set_primary` moves or clears the flag, `primary: true` on an input does the same, and removing the primary leaves the board with none. Positions are dense from 0 and renumbered on remove and reorder (`toIndex` above the count = last). `board_create` with `repositories` validates all of them first and creates the board and its repositories in one transaction; at most one input may be `primary` (`invalidArgument`).

**Space icon** (decided 2026-12-09). The UI shows each board as a small square: one or two characters on a colour. By default both are derived in the UI, never stored: the text is the upper-cased first characters of the first two words of the trimmed name ("Mobile app" gives "MA"), or, for a one-word name, its first character upper-cased and its second lower-cased ("Sw"). Words split on whitespace, `-`, `_`, `.` and `/`; a single word that starts with a capital also splits where a lower-case letter or digit meets a capital ("YontrackSwitchyard" gives "YS", "iOS" gives "Io"). Only letters and digits count as the second character; a name that starts with anything else (an emoji) gives that character alone, and a blank name gives `?`. The colour comes from a hash of the board ID. `board_set_icon` overrides either. `text` is trimmed; blank means null; otherwise 1 or 2 characters (Unicode scalar values) with no whitespace or control character, stored with its case as given. `color` is a lowercase `#rrggbb`. Each call sets both fields, so a client that changes one sends the other's current value. The UI draws the text in white, or in near-black when white would not reach 4.5:1 on the colour. Emits a `board` upsert.

A change to a board's repositories applies to its **draft cards that follow the board** (§4.4) at their next read: settings, order and primary flag change their computed directories, and a removed repository is unchecked on them. A card that has a session keeps the directories it launched with; removing a repository never fails because of it (its `CardDirectory.boardRepositoryId` becomes null). Every board repository command emits `sy:data-changed` with the `board` and, for the board's cards that follow it and have no session, `card` upserts.

### 4.3 Columns (removed)

Removed by issue #26: `column_create`, `column_rename`, `column_reorder`, `column_archive`, `column_unarchive` and the `Column` type. A space's columns are the fixed state groups of §3. The section number is kept so the others do not move.

### 4.4 Cards

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `card_get` | `{ cardId }` | `CardDetail` | `notFound` |
| `card_create` | `CardCreateRequest` | `CardDetail` (state `draft`; last in card order, §3) | `notFound`, `invalidArgument` (also: `agent: 'generic'` without a non-empty `genericCommand`), `directoryNotFound`, `notAGitRepository` |
| `card_update` | `{ cardId, patch: CardPatch }` | `CardDetail` | `notFound`, `invalidArgument` (also: the card would be `generic` with no non-empty command), `invalidState`, `sessionActive` |
| `card_set_repositories` | `{ cardId, repositoryIds: RepositoryId[] }` | `CardDetail` (the card follows its board from now on) | `notFound` (also: a repository is not on the card's board), `invalidState` (card has a session) |
| `card_set_directories` | `{ cardId, directories: CardDirectoryInput[] }` (legacy, not offered by the UI) | `CardDetail` (the card uses explicit directories) | `invalidState` (card has a session), `invalidArgument`, `directoryNotFound`, `notAGitRepository` |
| `card_move` | `{ cardId, toBoardId }` | `CardSummary` | `notFound`, `invalidArgument` (also `field: 'toBoardId'`, `reason: 'issueAlreadyOnBoard'`: the card has an issue that a card of the destination board, archived included, already has, §4.12) |
| `card_archive` | `{ cardId }` | `CardSummary` | `notFound`, `sessionActive` |
| `cards_archive` | `{ cardIds: CardId[] }` (1 to 1,000 IDs) | `CardSummary[]` (the cards, archived, in card order) | `notFound` (an ID names no card), `invalidArgument` (empty, or more than 1,000), `sessionActive` (a card has a live process; `details: null`, nothing archived) |
| `card_unarchive` | `{ cardId }` | `CardSummary` | `notFound`, `invalidState` (the card's board is archived: restore the board first) |
| `card_delete` | `{ cardId, confirmed: boolean }` | `void` | `notFound`, `sessionActive`, `confirmationRequired` (`deleteCardWithSession`) when the card has any session and `confirmed` is false |
| `card_set_tags` | `{ cardId, tagIds: TagId[] }` | `CardSummary` | `notFound` |
| `card_set_color` | `{ cardId, color: Color \| null }` | `CardSummary` | `notFound`, `invalidArgument` |
| `cards_search` | `{ filter: CardFilter }` | `CardSummary[]` (card order, §3) | `invalidArgument` |

```ts
interface CardCreateRequest {          // no tri-state field (§1)
  boardId: BoardId; title: string;
  model: string | null;                // required; null = CLI default. The UI prefills settings.defaultModel
  permissionMode: PermissionMode | null; // required; null = CLI default. The UI prefills settings.defaultPermissionMode
  draftPrompt?: string;                // default ''
  agent?: AgentKind;                   // default settings.defaultAgent
  genericCommand?: string[];           // required, non-empty, when agent is 'generic'; ignored otherwise
  remoteControl?: boolean;             // default settings.defaultRemoteControl for claudeCode, false for generic; true with generic: invalidArgument
  color?: Color;                       // default none
  tagIds?: TagId[];                    // default none
  repositoryIds?: RepositoryId[];      // default: the board's primary repository, if any; every ID on boardId (notFound)
  directories?: CardDirectoryInput[];  // legacy explicit directories, not offered by the UI; with it, repositoryIds must be absent (invalidArgument)
}

interface CardPatch {                  // tri-state per §1
  title?: string;                      // any time
  draftPrompt?: string;                // draft, or ended/stopped/failed and restartable (§4.7); else invalidState
  agent?: AgentKind;                   // no session yet, else invalidState
  genericCommand?: string[] | null;    // no session yet
  model?: string | null;               // no live process (sessionActive); applies to the next launch or resume
  permissionMode?: PermissionMode | null; // no live process; applies to the next launch or resume
  remoteControl?: boolean;             // any time (§4.7 "Remote Control"); true on a Generic card: invalidArgument
}
```

Patch rule: §1 (absent = unchanged, `null` = clear, value = set). Changing `agent` to `generic` also sets `remoteControl` to false.

Move semantics: `card_move` moves a card to another board (the UI offers it from the card menu); `toBoardId` equal to the card's board changes nothing and returns the card. Moving keeps the session, tags, colour, flag and `createdAt`, so the card takes its creation-time place among the destination's cards (§3). A live card can be moved. Moving never changes the state, so the card lands in the column of its state. An archived card, or an archived `toBoardId`, is `notFound`.

Flags: `card_set_flag` (§4.16).

Archive semantics: `card_archive` and `cards_archive` keep everything on the card (session, tags, colour, flag, attachments); `card_unarchive` restores it in its creation-time place. `cards_archive` serves the Ended column's **Archive all** (the UI asks first and gives the count): it checks every ID first and archives all of them in one transaction, or none. A card already archived is left as it is and returned. Duplicate IDs count once. One `sy:data-changed` carries the `card` upserts and the `board` upsert (its `cardCount`).

Delete semantics: deletes the card, its tags links, sessions, launches, events, cost snapshots, notes (§4.17) and attachments (rows, then its attachments folder after the commit, §4.13). It never removes worktrees: their `createdByCardId` becomes `null` and they stay listed in `worktree_list`.

**Board selection** (issue #4). A card created without `directories` **follows its board**: it stores only which of its board's repositories it uses (`repositoryIds`, checked boxes in the UI), never a path or a setting of its own. Until its first session, its `directories` are computed at each read, in this order:

- The primary directory is the board's primary repository if it is selected, else the first selected repository in board order. The others are additional directories, in board order. A card with no repository selected has no directory (`noPrimaryDirectory` at `session_start`).
- Each directory has `mode: 'newWorktree'`, `path` = the repository's `path`, `baseRef` = its `baseRef`, `boardRepositoryId` = its ID, and `branchName` = the branch rule below. Its `id` is the board repository's ID while nothing is stored for it (a worktree created by a failed start is stored, and keeps its directory ID and branch).
- `card_move` to another board replaces the selection of a card that follows its board and has no session by the new board's primary repository, if any.

**Branch rule.** `branchName = branchPrefix + slug(card title)`. The slug: emoji and pictographs treated as separators, the rest transliterated to ASCII (`deunicode`), lowercased, every run of characters outside `[a-z0-9]` replaced by one `-`, leading and trailing `-` removed, then cut to 50 characters: when longer, cut at the last `-` within the first 51 characters (and trimmed of `-`), or at 50 characters if there is none. An empty slug becomes `card-<first 8 characters of the card ID>`. The name is read-only: it follows the title until the card's first session, then the stored directories freeze it. All directories of a card share the slug; each takes its own repository's prefix.

**Collisions** are resolved at `session_start` step 3, per repository: if the branch already exists there (`WorktreeOps::branch_exists`) or was already given to another directory of the same repository in this start (one repository listed twice on a board), `-2`, `-3`, … is appended until it is free, and the final name is stored on the directory. `branchExists` is therefore not returned for a card that follows its board.

**Explicit directories** (legacy). Cards created before revision 4 keep their stored directories, are shown read-only and start with them as before (`usesBoardRepositories: false`). `card_set_repositories` discards them and makes the card follow its board. `card_create` with `directories` and `card_set_directories` remain for these cards and for the test harnesses, whose scenarios run in place; the UI no longer offers them.

Directory rules for explicit directories: at most one `primary`; a card may have none while it is a draft, but cannot start without one (§4.7). Additional directories may be different repositories. `path` must exist and be a directory (`directoryNotFound`). `newWorktree` requires `path` inside a git repository (`notAGitRepository`) and a `branchName`. Locked once the card has a session; a restart (§4.7) reuses them.

### 4.5 Tags

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `tags_list` | none | `Tag[]` (by name) | |
| `tag_create` | `{ name, color: Color }` | `Tag` | `invalidArgument` (empty, over 50 characters, duplicate name ignoring case) |
| `tag_update` | `{ tagId, name?, color? }` | `Tag` | `notFound`, `invalidArgument` |
| `tag_delete` | `{ tagId }` | `void` (removed from every card) | `notFound` |

Tags are global, shared by all boards.

### 4.6 Views

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `views_list` | none | `View[]` (the seven built-ins of §3, by position) with live counts over every board | |
| `view_cards` | `{ viewId, boardIds?: BoardId[] }` | `CardSummary[]` (card order, §3) | `notFound` (unknown `viewId`), `invalidArgument` (more than 1,000 `boardIds`) |

Issue #26 removed custom views: `view_create`, `view_update`, `view_reorder`, `view_delete`, `ViewDisplay` and the `boardByState` display. Every view is a built-in list.

**The space filter.** `boardIds` narrows the view to those boards: the view's filter with `boardIds` added. Absent or empty means every board; an ID that names no board, or an archived board, matches nothing and is not an error. The UI passes `Settings.viewSpaceFilter`, one list shared by every view and saved with `settings_update`. `views_list` counts ignore it, so the panel badges, and the Needs me highlight, always count every board. The other filters of the view header (search, model, repository, tags, flagged, favourite) are applied by the UI to the `view_cards` result, as before.

### 4.7 Sessions

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `agents_list` | none | `AgentInfo[]` (probes again) | |
| `session_start` | `{ cardId, cols: number, rows: number }` | `SessionStartResult` | `invalidState` (the card is not `draft` and not restartable), `invalidArgument` (`field: 'directories'`, `reason: 'noPrimaryDirectory'`: the card has no primary directory, also when it follows a board with no repository or has none selected; `field: 'branchName'`: a computed branch name is not valid; `field: 'genericCommand'`: generic with no command), `agentUnavailable`, `directoryNotFound`, `notAGitRepository`, `branchExists`, `branchNotFound`, `worktreePathOccupied` (both from recreating a removed worktree in step 3, §4.9), `gitFailed`, `promptTooLong`, `spawnFailed`, `invalidArgument` (`field: 'instructions'`, `reason: 'tooLarge'`, §4.15) |
| `session_resume` | `{ cardId, cols, rows, prompt?: string }` | `SessionStartResult` | `invalidState` (not `ended`/`stopped`/`failed`), `notResumable`, `agentUnavailable`, `directoryNotFound`, `promptTooLong`, `spawnFailed`, `invalidArgument` (`field: 'instructions'`, `reason: 'tooLarge'`, §4.15) |
| `session_stop` | `{ cardId }` | `void` (resolves once the stop signal is sent; the final state arrives as `sy:card-status`) | `sessionNotLive` |
| `session_write` | `{ cardId, data: string }` (base64 bytes, as produced by xterm.js `onData`/`onBinary`) | `void` | `sessionNotLive` |
| `session_resize` | `{ cardId, cols, rows }` (1..1000 each) | `void` | `sessionNotLive`, `invalidArgument` |
| `session_metadata` | `{ cardId }` | `SessionMetadata \| null` (null if never started) | `notFound` |
| `session_history` | `{ cardId }` | `SessionRecord[]` (newest first) | `notFound` |

```ts
interface SessionStartResult {
  sessionId: SessionId; launchId: LaunchId;
  status: SessionStatus;          // 'starting'
  warnings: CardNotice[];         // sharedWorkingDirectory, cliVersionUntested, instructionsStale; also delivered by sy:card-notices
}
```

`session_start` order of work, all before it resolves: (1) validate the request and the card (state, primary directory, generic command, directories exist); (2) probe the agent (`agentUnavailable` stops here, before anything is created); (3) for a card that follows its board and has no session, store its computed directories with each branch made free (§4.4, collisions), replacing any stored before; then create pending worktrees (§4.9); (4) build the launch spec; (5) spawn; (6) feed `launched`. If any step fails, the card stays in its state, worktrees created by this call are kept (they hold no work yet and are listed), and the error is returned. `session_resume` follows the same order without step 3, and passes the session's directories, the card's model and permission mode (`adapter.md` §6). Both also check the session's Claude profile directory in step 1 (§4.14). For a Claude Code card, both compose the instructions between steps 3 and 4 (§4.15): an over-limit composition stops the launch there with `invalidArgument` (`field: 'instructions'`, `reason: 'tooLarge'`).

**Session evidence.** A session has evidence that the CLI created it once any launch of it produced one of: a `sessionStarted` (hooks); any other hook except `SessionEnd` carrying its CLI session ID (a lost `SessionStart`, row T04; `SessionEnd` does not count because a refused `--resume` sends it, `adapter.md` §5.5); a status line payload carrying its CLI session ID (the CLI shows no status line before the trust dialog is accepted, D; it can arrive before `SessionStart`, O: `sequences/failed-sighup.jsonl`); or the transcript file at the `transcript_path` named by a payload was opened by the tailer. The core records the first kind in `sessions.cli_session_confirmed_by` (schema.md) from the adapter's `Evidence` output.

**Resumable and restartable** (computed by the core for every `CardSummary`; both false for draft and live cards):

| Card | `resumable` | `restartable` |
| --- | --- | --- |
| Claude Code, `ended`/`stopped`/`failed`, current session has a `cliSessionId` and evidence, and every directory resolves (below) | true | true only if the last launch was a resume that ended `failed` without `sessionStarted` (the CLI refused the ID, `sequences/failed-bad-resume.jsonl`); else false |
| Claude Code, `ended`/`stopped`/`failed`, evidence, but a worktree directory of the session does not resolve (its worktree is removed and not yet recreated) | false | true |
| Claude Code, `ended`/`stopped`/`failed`, no evidence (declined trust dialog, hooks and status line disabled with no transcript, crash before start) | false | true |
| Generic, `ended`/`stopped`/`failed` | false | true |

**Directory resolution for a resume** (`adapter.md` §6): each `session_directories` row with a `worktree_id` resolves to the `path` of that `worktrees` row if its `removed_at` is null; an in-place row resolves to its `effective_path`. A removed worktree does not resolve. Recreating it (`worktree_create`, §4.9) re-adds it at the **same folder path** and revives the **same `worktrees` row** (`removed_at` cleared, same ID), so `session_directories.worktree_id` needs no change, the card becomes resumable again, and the resume runs in the same working directory as the original session, where the CLI stores it (adapter.md §6). That resume is expected to work but stays unverified until the Phase 3 manual run; if the CLI refuses, the launch ends `failed` without `sessionStarted` and the card is restartable (first row above). A resolved folder missing on disk gives `directoryNotFound` at `session_resume`; `resumable` is computed from the database only.

So an ended, stopped or failed card always has at least one way forward. `stopped` (issue #26: Switchyard quit or crashed) is treated exactly like `ended` by every rule of this section and by every command that accepts an ended card. `session_resume` requires `resumable` (else `notResumable`). `session_start` accepts `draft`, or `ended`/`stopped`/`failed` with `restartable` (else `invalidState`). A **restart** creates a new session record with a new CLI session ID (Claude) and launches it fresh with the card's current draft prompt, model and permission mode, and the card's directories (worktrees already created and not removed are reused; removed ones are recreated on their kept branch at their old path in step 3 of `session_start`, by the rules of §4.9 with `recreateBranch` absent). The previous session stays in `session_history`, and `costs_totals` keeps counting it (§4.10). The `launched` input is the same as for a first launch (`resume: false`), and the machine applies T52 (`state-machine.md`).

**Remote Control** (issue #12, `adapter.md` §5.9). Only for adapters with the `remoteControl` capability. The card's switch is `cards.remote_control` (schema.md §3f); `RemoteControlStatus` is computed by the core:

- **`requested`** is the switch. A launch or resume passes `remote_control_name` when it is on (`adapter.md` §5.9 for the name). Changing it never stops or restarts a session.
- **`active`** is kept in the live record (events.md §2) from the adapter's `RemoteControl { active }` outputs for the current launch. It is false at each spawn and after the process exits. It follows the CLI, not the switch: it is true also when the user typed `/remote-control` themselves.
- **`pending`**, live cards only. On `card_update` that changes `remoteControl` while the process is live: to on while not `active` → `connect`; to off while `active` → `openPanel`; any other case → null. When `active` changes, a `connect` that is now satisfied (active) or an `openPanel` that is now satisfied (inactive) is cleared. A launch, a resume and a process exit clear it.
- **Typing it.** When the card is `waitingForMe` and `pending` is set, at the moment it is set or when the card next enters `waitingForMe`, the core writes the adapter's text to the PTY, as `session_write` would (`connect`: `remote_control_connect_input(name)`; `openPanel`: `remote_control_panel_input()`), then sets `pending` to null. It never types in any other state, so it never cuts into a turn or a permission dialog. Text the user has already typed at the prompt is not cleared (a known limit). Disconnecting is the user's: `openPanel` only opens the CLI's panel.
- **`remoteControlInactive` notice.** Raised when, for the current live launch, `requested` is on, `active` is false, and the adapter output `RemoteControl { active: false }` arrives at least `REMOTE_CONTROL_GRACE_MS = 30_000` after the request point (the spawn, or the moment a `connect` was typed). Cleared when `active` becomes true, when the switch is turned off, and when the process exits. The UI tells the user to read the CLI's own message in the terminal.
- Every change of `requested`, `active`, `pending` or of this notice emits `sy:card-remote-control` (and `sy:card-notices` for the notice), under the live-hub rules of events.md §2.

### 4.8 Terminal view

The terminal stream uses a Tauri `Channel` (ordered, built for streaming), not events. Protocol details: `events.md` §4.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `terminal_attach` | `req: TerminalAttachRequest` = `{ cardId, cols, rows }`, plus a second argument `onFrame: Channel<TerminalFrame>` | `TerminalAttachResult` = `{ attachmentId: string; launchId: LaunchId }` | `sessionNotLive` |
| `terminal_detach` | `{ attachmentId }` | `void` (idempotent) | |
| `terminal_ack` | `{ attachmentId, seq: number }` | `void` | `notFound` |

JS: `invoke('terminal_attach', { req: { cardId, cols, rows }, onFrame: channel })`. Rust: `fn terminal_attach(req: TerminalAttachRequest, on_frame: tauri::ipc::Channel<TerminalFrame>, ...)`.

Attach also resizes the session to `cols × rows`. A session has at most one attachment; a new attach replaces the old one, which receives a `detached` frame with reason `replaced`. Detaching never stops the session.

### 4.9 Repositories and worktrees

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `directory_inspect` | `{ path }` | `DirectoryInfo` | |
| `worktree_list` | `{ repoPath?: string; cardId?: CardId; includeRemoved?: boolean }` | `WorktreeInfo[]` | `notFound` |
| `worktree_status` | `{ worktreeId }` | `WorktreeStatus` | `notFound`, `gitFailed` |
| `worktree_create` | `{ cardId, directoryId, recreateBranch?: boolean }` | `CardDirectory` (with `worktree` set) | `notFound`, `invalidArgument` (mode is not `newWorktree`, or its worktree exists and is not removed, or `recreateBranch` given for a directory with no removed worktree), `notAGitRepository`, `branchExists`, `branchNotFound`, `worktreePathOccupied`, `gitFailed` |
| `worktree_remove` | `{ worktreeId, confirmation?: WorktreeRemoveConfirmation }` | `void` | `notFound`, `worktreeInUse`, `confirmationRequired`, `gitFailed` |
| `worktrees_remove` | `{ scope: WorktreesScope, confirmation?: WorktreesRemoveConfirmation, keepDirty?: boolean }` | `WorktreesRemoveResult` | `notFound`, `invalidArgument` (scope `cards`: empty, or more than 1,000 IDs), `sessionActive` (scope `card` only: the card has a live process), `confirmationRequired` |
| `card_open_terminal` | `{ cardId }` | `void` (the card's primary directory is opened in `Settings.terminalApp`, or Terminal when null, through `Dialogs::open_in_terminal`, §5) | `notFound`, `pathMissing`, `openFailed` |

```ts
interface DirectoryInfo { path: string; exists: boolean; isDirectory: boolean; gitRoot: string | null; currentBranch: string | null; isWorktree: boolean }
interface WorktreeRemoveConfirmation { kind: 'removeWorktree' | 'removeDirtyWorktree'; token: string }
type WorktreesScope = { kind: 'card'; cardId: CardId } | { kind: 'cards'; cardIds: CardId[] } | { kind: 'board'; boardId: BoardId };
interface WorktreesRemoveConfirmation { kind: 'removeWorktrees' | 'removeDirtyWorktrees'; token: string }
interface WorktreeRemovalItem { worktreeId: WorktreeId; cardId: CardId; path: string; branch: string; dirty: boolean; changedFiles: number }
interface WorktreeRemovalFailure { worktreeId: WorktreeId; path: string; message: string }
interface WorktreesRemoveResult {
  removed: WorktreeId[];          // removed by this call
  keptDirty: WorktreeId[];        // left in place: uncommitted changes and keepDirty, or found dirty at removal time without the second step
  skippedCardIds: CardId[];       // cards with a live process, and cards whose worktree another live card uses; their worktrees were not touched
  failed: WorktreeRemovalFailure[];
}
```

`WorktreesScope` is internally tagged by `kind` (Rust: `#[serde(tag = "kind", rename_all = "camelCase")]`, fields camelCase).

**`worktrees_remove`** (issue #17; the `column` scope replaced by `cards`, issue #26). Removes, in one confirmed operation, the worktrees of one card, of a list of cards, or of every card on a board. The branch is always kept. A removed worktree is exactly as after `worktree_remove` (its row keeps `removedAt`; a restart recreates it). The UI uses it for **Remove worktrees…** on a board and on the Ended column of a space (scope `cards` with that column's cards, as the UI shows them), and before `card_archive`, `card_delete` and `board_archive` when the user ticks "Also remove its worktrees" (the card or board command runs only when the result has an empty `failed` and an empty `skippedCardIds`).

- **Cards in scope.** `card`: that card, archived or not (`notFound` if it does not exist). `cards`: the listed cards, archived or not, each once (`notFound` if any does not exist; 1 to 1,000 IDs, else `invalidArgument`); a live card among them is skipped as on a board, never `sessionActive`. `board`: every card on the board, archived ones included (`notFound` if the board does not exist). Archived boards are accepted.
- **Worktrees in scope.** The `worktrees` rows named by `card_directories.worktree_id` of the cards in scope, with `removedAt` null, each once. A card with a live process is put in `skippedCardIds` and its worktrees are left out, as is any worktree that one of its users (`worktree_users`, as in §4.9 step 3) has live; the in-scope card naming that worktree is then put in `skippedCardIds` too, although it is not live itself. For scope `card`, a live card gives `sessionActive` instead.
- **Nothing to remove** (no worktree in scope): return the result at once, with `skippedCardIds` filled, and no confirmation.
- **Token protocol**, single-use tokens with the rules of `worktree_remove` (128 random bits, 5 minutes, in memory, consumed by any call that presents them and reaches the token step: a call stopped earlier by `notFound`, `sessionActive` or nothing to remove leaves it), bound to the scope (for `cards`, the set of card IDs, in any order) and the step:

| Call | No worktree dirty | Some dirty |
| --- | --- | --- |
| no `confirmation`, or an invalid, expired or used token | `confirmationRequired` `removeWorktrees`, token T1 | same |
| `{kind: 'removeWorktrees', token: T1}` | removes them all, returns the result | `confirmationRequired` `removeDirtyWorktrees`, token T2 |
| `{kind: 'removeDirtyWorktrees', token: T2}` | removes them all | removes the clean ones; the dirty ones are forced, or with `keepDirty: true` left in `keptDirty` |

  Each `confirmationRequired` has `details.worktrees` (the worktrees in scope, with `dirty` and `changedFiles` read now; for `removeDirtyWorktrees` only the dirty ones), `details.cardIds` (the skipped live cards, or null when none), `changedFiles` (the sum over the listed worktrees), `worktreePath` null. T2 is also bound to the dirty worktrees it listed. Dirtiness is read again at removal time: a worktree found dirty without a valid T2, or dirty but not listed by that T2, is not forced and goes to `keptDirty`. `keepDirty` is ignored without a T2.
- **Removal** runs each worktree as steps 3 and 5 of `worktree_remove` (busy guard, live check, `git worktree remove`, `removedAt`), one after another. A failure (git error, the worktree being removed by another call, a card turned live meanwhile) is put in `failed` with a one-line message, and the others continue. One `sy:data-changed` lists the removed worktrees. Paths are never logged.


**`card_open_terminal`** (issue #15). The core resolves the path itself; the UI never sends one. The primary directory is used: for `inPlace`, its `path`; for `newWorktree`, the `path` of its worktree, only when that worktree exists and `removedAt` is null (the repository is never opened in its place). `pathMissing` (`details: null`) when there is no such directory or it is not a directory on disk. `openFailed` (`details: null`) when `Dialogs::open_in_terminal` returns false. The path is never logged. In test mode the app's `Dialogs` never launches a terminal and answers true.

**Recreating a removed worktree** (decided at Gate 1, 2026-11-29). `worktree_create` on a directory whose `card_directories.worktree_id` names a row with `removed_at` set re-adds the worktree **at that row's `path`, on that row's `branch`**, and revives the row: `removed_at` set to null, same `id`, `path`, `branch`, `repo_path`, `created_at` and `created_by_card_id`; `base_ref` unchanged. No new `worktrees` row is inserted and no `session_directories` row is touched (schema.md §4). The removed row keeps its `path` under `UNIQUE`, so no other worktree can take that folder meanwhile (`adapter.md` §8). The core decides from `WorktreeOps::list(repo_path)` and the file system, in this order, each stopping the call:

1. `notAGitRepository` if `repo_path` is no longer a git repository.
2. **Branch check:** `WorktreeOps::branch_exists(repo_path, branch)`. If the branch is missing and `recreateBranch` is not `true`: `branchNotFound`, nothing changed. The UI explains that the branch was deleted and offers to recreate it; with `recreateBranch: true` the branch is created anew at `base_ref` (the commit recorded at first creation), `adapter.md` §8 `existing_branch: false`; if that commit no longer exists, `gitFailed`. `recreateBranch` is ignored when the branch exists.
3. **Path check**, with `P` = the row's `path`:
   - git lists a worktree at `P` (paths compared with `platform::paths::canonical_for_compare`), not `prunable`, on `branch`: **adopt** it, no git command (someone re-added it by hand).
   - git lists a worktree at `P`, not `prunable`, on another branch or detached: `worktreePathOccupied`.
   - git lists `P` as `prunable` (registered, folder missing): first clear that one stale registration with `WorktreeOps::remove(repo_path, P, false)` (git accepts it for a missing folder and deletes nothing on disk; O locally, git 2.50.1), then re-add normally. A locked registration makes that fail: `gitFailed`.
   - git does not list `P`, and `P` does not exist or is an empty directory: re-add normally.
   - git does not list `P`, and `P` exists and is a file or a non-empty directory (the folder is there but git no longer knows it, or something else was put there): `worktreePathOccupied`. Nothing is deleted, moved or overwritten; the user clears the folder and retries.
4. `git worktree add` (`adapter.md` §8); a branch checked out in another worktree, or any other git error, gives `gitFailed` with nothing changed in the database.
5. One transaction: clear `removed_at`. Then `sy:data-changed`.

`worktreePathOccupied` and `branchNotFound` carry `details: null`; the folder is the `path` of the directory's `WorktreeInfo`.

**`worktree_remove` confirmation protocol.** The core enforces both steps with single-use tokens, so no caller can skip the first prompt:

| Call | Worktree clean | Worktree dirty |
| --- | --- | --- |
| no `confirmation`, or an invalid, expired or used token | `confirmationRequired` `removeWorktree`, `token` T1 (with `changedFiles`, `worktreePath`) | same |
| `{kind: 'removeWorktree', token: T1}` | removed | `confirmationRequired` `removeDirtyWorktree`, `token` T2 (with `changedFiles`) |
| `{kind: 'removeDirtyWorktree', token: T2}` | removed | removed (forced) |

Order of checks, each stopping the call: (1) `notFound` if no `worktrees` row has this ID; (2) **already removed** (`removedAt` set): return `void` at once, without a confirmation, a token or git (idempotent); (3) `worktreeInUse` if a card using this worktree (as `card_directories.worktree_id` or `session_directories.worktree_id` of its current session) has a live process; checked before any token is issued or consumed, so a presented token stays valid; (4) the token protocol above, with the dirtiness read by `worktree_status`; (5) `git worktree remove`, `gitFailed` on error.

Tokens: 128 random bits, lowercase hex, held in memory only, bound to the worktree ID and the step, valid for 5 minutes, consumed by any call that presents them and reaches step 4 (also when that call then fails). A `removeDirtyWorktree` token is issued only after a valid `removeWorktree` token. The core re-checks dirtiness at removal time. Removal never deletes the branch. A removed worktree keeps its row with `removedAt` set; the card directory then shows `exists: false`, and the card is not resumable, only restartable, until the user recreates it at the same path (`worktree_create`, above and §4.7).

### 4.10 Cost and totals

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `costs_totals` | `{ scope: CostScope }` | `CostTotal` | `notFound` |

```ts
type CostScope = { kind: 'board'; boardId: BoardId } | { kind: 'view'; viewId: ViewId; boardIds?: BoardId[] }; // boardIds: as view_cards (§4.6)
```

Rule: a card's cost is the sum, over its distinct CLI session IDs, of the latest cost snapshot of each (the CLI's figures are cumulative across resumes, spike report §4, so launches are never summed). A total sums its cards' costs. `incomplete` is true if any included snapshot is incomplete.

### 4.11 Settings

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `settings_get` | none | `Settings` | |
| `settings_update` | `{ patch: SettingsPatch }` (§3) | `Settings` | `invalidArgument` (`instructions` per §4.15 validation; range, `degradedAfterSeconds < startupNoticeSeconds`, `claudePath` not an executable file, or not the fake under the test-mode guard; `field: 'defaultClaudeProfileId'`, `reason: 'unknownProfile'`: neither `builtin:default` nor a stored profile, `terminalApp` blank or not installed per `Dialogs::app_exists`) |

Rust: `SettingsUpdateRequest { patch: SettingsPatch }`, where `SettingsPatch` has every non-nullable `Settings` field as `Option<T>`, the nullable fields (`defaultModel`, `defaultPermissionMode`, `claudePath`, `terminalApp`) as `Option<Option<T>>` (§1), `notifications: Option<NotificationSwitchesPatch>`, and `instructions: Option<Instructions>`.

```rust
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationSwitches {            // Settings.notifications: every kind present
    pub needs_permission: bool, pub waiting_for_me: bool, pub stuck: bool, pub failed: bool, pub answer_prompt: bool,
}
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationSwitchesPatch {       // absent = unchanged; not tri-state (a switch is never null)
    #[serde(default, skip_serializing_if = "Option::is_none")] pub needs_permission: Option<bool>,
    // … the same for waiting_for_me, stuck, failed, answer_prompt
}
```

The JSON keys are the `NotificationKind` values, so `Record<NotificationKind, boolean>` and these structs have the same wire form. In the patch, `null` for a switch is treated as absent.

New timer values apply to timers started after the change (`state-machine.md` §3).

### 4.12 GitHub issues imported as cards

Issue #14, decided in a grilling session on 2026-11-30.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `github_repositories_list` | `{ boardId }` | `GitHubRepository[]` (one per board repository, in board order; resolved again on every call) | `notFound`, `githubUnavailable` (`ghNotFound` or `notAuthenticated` only: a repository that is not on GitHub is reported in its row) |
| `github_labels_list` | `{ repositoryId }` | `string[]` (label names, sorted case-insensitively) | `notFound`, `githubUnavailable`, `githubFailed` |
| `github_milestones_list` | `{ repositoryId }` | `GitHubMilestone[]` (open milestones, in GitHub's order: by due date) | `notFound`, `githubUnavailable`, `githubFailed` |
| `github_issues_list` | `{ repositoryId, labels?: string[], milestone?: number, noMilestone?: boolean, search?: string, limit?: number }` | `GitHubIssuePage` | `notFound`, `invalidArgument` (`limit` outside 1..1000; `milestone` 0, or with `noMilestone: true`), `githubUnavailable`, `githubFailed` |
| `issues_import_options` | `{ boardId }` | `IssuesImportOptions` | `notFound` |
| `card_issue_open` | `{ cardId }` | `void` (the card's issue URL is opened in the default browser through `Dialogs::open_url`, §5) | `notFound`, `invalidState` (the card has no issue), `internal` (the URL is not `https://`) |
| `issues_import` | `IssuesImportRequest` | `IssuesImportResult` | `notFound` (board, or repository not on the board), `invalidArgument` (empty `issues`, more than 100 issues, an invalid `repo`, number or URL, a template empty after trim or longer than 10 000 characters, an issue title empty after trim) |

```ts
interface GitHubRepository {
  repositoryId: RepositoryId;
  repo: string | null;                 // 'owner/name'; null when it does not resolve
  problem: GitHubProblem | null;       // non-null iff repo is null: 'notGitHub' or 'failed'
}

interface GitHubIssuePage {
  repo: string;                        // 'owner/name'
  issues: GitHubIssue[];               // open issues only, never pull requests, newest first
  hasMore: boolean;                    // more issues match than `limit`
}

interface GitHubIssue {
  number: number; title: string; url: string;
  labels: string[];                    // label names
  milestone: string | null;            // the milestone title; null without one
  createdAt: EpochMs;
  onBoard: boolean;                    // a card of the repository's board, archived included, has this issue (rule below)
}

interface GitHubMilestone {
  number: number;                      // what github_issues_list takes as `milestone`
  title: string;
}

interface IssuesImportOptions {
  templates: string[];                 // the template history, most recent first; never empty (the default when nothing was used yet)
}

interface IssuesImportRequest {        // no tri-state field (§1)
  boardId: BoardId;
  repositoryId: RepositoryId;          // the board repository the issues come from
  repo: string;                        // 'owner/name' from github_repositories_list
  issues: IssueToImport[];             // 1..100, in the order the cards are created
  template: string;                    // the prompt template (rule below)
}
interface IssueToImport { number: number; title: string; url: string }

interface IssuesImportResult {
  cards: CardSummary[];                // created, in request order
  skipped: number[];                   // issue numbers already on the board, in request order
}
```

**Reaching GitHub.** Every GitHub call runs the user's `gh` program through `GitHubOps` (§5). Switchyard never reads, stores or passes a token. `gh` is looked up on the same PATH as the agents (`AppCoreConfig.path_override`, else the login PATH), and runs with an allowlisted environment: `PATH`, `HOME`, `USER`, `LANG`, `XDG_CONFIG_HOME`, `GH_CONFIG_DIR`, `GH_HOST`, the system proxy variables, `GH_PROMPT_DISABLED=1`, `NO_COLOR=1`, `GH_NO_UPDATE_NOTIFIER=1`. Mapping: program not found → `githubUnavailable`/`ghNotFound`; stderr asking to run `gh auth login` → `githubUnavailable`/`notAuthenticated`; any other failure → `githubFailed`/`failed`, with the first line of stderr. A call is killed after 30 s (`githubFailed`). Commands used (gh 2.102.0):

- resolve: `gh repo view --json nameWithOwner` in the repository's `path`. A failure is `notGitHub` only when gh says the folder has no GitHub repository (no git remote, no remote on a GitHub host, or the repository cannot be found); any other failure, a network error for instance, is `failed`. `github_repositories_list` resolves every repository concurrently and refreshes an in-memory cache of `path` → `repo`; `github_labels_list`, `github_milestones_list` and `github_issues_list` use the cache and resolve only a path missing from it.
- labels are passed one `--label` each, written as a CSV field (gh splits the value as CSV): a name with a comma or a double quote is quoted, its quotes doubled.
- labels: `gh label list --repo <repo> --json name --limit 1000`.
- milestones: `gh api --paginate --slurp repos/<repo>/milestones?state=open&per_page=100`, the pages flattened, `number` and `title` kept.
- issues: `gh issue list --repo <repo> --state open --json number,title,url,labels,milestone,createdAt --limit <limit + 1>`, one `--label <name>` per label (gh requires all of them), `--milestone <number>` with a `milestone`, and a `--search` query built from: `<search> in:title` with a non-blank `search`, `no:milestone` with `noMilestone: true`, then `sort:created-desc`; no `--search` when neither is given. `limit` defaults to 100. The UI's **Load more** calls again with a larger `limit`; `hasMore` is true when gh returned `limit + 1` issues, and the extra one is dropped.

**Already on the board.** An issue is on a board when a card of that board, archived included, has a `CardIssue` with the same `number` and the same `repo` compared case-insensitively. A deleted card frees its issue. A card created by hand has no issue, whatever its title. A repository renamed or transferred on GitHub counts as another one.

**Import.** `issues_import` creates, for every issue of the request not already on the board, one draft card, in one transaction, in request order (so they follow each other in card order, §1 IDs, §3), in the board's Draft column:

- `title` = `#<number> <issue title trimmed>`, cut to 500 characters;
- `draftPrompt` = the template expanded for the issue;
- `repositoryIds` = `[repositoryId]` only (the card follows its board, §4.4);
- `agent` = `settings.defaultAgent`, or `claudeCode` when that is `generic` (an imported card has no command); `model` and `permissionMode` = `settings.defaultModel` and `settings.defaultPermissionMode`; no colour, no tags;
- `issue` = `{ repo, number, url }`, stored once and never changed: editing the title, moving or archiving the card keeps it, and nothing is ever written to GitHub.

An issue already on the board (also one listed twice in the request) is skipped and its number returned in `skipped`; the others are still created. The store's unique index (schema.md §3b) backs this rule. When nothing is created the result is `{ cards: [], skipped }`, not an error. The template is then recorded in the history, even when every issue was skipped. One `sy:data-changed` carries the `card` upserts and the `board` upsert.

**Template.** The placeholders are `{{number}}`, `{{title}}` (the issue title, not the card title), `{{url}}` and `{{repo}}`, replaced everywhere they appear, in one pass (a value that contains `{{…}}` is not expanded again). Any other `{{…}}` is left as it is. There is no `{{body}}`: the agent fetches the issue itself from the link below.

**History.** Global, not per board: the last 20 distinct templates (compared exactly), most recent first. Using a template moves it to the front. Before any import it is `['Work on issue #{{number}}: {{title}}']`.

**Issue context at launch.** A fresh launch (`session_start` of a draft, or a restart, §4.7) of a card whose `issue` is set passes the prompt `Issue: <repo>#<number> — <url>` followed by a blank line and the draft prompt; with an empty draft prompt, only the issue line. `session_resume` never adds it: the conversation already has it. The stored draft prompt does not change, and `promptTooLong` is checked on the passed prompt. Agents without `initialPrompt` get nothing, as today.

### 4.13 Attachments on the draft prompt

Issue #6, decided in a grilling session on 2026-11-30.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `card_attachments_add` | `{ cardId, files: AttachmentSource[] }` | `CardAttachment[]` (all of the card's attachments, in order) | `notFound`, `invalidState` (rule below), `invalidArgument` (`files` empty; `field: 'path'`, `reason: 'notAFile'`: a path is missing, not absolute or not a regular file; `field: 'name'`, `reason: 'invalidName'`; `field: 'data'`: not base64), `tooManyAttachments`, `attachmentTooLarge` |
| `card_attachment_remove` | `{ cardId, attachmentId }` | `CardAttachment[]` | `notFound` (also: the attachment is not on the card), `invalidState` |
| `card_attachment_preview` | `{ cardId, attachmentId }` | `AttachmentPreview` | `notFound`, `invalidArgument` (`field: 'attachmentId'`, `reason: 'notAnImage'`) |

```ts
type AttachmentSource =
  | { kind: 'path'; path: string }                   // file picker and drag and drop: the core copies the file
  | { kind: 'bytes'; name: string; data: string };   // clipboard paste: base64 bytes; the UI names it pasted-<yyyyMMdd-HHmmss>.png in local time

interface CardAttachment {
  id: AttachmentId;
  name: string;                                      // file name of the copy, unique on the card
  path: string;                                      // absolute path of the copy: <data dir>/attachments/<card id>/<name>
  sizeBytes: number;
  kind: 'image' | 'pdf' | 'other';                   // by extension, case-insensitive: png, jpg, jpeg, gif, webp → image; pdf → pdf
  warning: 'unreadableFormat' | 'textTooLarge' | null; // rule below; the file is attached anyway
  createdAt: EpochMs;
}

interface AttachmentPreview { mimeType: string; data: string }  // base64 bytes of an image attachment, for its thumbnail
```

**Who may change them.** `card_attachments_add` and `card_attachment_remove` accept a card in `draft`, or `ended`/`stopped`/`failed` and `restartable` (the same rule as `draftPrompt`, §4.4); otherwise `invalidState`. The agent is not checked: the UI shows the controls only when the card's agent has the `attachments` capability.

**Adding.** The core checks every file of the request first, then copies them all, and stores the rows in one transaction; if anything fails, nothing of the request is kept.

- A `path` source must be absolute and name a regular file (symbolic links followed). Its name is the path's last component.
- A `bytes` source's `name` is its name.
- A name is valid when it is 1 to 200 characters, contains no `/`, NUL or control character, is not `.` or `..` and does not start with `.`; otherwise `invalidArgument` (`invalidName`).
- **Limits.** At most 20 MiB (20 971 520 bytes) per file: `attachmentTooLarge`, `details: { kind: 'limit', limit: 20971520, actual: <size> }` for the first file over it. At most 20 attachments per card: `tooManyAttachments`, `details: { kind: 'limit', limit: 20, actual: <count after the request> }`.
- **Names on a clash.** A name already on the card, or earlier in the same request, compared ignoring case (the file system is case-insensitive), gets ` (2)`, ` (3)`, … before its extension (`spec (2).pdf`, `Makefile (2)`) until it is free.
- The copy is written to `<data dir>/attachments/<card id>/<name>`, the folder created with mode 0700 and the file with 0600. The `path` is never stored: it is derived from the data dir, the card ID and the name.
- **Warning**, computed once, from the copy: for `kind: 'other'`, `unreadableFormat` when the first 8 KiB contain a NUL byte (binaries the agent's Read tool refuses, such as `.heic`, `.zip`, `.xlsx`), else `textTooLarge` when the file is over 256 KiB (262 144 bytes); `null` otherwise, and always for images and PDFs.

**Removing** deletes the row, then the file. **Deleting the card** deletes the rows with it and then its folder; a folder left behind by a failed removal, or whose card no longer exists, is removed at the next `AppCore::open`. Archiving keeps them.

**At launch.** Only for an agent with the `attachments` capability, and only when the card has attachments:

- A fresh launch (`session_start` of a draft, or a restart) passes the prompt followed by a blank line, `Attached files:`, then one line `- <path>` per attachment in order. With no other prompt, only that block. It comes after the issue context of §4.12. The stored draft prompt does not change, and `promptTooLong` is checked on the passed prompt.
- Every launch, fresh or resume, sets `LaunchRequest.attachments_dir` to the card's attachments folder, which the Claude Code adapter passes with `--add-dir` (`adapter.md` §5.3, §6), so the agent reads the files without a permission prompt. `session_resume` adds no block: the conversation already has it.

Each command emits `sy:data-changed` with the `card` upsert.

### 4.14 Claude profiles

Issue #20. A **Claude profile** is a named Claude configuration directory. A session launched under it gets `CLAUDE_CONFIG_DIR=<configDir>`, so the CLI uses that directory's settings, login, transcripts and `.claude.json` instead of `~/.claude` (`adapter.md` §5.4). The built-in **Default** profile, ID `builtin:default`, sets no `CLAUDE_CONFIG_DIR`. It is not stored and not listed, cannot be edited or deleted, and the UI shows it as "Default".

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `claude_profiles_list` | none | `ClaudeProfile[]` (by name, case-insensitive) | |
| `claude_profile_create` | `{ name: string, configDir: string }` | `ClaudeProfile` | `invalidArgument` (`field: 'name'`: `reason: 'empty'`, `'tooLong'` or `'duplicate'`; `field: 'configDir'`, `reason: 'notAbsolute'`), `directoryNotFound` (missing, or not a directory) |
| `claude_profile_update` | `{ profileId, patch: ClaudeProfilePatch }` | `ClaudeProfile` | `notFound`, and the errors of `claude_profile_create` for the fields present |
| `claude_profile_delete` | `{ profileId }` | `void` | `notFound`, `invalidArgument` (`field: 'profileId'`, `reason: 'profileInUse'`: a board, archived ones included, or `Settings.defaultClaudeProfileId` names it) |

```ts
interface ClaudeProfile {
  id: ClaudeProfileId;                 // UUID v7
  name: string;                        // trimmed, 1 to 100 characters, unique ignoring case
  configDir: string;                   // absolute; a leading '~' or '~/' was expanded against AppCoreConfig.home_dir
  createdAt: EpochMs; updatedAt: EpochMs;
}
interface ClaudeProfilePatch {         // no nullable field; absent = unchanged
  name?: string; configDir?: string;
}
```

Rust: `ClaudeProfileUpdateRequest { profile_id, patch: ClaudeProfilePatch }`; `ClaudeProfilePatch` has `Option<String>` fields.

- **Validation.** `name` is trimmed. `configDir` is trimmed; a leading `~` (alone or followed by `/`) is replaced by `AppCoreConfig.home_dir`; the result must be absolute and must be an existing directory (symbolic links followed). It is stored as expanded, not canonicalised. Switchyard never creates the directory, and never reads, lists or writes anything inside it, except the read-only status line lookup of `adapter.md` §5.7.
- **Which profile a board uses.** `board.claudeProfileId ?? settings.defaultClaudeProfileId`. A board's profile applies to the **Claude Code** sessions created after the change. The Generic adapter ignores profiles.
- **Recorded per session.** When `session_start` creates a session record (a first launch, or a restart, which creates a new session), the core resolves the board's profile and stores its `configDir`, or null for Default, in `sessions.claude_config_dir` (`schema.md` §3d). Generic sessions store null. Every launch of that session, fresh or resume, passes the recorded directory as `LaunchRequest.claude_config_dir`, whatever the board says later, because the CLI keeps the transcript and the login there (`adapter.md` §6). Editing or deleting a profile never changes a recorded session.
- **Missing directory at launch.** In step 1 of `session_start` and `session_resume`, a recorded or resolved directory that no longer exists, or is not a directory, gives `directoryNotFound`. Its message names the profile (or the path, when no profile has that directory any more). The card stays as it was.
- **Login.** Switchyard does nothing about it. A profile that has never been logged in shows the CLI's own login flow in the card's terminal. Switchyard never reads, stores or passes credentials.
- **Events.** Every profile command emits `sy:data-changed` with a `claudeProfile` upsert or delete. `board_set_claude_profile` emits a `board` upsert. A change of `defaultClaudeProfileId` emits `settings`.

### 4.15 Instructions

Issue #10. **Instructions** are text added to the system prompt of every Claude Code session that Switchyard launches or resumes. They are set at two levels, **global** (`Settings.instructions`) and **board** (`Board.instructions`), each from a git repository source, from inline text, or both. The adapter passes the composed text with `--append-system-prompt-file` (`adapter.md` §5.3), after the CLI's default system prompt; nothing is written to the worktree, `~/.claude` or any settings file. There is no card level. Generic sessions get none.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `instructions_preview` | `{ boardId: BoardId \| null, refresh?: boolean }` (null: the global level alone) | `InstructionsPreview` | `notFound` |

`board_set_instructions` (§4.2) and `settings_update` (§4.11) set the two levels.

```ts
interface Instructions {
  text: string;                        // inline Markdown; '' when none. Stored as given (not trimmed), at most 262144 UTF-8 bytes
  source: InstructionSource | null;    // a git repository source, or none
}
interface InstructionSource {
  url: string;                         // trimmed. https://host/…, ssh://…, scp-style user@host:path, or file:///abs/path
  ref: string | null;                  // a branch or tag name; null: the remote's default branch (its HEAD)
  path: string;                        // relative to the repository root, '/'-separated; '' is the root. A file, or a folder
}
interface InstructionsPreview {
  text: string;                        // exactly what a launch on this board (or, for boardId null, of the global level alone) would pass now; '' when nothing
  bytes: number;                       // UTF-8 length of text
  overWarning: boolean;                // bytes > 32768
  overLimit: boolean;                  // bytes > 262144: a launch would be refused
  sources: InstructionSourceStatus[];  // one per repo source taking part, global first; an ignored global level is left out
}
interface InstructionSourceStatus {
  level: 'global' | 'board';
  url: string; ref: string | null; path: string;
  commit: string | null;               // full SHA of the cached copy used; null: no cached copy
  fetchedAt: EpochMs | null;           // the last successful fetch of (url, ref)
  error: string | null;                // the last fetch's error, or a content error of the cached copy (path missing, not UTF-8); null: none
}
interface LaunchInstructions {         // recorded per launch; the text itself is not stored
  sha256: string;                      // lowercase hex of the composed text's UTF-8 bytes
  bytes: number;
  sources: { level: 'global' | 'board'; url: string; ref: string | null; path: string; commit: string | null }[];
}
```

Rust: `BoardSetInstructionsRequest { board_id, instructions, ignore_global_instructions }`, `InstructionsPreviewRequest { board_id: Option<BoardId>, refresh: Option<bool> }`. `InstructionSource.ref` is `r#ref` in Rust, `ref` on the wire.

- **Validation** (both commands; `invalidArgument` with `field` `'instructions.text'`, `'instructions.source.url'`, `'instructions.source.ref'` or `'instructions.source.path'`):
  - `text` over 262144 UTF-8 bytes: `reason: 'tooLong'`.
  - `url`: trimmed, not empty, at most 2048 bytes, no whitespace or control character, and one of: `https://<host>[:port]/…`; `ssh://[user@]<host>[:port]/…`; scp-style `[user@]<host>:<path>` (no `://`, the host before the first `:` has no `/`; never `credentialsInUrl`, because its user part cannot hold a password); `file:///<absolute path>`. Anything else, including `http://`, `git://` and `ext::`: `reason: 'unsupportedScheme'`. An `https://` or `ssh://` URL with a password (`user:secret@`): `reason: 'credentialsInUrl'`, because Switchyard never stores credentials. A URL starting with `-`: `reason: 'unsupportedScheme'`.
  - `ref`: null, or trimmed and accepted by the rules of `git check-ref-format --allow-onelevel` and not starting with `-`; else `reason: 'invalidRef'`. An empty string is stored as null.
  - `path`: trimmed; leading and trailing `/` removed; no `..` or `.` component, no `\\`, no control character; else `reason: 'invalidPath'`.
- **Fetch** (the core, through the system `git`; the code lives apart from the worktree crate, which never talks to a remote):
  - One **bare cache repository per URL**: `<data dir>/instruction-sources/<first 32 hex of sha256(url)>.git`, created with `git init --bare` on first use. Every level and board using that URL shares it. Each ref is fetched with `git fetch --depth 1 --no-tags --no-recurse-submodules -- <url> +<ref or HEAD>:refs/switchyard/<first 32 hex of sha256(ref or "HEAD")>`. No working tree is checked out; files are read with `git ls-tree` and `git cat-file` on that ref.
  - Environment: the child allowlist (`adapter.md` §9) plus `SSH_AUTH_SOCK` when set, `GIT_TERMINAL_PROMPT=0`, `GIT_ALLOW_PROTOCOL=file:https:ssh`, `GIT_ASKPASS=` unset, `LC_ALL=C`, no stdin. Authentication is whatever the user's git already has (SSH agent, credential helper, `gh auth setup-git`). Switchyard never reads, stores or passes a credential; a fetch that would need a prompt fails.
  - **Timeout 10 s per fetch**; the process is killed at the timeout. The fetches of one launch or preview run in parallel, one per URL at a time: fetches into one cache repository are serialised (git's `shallow.lock`), so a launch whose two levels use the same URL with different refs can wait about 20 s. Content is read by the commit SHA resolved once per source, so the recorded commit is the content's.
  - The outcome is recorded per (url, ref) in `instruction_fetches` (`schema.md` §3e): `fetchedAt` and `commit` on success, `error` (git's first stderr line, any `user:secret@` removed, at most 500 characters; or `'timed out after 10 s'`) on failure. A failure keeps the previous commit and `fetchedAt`.
  - **When:** for each repo source taking part, at every `session_start` and `session_resume` of a Claude Code card, and at `instructions_preview` with `refresh: true`. The UI calls the latter after saving a source and on **Refresh**. `instructions_preview` without `refresh` never touches the network.
  - **Test mode** (`AgentPolicy::TestOnly`): only `file://` URLs are fetched; any other fails with `error: 'network fetch disabled in test mode'`, so no test reaches the network.
  - **Garbage collection:** after `settings_update`, `board_set_instructions` and at app start, a cache repository whose URL no board (archived ones included) or the global level uses is deleted, with its `instruction_fetches` rows.
- **Reading a source** from its cached ref: the entry at `path` (the root tree when `path` is `''`). A blob: that file, whatever its name. A tree: every blob directly in it whose name ends in `.md` (case-sensitive), not recursive, sorted by name as bytes, joined with one blank line. Symbolic links and submodules are skipped. A missing path, an empty folder or a file that is not UTF-8 gives a content error (`InstructionSourceStatus.error`) and the source contributes nothing.
- **Composition** (a pure function in the core, unit-tested): inputs are the global `Instructions`, the board's `Instructions`, the board name, `ignoreGlobalInstructions`, and each source's content and commit. Parts, in this order: global repo, global inline, board repo, board inline. With `ignoreGlobalInstructions`, the two global parts are dropped. A repo part is empty when it has no content; an inline part is empty when `text.trim()` is empty. Output, each block separated by one blank line, the whole ending with exactly one `\n`, and `''` when every part is empty:
  1. When both a global part and a board part are present, the line `Space instructions override global instructions where they conflict.`
  2. When a global part is present: `## Global instructions`; then, for the repo part, `Source: <url> @ <ref, or "default branch"> (<first 12 of commit>), <path, or "/">` followed by the content with trailing whitespace trimmed; then the inline text trimmed.
  3. When a board part is present: `## Space instructions — <board name>`, then the same two blocks for the board level.
- **Size:** over 32768 bytes, `overWarning` (the UI warns in the editor and the preview). Over 262144 bytes, `session_start` and `session_resume` fail with `invalidArgument` (`field: 'instructions'`, `reason: 'tooLarge'`, message with the size), before anything is spawned.
- **At launch** (`session_start`, `session_resume`, Claude Code only): the core fetches, composes from what each source's cache holds after the fetch, and passes the text as `LaunchRequest.instructions` (`adapter.md` §2), `None` when it is `''`. For each source whose fetch failed: the notice `instructionsStale` with `fetchedAt` of the cached copy used, or null when there was none and the source was skipped. A content error gives the same notice with the content error as `error`. These notices are core notices of the launch: the next launch of the card replaces them. The launch record stores `LaunchInstructions` (`schema.md` §3e). A running session keeps what it started with; a resume composes again from the current instructions.
- **Trust:** anyone who can push to a source repository steers the sessions that use it. That is the user's choice; there is no pinning or approval step. Pointing `ref` at a tag gives stability.
- **Privacy:** the composed text and the source contents are never logged. The text is not stored per launch, only its hash, its size and the source commits.
- **Events.** `board_set_instructions` emits a `board` upsert; a change of `Settings.instructions` emits `settings`. `instructions_preview` emits nothing.

### 4.16 Flags

Issue #26. A card is flagged or not, with an optional message. A flag has no colour or level.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `card_set_flag` | `{ cardId, flagged: boolean, message?: string \| null }` | `CardSummary` | `notFound`, `invalidArgument` (`field: 'message'`, `reason: 'tooLong'`) |
| `flag_messages_list` | none | `string[]` (the recent messages, most recent first, at most 10) | |
| `flag_message_remove` | `{ message: string }` | `string[]` (the list after the removal) | |

Rust: `CardSetFlagRequest { card_id, flagged: bool, message: Option<String> }` (absent and `null` mean the same: no message), `FlagMessageRemoveRequest { message }`. `flag_messages_list` has no request type.

- **The message** is trimmed (Rust `trim`); empty after trim means no message (`null`). Over 200 characters after trim (Unicode scalar values, Rust `chars().count()`): `invalidArgument`, nothing changed.
- **`card_set_flag`** with `flagged: true` sets `flagged` and `flagMessage` to the trimmed message or `null`, replacing any earlier message. With `flagged: false` it clears both, and `message` is ignored (it is still length-checked). It accepts any existing card, archived or not, in any state, live included. It updates the card's `updatedAt` and nothing else on the card.
- **Recent messages.** Global, shared by every card and board, stored in the database (`flag_messages`, `schema.md` §3g), never in web storage. `card_set_flag` with `flagged: true` and a non-empty message records it, in the same transaction: a message equal to one in the list (exact comparison after trim, case-sensitive) moves to the top; a new one is added at the top, and when that makes 11, the least recently used is dropped. An empty message is never recorded. Setting a message from the list (the UI fills the field from it) records it the same way. `flag_message_remove` removes the message equal to its trimmed `message`; one not in the list changes nothing and is not an error. Removing a message from the list never changes a card's `flagMessage`.
- **What a flag never touches.** The state machine, the card's state, `status`, notifications, keep-awake, the session (nothing is sent to the agent) and the session event log (`session_events`). A flag survives every state change, archive, unarchive and `card_move`, until `card_set_flag` clears it. Deleting the card deletes it.
- **Events.** `card_set_flag` emits one `sy:data-changed` with the `card` upsert and, when the recent list changed, a `flagMessages` upsert with `ids: []`. `flag_message_remove` emits a `flagMessages` upsert with `ids: []` when the list changed. The UI then calls `flag_messages_list`.
- **Privacy.** Flag messages are user text: never logged (`README.md` §6).

### 4.17 Notes on a card

Issue #32, decided in a grilling session on 2026-12-11. A card holds any number of private notes, each plain text with a creation and an update time. Notes have no history.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `card_notes_list` | `{ cardId }` | `CardNote[]` (newest first: `createdAt` descending, then `id` descending) | `notFound` |
| `card_note_create` | `{ cardId, body: string }` | `CardNote` | `notFound` (also: the card is archived), `invalidArgument` (`field: 'body'`, `reason: 'empty'` or `'tooLong'`) |
| `card_note_update` | `{ noteId, body: string }` | `CardNote` | `notFound` (also: its card is archived), `invalidArgument` (as for create) |
| `card_note_delete` | `{ noteId }` | `void` | `notFound` (also: its card is archived) |
| `card_note_move_to_board` | `{ noteId }` | `BoardNote` | `notFound` (also: its card or its board is archived) |

```ts
interface CardNote {
  id: NoteId;
  cardId: CardId;
  body: string;                                      // as typed, not trimmed
  createdAt: EpochMs;
  updatedAt: EpochMs;                                // equal to createdAt until the body changes
}
```

Rust: `CardNotesListRequest { card_id }`, `CardNoteCreateRequest { card_id, body }`, `CardNoteUpdateRequest { note_id, body }`, `CardNoteDeleteRequest { note_id }`, `CardNoteMoveToBoardRequest { note_id }`.

- **`card_note_move_to_board`** (2026-12-17) moves a card note to its card's space as a space note (§4.19): in one transaction it deletes the card note and inserts a `BoardNote` with the same body, `createdAt` and `updatedAt`, at index 0 of the space's notes. It returns the new space note, which has a new ID. It emits one `sy:data-changed` with a `card` upsert (for `noteCount`), a `cardNotes` upsert with `ids: [cardId]` and a `boardNotes` upsert with `ids: [boardId]`.

- **Body.** Stored as typed. Empty after trim (Rust `trim`): `invalidArgument` with `reason: 'empty'` (the UI deletes a note that was emptied instead of saving it). Over 65,536 bytes in UTF-8: `invalidArgument` with `reason: 'tooLong'`. Nothing changes on either error.
- **Times.** `card_note_create` sets `createdAt` and `updatedAt` to now. `card_note_update` sets `updatedAt` to now only when the body differs from the stored one; an identical body changes nothing and returns the note as it is.
- **Any state.** Notes can be listed, created, edited and deleted on a card in any state, live included. Writes are refused (`notFound`) only on an archived card, or a card of an archived board; `card_notes_list` accepts them, so the notes come back unchanged on restore.
- **What a note never touches.** The state machine, the card's state, `status`, `updatedAt`, notifications, the session, the prompt, the instructions and the agent: notes are never sent to the CLI. Archive, unarchive and `card_move` keep them. `card_delete` deletes them.
- **`noteCount`** on `CardSummary` counts the card's notes, archived cards included.
- **Events.** `card_note_create` and `card_note_delete` emit one `sy:data-changed` with a `card` upsert (for `noteCount`) and a `cardNotes` upsert whose `ids` is `[cardId]`. `card_note_update` emits only the `cardNotes` upsert. A UI showing that card's notes calls `card_notes_list` again unless it made the change itself.
- **Privacy.** Note bodies are user text: never logged, never in a `CoreError.message` (`README.md` §6).

### 4.18 Favourite cards

2026-12-17. A card is a favourite or not; the star on the card face and in the card panel toggles it, and the view `builtin:favourites` (§3) lists every favourite card across the spaces.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `card_set_favourite` | `{ cardId, favourite: boolean }` | `CardSummary` | `notFound` |

Rust: `CardSetFavouriteRequest { card_id, favourite: bool }`.

- **`card_set_favourite`** sets `favourite`. It accepts any existing card, archived or not, in any state, live included. Setting the value the card already has is not an error. It updates the card's `updatedAt` and nothing else on the card.
- **What a favourite never touches.** The state machine, the card's state, `status`, notifications, keep-awake, the session and the session event log. It survives every state change, archive, unarchive and `card_move`, until `card_set_favourite` clears it. Deleting the card deletes it. It is independent of the flag (§4.16).
- **Events.** `card_set_favourite` emits one `sy:data-changed` with the `card` upsert.

### 4.19 Notes on a space

2026-12-17, decided with the owner from three UI proposals (proposal A, "sticky notes"). A space holds an ordered list of free-text notes, shown in a Notes column to the left of the five state columns on the space's board only (not in the views). A note can be turned into a Draft card: a small one-shot Claude Code run on Haiku writes the card's title from the note (`adapter.md` §5.10), the note's text becomes the draft prompt, and the note is deleted.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `board_notes_list` | `{ boardId }` | `BoardNote[]` (by `position`) | `notFound` |
| `board_note_create` | `{ boardId, body: string, toIndex?: number }` | `BoardNote` | `notFound` (also: the board is archived), `invalidArgument` (`field: 'body'`, `reason: 'empty'` or `'tooLong'`) |
| `board_note_update` | `{ noteId, body: string }` | `BoardNote` | `notFound` (also: its board is archived), `invalidArgument` (as for create), `invalidState` (the note is starting) |
| `board_note_delete` | `{ noteId }` | `void` | `notFound` (also: its board is archived), `invalidState` (the note is starting) |
| `board_note_move` | `{ noteId, toIndex: number }` | `BoardNote[]` (the space's notes, by `position`) | `notFound` (also: its board is archived) |
| `board_note_start` | `{ noteId }` | `BoardNoteStartResult` | `notFound` (also: its board is archived, or the note was deleted while the title was being written), `invalidState` (the note is already starting) |

```ts
interface BoardNote {
  id: BoardNoteId;
  boardId: BoardId;
  body: string;                                      // as typed, not trimmed
  position: number;                                  // dense from 0 within the space
  createdAt: EpochMs;
  updatedAt: EpochMs;                                // equal to createdAt until the body changes
}

interface BoardNoteStartResult {
  card: CardSummary;                                 // the new card, in `draft`
  titleSource: 'agent' | 'firstLine';                // 'firstLine': the one-shot run failed, timed out, was unavailable or answered nothing usable
}
```

Rust: `BoardNotesListRequest { board_id }`, `BoardNoteCreateRequest { board_id, body, to_index: Option<u32> }`, `BoardNoteUpdateRequest { note_id, body }`, `BoardNoteDeleteRequest { note_id }`, `BoardNoteMoveRequest { note_id, to_index: u32 }`, `BoardNoteStartRequest { note_id }`, `BoardNoteStartResult { card, title_source: TitleSource }`, `enum TitleSource { Agent, FirstLine }` (wire `'agent'`, `'firstLine'`).

- **Body.** As for card notes (§4.17): stored as typed; empty after trim is `invalidArgument` `reason: 'empty'`; over 65,536 bytes in UTF-8 is `reason: 'tooLong'`. Plain text only. The UI never stores an empty note: a new note exists only in the UI until its first non-empty save, and a note emptied by the user is deleted.
- **Order.** Positions are dense from 0 within the space; there is no sort by time. `board_note_create` inserts at `toIndex` (default 0, the top; above the count = last) and renumbers. `board_note_move` moves one note to `toIndex` (above the count = last) and renumbers. `board_note_delete` and a start renumber the rest. Editing a note never moves it.
- **Times.** `board_note_create` sets `createdAt` and `updatedAt` to now. `board_note_update` sets `updatedAt` to now only when the body differs; an identical body changes nothing and returns the note as it is.
- **Archived spaces.** Writes are refused with `notFound` on a note of an archived board; `board_notes_list` accepts an archived board, so the notes come back unchanged when the space is unarchived. Archiving a space keeps its notes; nothing asks about them or counts them.
- **What a space note never touches.** The state machine, any card, sessions, notifications, the instructions and the agent. A note's text reaches Claude only through `board_note_start`, which the user triggers explicitly (the owner accepted the click on Start as the consent, 2026-12-17).

**Starting a task from a note** (`board_note_start`). The command is asynchronous and may take up to about 35 s:

1. The core marks the note as *starting* (in memory, not stored). While it is starting, `board_note_update`, `board_note_delete` and a second `board_note_start` on it are `invalidState`; `board_note_move` is allowed. A quit or crash forgets the mark; the note stays.
2. It asks the Claude Code adapter for a one-shot title run (`adapter.md` §5.10) and runs it through the platform module, with the note's body on standard input, the space's Claude profile (§4.14: `claude_config_dir` as for a launch on that board), the allowlisted environment, and a **30 s** timeout. The run is skipped, and the title falls back, when: the Claude Code agent is unavailable (`agentUnavailable` from the probe), the policy refuses the program (`AgentPolicy::TestOnly` runs only the fake), or the adapter returns no run.
3. **Title.** From the run's standard output, the adapter's `parse_title` (`adapter.md` §5.10). If the run failed (spawn error, non-zero exit, timeout) or `parse_title` returns nothing, the **first-line fallback**: the note split into lines on `\r\n`, `\r` or `\n`, control characters removed, its first line that is not blank, trimmed, cut to 80 characters (Unicode scalar values) with `…` replacing the last one when cut; `titleSource: 'firstLine'`. Otherwise `titleSource: 'agent'`.
4. In one transaction, the core re-reads the note (deleted meanwhile: `notFound`, no card, nothing changed), creates a card on the note's board exactly as `card_create` would with: `title` from step 3; `draftPrompt` = the note's body **as stored at this moment**, unchanged; `agent: 'claudeCode'` (whatever `settings.defaultAgent` says: a Generic card would need a command, and the note is meant for Claude); `model` = `settings.defaultModel`; `permissionMode` = `settings.defaultPermissionMode`; `remoteControl` = `settings.defaultRemoteControl`; `repositoryIds` absent (the board's primary repository, §4.4); no tag, colour or flag. Then it deletes the note and renumbers the rest. The starting mark is cleared in every outcome.
5. Events: one `sy:data-changed` with the `card` upsert, the `board` upsert (`cardCount`) and a `boardNotes` upsert with `ids: [boardId]`.
- **Undo** is the UI's: it deletes the new card (`card_delete`, allowed without confirmation since it has no session) and recreates the note with `board_note_create` at its former index. The recreated note has a new ID and new times.
- **Privacy.** Note bodies, generated titles and the run's output are never logged and never in a `CoreError.message` (`README.md` §6). The log may record the note ID, the outcome (`agent`, `firstLine` and why: `unavailable`, `timeout`, `exit <code>`, `empty`), the exit code and the duration.
- **Cost.** The one-shot run is billed to the user's Claude account like any CLI use. Switchyard does not track or show its cost.
- **Events.** `board_note_create`, `board_note_update`, `board_note_delete` and `board_note_move` each emit one `sy:data-changed` with a `boardNotes` upsert whose `ids` is `[boardId]`. A UI showing that space's notes calls `board_notes_list` again unless it made the change itself.

### 4.20 A shell in a card's worktree

Issue #37, 2026-12-18, decided with the owner from three UI proposals (proposal B, "split in the drawer"). A card in an active state can open a plain interactive shell in its primary directory, shown in a pane under the session terminal. The shell has no link to the card's session: it is not a session, has no launch, and never reaches the state machine.

| Command | Request | Result | Errors |
| --- | --- | --- | --- |
| `shells_list` | none | `ShellInfo[]` (every running shell, by `startedAt`) | |
| `shell_open` | `{ cardId, cols: number, rows: number }` | `ShellInfo` | `notFound` (also: the card is archived), `invalidState` (no shell is running for the card and its state is not active, see below), `invalidArgument` (`field: 'directories'`, `reason: 'noPrimaryDirectory'`), `pathMissing` (the primary directory is not on disk), `spawnFailed` |
| `shell_attach` | `req: ShellAttachRequest` = `{ cardId, cols, rows }`, plus a second argument `onFrame: Channel<TerminalFrame>` | `ShellAttachResult` = `{ attachmentId: string }` | `notFound` (no shell is running for the card), `invalidArgument` (`cols` or `rows` out of range, as `terminal_attach`) |
| `shell_detach` | `{ attachmentId }` | `void` (idempotent) | |
| `shell_ack` | `{ attachmentId, seq: number }` | `void` | `notFound` |
| `shell_write` | `{ cardId, data: string }` (base64) | `void` | `notFound` (no shell is running for the card), `invalidArgument` (`data` is not valid base64), `invalidState` (the shell's input queue is full, as `session_write`) |
| `shell_resize` | `{ cardId, cols: number, rows: number }` | `void` | `notFound` (no shell), `invalidArgument` (as `session_resize`) |
| `shell_close` | `{ cardId, confirmed: boolean }` | `void` (resolves once the shell has ended; idempotent: no shell is not an error) | `confirmationRequired` (`closeBusyShell`, `cardIds: [cardId]`, every other detail null) when the shell is busy and `confirmed` is false |

```ts
interface ShellInfo {
  cardId: CardId;
  cwd: string;              // absolute path of the directory the shell started in
  program: string;          // the shell's file name, e.g. 'zsh', for display
  startedAt: EpochMs;
}
```

Rust: `ShellOpenRequest { card_id, cols: u16, rows: u16 }`, `ShellAttachRequest { card_id, cols: u16, rows: u16 }`, `ShellAttachResult { attachment_id }`, `ShellDetachRequest { attachment_id }`, `ShellAckRequest { attachment_id, seq: u64 }`, `ShellWriteRequest { card_id, data }`, `ShellResizeRequest { card_id, cols: u16, rows: u16 }`, `ShellCloseRequest { card_id, confirmed: bool }`, `ShellInfo`, all in `switchyard-model`. JS: `invoke('shell_attach', { req: { cardId, cols, rows }, onFrame: channel })`; `shell_attach` is the second command, with `terminal_attach`, that takes the channel argument (§1).

- **Active states.** `starting`, `running`, `needsPermission`, `waitingForMe`, `stuck` and `failed`: the Working and Needs me columns. `shell_open` in any other state is `invalidState`, unless a shell is already running for the card.
- **One shell per card.** `shell_open` on a card whose shell is running returns its `ShellInfo` and does nothing else, in any state. There is no limit on the number of shells across cards.
- **Directory.** The card's primary directory as a launch would use it (`CardDirectory` with `role: 'primary'`): its worktree's path when it has a worktree, the directory's path otherwise. Additional directories are ignored. A primary worktree marked removed, or a path not on disk, is `pathMissing`.
- **Program and environment** (the platform module, `platform::shell`). The program is the `SHELL` of `AppCoreConfig.parent_env` when it is an absolute path to an executable file, else `/bin/zsh`, started as a login shell (`-l`) in a new pseudo-terminal of `cols × rows`, in its own process group, as a session is. The environment is `parent_env` with these removed: `CLAUDECODE`, `CLAUDE_CODE_*`, `ANTHROPIC_*`, `CLAUDE_CONFIG_DIR` and `SWITCHYARD_*`; then `PATH` set as for a session (`login_path()` or `path_override`), `TERM=xterm-256color`, `COLORTERM=truecolor`, and `LANG=en_US.UTF-8` when `parent_env` has neither `LANG` nor `LC_ALL`. Nothing else is added: no card ID, no hook token, no relay, no Claude profile. A `claude` run in it uses the user's default configuration. Unlike a session's, this environment is not an allowlist: the shell is the user's own terminal, and the login shell rebuilds it from their profile anyway. **Test mode**: under `AgentPolicy::TestOnly` the program is `AppCoreConfig.shell_program` (default `/bin/sh`) with `-i` instead of `-l`, and `PS1='$ '`, so no user startup file runs and no screenshot shows the owner's prompt.
- **Terminal stream.** Exactly as a session's (`events.md` §4): the same `TerminalFrame` kinds, coalescing, in-memory screen model with 5,000 lines of scrollback, snapshot on attach, flow control through `shell_ack`, at most one attachment per shell (a new attach replaces the old one, which receives `detached` `replaced`), resize through `shell_resize`, input through `shell_write`. Rule 7 (answering terminal queries with no view attached) applies too. The `exited` frame carries an `ExitSummary` with the shell's `code` and `signal`, `stopRequestedBy: null`, `sessionEndReason: null`, `reachedSessionStart: true`. Nothing is persisted.
- **Busy.** A shell is busy when the foreground process group of its terminal is not the shell's own (a command is running in it). The core reads it when asked (`shell_close`, quit) and does not track it.
- **Ending.** A shell ends when its process exits (`exit`, or a signal), on `shell_close`, and when the core closes it: before `card_archive`, `cards_archive` and `card_delete` of its card, before `board_archive` of its card's board, before `worktree_remove` or `worktrees_remove` removes the worktree it started in, and on quit. These close it without asking and are not refused because of it; the UI warns in its own confirmation. The core closes a shell by sending SIGHUP to its process group and to its terminal's foreground process group (a command run under job control has its own group), then SIGKILL to both after 1 s if they are still running (the platform module, as `terminate`). When the shell ends, the core flushes its output, sends `exited` to the attachment, forgets the shell and emits `sy:shell` with `shell: null`.
- **What a shell never touches.** The state machine, the card's state, `status`, `notices`, `updatedAt`, notifications, keep-awake, costs, the event log, the database and `sy:data-changed`. A card's session ending, stopping or restarting leaves its shell running. Terminal input and output of a shell are never logged and never stored (`README.md` §6); the log may record the card ID, the program's file name, the exit code and the duration.
- **Events.** `sy:shell` (events.md §3) when a shell starts and when it ends. The UI reads the running shells with `shells_list` at start-up and keeps them from `sy:shell`.

## 5. The core API without Tauri (`switchyard-app`)

The behaviour of every command lives in the crate `switchyard-app` (core-engineer), which does not depend on `tauri`. The Tauri package `switchyard` (`core/`) only wraps it: each `#[tauri::command]` deserialises `req`, calls the `AppCore` method of the same name, and returns its result. End-to-end tests (`fake-cli.md` §7) construct an `AppCore` directly. UI tests run separately against the mocked core (`README.md` §5); nothing here involves a webview.

```rust
pub struct AppCore { /* private */ }

pub struct AppCoreConfig {
    pub data_dir: PathBuf,                 // always explicit; the app passes SWITCHYARD_DATA_DIR or the per-user dir
    pub relay_program: PathBuf,            // absolute path of switchyard-relay (adapter.md §4)
    pub parent_env: Vec<(OsString, OsString)>, // what the child env allowlist filters; the app passes std::env::vars_os()
    pub path_override: Option<OsString>,   // Some: used instead of platform::env::login_path(); the login shell is not run
    pub home_dir: PathBuf,                 // the user's home for every lookup the core and adapters make: status line chaining
                                           // (adapter.md §5.7), the login PATH fallback. App: platform::paths::home_dir(). Tests: <tmp>/home
    pub managed_settings_dir: Option<PathBuf>, // the CLI's file-based managed settings directory (adapter.md §5.7).
                                           // App: Some(platform::paths::managed_settings_dir()). Tests: None (nothing is read)
    pub agent_policy: AgentPolicy,
    pub clock: ClockSource,
    pub events: Arc<dyn EventSink>,
    pub notifier: Arc<dyn SystemNotifier>,
    pub dialogs: Arc<dyn Dialogs>,
    pub github: Option<Arc<dyn GitHubOps>>, // §4.12. None: the core's own gh runner under AgentPolicy::Production;
                                           // under AgentPolicy::TestOnly, None means every GitHub call fails with
                                           // githubUnavailable/ghNotFound, so a test never runs the real gh. Tests pass a fake.
    pub power: Option<Arc<dyn PowerControl>>, // Settings.keepAwake (issue #11). None: SystemPower (the platform's idle-sleep
                                           // assertion) under AgentPolicy::Production; under AgentPolicy::TestOnly, nothing is
                                           // ever held. Tests pass a recorder.
    pub shell_program: Option<PathBuf>,    // §4.20, test mode only: the shell program under AgentPolicy::TestOnly
                                           // (None: /bin/sh). Ignored under AgentPolicy::Production. App: None.
}

/// Keeps the computer awake. The live hub counts the sessions in `starting`, `running` or `stuck` while
/// Settings.keepAwake is on (0 while it is off), at the end of each of its critical sections; when the count
/// changes it emits sy:keep-awake in that section and, after releasing the lock, calls keep_awake with the
/// count, in order, never with the lock held. App: `SystemPower` (macOS: IOPMAssertionCreateWithName,
/// PreventUserIdleSystemSleep, named "Switchyard: N session(s) running"; the display may still sleep).
pub trait PowerControl: Send + Sync + 'static {
    /// working_sessions > 0: hold an idle-sleep assertion naming that count (replacing a held one); 0: release it.
    fn keep_awake(&self, working_sessions: usize);
}

/// The gh calls of §4.12; blocking, the core runs them on the blocking pool.
pub trait GitHubOps: Send + Sync + 'static {
    /// `nameWithOwner` of the repository at `repo_path`.
    fn resolve_repository(&self, repo_path: &Path) -> Result<String, GitHubError>;
    fn list_labels(&self, repo: &str) -> Result<Vec<String>, GitHubError>;
    fn list_milestones(&self, repo: &str) -> Result<Vec<GitHubMilestone>, GitHubError>;
    /// At most `limit` issues as gh returns them (the core asks for limit + 1).
    fn list_issues(&self, repo: &str, filter: &IssueFilter, limit: u32)
        -> Result<Vec<GitHubIssueData>, GitHubError>;
}
pub struct IssueFilter { pub labels: Vec<String>, pub milestone: MilestoneFilter, pub search: Option<String> }
pub enum MilestoneFilter { Any, Number(u64), None }
pub struct GitHubIssueData { pub number: u64, pub title: String, pub url: String, pub labels: Vec<String>, pub milestone: Option<String>, pub created_at: EpochMs }
pub struct GitHubError { pub problem: GitHubProblem, pub stderr_first_line: Option<String> }

pub enum AgentPolicy {
    /// claudePath or `claude` on the PATH; Generic commands resolved on the PATH.
    Production,
    /// Every agent program (Claude and Generic) must canonicalise to `fake_cli`, else the probe reports
    /// it unavailable and launches fail with `agentUnavailable`. `claude` is never looked up on any PATH.
    TestOnly { fake_cli: PathBuf },
}

pub enum ClockSource {
    System,
    #[cfg(feature = "test-clock")]
    Test(TestClock),
}

pub trait EventSink: Send + Sync + 'static {
    /// Called by the core's single emitter task, in seq order (events.md §2).
    fn emit(&self, event: CoreEvent);
}
/// One variant per event of events.md §3; `name()` returns the `sy:` name and the variant
/// serialises to exactly that event's payload.
pub enum CoreEvent { CardStatus(CardStatusEvent), CardNotices(CardNoticesEvent), SessionMetadata(SessionMetadataEvent),
    SessionExited(SessionExitedEvent), Notification(NotificationEvent), DataChanged(DataChangedEvent),
    QuitRequested(QuitRequestedEvent), FocusCard(FocusCardEvent), KeepAwake(KeepAwakeEvent), Shell(ShellEvent) }

pub trait FrameSink: Send + 'static {              // terminal_attach and shell_attach; Tauri: wraps Channel<TerminalFrame>
    fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed>;
}
/// The receiving side is gone (the webview dropped the Channel, or a test dropped its receiver).
/// The core then drops the attachment as if `terminal_detach` had been called, sends it nothing
/// more (no `detached` frame), and the session keeps running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSinkClosed;
pub trait SystemNotifier: Send + Sync + 'static {  // Tauri: the notification plugin; tests: a recorder
    fn show(&self, title: &str, body: &str) -> bool; // false if the OS refused
}
pub trait Dialogs: Send + Sync + 'static {         // dialog_pick_directory, dialog_pick_files, url_open, card_issue_open, card_open_terminal, settings_update; tests: scripted answers
    fn pick_directory(&self, title: Option<&str>) -> Option<PathBuf>;
    /// dialog_pick_files (§4.1): several files allowed; empty when cancelled.
    fn pick_files(&self, title: Option<&str>) -> Vec<PathBuf>;
    /// url_open (§4.1) and card_issue_open (§4.12): an https or http URL (issue URLs are https only).
    /// App: the platform module (`open` on macOS), no Tauri plugin; tests: a recorder.
    /// false if it could not be opened (the command then returns `internal`).
    fn open_url(&self, url: &str) -> bool;
    /// settings_update (§4.11): whether the terminal application is installed, with no side effect
    /// (App: `<name>.app` in the standard application folders or found by Spotlight, or a bundle ID found by Spotlight).
    fn app_exists(&self, app: &str) -> bool;
    /// card_open_terminal (§4.9). App: the platform module (`open -a <name> <dir>` or `open -b <id> <dir>`
    /// on macOS); in test mode nothing is launched and it answers true. false if it could not be opened.
    fn open_in_terminal(&self, app: &str, dir: &Path) -> bool;
}

impl AppCore {
    /// Opens or migrates the database in data_dir (backing it up first when a migration is pending,
    /// schema.md §1), starts the hook server, probes agents, restores every card (state-machine.md
    /// `restore`) and feeds `processLost` to each live one (T29: the card becomes `stopped`).
    /// A failed backup returns `storage`, with no migration run.
    pub async fn open(config: AppCoreConfig) -> Result<AppCore, CoreError>;
    // One async method per command of §4, same name, same request and result types:
    pub async fn card_create(&self, req: CardCreateRequest) -> Result<CardDetail, CoreError>;
    pub async fn terminal_attach(&self, req: TerminalAttachRequest, on_frame: Box<dyn FrameSink>)
        -> Result<TerminalAttachResult, CoreError>;
    pub async fn shell_attach(&self, req: ShellAttachRequest, on_frame: Box<dyn FrameSink>)
        -> Result<ShellAttachResult, CoreError>;   // §4.20, the same FrameSink and FrameSinkClosed rules
    // … and so on for every command; commands without input take no argument.
    /// The window close or Cmd-Q path (§4.1 quit flow): true with no live session and no busy shell
    /// (the idle shells are closed, then the wrapper exits); otherwise emits sy:quit-requested and returns false.
    pub async fn request_quit(&self) -> bool;
    /// Window focus changes, for sy:focus-card (events.md §3).
    pub fn window_focus_changed(&self, focused: bool);
    /// Stops processing, persists nothing more, drops every PTY (children get SIGHUP) and waits
    /// for the children to exit. Simulates a crash for the T29 relaunch test.
    #[cfg(feature = "test-clock")]
    pub async fn crash_for_test(self);
    /// Relay deliveries for this card, for the end-to-end harness (fake-cli.md §7, `afterStep`).
    #[cfg(feature = "test-clock")]
    pub fn delivery_counts_for_test(&self, card_id: &str) -> DeliveryCounts;
}

#[cfg(feature = "test-clock")]
pub struct DeliveryCounts {
    /// Bodies on either route (`hook`, `statusline`) accepted with 204 for the card's current launch
    /// whose handling has finished: the adapter's outputs stepped, persisted, and their events
    /// enqueued (events.md §2), including bodies the adapter dropped and inputs the machine ignored.
    /// Reset to 0 when a launch is spawned.
    pub processed: u64,
    /// Requests to this card's routes answered 401 since `open`. Never reset.
    pub rejected: u64,
}
```

With the `test-clock` feature the hook server also counts per card; without it nothing is counted.

- **Async runtime:** tokio, multi-threaded (Tauri's runtime in production; `#[tokio::test(flavor = "multi_thread")]` in tests).
- **Relaunch** = drop the `AppCore` (after `app_quit`, or after `crash_for_test`) and call `AppCore::open` again with the same `data_dir`. In tests the new config passes a **clone of the same `TestClock`**, so time continues where it was (below).
- **The app binary** builds `AppCoreConfig` from: `SWITCHYARD_DATA_DIR` (absolute path, optional; default the per-user app data dir), `relay_program` next to `current_exe()`, `parent_env = std::env::vars_os()`, `path_override = None`, `home_dir = platform::paths::home_dir()`, `managed_settings_dir = Some(platform::paths::managed_settings_dir())`, `ClockSource::System`. Nothing else in the core calls `platform::paths::home_dir()`. If `SWITCHYARD_TEST_MODE=1`, it uses `AgentPolicy::TestOnly { fake_cli: SWITCHYARD_FAKE_CLI }` and refuses to start (exit code 2, one line on stderr) unless both `SWITCHYARD_FAKE_CLI` (an existing file) and `SWITCHYARD_DATA_DIR` are set. Otherwise `AgentPolicy::Production`. No `SWITCHYARD_*` variable reaches a child (adapter.md §9).
- **Web storage in test mode** (issue #23). With `SWITCHYARD_TEST_MODE=1`, the main window's web view uses a non-persistent data store (Tauri `incognito`). WebKit keys its persistent storage (`localStorage`, such as the card panel's width) to the bundle identifier, which the owner's installed app shares, so a test-mode app must neither read nor write it. Outside test mode, nothing changes.
- **The start-up scene** (test mode only; issue #13, for the README screenshots). If `SWITCHYARD_TEST_MODE=1` and `SWITCHYARD_SCENE` names a JSON file `{ "start"?: CardId[], "openCard"?: CardId }` (plus the optional fields below) (unknown fields rejected), the app binary, once `AppCore` is open, calls `session_start { cardId, cols: 100, rows: 30 }` for each card of `start` in order, logging and skipping a failure, and returns `openCard` as `AppSnapshot.startupCard` from every `app_snapshot`. An unreadable or invalid scene refuses the start (exit code 2, one line on stderr). Outside test mode `SWITCHYARD_SCENE` is ignored and `startupCard` is always null. **Snapshot** (issue #23): the scene may also carry `"snapshot": { "path": "<absolute .png path>", "settleMs"?: <0..120000, default 8000> }`. In `setup` the app then makes its window fully transparent (`alphaValue` 0) and click-through, and moves it as far off screen as macOS allows. It stays ordered in, because WebKit stops painting xterm's canvas in a window that is ordered out or covered. Nothing of it is visible, except for the few milliseconds between its creation and being made transparent (when the scene has `webStorage`, the window is created inside `setup` so it can carry the initialisation script). Once the main window's web view has loaded and `settleMs` has passed, the app renders that web view to a PNG at `path` with WKWebView `takeSnapshot` (macOS; its own content, so no Screen Recording permission is needed), through the platform module. It then quits through the SIGTERM path (a clean quit) and exits 0 if the file was written, or 3 if the snapshot failed, with one line on stderr. The image is the web content only, with no title bar or shadow, at the backing scale of the display. A relative `path` or an out-of-range `settleMs` makes the scene invalid (exit 2). The scene may also carry `"webStorage": { "<key>": "<string value>", … }` (at most 32 entries, keys and values at most 1024 characters each). In test mode the app writes these into the web view's `localStorage`, which is non-persistent, before the page's scripts run, through an initialisation script. The seeder uses it to give the screenshots a card panel wide enough for the fake CLI's 100-column output (`switchyard.drawerWidth`). `AppCore::app_snapshot` itself always returns `startupCard: null`; the Tauri wrapper fills it. The wrapper reports `startupCard` only once the scene has started its `start` cards and the opened card's state has stayed the same for 1.5 s (at most 10 s after the last start; the wrapper waits at most 30 s), so the UI places that card in its own column (issue #26). **Start-up dialog** (issue #10): the scene may also carry `"openDialog": StartupDialog` (the wire shape of §3, unknown fields rejected); the app binary returns it as `AppSnapshot.startupDialog` from every `app_snapshot`, and the UI opens that dialog once, after `startupCard`. A `boardId` that names no board makes the scene invalid (exit 2). `AppCore::app_snapshot` always returns `startupDialog: null`; the Tauri wrapper fills it. **Shells** (issue #37): the scene may also carry `"shells": [{ "cardId": CardId, "input"?: string }]` (at most 8 entries, `input` at most 1024 characters). After the `start` cards, the app binary calls `shell_open { cardId, cols: 100, rows: 12 }` for each, in order, then `shell_write` of `input` when given (the seeder uses it to type a command for the screenshot), logging and skipping a failure.
- **SIGTERM is a clean quit.** The app binary handles SIGTERM like the Dock's Quit: no question asked, every live session stopped as by a confirmed `app_quit` (`stopRequestedBy: appQuit`, within the 6 s), then exit code 0. A second SIGTERM during the stop is ignored. SIGINT and SIGHUP keep their default behaviour.
- **Test clock** (`test-clock` Cargo feature of `switchyard-app`; the `switchyard` app package never enables it, so release builds cannot construct one):

```rust
#[cfg(feature = "test-clock")]
#[derive(Clone)]
pub struct TestClock { /* shared */ }
#[cfg(feature = "test-clock")]
impl TestClock {
    pub fn new() -> TestClock;                 // offset 0; the only constructor
    /// now = system time + offset. Time keeps flowing, so the 50 ms guard and real pauses behave as in production.
    pub fn now_ms(&self) -> EpochMs;
    /// 1. offset += ms.
    /// 2. For every live session, in card ID order, one `poll(now)` (adapter.md §3) run by the session's
    ///    task after every input already queued for it (PTY chunks read before this call, relay
    ///    deliveries), and its outputs stepped. The activity detector thus sees the jump (adapter.md §7.1).
    /// 3. Fires every armed timer whose deadline ≤ now, ordered by (deadline, card ID, TimerKind),
    ///    each through its session's task.
    /// Returns once every step of 2 and 3 has been persisted and its events enqueued (events.md §2).
    /// Returns the number of timers fired.
    pub async fn advance(&self, ms: u64) -> usize;
}
```

A `TestClock` drives the `AppCore` most recently opened with it: `AppCore::open` with `ClockSource::Test(clock)` attaches its timer service to the clock, replacing any earlier attachment; dropping that `AppCore` (or `crash_for_test`) detaches it. Clones share the offset. The core's timer service takes every deadline from the `ClockSource`; with `Test`, a timer also fires on its own when real time reaches its deadline. Every `at` the core gives the machine and the adapter (`on_hook`, `on_status_line`, `on_pty_output`, `on_pty_input`, `poll`) is `now_ms()` of the same clock, so the activity detector's windows run on the injected clock too. Step 2 makes the degraded-mode rows deterministic in tests: a scenario that pauses at a `waitInput` gate with a quiet terminal and then advances `degraded` (60 s) gets the quiet edge first, then T06, never T06b. The fake-CLI expectation `advanceTimer: k` means `advance(d)` where `d` is the current setting for `k` (`startupNoticeSeconds`, `degradedAfterSeconds`, `stuckSilenceMinutes` or `toolTimeoutMinutes`, in ms). Advancing for a timer that is not armed fires nothing.
