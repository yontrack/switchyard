import { makeError, type CoreApi, type Unsubscribe } from '../api';
import { base64ToText, textToBase64 } from '../base64';
import {
  INSTRUCTIONS_LIMIT_BYTES,
  composeInstructions,
  emptyInstructions,
  fakeDigest,
  previewOf,
  readSource,
  sourceStatus,
  utf8Length,
  type FakeRepository,
  type FetchRecord,
  type LevelParts,
} from './instructions';
import type {
  RemoteControlStatus,
  ErrorDetails,
  AttachmentKind,
  AttachmentPreview,
  AttachmentSource,
  AttachmentWarning,
  CardAttachment,
  CardNote,
  CardNotesListRequest,
  CardNoteCreateRequest,
  CardNoteUpdateRequest,
  CardNoteDeleteRequest,
  CardNoteMoveToBoardRequest,
  BoardNote,
  BoardNoteId,
  BoardNotesListRequest,
  BoardNoteCreateRequest,
  BoardNoteUpdateRequest,
  BoardNoteDeleteRequest,
  BoardNoteMoveRequest,
  BoardNoteStartRequest,
  BoardNoteStartResult,
  TitleSource,
  NoteId,
  CardAttachmentPreviewRequest,
  CardAttachmentRemoveRequest,
  CardAttachmentsAddRequest,
  DialogPickFilesRequest,
  UrlOpenRequest,
  AgentInfo,
  AgentKind,
  AppQuitRequest,
  AppSnapshot,
  Board,
  BoardArchiveRequest,
  BoardCreateRequest,
  BoardGetRequest,
  BoardId,
  BoardRenameRequest,
  BoardRepository,
  BoardRepositoryAddRequest,
  BoardRepositoryInput,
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
  CardFilter,
  CardDirectory,
  CardDirectoryInput,
  CardGetRequest,
  CardId,
  CardMoveRequest,
  CardNotice,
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
  CoreEventMap,
  CoreEventName,
  CostTotal,
  CostsTotalsRequest,
  DataChange,
  DialogPickDirectoryRequest,
  DirectoryInfo,
  DirectoryInspectRequest,
  ErrorCode,
  ExitSummary,
  RepositoryId,
  NotificationKind,
  SessionHistoryRequest,
  SessionId,
  SessionMetadata,
  SessionMetadataRequest,
  SessionRecord,
  SessionResizeRequest,
  SessionResumeRequest,
  SessionStartRequest,
  SessionStartResult,
  SessionState,
  SessionStatus,
  SessionStopRequest,
  SessionWriteRequest,
  Settings,
  StartupDialog,
  SettingsUpdateRequest,
  ClaudeProfile,
  ClaudeProfileCreateRequest,
  ClaudeProfileDeleteRequest,
  ClaudeProfileUpdateRequest,
  ClaudeProfileId,
  BoardSetClaudeProfileRequest,
  BoardSetIconRequest,
  BoardSetInstructionsRequest,
  InstructionLevel,
  LaunchInstructions,
  InstructionSource,
  Instructions,
  InstructionsPreview,
  InstructionsPreviewRequest,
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
  ViewId,
  WorktreeCreateRequest,
  WorktreeId,
  WorktreeInfo,
  WorktreeListRequest,
  WorktreeRemoveRequest,
  WorktreesRemoveRequest,
  WorktreesRemoveResult,
  WorktreeRemovalItem,
  WorktreesScope,
  WorktreeStatus,
  WorktreeStatusRequest,
  CostScope,
  MachineEventType,
  CardIssue,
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
  GitHubProblem,
  GitHubRepository,
  GithubIssuesListRequest,
  GithubLabelsListRequest,
  GithubMilestonesListRequest,
  GithubRepositoriesListRequest,
  IssuesImportOptions,
  IssuesImportOptionsRequest,
  IssuesImportRequest,
  IssuesImportResult,
} from '../types';
import { COMMAND_NAMES, type CommandMethod } from '../names';
import { cardOrderCompare, matchesFilter } from './filter';
import { SCRIPT_TEXT } from './script';
import { branchFor } from './branch';
import { isOpenableUrl } from '../../terminal/links';
import {
  DEFAULT_ISSUE_TEMPLATE,
  REPO_RE,
  expandIssueTemplate,
  importedCardTitle,
  issueUrl,
  pushTemplate,
  type MockGitHubRepository,
} from './github';

export interface MockCoreOptions {
  /** Clock. Default `Date.now`. */
  now?: () => number;
  /** Delay between scripted steps in ms. Default 1500. */
  stepMs?: number;
  /** Hold a fresh launch in Starting with the trust-dialog notice until Enter is written. */
  trustPrompt?: boolean;
  /**
   * With `trustPrompt`: like the real dialog, Enter alone takes the default "No, exit" and ends
   * the session with exit code 1; a write that holds the Down arrow (ESC [ B) before Enter accepts.
   */
  trustDefaultExits?: boolean;
  /** Seed the demo boards of the approved mockup. Default false (empty). */
  seed?: (core: MockCore) => void;
  /**
   * Test mode: delay specific commands by this many milliseconds (timer based) before they run,
   * so a test can make one command resolve after another, as concurrent real commands do.
   * `holdCommand` does the same until a test releases it.
   */
  delayMs?: Partial<Record<CommandMethod, number>>;
  /** Delay between `session_stop` resolving (signal sent) and the process ending. Default 0 (next timer tick). */
  stopDelayMs?: number;
  /** The card `app_snapshot` names as `startupCard`. Default null. */
  startupCard?: CardId | null;
  /** The dialog `app_snapshot` names as `startupDialog`. Default null. */
  startupDialog?: StartupDialog | null;
  /** How long `board_note_start` runs (the one-shot title run) before it answers. Default 150. */
  noteStartMs?: number;
  /** What the one-shot title run gives: 'agent' (default) or 'firstLine', its fallback. */
  noteTitleSource?: TitleSource;
}

type Step =
  'sessionStarted' | 'permissionRequested' | 'permissionGranted' | 'turnStopped' | 'sessionEnded';
const STEPS: readonly Step[] = [
  'sessionStarted',
  'permissionRequested',
  'permissionGranted',
  'turnStopped',
  'sessionEnded',
];

/** What the launch passes as instructions (4.15), and the notices of fetches that failed. */
interface PreparedInstructions {
  record: LaunchInstructions | null;
  notices: CardNotice[];
}

interface Run {
  cardId: CardId;
  sessionId: SessionId;
  launchId: string;
  step: number;
  autoplay: boolean;
  holdForTrust: boolean;
  timer: ReturnType<typeof setTimeout> | null;
  screen: string;
  cols: number;
  rows: number;
  /** A stop signal was sent; the process ends on a later tick. */
  stopping: boolean;
}

interface Attachment {
  id: string;
  cardId: CardId;
  seq: number;
  send: (frame: TerminalFrame) => void;
  sentBytes: number;
  ackedSeq: number;
}

/** A card's shell (commands.md 4.20): a fake prompt that echoes what is typed. */
interface ShellRun {
  info: ShellInfo;
  screen: string;
  /** The line being typed. */
  line: string;
  /** A command is running (the foreground process group is not the shell's own). */
  busy: boolean;
  cols: number;
  rows: number;
}

interface WorktreeRecord {
  info: WorktreeInfo;
  changedFiles: number;
}

const LIVE: readonly SessionState[] = [
  'starting',
  'running',
  'needsPermission',
  'waitingForMe',
  'stuck',
];
export const isLive = (s: SessionState): boolean => LIVE.includes(s);

const BUILTIN_FILTERS: Record<
  string,
  { name: string; position: number; filter: CardFilterBuiltin }
> = {
  'builtin:needsMe': {
    name: 'Needs me',
    position: 0,
    filter: { states: ['needsPermission', 'waitingForMe', 'stuck', 'failed'] },
  },
  'builtin:working': { name: 'Working', position: 1, filter: { states: ['starting', 'running'] } },
  'builtin:stopped': { name: 'Stopped', position: 2, filter: { states: ['stopped'] } },
  'builtin:recentlyEnded': {
    name: 'Recently ended',
    position: 3,
    filter: { states: ['ended'], endedWithinMs: 86_400_000 },
  },
  'builtin:drafts': { name: 'Drafts', position: 4, filter: { states: ['draft'] } },
  'builtin:flagged': { name: 'Flagged', position: 5, filter: { flagged: true } },
  'builtin:favourites': { name: 'Favourites', position: 6, filter: { favourite: true } },
};
type CardFilterBuiltin = View['filter'];

const NOTIFICATION_BODY: Partial<Record<NotificationKind, string>> = {
  needsPermission: 'Needs permission',
  waitingForMe: 'Waiting for you',
  answerPrompt: 'Waiting for an answer in the terminal',
};

const COLOR_RE = /^#[0-9a-f]{6}$/;
const PROMPT_LIMIT = 30_000;
const ATTACHMENT_MAX_BYTES = 20_971_520;
const ATTACHMENT_MAX_COUNT = 20;
const TEXT_WARNING_BYTES = 262_144;
const IMAGE_EXT: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
};
/** A 1x1 PNG, the thumbnail the mock serves for every image. */
const TINY_PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
const BINARY_EXT = new Set(['heic', 'zip', 'xlsx', 'docx', 'bin', 'mov', 'mp4', 'dmg']);

function extensionOf(name: string): string {
  const i = name.lastIndexOf('.');
  return i > 0 ? name.slice(i + 1).toLowerCase() : '';
}
function attachmentKind(name: string): AttachmentKind {
  const ext = extensionOf(name);
  if (ext in IMAGE_EXT) return 'image';
  return ext === 'pdf' ? 'pdf' : 'other';
}
function validAttachmentName(name: string): boolean {
  return (
    name.length >= 1 &&
    name.length <= 200 &&
    !/[/\p{Cc}]/u.test(name) &&
    name !== '.' &&
    name !== '..' &&
    !name.startsWith('.')
  );
}
/** `spec.pdf` taken: `spec (2).pdf`, then `spec (3).pdf` (commands.md 4.13), ignoring case. */
function freeName(name: string, taken: Set<string>): string {
  if (!taken.has(name.toLowerCase())) return name;
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : '';
  for (let n = 2; ; n += 1) {
    const candidate = `${stem} (${n})${ext}`;
    if (!taken.has(candidate.toLowerCase())) return candidate;
  }
}
const MOCK_AGENTS: AgentInfo[] = [
  {
    kind: 'claudeCode',
    displayName: 'Claude Code',
    available: true,
    programPath: '/usr/local/bin/claude',
    version: '2.1.300',
    versionTested: true,
    testedRange: '2.1.273 – 2.1.326',
    capabilities: {
      hooks: true,
      resume: true,
      modelSelection: true,
      permissionModes: true,
      additionalDirs: true,
      initialPrompt: true,
      cost: true,
      transcript: true,
      attachments: true,
      remoteControl: true,
    },
  },
  {
    kind: 'generic',
    displayName: 'Generic terminal',
    available: true,
    programPath: null,
    version: null,
    versionTested: true,
    testedRange: null,
    capabilities: {
      hooks: false,
      resume: false,
      modelSelection: false,
      permissionModes: false,
      additionalDirs: false,
      initialPrompt: false,
      cost: false,
      transcript: false,
      attachments: false,
      remoteControl: false,
    },
  },
];

/** The built-in Default profile (commands.md 4.14). */
export const BUILTIN_PROFILE = 'builtin:default';
/** The mock's `AppCoreConfig.home_dir`, against which a leading `~` is expanded. */
export const MOCK_HOME = '/Users/demo';

const DEFAULT_SETTINGS: Settings = {
  stuckSilenceMinutes: 5,
  toolTimeoutMinutes: 15,
  toolFailureThreshold: 5,
  startupNoticeSeconds: 10,
  degradedAfterSeconds: 60,
  notifications: {
    needsPermission: true,
    waitingForMe: true,
    stuck: true,
    failed: true,
    answerPrompt: true,
  },
  defaultAgent: 'claudeCode',
  defaultModel: null,
  defaultPermissionMode: null,
  claudePath: null,
  defaultClaudeProfileId: BUILTIN_PROFILE,
  terminalApp: null,
  keepAwake: false,
  instructions: emptyInstructions(),
  defaultRemoteControl: false,
  cardDetail: 'full',
  panelCollapsed: false,
  viewSpaceFilter: [],
};

const clone = <T>(value: T): T => structuredClone(value);

/** A note's body is capped at 64 KiB of UTF-8 (commands.md 4.17). */
const NOTE_MAX_BYTES = 65_536;
function fail(code: ErrorCode, message: string, details: ErrorDetails | null = null): never {
  throw makeError(code, message, details);
}
/** Any C0 control character, which the contract refuses in a URL, a ref and a path. */
function hasControl(text: string): boolean {
  return [...text].some((ch) => (ch.codePointAt(0) ?? 0) < 0x20);
}
function invalid(field: string, reason: string): never {
  throw makeError('invalidArgument', `Invalid ${field}: ${reason}`, {
    kind: 'validation',
    field,
    reason,
  });
}
function confirmation(
  kind:
    | 'deleteCardWithSession'
    | 'removeWorktree'
    | 'removeDirtyWorktree'
    | 'removeWorktrees'
    | 'removeDirtyWorktrees'
    | 'quitWithLiveSessions'
    | 'closeBusyShell',
  extra: Partial<{
    liveSessionCount: number;
    cardIds: CardId[];
    changedFiles: number;
    worktreePath: string;
    token: string;
    worktrees: WorktreeRemovalItem[];
  }>,
): never {
  throw makeError('confirmationRequired', 'Confirmation required', {
    kind: 'confirmation',
    confirmation: kind,
    liveSessionCount: extra.liveSessionCount ?? null,
    cardIds: extra.cardIds ?? null,
    changedFiles: extra.changedFiles ?? null,
    worktreePath: extra.worktreePath ?? null,
    token: extra.token ?? null,
    worktrees: extra.worktrees ?? null,
  });
}

function cleanName(name: string, max: number, field = 'name'): string {
  const trimmed = name.trim();
  if (trimmed.length < 1) invalid(field, 'empty');
  if ([...trimmed].length > max) invalid(field, 'tooLong');
  return trimmed;
}

/** Errata 32: a filter text over 1,000 characters or a list over 1,000 entries is refused. */
function checkFilter(filter: CardFilter): void {
  if ((filter.text ?? '').length > 1_000) invalid('filter.text', 'tooLong');
  for (const list of [
    filter.tagIds,
    filter.states,
    filter.models,
    filter.repositories,
    filter.boardIds,
  ]) {
    if (list && list.length > 1_000) invalid('filter', 'tooLong');
  }
}

/** Subset of `git check-ref-format` rules, enough for the mock. */
function validBranchName(name: string): boolean {
  return (
    name.length > 0 &&
    !/[\s~^:?*[\\]/.test(name) &&
    !name.includes('..') &&
    !name.startsWith('-') &&
    !name.startsWith('/') &&
    !name.endsWith('/') &&
    !name.endsWith('.lock') &&
    !name.endsWith('.')
  );
}

/**
 * In-memory implementation of the command API and event protocol. It follows the contract:
 * `seq` on every event, `liveSeq` on every card, error codes, reorder/move/archive rules, the
 * snapshot-then-events protocol, worktree removal tokens, and the terminal channel protocol.
 *
 * Mock conventions for directories (the real core touches the disk): a path that does not start
 * with '/' or contains 'missing' does not exist; a path containing '/plain' is not a git repository.
 *
 * Recreating a removed worktree (commands.md 4.9): the same id and path come back. A branch name
 * containing 'gone' is deleted while its worktree is removed, so the recreation answers
 * `branchNotFound` until `recreateBranch: true` is sent (`deleteBranch` does the same on demand).
 * A repository path containing '/occupied' has something else in the worktree's folder, so the
 * recreation answers `worktreePathOccupied` and changes nothing.
 *
 * GitHub (commands.md 4.12): `seedGitHub` says what gh answers in a repository folder; a folder
 * without it is not on GitHub. `setGitHubUnavailable` and `setGitHubFailure` stand for gh missing,
 * logged out or failing. `card_issue_open` records the URL in `openedUrls` instead of a browser.
 */
export class MockCore implements CoreApi {
  private readonly nowFn: () => number;
  private readonly stepMs: number;
  private readonly trustPrompt: boolean;
  private readonly trustDefaultExits: boolean;
  private readonly delayMs: Partial<Record<CommandMethod, number>>;
  private readonly stopDelayMs: number;
  private readonly holds = new Map<CommandMethod, Promise<void>[]>();
  private readonly outbox: { name: CoreEventName; payload: unknown }[] = [];
  private draining = false;
  /** The draft prompt each card had when it last launched (tests check Start used the saved one). */
  readonly launchedPrompts = new Map<CardId, string>();
  private seqCounter = 0;
  private idCounter = 0;
  private readonly listeners = new Map<CoreEventName, Set<(payload: never) => void>>();
  private readonly boards = new Map<BoardId, Board>();
  private readonly cards = new Map<CardId, CardDetail>();
  private readonly repositories = new Map<RepositoryId, BoardRepository>();
  /** The board repositories a card that follows its board has checked. */
  private readonly selections = new Map<CardId, RepositoryId[]>();
  /** Cards whose computed directories were stored at session start (commands.md 4.7 step 3). */
  private readonly storedDirectories = new Set<CardId>();
  private readonly tags = new Map<string, Tag>();
  /** The recent flag messages, most recent first (commands.md 4.16). */
  private flagMessages: string[] = [];
  /** Private notes by id (commands.md 4.17). */
  private readonly notes = new Map<NoteId, CardNote>();
  /** Notes on a space by id (commands.md 4.19). */
  private readonly boardNotes = new Map<BoardNoteId, BoardNote>();
  /** The notes whose title run is going on (in memory, as in the core). */
  private readonly startingNotes = new Set<BoardNoteId>();
  private noteStartMs: number;
  /** What the next `board_note_start` runs report; a test sets it with `setNoteTitleSource`. */
  private noteTitleSource: TitleSource;
  private settings: Settings = clone(DEFAULT_SETTINGS);
  private readonly claudeProfiles = new Map<ClaudeProfileId, ClaudeProfile>();
  /** What the mock "remote" holds per URL (it cannot run git): see `seedInstructionRepository`. */
  private readonly fakeRepositories = new Map<string, FakeRepository>();
  private readonly instructionFetches = new Map<string, FetchRecord>();
  private readonly agents: AgentInfo[] = clone(MOCK_AGENTS);
  /** Settable by tests before the UI starts; returned by `appSnapshot`. */
  startupCard: CardId | null;
  /** Settable by tests before the UI starts; returned by `appSnapshot`. */
  startupDialog: StartupDialog | null;
  private readonly sessions = new Map<CardId, SessionRecord[]>();
  private readonly metadata = new Map<CardId, SessionMetadata>();
  private readonly sessionCost = new Map<SessionId, number>();
  private readonly runs = new Map<CardId, Run>();
  private readonly attachments = new Map<string, Attachment>();
  /** The running shells of cards (commands.md 4.20), by card. */
  private readonly shells = new Map<CardId, ShellRun>();
  private readonly shellAttachments = new Map<string, Attachment>();
  /** Thumbnail bytes of the image attachments of cards (commands.md 4.13), by attachment id. */
  private readonly previews = new Map<string, AttachmentPreview>();
  private readonly worktrees = new Map<WorktreeId, WorktreeRecord>();
  private readonly missingBranches = new Set<string>();
  private readonly tokens = new Map<
    string,
    { worktreeId: WorktreeId; kind: string; expires: number }
  >();
  /** Tokens of worktrees_remove, bound to the scope and the step (commands.md 4.9). */
  private readonly bulkTokens = new Map<
    string,
    { scope: string; kind: string; expires: number; listed: string[] }
  >();
  /** Test hook: worktrees whose removal fails with this message (a git error). */
  private readonly removalFailures = new Map<WorktreeId, string>();
  private pickIndex = 0;
  /** What gh answers per repository folder (issue #14); a folder not listed is not on GitHub. */
  private readonly github = new Map<string, MockGitHubRepository>();
  /** gh missing or not logged in: every GitHub call fails with githubUnavailable. */
  private ghUnavailable: 'ghNotFound' | 'notAuthenticated' | null = null;
  /** Any other gh error, for the label and issue lists. */
  private ghFailure: string | null = null;
  /** The template history (commands.md 4.12), global; empty before the first import, as in the core. */
  private issueTemplates: string[] = [];
  /** The URLs card_issue_open and url_open opened, in order (the real core calls Dialogs::open_url). */
  readonly openedUrls: string[] = [];
  /** The folders card_open_terminal opened, in order (the real core calls Dialogs::open_in_terminal). */
  readonly openedTerminals: { app: string; path: string }[] = [];
  /** The applications the mock treats as installed, for the terminalApp setting. */
  private readonly installedApps = new Set([
    'Terminal',
    'iTerm',
    'Ghostty',
    'com.googlecode.iterm2',
  ]);
  /** card_open_terminal fails with openFailed. */
  private terminalOpenFails = false;

  constructor(options: MockCoreOptions = {}) {
    this.nowFn = options.now ?? Date.now;
    this.stepMs = options.stepMs ?? 1500;
    this.trustPrompt = options.trustPrompt ?? false;
    this.trustDefaultExits = options.trustDefaultExits ?? false;
    this.delayMs = options.delayMs ?? {};
    this.stopDelayMs = options.stopDelayMs ?? 0;
    this.startupCard = options.startupCard ?? null;
    this.startupDialog = options.startupDialog ?? null;
    this.noteStartMs = options.noteStartMs ?? 150;
    this.noteTitleSource = options.noteTitleSource ?? 'agent';
    this.makeCommandsAsynchronous();
    options.seed?.(this);
  }

  // ---------------------------------------------------------------- asynchrony

  /**
   * The real core runs every command on another thread: a command's effect and its answer come
   * later than the call, and concurrent commands interleave. Each command here waits a few
   * microtask turns (and any configured delay or hold) before its body runs.
   */
  private makeCommandsAsynchronous(): void {
    const target = this as unknown as Record<string, unknown>;
    for (const name of Object.keys(COMMAND_NAMES) as CommandMethod[]) {
      const original = this.raw(name) as (...args: unknown[]) => Promise<unknown>;
      target[name] = async (...args: unknown[]) => {
        await Promise.resolve();
        await Promise.resolve();
        const ms = this.delayMs[name];
        if (ms !== undefined && ms > 0) await new Promise<void>((r) => setTimeout(r, ms));
        const held = this.holds.get(name);
        if (held) await Promise.all(held);
        return original(...args);
      };
    }
  }

  /** The command's own body, without the latency of `makeCommandsAsynchronous`. */
  private raw<K extends CommandMethod>(name: K): MockCore[K] {
    return (MockCore.prototype[name] as (...args: unknown[]) => unknown).bind(this) as MockCore[K];
  }

  /**
   * Test mode: calls to `name` wait until the returned function is called. Calls made while held
   * all wait; a later call is held too until released.
   */
  holdCommand(name: CommandMethod): () => void {
    let release: () => void = () => {};
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const list = this.holds.get(name) ?? [];
    list.push(gate);
    this.holds.set(name, list);
    return () => {
      const current = this.holds.get(name) ?? [];
      this.holds.set(
        name,
        current.filter((g) => g !== gate),
      );
      release();
    };
  }

  // ---------------------------------------------------------------- infrastructure

  now(): number {
    return this.nowFn();
  }

  newId(): string {
    this.idCounter += 1;
    return `00000000-0000-7000-8000-${this.idCounter.toString(16).padStart(12, '0')}`;
  }

  /** Last seq assigned (events.md section 2). */
  currentSeq(): number {
    return this.seqCounter;
  }

  /** Sessions keeping the computer awake, as last announced by sy:keep-awake. */
  private awakeSessions = 0;

  /** The sessions keeping the computer awake now: starting, running or stuck, while it is on. */
  private countAwake(): number {
    if (!this.settings.keepAwake) return 0;
    return [...this.cards.values()].filter((c) =>
      ['starting', 'running', 'stuck'].includes(c.status.state),
    ).length;
  }

  /** Announces a change of the count (sy:keep-awake), as the real core does after each step. */
  private settleAwake(): void {
    const sessions = this.countAwake();
    if (sessions === this.awakeSessions) return;
    this.awakeSessions = sessions;
    this.emit('sy:keep-awake', { sessions });
  }

  private emit<K extends CoreEventName>(name: K, payload: Omit<CoreEventMap[K], 'seq'>): number {
    this.seqCounter += 1;
    const full = { ...payload, seq: this.seqCounter } as CoreEventMap[K];
    this.outbox.push({ name, payload: full });
    this.scheduleDrain();
    return this.seqCounter;
  }

  /**
   * One emitter task, as in the real core (events.md section 2): events keep their seq order but
   * reach the listeners after the step that raised them, and after a read that already counted them.
   */
  private scheduleDrain(): void {
    if (this.draining) return;
    this.draining = true;
    void Promise.resolve()
      .then(() => undefined)
      .then(() => undefined)
      .then(() => {
        this.draining = false;
        const batch = this.outbox.splice(0, this.outbox.length);
        for (const { name, payload } of batch) {
          const set = this.listeners.get(name);
          if (!set) continue;
          for (const handler of [...set]) (handler as (p: unknown) => void)(clone(payload));
        }
      });
  }

  async on<K extends CoreEventName>(
    name: K,
    handler: (payload: CoreEventMap[K]) => void,
  ): Promise<Unsubscribe> {
    let set = this.listeners.get(name);
    if (!set) {
      set = new Set();
      this.listeners.set(name, set);
    }
    const registered = handler as (payload: never) => void;
    set.add(registered);
    return () => {
      set.delete(registered);
    };
  }

  private changed(changes: DataChange[]): void {
    this.emit('sy:data-changed', { changes });
  }

  // ---------------------------------------------------------------- seeding API (also used by tests)

  /** Direct insertion helpers for seeds. They bypass validation and emit nothing. */
  seedBoard(name: string): { board: Board } {
    const now = this.now();
    const board: Board = {
      id: this.newId(),
      name,
      position: this.activeBoards().length,
      archivedAt: null,
      createdAt: now,
      updatedAt: now,
      cardCount: 0,
      repositories: [],
      claudeProfileId: null,
      instructions: emptyInstructions(),
      ignoreGlobalInstructions: false,
      iconText: null,
      iconColor: null,
    };
    this.boards.set(board.id, board);
    return { board: this.boardOut(board) };
  }

  /** Seed a board repository (no validation, no event). */
  seedRepository(
    boardId: BoardId,
    init: Partial<Omit<BoardRepository, 'id' | 'boardId' | 'position'>> & { path: string },
  ): BoardRepository {
    const position = this.reposOf(boardId).length;
    const repo: BoardRepository = {
      id: this.newId(),
      boardId,
      position,
      path: init.path,
      displayName: init.displayName ?? null,
      baseRef: init.baseRef ?? null,
      branchPrefix: init.branchPrefix ?? 'sy/',
      primary: init.primary ?? false,
    };
    if (repo.primary) this.reposOf(boardId).forEach((r) => (r.primary = false));
    this.repositories.set(repo.id, repo);
    return clone(repo);
  }

  /** What gh answers in the repository folder `path` (no validation, no event). */
  seedGitHub(path: string, data: MockGitHubRepository): void {
    this.github.set(path, clone(data));
  }

  /** Makes card_open_terminal fail with openFailed, as when the opener refuses. */
  setTerminalOpenFails(fails: boolean): void {
    this.terminalOpenFails = fails;
  }

  /** Test hook: gh is missing or not logged in (null: it works again). */
  setGitHubUnavailable(problem: 'ghNotFound' | 'notAuthenticated' | null): void {
    this.ghUnavailable = problem;
  }

  /** Test hook: gh fails listing labels and issues with this first line of stderr (null: it works). */
  setGitHubFailure(stderrFirstLine: string | null): void {
    this.ghFailure = stderrFirstLine;
  }

  seedTag(name: string, color: string): Tag {
    const tag: Tag = { id: this.newId(), name, color };
    this.tags.set(tag.id, tag);
    return tag;
  }

  seedCard(init: {
    boardId: BoardId;
    title: string;
    state?: SessionState;
    flagged?: boolean;
    flagMessage?: string | null;
    favourite?: boolean;
    tagIds?: string[];
    model?: string | null;
    minutesAgo?: number;
    costUsd?: number | null;
    draftPrompt?: string;
    /** Explicit (legacy) directories: the card does not follow its board. */
    directories?: CardDirectoryInput[];
    /** Board repositories the card follows its board with. */
    repositoryIds?: RepositoryId[];
    live?: boolean;
    notices?: CardNotice[];
    /** The card's Remote Control switch; with `active`, a connected live card (issue #12). */
    remoteControl?: { requested: boolean; active?: boolean };
    worktreeDirty?: number;
    /** An ended or failed session with no evidence of a CLI session: restartable, not resumable. */
    noEvidence?: boolean;
    /** A failed or ended session whose exit says the CLI never started (`reachedSessionStart` false). */
    beforeStart?: boolean;
    /** An imported card's issue (issue #14). */
    issue?: CardIssue;
    /** The profile directory the seeded session recorded (issue #20). */
    claudeConfigDir?: string | null;
  }): CardDetail {
    const now = this.now();
    const state = init.state ?? 'draft';
    const since = now - (init.minutesAgo ?? 0) * 60_000;
    const card = this.buildCard({
      boardId: init.boardId,
      title: init.title,
      model: init.model ?? null,
      permissionMode: null,
      draftPrompt: init.draftPrompt ?? '',
      tagIds: init.tagIds ?? [],
      directories: init.directories ?? [],
      repositoryIds: init.repositoryIds ?? [],
      usesBoardRepositories: init.directories === undefined,
      issue: init.issue ?? null,
    });
    if (init.flagged === true) {
      card.flagged = true;
      card.flagMessage = init.flagMessage ?? null;
    }
    if (init.favourite === true) card.favourite = true;
    card.status = { ...card.status, state, since };
    if (state !== 'draft') {
      card.hasSession = true;
      card.sessionStartedAt = since;
      card.resolvedModel = init.model ? { id: init.model, displayName: init.model } : null;
      const sessionId = this.newId();
      const record: SessionRecord = {
        id: sessionId,
        cardId: card.id,
        agent: card.agent,
        cliSessionId: this.newId(),
        cliSessionConfirmedBy: init.noEvidence ? null : 'sessionStart',
        claudeConfigDir: init.claudeConfigDir ?? null,
        createdAt: since,
        endedAt: isLive(state) ? null : now,
        launches: [
          {
            id: this.newId(),
            kind: 'fresh',
            spawnedAt: since,
            sessionStartAt: since,
            exitedAt: isLive(state) ? null : now,
            exit: null,
            degraded: false,
            cliVersion: '2.1.300',
            instructions: null,
          },
        ],
      };
      this.sessions.set(card.id, [record]);
      if (init.costUsd !== undefined && init.costUsd !== null) {
        this.sessionCost.set(sessionId, init.costUsd);
        card.costUsd = init.costUsd;
      }
      if (!isLive(state)) {
        const exit: ExitSummary = {
          code: state === 'failed' ? 1 : 0,
          signal: null,
          stopRequestedBy: state === 'stopped' ? 'appQuit' : null,
          sessionEndReason: state === 'failed' ? null : 'prompt_input_exit',
          reachedSessionStart: init.beforeStart !== true,
          at: since,
        };
        card.status.exit = exit;
        const launch = record.launches[0];
        if (launch) launch.exit = exit;
      } else if (init.live !== false) {
        const run: Run = {
          cardId: card.id,
          sessionId,
          launchId: record.launches[0]?.id ?? this.newId(),
          step: state === 'needsPermission' ? 2 : state === 'waitingForMe' ? 4 : 1,
          autoplay: false,
          holdForTrust: false,
          timer: null,
          screen:
            SCRIPT_TEXT.banner() +
            SCRIPT_TEXT.started() +
            (state === 'needsPermission' ? SCRIPT_TEXT.permission() : ''),
          cols: 80,
          rows: 24,
          stopping: false,
        };
        this.runs.set(card.id, run);
      }
      if (state === 'stuck') {
        card.status.stuckReason = { kind: 'silence', since: since };
      }
    }
    if (init.notices) card.notices = init.notices;
    if (init.remoteControl) {
      card.remoteControl = {
        requested: init.remoteControl.requested,
        active: (init.remoteControl.active ?? false) && this.runs.has(card.id),
        pending: null,
      };
    }
    this.cards.set(card.id, card);
    this.refreshFlags(card);
    const dir = card.directories.find(
      (d) => d.worktree !== null && init.worktreeDirty !== undefined,
    );
    if (dir?.worktree) {
      const record = this.worktrees.get(dir.worktree.id);
      if (record) record.changedFiles = init.worktreeDirty ?? 0;
    }
    this.settleAwake();
    return this.detail(card);
  }

  // ---------------------------------------------------------------- internal queries

  private activeBoards(): Board[] {
    return [...this.boards.values()]
      .filter((b) => b.archivedAt === null)
      .sort((a, b) => a.position - b.position);
  }
  /** Card order (commands.md section 3): creation time, then id. */
  private ordered(cards: Iterable<CardDetail>): CardDetail[] {
    return [...cards].sort(cardOrderCompare);
  }
  private activeCardsOf(boardId: BoardId): CardDetail[] {
    return this.ordered(
      [...this.cards.values()].filter((c) => c.boardId === boardId && c.archivedAt === null),
    );
  }
  private boardOut(board: Board): Board {
    const cardCount = [...this.cards.values()].filter(
      (c) => c.boardId === board.id && c.archivedAt === null,
    ).length;
    return { ...clone(board), cardCount, repositories: clone(this.reposOf(board.id)) };
  }
  private reposOf(boardId: BoardId): BoardRepository[] {
    return [...this.repositories.values()]
      .filter((r) => r.boardId === boardId)
      .sort((a, b) => a.position - b.position);
  }
  private requireBoard(id: BoardId): Board {
    const board = this.boards.get(id);
    if (!board) fail('notFound', 'Space not found');
    return board;
  }
  private requireActiveBoard(id: BoardId): Board {
    const board = this.requireBoard(id);
    if (board.archivedAt !== null) fail('notFound', 'Space is archived');
    return board;
  }
  private requireCard(id: CardId): CardDetail {
    const card = this.cards.get(id);
    if (!card) fail('notFound', 'Card not found');
    return card;
  }

  private summary(card: CardDetail): CardSummary {
    this.syncFollowing(card);
    return {
      id: card.id,
      boardId: card.boardId,
      flagged: card.flagged,
      flagMessage: card.flagMessage,
      favourite: card.favourite,
      title: card.title,
      color: card.color,
      tagIds: [...card.tagIds],
      agent: card.agent,
      model: card.model,
      resolvedModel: card.resolvedModel ? { ...card.resolvedModel } : null,
      status: clone(card.status),
      notices: clone(card.notices),
      sessionStartedAt: card.sessionStartedAt,
      primaryPath: card.primaryPath,
      branchName: card.branchName,
      issue: card.issue ? { ...card.issue } : null,
      attachmentCount: card.attachments.length,
      noteCount: this.noteCountOf(card.id),
      remoteControl: { ...card.remoteControl },
      repositoryPaths: [...card.repositoryPaths],
      costUsd: card.costUsd,
      hasSession: card.hasSession,
      resumable: card.resumable,
      restartable: card.restartable,
      liveSeq: card.liveSeq,
      archivedAt: card.archivedAt,
      createdAt: card.createdAt,
      updatedAt: card.updatedAt,
    };
  }
  private detail(card: CardDetail): CardDetail {
    this.syncFollowing(card);
    return {
      ...this.summary(card),
      draftPrompt: card.draftPrompt,
      permissionMode: card.permissionMode,
      genericCommand: card.genericCommand ? [...card.genericCommand] : null,
      directories: clone(card.directories),
      usesBoardRepositories: card.usesBoardRepositories,
      claudeConfigDir: this.sessions.get(card.id)?.[0]?.claudeConfigDir ?? null,
      attachments: clone(card.attachments),
    };
  }
  private touch(card: CardDetail): void {
    card.updatedAt = this.now();
  }

  private idleStatus(state: SessionState = 'draft'): SessionStatus {
    return {
      state,
      since: this.now(),
      toolInFlight: null,
      stuckReason: null,
      mode: 'hooks',
      lastSignalAt: null,
      stopRequestedBy: null,
      exit: null,
      backgroundTasks: 0,
    };
  }

  private buildCard(init: {
    boardId: BoardId;
    title: string;
    model: string | null;
    permissionMode: CardDetail['permissionMode'];
    draftPrompt: string;
    tagIds: string[];
    directories: CardDirectoryInput[];
    repositoryIds: RepositoryId[];
    usesBoardRepositories: boolean;
    agent?: CardDetail['agent'];
    remoteControl?: boolean;
    genericCommand?: string[] | null;
    color?: string | null;
    issue?: CardIssue | null;
  }): CardDetail {
    const now = this.now();
    const card: CardDetail = {
      id: this.newId(),
      boardId: init.boardId,
      flagged: false,
      flagMessage: null,
      favourite: false,
      title: init.title,
      color: init.color ?? null,
      tagIds: [...init.tagIds],
      agent: init.agent ?? this.settings.defaultAgent,
      model: init.model,
      resolvedModel: null,
      status: this.idleStatus(),
      notices: [],
      sessionStartedAt: null,
      primaryPath: null,
      branchName: null,
      issue: init.issue ?? null,
      attachmentCount: 0,
      noteCount: 0,
      remoteControl: { requested: init.remoteControl ?? false, active: false, pending: null },
      repositoryPaths: [],
      costUsd: null,
      hasSession: false,
      resumable: false,
      restartable: false,
      liveSeq: 0,
      archivedAt: null,
      createdAt: now,
      updatedAt: now,
      claudeConfigDir: null,
      draftPrompt: init.draftPrompt,
      permissionMode: init.permissionMode,
      genericCommand: init.genericCommand ?? null,
      directories: [],
      usesBoardRepositories: init.usesBoardRepositories,
      attachments: [],
    };
    if (init.usesBoardRepositories) {
      this.selections.set(card.id, [...init.repositoryIds]);
      this.syncFollowing(card);
    } else {
      this.applyDirectories(card, init.directories);
    }
    return card;
  }

  // ---------------------------------------------------------------- directories

  private inspect(path: string): DirectoryInfo {
    const exists = path.startsWith('/') && !path.includes('missing');
    const git = exists && !path.includes('/plain');
    return {
      path,
      exists,
      isDirectory: exists,
      gitRoot: git ? path : null,
      currentBranch: git ? 'main' : null,
      isWorktree: false,
    };
  }

  private validateDirectories(inputs: CardDirectoryInput[]): void {
    if (inputs.filter((d) => d.role === 'primary').length > 1) invalid('directories', 'onePrimary');
    for (const input of inputs) {
      if (input.path.trim() === '') invalid('directories', 'emptyPath');
      const info = this.inspect(input.path);
      if (!info.exists || !info.isDirectory) fail('directoryNotFound', 'Directory not found');
      if (input.mode === 'newWorktree') {
        if (!info.gitRoot) fail('notAGitRepository', 'Not a git repository');
        if (input.branchName === undefined || !validBranchName(input.branchName)) {
          invalid('branchName', 'invalidRef');
        }
      }
    }
  }

  private applyDirectories(card: CardDetail, inputs: CardDirectoryInput[]): void {
    const ordered = [
      ...inputs.filter((d) => d.role === 'primary'),
      ...inputs.filter((d) => d.role === 'additional'),
    ];
    let additional = 0;
    card.directories = ordered.map((input): CardDirectory => {
      const position = input.role === 'primary' ? 0 : additional++;
      const dir: CardDirectory = {
        id: this.newId(),
        role: input.role,
        position,
        path: input.path,
        mode: input.mode,
        branchName: input.mode === 'newWorktree' ? (input.branchName ?? null) : null,
        baseRef: input.mode === 'newWorktree' ? (input.baseRef ?? null) : null,
        worktree: null,
        effectivePath: input.path,
        boardRepositoryId: null,
      };
      return dir;
    });
    this.refreshPaths(card);
  }

  /**
   * commands.md 4.4 "Board selection": a draft that follows its board has its directories computed
   * at each read. Once stored at session start, or once it has a session, they are frozen.
   */
  private syncFollowing(card: CardDetail): void {
    if (!card.usesBoardRepositories || card.hasSession || this.storedDirectories.has(card.id)) {
      return;
    }
    const selected = new Set(this.selections.get(card.id) ?? []);
    const repos = this.reposOf(card.boardId).filter((r) => selected.has(r.id));
    // The selection loses removed repositories (rule 18).
    this.selections.set(
      card.id,
      repos.map((r) => r.id),
    );
    const primary = repos.find((r) => r.primary) ?? repos[0];
    const ordered = primary ? [primary, ...repos.filter((r) => r.id !== primary.id)] : [];
    card.directories = ordered.map((repo, i): CardDirectory => ({
      id: repo.id,
      role: repo === primary ? 'primary' : 'additional',
      position: repo === primary ? 0 : i - 1,
      path: repo.path,
      mode: 'newWorktree',
      branchName: branchFor(repo.branchPrefix, card.title, card.id),
      baseRef: repo.baseRef,
      worktree: null,
      effectivePath: repo.path,
      boardRepositoryId: repo.id,
    }));
    this.refreshPaths(card);
  }

  /** commands.md 4.7 step 3: store the computed directories with each branch made free (-2, -3, ...). */
  private storeFollowingDirectories(card: CardDetail): void {
    if (!card.usesBoardRepositories || card.hasSession || this.storedDirectories.has(card.id)) {
      return;
    }
    this.syncFollowing(card);
    for (const dir of card.directories) {
      const taken = (name: string): boolean =>
        ['main', 'master'].includes(name) ||
        [...this.worktrees.values()].some(
          (w) =>
            w.info.repoPath === dir.path && w.info.branch === name && w.info.removedAt === null,
        );
      const base = dir.branchName ?? '';
      let name = base;
      for (let n = 2; taken(name); n += 1) name = `${base}-${n}`;
      dir.branchName = name;
      dir.id = this.newId();
    }
    this.storedDirectories.add(card.id);
    this.refreshPaths(card);
  }

  private refreshPaths(card: CardDetail): void {
    const primary = card.directories.find((d) => d.role === 'primary');
    card.primaryPath = primary ? primary.effectivePath : null;
    card.branchName = primary ? (primary.branchName ?? primary.worktree?.branch ?? null) : null;
    card.repositoryPaths = card.directories.map((d) => this.inspect(d.path).gitRoot ?? d.path);
  }

  /** commands.md 4.9: same row, same path, same branch; the checks run in the contract's order. */
  private recreateWorktreeFor(card: CardDetail, dir: CardDirectory, recreateBranch: boolean): void {
    const record = dir.worktree ? this.worktrees.get(dir.worktree.id) : undefined;
    if (!record || record.info.removedAt === null) invalid('directoryId', 'worktreeExists');
    const info = record.info;
    if (!this.inspect(info.repoPath).gitRoot) fail('notAGitRepository', 'Not a git repository');
    const key = `${info.repoPath}\u0000${info.branch}`;
    if (this.missingBranches.has(key) && !recreateBranch) {
      fail('branchNotFound', `The branch ${info.branch} no longer exists`, {
        kind: 'directory',
        directoryId: dir.id,
      });
    }
    if (info.repoPath.includes('/occupied')) {
      fail('worktreePathOccupied', `The folder ${info.path} already holds something else`, {
        kind: 'directory',
        directoryId: dir.id,
      });
    }
    this.missingBranches.delete(key);
    info.removedAt = null;
    info.exists = true;
    dir.worktree = clone(info);
    dir.effectivePath = info.path;
    this.refreshPaths(card);
  }

  /** Test hook: the branch was deleted behind the app's back. */
  deleteBranch(repoPath: string, branch: string): void {
    this.missingBranches.add(`${repoPath}\u0000${branch}`);
  }

  private createWorktreeFor(card: CardDetail, dir: CardDirectory, recreateBranch = false): void {
    if (dir.worktree !== null) {
      this.recreateWorktreeFor(card, dir, recreateBranch);
      return;
    }
    if (recreateBranch) invalid('recreateBranch', 'noRemovedWorktree');
    const branch = dir.branchName ?? `card/${card.id.slice(-6)}`;
    const clash = [...this.worktrees.values()].some(
      (w) => w.info.repoPath === dir.path && w.info.branch === branch && w.info.removedAt === null,
    );
    if (clash || ['main', 'master'].includes(branch)) fail('branchExists', 'Branch already exists');
    const id = this.newId();
    const info: WorktreeInfo = {
      id,
      repoPath: dir.path,
      path: `/mock-data/worktrees/${dir.path.split('/').filter(Boolean).pop() ?? 'repo'}/${branch.replace(/\//g, '-')}-${id.slice(-4)}`,
      branch,
      baseRef: dir.baseRef ?? 'HEAD',
      createdByCardId: card.id,
      createdAt: this.now(),
      removedAt: null,
      exists: true,
    };
    this.worktrees.set(id, { info, changedFiles: 0 });
    dir.worktree = clone(info);
    dir.effectivePath = info.path;
    this.refreshPaths(card);
  }

  private ensureWorktrees(card: CardDetail): void {
    for (const dir of card.directories) {
      if (
        dir.mode === 'newWorktree' &&
        (dir.worktree === null || dir.worktree.removedAt !== null)
      ) {
        this.createWorktreeFor(card, dir);
      }
    }
  }

  // ---------------------------------------------------------------- resumable / restartable

  private refreshFlags(card: CardDetail): void {
    for (const dir of card.directories) {
      if (dir.worktree) {
        const rec = this.worktrees.get(dir.worktree.id);
        if (rec) dir.worktree = clone(rec.info);
      }
    }
    const state = card.status.state;
    if (state !== 'ended' && state !== 'stopped' && state !== 'failed') {
      card.resumable = false;
      card.restartable = false;
      return;
    }
    const session = this.sessions.get(card.id)?.[0];
    const worktreeMissing = card.directories.some(
      (d) => d.worktree !== null && d.worktree.removedAt !== null,
    );
    if (card.agent === 'generic' || !session || session.cliSessionConfirmedBy === null) {
      card.resumable = false;
      card.restartable = true;
    } else if (worktreeMissing) {
      card.resumable = false;
      card.restartable = true;
    } else {
      card.resumable = true;
      card.restartable = false;
    }
  }

  // ---------------------------------------------------------------- live status

  private setStatus(
    card: CardDetail,
    patch: Partial<SessionStatus>,
    event: MachineEventType,
    source: 'hook' | 'process' | 'app' | 'terminal',
  ): void {
    const previousState = card.status.state;
    const now = this.now();
    const state = patch.state ?? previousState;
    card.status = {
      ...card.status,
      ...patch,
      state,
      since: state !== previousState ? now : card.status.since,
      lastSignalAt: now,
    };
    this.refreshFlags(card);
    this.touch(card);
    const run = this.runs.get(card.id);
    const record = this.sessions.get(card.id)?.[0];
    const seq = this.emit('sy:card-status', {
      cardId: card.id,
      sessionId: run?.sessionId ?? record?.id ?? '',
      launchId: run?.launchId ?? record?.launches.at(-1)?.id ?? '',
      previousState,
      status: clone(card.status),
      cause: { event, source },
      at: now,
    });
    card.liveSeq = seq;
    this.settleAwake();
  }

  private setNotices(card: CardDetail, notices: CardNotice[]): void {
    if (JSON.stringify(card.notices) === JSON.stringify(notices)) return;
    card.notices = notices;
    const seq = this.emit('sy:card-notices', {
      cardId: card.id,
      notices: clone(notices),
      at: this.now(),
    });
    card.liveSeq = seq;
  }

  private agentSupportsRemote(agent: CardDetail['agent']): boolean {
    return MOCK_AGENTS.find((a) => a.kind === agent)?.capabilities.remoteControl ?? false;
  }

  /** Replace the card's Remote Control status and emit sy:card-remote-control when it changed. */
  private setRemoteControl(card: CardDetail, change: Partial<RemoteControlStatus>): void {
    const next = { ...card.remoteControl, ...change };
    if (JSON.stringify(next) === JSON.stringify(card.remoteControl)) return;
    card.remoteControl = next;
    const seq = this.emit('sy:card-remote-control', {
      cardId: card.id,
      remoteControl: { ...next },
      at: this.now(),
    });
    card.liveSeq = seq;
  }

  /** The core types the pending command only while the card waits for the user (4.7). */
  private typePendingRemoteControl(card: CardDetail): void {
    const pending = card.remoteControl.pending;
    if (pending === null || card.status.state !== 'waitingForMe') return;
    // The mock assumes the CLI connects at once; an opened panel leaves `active` to the user.
    this.setRemoteControl(
      card,
      pending === 'connect' ? { pending: null, active: true } : { pending: null },
    );
    if (pending === 'connect') {
      this.setNotices(
        card,
        card.notices.filter((n) => n.kind !== 'remoteControlInactive'),
      );
    }
  }

  /**
   * Test and scene hook: the CLI reports Remote Control connected or not, as a hook or status line
   * would. `inactiveNotice` raises the "requested but not active" notice.
   */
  simulateRemoteControl(cardId: CardId, active: boolean, inactiveNotice = false): void {
    const card = this.requireCard(cardId);
    if (!this.runs.has(cardId)) return;
    const pending = card.remoteControl.pending;
    const satisfied = (active && pending === 'connect') || (!active && pending === 'openPanel');
    this.setRemoteControl(card, { active, pending: satisfied ? null : pending });
    const others = card.notices.filter((n) => n.kind !== 'remoteControlInactive');
    this.setNotices(
      card,
      inactiveNotice && card.remoteControl.requested && !active
        ? [...others, { kind: 'remoteControlInactive' }]
        : others,
    );
  }

  private notify(card: CardDetail, kind: NotificationKind, body?: string): void {
    if (!this.settings.notifications[kind]) return;
    this.emit('sy:notification', {
      cardId: card.id,
      kind,
      title: card.title,
      body: body ?? NOTIFICATION_BODY[kind] ?? kind,
      shownBySystem: true,
      at: this.now(),
    });
  }

  private recomputeShared(): void {
    const live = [...this.cards.values()].filter(
      (c) => isLive(c.status.state) && this.runs.has(c.id),
    );
    for (const card of this.cards.values()) {
      const others: CardNotice[] = card.notices.filter((n) => n.kind !== 'sharedWorkingDirectory');
      if (live.includes(card)) {
        const mine = card.directories
          .filter((d) => d.mode === 'inPlace')
          .map((d) => d.effectivePath);
        for (const path of mine) {
          const otherIds = live
            .filter(
              (o) =>
                o.id !== card.id &&
                o.directories.some((d) => d.mode === 'inPlace' && d.effectivePath === path),
            )
            .map((o) => o.id);
          if (otherIds.length > 0) {
            others.push({ kind: 'sharedWorkingDirectory', path, otherCardIds: otherIds });
          }
        }
      }
      this.setNotices(card, others);
    }
  }

  // ---------------------------------------------------------------- scripted fake session

  private schedule(run: Run): void {
    if (run.timer !== null) clearTimeout(run.timer);
    run.timer = null;
    if (!run.autoplay || run.holdForTrust || run.step >= STEPS.length) return;
    run.timer = setTimeout(() => {
      run.timer = null;
      this.runStep(run);
    }, this.stepMs);
  }

  private output(run: Run, text: string): void {
    run.screen += text;
    if (run.screen.length > 200_000) run.screen = run.screen.slice(-100_000);
    for (const att of this.attachments.values()) {
      if (att.cardId !== run.cardId) continue;
      const data = textToBase64(text);
      att.seq += 1;
      att.sentBytes += data.length;
      att.send({ kind: 'output', seq: att.seq, data });
    }
  }

  private runStep(run: Run): void {
    const card = this.cards.get(run.cardId);
    if (!card || this.runs.get(run.cardId) !== run || run.stopping) return;
    const step = STEPS[run.step];
    if (step === undefined) return;
    run.step += 1;
    const now = this.now();
    switch (step) {
      case 'sessionStarted': {
        const record = this.sessions.get(card.id)?.[0];
        const launch = record?.launches.at(-1);
        if (record && launch) {
          launch.sessionStartAt = now;
          record.cliSessionConfirmedBy ??= 'sessionStart';
        }
        card.hasSession = true;
        card.sessionStartedAt ??= now;
        card.resolvedModel = { id: card.model ?? 'sonnet', displayName: card.model ?? 'Sonnet' };
        this.setNotices(
          card,
          card.notices.filter((n) => n.kind !== 'answerPromptInTerminal'),
        );
        this.setStatus(card, { state: 'running' }, 'sessionStarted', 'hook');
        this.output(run, SCRIPT_TEXT.started());
        this.bumpMetadata(card, run, 0.03);
        break;
      }
      case 'permissionRequested':
        this.setStatus(
          card,
          { state: 'needsPermission', toolInFlight: { toolName: 'Edit', since: now } },
          'permissionRequested',
          'hook',
        );
        this.output(run, SCRIPT_TEXT.permission());
        this.notify(card, 'needsPermission');
        break;
      case 'permissionGranted':
        this.setStatus(card, { state: 'running', toolInFlight: null }, 'toolStarted', 'hook');
        this.output(run, SCRIPT_TEXT.granted());
        this.bumpMetadata(card, run, 0.12);
        break;
      case 'turnStopped':
        this.setStatus(card, { state: 'waitingForMe', toolInFlight: null }, 'turnStopped', 'hook');
        this.typePendingRemoteControl(card);
        this.output(run, SCRIPT_TEXT.stopped());
        this.bumpMetadata(card, run, 0.05);
        this.notify(card, 'waitingForMe');
        break;
      case 'sessionEnded':
        this.output(run, SCRIPT_TEXT.ended());
        this.finish(
          card,
          run,
          {
            code: 0,
            signal: null,
            stopRequestedBy: null,
            sessionEndReason: 'prompt_input_exit',
            reachedSessionStart: true,
            at: now,
          },
          'sessionEnded',
        );
        return;
    }
    this.schedule(run);
  }

  private bumpMetadata(card: CardDetail, run: Run, deltaUsd: number): void {
    const now = this.now();
    const previous = this.metadata.get(card.id);
    const usd = Math.round(((this.sessionCost.get(run.sessionId) ?? 0) + deltaUsd) * 100) / 100;
    this.sessionCost.set(run.sessionId, usd);
    const record = this.sessions.get(card.id)?.[0];
    const metadata: SessionMetadata = {
      cardId: card.id,
      sessionId: run.sessionId,
      model: card.resolvedModel ? { ...card.resolvedModel } : null,
      startedAt: card.sessionStartedAt,
      activeDurationMs: (previous?.activeDurationMs ?? 0) + this.stepMs,
      cost: { usd, source: 'statusLine', final: false, incomplete: false },
      tokens: {
        input: Math.round(usd * 40_000),
        output: Math.round(usd * 6_000),
        cacheRead: Math.round(usd * 90_000),
        cacheCreation: Math.round(usd * 8_000),
        thinking: null,
        source: 'costState',
      },
      context: { windowSize: 200_000, usedPercentage: Math.min(95, Math.round(usd * 100)) },
      rateLimits: { fiveHourUsedPercentage: 12, sevenDayUsedPercentage: 4 },
      cliVersion: record?.launches.at(-1)?.cliVersion ?? '2.1.300',
      observedPermissionMode: card.permissionMode ?? 'default',
      updatedAt: now,
    };
    this.metadata.set(card.id, metadata);
    card.costUsd = this.totalCost(card.id);
    this.emit('sy:session-metadata', { metadata: clone(metadata) });
  }

  private totalCost(cardId: CardId): number | null {
    const records = this.sessions.get(cardId) ?? [];
    let sum = 0;
    let any = false;
    for (const r of records) {
      const c = this.sessionCost.get(r.id);
      if (c !== undefined) {
        sum += c;
        any = true;
      }
    }
    return any ? Math.round(sum * 100) / 100 : null;
  }

  private finish(card: CardDetail, run: Run, exit: ExitSummary, event: MachineEventType): void {
    if (run.timer !== null) clearTimeout(run.timer);
    run.timer = null;
    this.runs.delete(card.id);
    this.setRemoteControl(card, { active: false, pending: null });
    this.setNotices(
      card,
      card.notices.filter((n) => n.kind !== 'remoteControlInactive'),
    );
    // commands.md section 3: an app quit ends the card as stopped (T28e), unless the user had
    // already pressed Stop (T27).
    const outcome =
      exit.code !== null && exit.code !== 0
        ? 'failed'
        : exit.stopRequestedBy === 'appQuit' && card.status.stopRequestedBy !== 'user'
          ? 'stopped'
          : 'ended';
    const record = this.sessions.get(card.id)?.[0];
    const launch = record?.launches.at(-1);
    if (record) record.endedAt = exit.at;
    if (launch) {
      launch.exit = exit;
      launch.exitedAt = exit.at;
    }
    this.setStatus(
      card,
      {
        state: outcome,
        toolInFlight: null,
        stuckReason: null,
        exit,
        stopRequestedBy: exit.stopRequestedBy,
      },
      event,
      event === 'stopRequested' ? 'app' : 'process',
    );
    // events.md section 2: the status, the notices it changed, the notification it raised, and
    // then sy:session-exited, which follows the final status of the launch.
    this.recomputeShared();
    if (outcome === 'failed')
      this.notify(card, 'failed', `Failed (exit ${exit.code ?? exit.signal ?? '?'})`);
    const meta = this.metadata.get(card.id);
    if (meta?.cost) {
      meta.cost = { ...meta.cost, final: true };
      this.emit('sy:session-metadata', { metadata: clone(meta) });
    }
    this.emit('sy:session-exited', {
      cardId: card.id,
      sessionId: run.sessionId,
      launchId: run.launchId,
      outcome,
      exit: clone(exit),
      resumable: card.resumable,
      restartable: card.restartable,
    });
    for (const att of [...this.attachments.values()]) {
      if (att.cardId !== card.id) continue;
      att.seq += 1;
      att.send({ kind: 'exited', seq: att.seq, exit: clone(exit) });
      this.attachments.delete(att.id);
    }
  }

  /** For tests and dev tools: make a live session fail with an exit code. */
  crashSession(cardId: CardId, code = 1): void {
    const card = this.requireCard(cardId);
    const run = this.runs.get(cardId);
    if (!run) fail('sessionNotLive', 'No live session');
    this.finish(
      card,
      run,
      {
        code,
        signal: null,
        stopRequestedBy: null,
        sessionEndReason: null,
        reachedSessionStart: !run.holdForTrust && run.step > 0,
        at: this.now(),
      },
      'processExited',
    );
  }

  /** Test and dev hook: play the next scripted step of a live session now (also when it does not autoplay). */
  playNextStep(cardId: CardId): void {
    const run = this.runs.get(cardId);
    if (!run) fail('sessionNotLive', 'No live session');
    this.runStep(run);
  }

  /** The quit path of commands.md 4.1: with live sessions the core asks the UI to confirm. */
  requestQuit(): boolean {
    const live = [...this.runs.keys()];
    const busy = this.busyShells();
    if (live.length === 0 && busy.length === 0) return true;
    this.emit('sy:quit-requested', {
      liveSessionCount: live.length,
      cardIds: live,
      busyShellCardIds: busy,
    });
    return false;
  }

  /** Dev and test hook: pretend a system notification was clicked. */
  focusCard(cardId: CardId): void {
    this.emit('sy:focus-card', { cardId, reason: 'notificationActivated', at: this.now() });
  }

  // ---------------------------------------------------------------- 4.1 app

  async appSnapshot(): Promise<AppSnapshot> {
    return {
      seq: this.seqCounter,
      boards: this.activeBoards().map((b) => this.boardOut(b)),
      views: await this.raw('viewsList')(),
      tags: await this.raw('tagsList')(),
      settings: this.settingsOut(),
      claudeProfiles: this.sortedProfiles(),
      agents: clone(this.agents),
      startupCard: this.startupCard,
      startupDialog: clone(this.startupDialog),
      keepAwakeSessions: this.countAwake(),
    };
  }

  async appQuit(req: AppQuitRequest): Promise<void> {
    const live = [...this.runs.keys()];
    // commands.md 4.1: the cards with a live session, then those with a busy shell and none.
    const busyOnly = this.busyShells().filter((id) => !live.includes(id));
    if ((live.length > 0 || busyOnly.length > 0) && !req.confirmed) {
      confirmation('quitWithLiveSessions', {
        liveSessionCount: live.length,
        cardIds: [...live, ...busyOnly],
      });
    }
    for (const id of [...this.shells.keys()]) this.endShell(id, { code: null, signal: 1 });
    for (const id of live) {
      const run = this.runs.get(id);
      const card = this.cards.get(id);
      if (!run || !card) continue;
      this.output(run, SCRIPT_TEXT.stopRequested());
      this.finish(
        card,
        run,
        {
          code: null,
          signal: 15,
          stopRequestedBy: 'appQuit',
          sessionEndReason: 'appExited',
          reachedSessionStart: true,
          at: this.now(),
        },
        'stopRequested',
      );
    }
  }

  async dialogPickDirectory(req: DialogPickDirectoryRequest): Promise<string | null> {
    void req;
    const picks = ['/Users/demo/projects/shop-web', '/Users/demo/projects/shop-api', null];
    const pick = picks[this.pickIndex % picks.length] ?? null;
    this.pickIndex += 1;
    return pick;
  }

  async dialogPickFiles(req: DialogPickFilesRequest): Promise<string[]> {
    void req;
    return ['/Users/demo/Documents/spec.pdf', '/Users/demo/Pictures/screenshot.png'];
  }

  async urlOpen(req: UrlOpenRequest): Promise<void> {
    if (req.url.length > 8192 || !isOpenableUrl(req.url)) {
      invalid('url', 'only https and http URLs are opened');
    }
    this.openedUrls.push(req.url);
  }

  // ---------------------------------------------------------------- 4.17 notes

  private noteCountOf(cardId: CardId): number {
    let count = 0;
    for (const note of this.notes.values()) if (note.cardId === cardId) count += 1;
    return count;
  }

  /** A write needs the card active and its space too; a list accepts archived cards. */
  private writableNoteCard(cardId: CardId): CardDetail {
    const card = this.requireCard(cardId);
    if (card.archivedAt !== null || this.requireBoard(card.boardId).archivedAt !== null) {
      fail('notFound', 'Card not found');
    }
    return card;
  }

  private requireNote(noteId: NoteId): CardNote {
    const note = this.notes.get(noteId);
    if (!note) fail('notFound', 'Note not found');
    return note;
  }

  /** Empty after trim, or over 65,536 UTF-8 bytes (commands.md 4.17 "Body"). */
  private checkNoteBody(body: string): void {
    if (body.trim() === '') invalid('body', 'empty');
    if (new TextEncoder().encode(body).length > NOTE_MAX_BYTES) invalid('body', 'tooLong');
  }

  /** Direct insertion for seeds: bypasses validation, emits nothing. */
  seedNote(cardId: CardId, body: string, createdAt?: number, updatedAt?: number): CardNote {
    this.requireCard(cardId);
    const created = createdAt ?? this.now();
    const note: CardNote = {
      id: this.newId(),
      cardId,
      body,
      createdAt: created,
      updatedAt: updatedAt ?? created,
    };
    this.notes.set(note.id, note);
    return clone(note);
  }

  async cardNotesList(req: CardNotesListRequest): Promise<CardNote[]> {
    this.requireCard(req.cardId);
    return clone(
      [...this.notes.values()]
        .filter((n) => n.cardId === req.cardId)
        .sort((a, b) => b.createdAt - a.createdAt || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0)),
    );
  }

  async cardNoteCreate(req: CardNoteCreateRequest): Promise<CardNote> {
    this.requireCard(req.cardId);
    this.checkNoteBody(req.body);
    const card = this.writableNoteCard(req.cardId);
    const now = this.now();
    const note: CardNote = {
      id: this.newId(),
      cardId: card.id,
      body: req.body,
      createdAt: now,
      updatedAt: now,
    };
    this.notes.set(note.id, note);
    this.changed([
      { entity: 'card', ids: [card.id], op: 'upsert' },
      { entity: 'cardNotes', ids: [card.id], op: 'upsert' },
    ]);
    return clone(note);
  }

  async cardNoteUpdate(req: CardNoteUpdateRequest): Promise<CardNote> {
    const note = this.requireNote(req.noteId);
    this.checkNoteBody(req.body);
    this.writableNoteCard(note.cardId);
    if (req.body !== note.body) {
      note.body = req.body;
      note.updatedAt = Math.max(this.now(), note.createdAt);
      this.changed([{ entity: 'cardNotes', ids: [note.cardId], op: 'upsert' }]);
    }
    return clone(note);
  }

  async cardNoteDelete(req: CardNoteDeleteRequest): Promise<void> {
    const note = this.requireNote(req.noteId);
    this.writableNoteCard(note.cardId);
    this.notes.delete(note.id);
    this.changed([
      { entity: 'card', ids: [note.cardId], op: 'upsert' },
      { entity: 'cardNotes', ids: [note.cardId], op: 'upsert' },
    ]);
  }

  async cardNoteMoveToBoard(req: CardNoteMoveToBoardRequest): Promise<BoardNote> {
    const note = this.requireNote(req.noteId);
    const card = this.writableNoteCard(note.cardId);
    this.notes.delete(note.id);
    const moved: BoardNote = {
      id: this.newId(),
      boardId: card.boardId,
      body: note.body,
      position: 0,
      createdAt: note.createdAt,
      updatedAt: note.updatedAt,
    };
    this.insertBoardNote(moved, 0);
    this.changed([
      { entity: 'card', ids: [card.id], op: 'upsert' },
      { entity: 'cardNotes', ids: [card.id], op: 'upsert' },
      { entity: 'boardNotes', ids: [card.boardId], op: 'upsert' },
    ]);
    return clone(moved);
  }

  // ---------------------------------------------------------------- 4.19 notes on a space

  /** The notes of a space, by position. */
  private boardNotesOf(boardId: BoardId): BoardNote[] {
    return [...this.boardNotes.values()]
      .filter((n) => n.boardId === boardId)
      .sort((a, b) => a.position - b.position);
  }

  private renumberBoardNotes(boardId: BoardId, list = this.boardNotesOf(boardId)): void {
    list.forEach((n, i) => {
      n.position = i;
    });
  }

  private insertBoardNote(note: BoardNote, toIndex: number): void {
    const list = this.boardNotesOf(note.boardId);
    list.splice(Math.min(Math.max(0, toIndex), list.length), 0, note);
    this.boardNotes.set(note.id, note);
    this.renumberBoardNotes(note.boardId, list);
  }

  private requireBoardNote(noteId: BoardNoteId): BoardNote {
    const note = this.boardNotes.get(noteId);
    if (!note) fail('notFound', 'Note not found');
    return note;
  }

  /** A write needs the space active; a list accepts an archived one. */
  private writableBoardNote(noteId: BoardNoteId): BoardNote {
    const note = this.requireBoardNote(noteId);
    this.requireActiveBoard(note.boardId);
    return note;
  }

  /** Direct insertion for seeds, at the end: bypasses validation, emits nothing. */
  seedBoardNote(boardId: BoardId, body: string, createdAt?: number, updatedAt?: number): BoardNote {
    this.requireBoard(boardId);
    const created = createdAt ?? this.now();
    const note: BoardNote = {
      id: this.newId(),
      boardId,
      body,
      position: this.boardNotesOf(boardId).length,
      createdAt: created,
      updatedAt: updatedAt ?? created,
    };
    this.boardNotes.set(note.id, note);
    return clone(note);
  }

  /** Test mode: what the one-shot title run of the next starts reports. */
  setNoteTitleSource(source: TitleSource): void {
    this.noteTitleSource = source;
  }

  /** Test mode: the notes of a space whose title run is going on. */
  startingNoteIds(): BoardNoteId[] {
    return [...this.startingNotes];
  }

  async boardNotesList(req: BoardNotesListRequest): Promise<BoardNote[]> {
    this.requireBoard(req.boardId);
    return clone(this.boardNotesOf(req.boardId));
  }

  async boardNoteCreate(req: BoardNoteCreateRequest): Promise<BoardNote> {
    this.requireBoard(req.boardId);
    this.checkNoteBody(req.body);
    this.requireActiveBoard(req.boardId);
    const now = this.now();
    const note: BoardNote = {
      id: this.newId(),
      boardId: req.boardId,
      body: req.body,
      position: 0,
      createdAt: now,
      updatedAt: now,
    };
    this.insertBoardNote(note, req.toIndex ?? 0);
    this.changed([{ entity: 'boardNotes', ids: [req.boardId], op: 'upsert' }]);
    return clone(note);
  }

  async boardNoteUpdate(req: BoardNoteUpdateRequest): Promise<BoardNote> {
    const note = this.requireBoardNote(req.noteId);
    this.checkNoteBody(req.body);
    this.requireActiveBoard(note.boardId);
    if (this.startingNotes.has(note.id)) fail('invalidState', 'The note is starting');
    if (req.body !== note.body) {
      note.body = req.body;
      note.updatedAt = Math.max(this.now(), note.createdAt);
      this.changed([{ entity: 'boardNotes', ids: [note.boardId], op: 'upsert' }]);
    }
    return clone(note);
  }

  async boardNoteDelete(req: BoardNoteDeleteRequest): Promise<void> {
    const note = this.writableBoardNote(req.noteId);
    if (this.startingNotes.has(note.id)) fail('invalidState', 'The note is starting');
    this.boardNotes.delete(note.id);
    this.renumberBoardNotes(note.boardId);
    this.changed([{ entity: 'boardNotes', ids: [note.boardId], op: 'upsert' }]);
  }

  async boardNoteMove(req: BoardNoteMoveRequest): Promise<BoardNote[]> {
    const note = this.writableBoardNote(req.noteId);
    const list = this.boardNotesOf(note.boardId).filter((n) => n.id !== note.id);
    list.splice(Math.min(Math.max(0, req.toIndex), list.length), 0, note);
    this.renumberBoardNotes(note.boardId, list);
    this.changed([{ entity: 'boardNotes', ids: [note.boardId], op: 'upsert' }]);
    return clone(this.boardNotesOf(note.boardId));
  }

  async boardNoteStart(req: BoardNoteStartRequest): Promise<BoardNoteStartResult> {
    const note = this.writableBoardNote(req.noteId);
    if (this.startingNotes.has(note.id)) fail('invalidState', 'The note is already starting');
    this.startingNotes.add(note.id);
    try {
      if (this.noteStartMs > 0) await new Promise<void>((r) => setTimeout(r, this.noteStartMs));
      // The note was deleted meanwhile: no card, nothing changed.
      const current = this.boardNotes.get(note.id);
      if (!current) fail('notFound', 'Note not found');
      const board = this.requireActiveBoard(current.boardId);
      const firstLine =
        current.body
          .split('\n')
          .map((l) => l.trim())
          .find((l) => l !== '') ?? '';
      const chars = [...firstLine];
      const fallback = chars.length > 80 ? `${chars.slice(0, 79).join('')}…` : firstLine;
      const titleSource = this.noteTitleSource;
      const title =
        titleSource === 'agent' ? `Haiku: ${[...fallback].slice(0, 40).join('')}`.trim() : fallback;
      const primary = this.reposOf(board.id).find((r) => r.primary);
      const card = this.buildCard({
        boardId: board.id,
        title,
        model: this.settings.defaultModel,
        permissionMode: this.settings.defaultPermissionMode,
        draftPrompt: current.body,
        tagIds: [],
        directories: [],
        repositoryIds: primary ? [primary.id] : [],
        usesBoardRepositories: true,
        agent: 'claudeCode',
        remoteControl: this.agentSupportsRemote('claudeCode') && this.settings.defaultRemoteControl,
      });
      this.cards.set(card.id, card);
      this.boardNotes.delete(current.id);
      this.renumberBoardNotes(board.id);
      this.changed([
        { entity: 'card', ids: [card.id], op: 'upsert' },
        { entity: 'board', ids: [board.id], op: 'upsert' },
        { entity: 'boardNotes', ids: [board.id], op: 'upsert' },
      ]);
      return { card: this.summary(card), titleSource };
    } finally {
      this.startingNotes.delete(note.id);
    }
  }

  // ---------------------------------------------------------------- 4.13 attachments

  private attachmentsEditable(card: CardDetail): boolean {
    const state = card.status.state;
    return (
      state === 'draft' ||
      ((state === 'ended' || state === 'stopped' || state === 'failed') && card.restartable)
    );
  }

  async cardAttachmentsAdd(req: CardAttachmentsAddRequest): Promise<CardAttachment[]> {
    const card = this.requireCard(req.cardId);
    if (!this.attachmentsEditable(card)) fail('invalidState', 'Attachments cannot change now');
    if (req.files.length === 0) invalid('files', 'empty');
    // Check everything first: nothing of a refused request is kept.
    const incoming: { name: string; size: number; source: AttachmentSource }[] = [];
    for (const source of req.files) {
      if (source.kind === 'path') {
        if (!source.path.startsWith('/') || source.path.endsWith('/')) invalid('path', 'notAFile');
        const name = source.path.slice(source.path.lastIndexOf('/') + 1);
        if (!validAttachmentName(name)) invalid('name', 'invalidName');
        // The mock has no file system: a size and a kind are made up from the extension.
        const kind = attachmentKind(name);
        const size = source.path.includes('huge')
          ? ATTACHMENT_MAX_BYTES + 1
          : kind === 'other'
            ? 2_048
            : 150_000;
        incoming.push({ name, size, source });
      } else {
        if (!validAttachmentName(source.name)) invalid('name', 'invalidName');
        if (!/^[A-Za-z0-9+/]*={0,2}$/.test(source.data) || source.data.length % 4 !== 0)
          invalid('data', 'notBase64');
        const padding = source.data.endsWith('==') ? 2 : source.data.endsWith('=') ? 1 : 0;
        incoming.push({
          name: source.name,
          size: (source.data.length / 4) * 3 - padding,
          source,
        });
      }
    }
    for (const f of incoming) {
      if (f.size > ATTACHMENT_MAX_BYTES) {
        fail('attachmentTooLarge', 'The file is too large', {
          kind: 'limit',
          limit: ATTACHMENT_MAX_BYTES,
          actual: f.size,
        });
      }
    }
    const count = card.attachments.length + incoming.length;
    if (count > ATTACHMENT_MAX_COUNT) {
      fail('tooManyAttachments', 'Too many attachments', {
        kind: 'limit',
        limit: ATTACHMENT_MAX_COUNT,
        actual: count,
      });
    }
    const taken = new Set(card.attachments.map((a) => a.name.toLowerCase()));
    const added: CardAttachment[] = [];
    for (const f of incoming) {
      const name = freeName(f.name, taken);
      taken.add(name.toLowerCase());
      const kind = attachmentKind(name);
      let warning: AttachmentWarning | null = null;
      if (kind === 'other') {
        if (BINARY_EXT.has(extensionOf(name))) warning = 'unreadableFormat';
        else if (f.size > TEXT_WARNING_BYTES) warning = 'textTooLarge';
      }
      const attachment: CardAttachment = {
        id: this.newId(),
        name,
        path: `/mock/attachments/${card.id}/${name}`,
        sizeBytes: f.size,
        kind,
        warning,
        createdAt: this.now(),
      };
      if (kind === 'image') {
        this.previews.set(attachment.id, {
          mimeType: IMAGE_EXT[extensionOf(name)] ?? 'image/png',
          data: f.source.kind === 'bytes' ? f.source.data : TINY_PNG,
        });
      }
      added.push(attachment);
    }
    card.attachments.push(...added);
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return clone(card.attachments);
  }

  async cardAttachmentRemove(req: CardAttachmentRemoveRequest): Promise<CardAttachment[]> {
    const card = this.requireCard(req.cardId);
    const index = card.attachments.findIndex((a) => a.id === req.attachmentId);
    if (index < 0) fail('notFound', 'Attachment not found');
    if (!this.attachmentsEditable(card)) fail('invalidState', 'Attachments cannot change now');
    card.attachments.splice(index, 1);
    this.previews.delete(req.attachmentId);
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return clone(card.attachments);
  }

  async cardAttachmentPreview(req: CardAttachmentPreviewRequest): Promise<AttachmentPreview> {
    const card = this.requireCard(req.cardId);
    const attachment = card.attachments.find((a) => a.id === req.attachmentId);
    if (!attachment) fail('notFound', 'Attachment not found');
    const preview = this.previews.get(attachment.id);
    if (!preview || attachment.kind !== 'image') invalid('attachmentId', 'notAnImage');
    return clone(preview);
  }

  // ---------------------------------------------------------------- 4.2 boards

  async boardsList(req: BoardsListRequest): Promise<Board[]> {
    const all = [...this.boards.values()]
      .filter((b) => req.includeArchived === true || b.archivedAt === null)
      .sort((a, b) => a.position - b.position);
    return all.map((b) => this.boardOut(b));
  }

  async boardGet(req: BoardGetRequest): Promise<BoardView> {
    const board = this.requireActiveBoard(req.boardId);
    return {
      seq: this.seqCounter,
      board: this.boardOut(board),
      cards: this.activeCardsOf(board.id).map((c) => this.summary(c)),
    };
  }

  /** Validates a repository input (commands.md 4.2) and returns its stored fields. */
  private checkRepositoryInput(input: BoardRepositoryInput): {
    path: string;
    displayName: string | null;
    baseRef: string | null;
    branchPrefix: string;
    primary: boolean;
  } {
    if (input.path.trim() === '') invalid('path', 'empty');
    const info = this.inspect(input.path);
    if (!info.exists || !info.isDirectory) fail('directoryNotFound', 'Directory not found');
    if (!info.gitRoot) fail('notAGitRepository', 'Not a git repository');
    const displayName = (input.displayName ?? '').trim();
    if ([...displayName].length > 200) invalid('displayName', 'tooLong');
    const branchPrefix = input.branchPrefix ?? 'sy/';
    if (!validBranchName(`${branchPrefix}x`)) invalid('branchPrefix', 'invalidRef');
    return {
      path: info.gitRoot,
      displayName: displayName === '' ? null : displayName,
      baseRef: (input.baseRef ?? '').trim() === '' ? null : (input.baseRef ?? '').trim(),
      branchPrefix,
      primary: input.primary === true,
    };
  }

  private requireRepository(id: RepositoryId): BoardRepository {
    const repo = this.repositories.get(id);
    if (!repo) fail('notFound', 'Repository not found');
    return repo;
  }

  private renumberRepositories(boardId: BoardId): void {
    this.reposOf(boardId).forEach((r, i) => {
      r.position = i;
    });
  }

  /** Rule 18: draft cards that follow the board see the change at their next read. */
  private repositoriesChanged(boardId: BoardId): Board {
    const board = this.requireBoard(boardId);
    board.updatedAt = this.now();
    const followers = [...this.cards.values()]
      .filter(
        (c) =>
          c.boardId === boardId &&
          c.usesBoardRepositories &&
          !c.hasSession &&
          !this.storedDirectories.has(c.id),
      )
      .map((c) => c.id);
    for (const id of followers) {
      const card = this.cards.get(id);
      if (card) this.syncFollowing(card);
    }
    this.changed([
      { entity: 'board', ids: [boardId], op: 'upsert' },
      ...(followers.length > 0
        ? [{ entity: 'card' as const, ids: followers, op: 'upsert' as const }]
        : []),
    ]);
    return this.boardOut(board);
  }

  private insertRepository(
    boardId: BoardId,
    fields: ReturnType<MockCore['checkRepositoryInput']>,
  ): BoardRepository {
    if (fields.primary) this.reposOf(boardId).forEach((r) => (r.primary = false));
    const repo: BoardRepository = {
      id: this.newId(),
      boardId,
      position: this.reposOf(boardId).length,
      ...fields,
    };
    this.repositories.set(repo.id, repo);
    return repo;
  }

  async boardCreate(req: BoardCreateRequest): Promise<Board> {
    const name = cleanName(req.name, 200);
    const inputs = req.repositories ?? [];
    const checked = inputs.map((i) => this.checkRepositoryInput(i));
    if (checked.filter((c) => c.primary).length > 1) invalid('repositories', 'onePrimary');
    const now = this.now();
    const board: Board = {
      id: this.newId(),
      name,
      position: this.activeBoards().length,
      archivedAt: null,
      createdAt: now,
      updatedAt: now,
      cardCount: 0,
      repositories: [],
      claudeProfileId: null,
      instructions: emptyInstructions(),
      ignoreGlobalInstructions: false,
      iconText: null,
      iconColor: null,
    };
    this.boards.set(board.id, board);
    for (const fields of checked) this.insertRepository(board.id, fields);
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  async boardRepositoryAdd(req: BoardRepositoryAddRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    this.insertRepository(board.id, this.checkRepositoryInput(req.repository));
    return this.repositoriesChanged(board.id);
  }

  async boardRepositoryUpdate(req: BoardRepositoryUpdateRequest): Promise<Board> {
    const repo = this.requireRepository(req.repositoryId);
    const patch = req.patch;
    if (patch.displayName !== undefined && patch.displayName !== null) {
      if ([...patch.displayName.trim()].length > 200) invalid('displayName', 'tooLong');
    }
    if (patch.branchPrefix !== undefined && !validBranchName(`${patch.branchPrefix}x`)) {
      invalid('branchPrefix', 'invalidRef');
    }
    if (patch.displayName !== undefined) {
      const name = (patch.displayName ?? '').trim();
      repo.displayName = name === '' ? null : name;
    }
    if (patch.baseRef !== undefined) {
      const ref = (patch.baseRef ?? '').trim();
      repo.baseRef = ref === '' ? null : ref;
    }
    if (patch.branchPrefix !== undefined) repo.branchPrefix = patch.branchPrefix;
    return this.repositoriesChanged(repo.boardId);
  }

  async boardRepositoryRemove(req: BoardRepositoryRemoveRequest): Promise<Board> {
    const repo = this.requireRepository(req.repositoryId);
    this.repositories.delete(repo.id);
    this.renumberRepositories(repo.boardId);
    for (const [cardId, ids] of this.selections) {
      this.selections.set(
        cardId,
        ids.filter((id) => id !== repo.id),
      );
    }
    // A card that has a session keeps what it launched with; only the link goes (rule 18).
    for (const card of this.cards.values()) {
      for (const dir of card.directories) {
        if (dir.boardRepositoryId === repo.id) dir.boardRepositoryId = null;
      }
    }
    return this.repositoriesChanged(repo.boardId);
  }

  async boardRepositoryReorder(req: BoardRepositoryReorderRequest): Promise<Board> {
    const repo = this.requireRepository(req.repositoryId);
    if (!Number.isInteger(req.toIndex) || req.toIndex < 0) invalid('toIndex', 'negative');
    const list = this.reposOf(repo.boardId).filter((r) => r.id !== repo.id);
    list.splice(Math.min(req.toIndex, list.length), 0, repo);
    list.forEach((r, i) => {
      r.position = i;
    });
    return this.repositoriesChanged(repo.boardId);
  }

  async boardRepositorySetPrimary(req: BoardRepositorySetPrimaryRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    if (req.repositoryId !== null) {
      const repo = this.requireRepository(req.repositoryId);
      if (repo.boardId !== board.id) fail('notFound', 'The repository is not in the space');
    }
    for (const r of this.reposOf(board.id)) r.primary = r.id === req.repositoryId;
    return this.repositoriesChanged(board.id);
  }

  async boardRename(req: BoardRenameRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    board.name = cleanName(req.name, 200);
    board.updatedAt = this.now();
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  async boardReorder(req: BoardReorderRequest): Promise<Board[]> {
    const board = this.requireActiveBoard(req.boardId);
    if (!Number.isInteger(req.toIndex) || req.toIndex < 0) invalid('toIndex', 'negative');
    const list = this.activeBoards().filter((b) => b.id !== board.id);
    list.splice(Math.min(req.toIndex, list.length), 0, board);
    list.forEach((b, i) => {
      b.position = i;
    });
    this.changed([{ entity: 'board', ids: list.map((b) => b.id), op: 'upsert' }]);
    return list.map((b) => this.boardOut(b));
  }

  async boardArchive(req: BoardArchiveRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    const live = [...this.cards.values()].some(
      (c) => c.boardId === board.id && c.archivedAt === null && isLive(c.status.state),
    );
    if (live) fail('sessionActive', 'A card in the space has a live process');
    for (const c of this.cards.values()) if (c.boardId === board.id) this.closeShellOf(c.id);
    const now = this.now();
    board.archivedAt = now;
    board.updatedAt = now;
    this.activeBoards().forEach((b, i) => {
      b.position = i;
    });
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  async boardUnarchive(req: BoardUnarchiveRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    board.archivedAt = null;
    board.position = this.activeBoards().length - 1;
    board.updatedAt = this.now();
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  // ---------------------------------------------------------------- 4.4 cards

  async cardGet(req: CardGetRequest): Promise<CardDetail> {
    return this.detail(this.requireCard(req.cardId));
  }

  async cardCreate(req: CardCreateRequest): Promise<CardDetail> {
    const board = this.requireActiveBoard(req.boardId);
    const title = cleanName(req.title, 200, 'title');
    const agent = req.agent ?? this.settings.defaultAgent;
    if (agent === 'generic' && (!req.genericCommand || req.genericCommand.length === 0)) {
      invalid('genericCommand', 'required');
    }
    if (req.directories !== undefined && req.repositoryIds !== undefined) {
      invalid('repositoryIds', 'withDirectories');
    }
    const boardRepos = this.reposOf(board.id);
    const repositoryIds =
      req.repositoryIds ??
      (boardRepos.find((r) => r.primary) ? [boardRepos.find((r) => r.primary)?.id ?? ''] : []);
    for (const id of repositoryIds) {
      if (!boardRepos.some((r) => r.id === id)) fail('notFound', 'Repository not in the space');
    }
    if (req.remoteControl === true && !this.agentSupportsRemote(agent)) {
      invalid('remoteControl', 'notSupported');
    }
    const remoteControl =
      this.agentSupportsRemote(agent) && (req.remoteControl ?? this.settings.defaultRemoteControl);
    const directories = req.directories ?? [];
    this.validateDirectories(directories);
    const tagIds = req.tagIds ?? [];
    if (req.color !== undefined && !COLOR_RE.test(req.color)) invalid('color', 'format');
    const card = this.buildCard({
      boardId: board.id,
      title,
      model: req.model,
      permissionMode: req.permissionMode,
      draftPrompt: req.draftPrompt ?? '',
      tagIds: tagIds.filter((t) => this.tags.has(t)),
      directories,
      repositoryIds,
      usesBoardRepositories: req.directories === undefined,
      agent,
      remoteControl,
      genericCommand: agent === 'generic' ? (req.genericCommand ?? null) : null,
      color: req.color ?? null,
    });
    this.cards.set(card.id, card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.detail(card);
  }

  async cardUpdate(req: CardUpdateRequest): Promise<CardDetail> {
    const card = this.requireCard(req.cardId);
    const patch = req.patch;
    const live = isLive(card.status.state);
    if (patch.title !== undefined) cleanName(patch.title, 200, 'title');
    if (patch.draftPrompt !== undefined) {
      const state = card.status.state;
      const editable =
        state === 'draft' ||
        ((state === 'ended' || state === 'stopped' || state === 'failed') && card.restartable);
      if (!editable) fail('invalidState', 'The draft prompt cannot be edited now');
    }
    if (patch.agent !== undefined && card.hasSession) fail('invalidState', 'The agent is locked');
    if (patch.genericCommand !== undefined && card.hasSession)
      fail('invalidState', 'The command is locked');
    if ((patch.model !== undefined || patch.permissionMode !== undefined) && live) {
      fail('sessionActive', 'The session is live');
    }
    const agent = patch.agent ?? card.agent;
    const command = patch.genericCommand === undefined ? card.genericCommand : patch.genericCommand;
    if (agent === 'generic' && (command === null || command.length === 0)) {
      invalid('genericCommand', 'required');
    }
    if (patch.remoteControl === true && !this.agentSupportsRemote(agent)) {
      invalid('remoteControl', 'notSupported');
    }
    if (patch.title !== undefined) card.title = patch.title.trim();
    if (patch.draftPrompt !== undefined) card.draftPrompt = patch.draftPrompt;
    if (patch.agent !== undefined) card.agent = patch.agent;
    if (patch.genericCommand !== undefined) card.genericCommand = patch.genericCommand;
    if (patch.model !== undefined) card.model = patch.model;
    if (patch.permissionMode !== undefined) card.permissionMode = patch.permissionMode;
    if (card.agent !== 'generic') card.genericCommand = null;
    if (!this.agentSupportsRemote(card.agent) && card.remoteControl.requested) {
      this.setRemoteControl(card, { requested: false, pending: null });
    }
    if (patch.remoteControl !== undefined && patch.remoteControl !== card.remoteControl.requested) {
      const rc = card.remoteControl;
      const on = patch.remoteControl;
      let pending: RemoteControlStatus['pending'] = null;
      if (live && this.runs.has(card.id)) {
        if (on && !rc.active) pending = 'connect';
        else if (!on && rc.active) pending = 'openPanel';
      }
      this.setRemoteControl(card, { requested: on, pending });
      this.typePendingRemoteControl(card);
    }
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.detail(card);
  }

  async cardSetRepositories(req: CardSetRepositoriesRequest): Promise<CardDetail> {
    const card = this.requireCard(req.cardId);
    if (card.hasSession) fail('invalidState', 'Directories are locked once the card has a session');
    const boardRepos = this.reposOf(card.boardId);
    for (const id of req.repositoryIds) {
      if (!boardRepos.some((r) => r.id === id)) fail('notFound', 'Repository not in the space');
    }
    card.usesBoardRepositories = true;
    this.storedDirectories.delete(card.id);
    this.selections.set(card.id, [...new Set(req.repositoryIds)]);
    this.syncFollowing(card);
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.detail(card);
  }

  async cardSetDirectories(req: CardSetDirectoriesRequest): Promise<CardDetail> {
    const card = this.requireCard(req.cardId);
    if (card.hasSession) fail('invalidState', 'Directories are locked once the card has a session');
    this.validateDirectories(req.directories);
    card.usesBoardRepositories = false;
    this.selections.delete(card.id);
    this.applyDirectories(card, req.directories);
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.detail(card);
  }

  async cardMove(req: CardMoveRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    if (card.archivedAt !== null) fail('notFound', 'Card is archived');
    const board = this.requireActiveBoard(req.toBoardId);
    if (board.id === card.boardId) return this.summary(card);
    const issue = card.issue;
    if (issue !== null && this.issueOnBoard(board.id, issue.repo, issue.number)) {
      invalid('toBoardId', 'issueAlreadyOnBoard');
    }
    card.boardId = board.id;
    if (card.usesBoardRepositories && !card.hasSession) {
      // commands.md 4.4: the selection becomes the new board's primary repository, if any.
      const primary = this.reposOf(board.id).find((r) => r.primary);
      this.selections.set(card.id, primary ? [primary.id] : []);
      this.storedDirectories.delete(card.id);
      this.syncFollowing(card);
    }
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async cardArchive(req: CardArchiveRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    if (isLive(card.status.state)) fail('sessionActive', 'The card has a live process');
    this.closeShellOf(card.id);
    card.archivedAt = this.now();
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async cardsArchive(req: CardsArchiveRequest): Promise<CardSummary[]> {
    if (req.cardIds.length === 0 || req.cardIds.length > 1_000) invalid('cardIds', 'count');
    const cards = this.ordered(new Set(req.cardIds.map((id) => this.requireCard(id))));
    if (cards.some((c) => isLive(c.status.state))) {
      fail('sessionActive', 'A card has a live process');
    }
    const boards = new Set<BoardId>();
    for (const card of cards) {
      if (card.archivedAt !== null) continue;
      this.closeShellOf(card.id);
      card.archivedAt = this.now();
      this.touch(card);
      boards.add(card.boardId);
    }
    this.changed([
      { entity: 'card', ids: cards.map((c) => c.id), op: 'upsert' },
      { entity: 'board', ids: [...boards], op: 'upsert' },
    ]);
    return cards.map((c) => this.summary(c));
  }

  async cardUnarchive(req: CardUnarchiveRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    if (this.requireBoard(card.boardId).archivedAt !== null)
      fail('invalidState', "The card's space is archived; restore the space first");
    card.archivedAt = null;
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async cardDelete(req: CardDeleteRequest): Promise<void> {
    const card = this.requireCard(req.cardId);
    if (isLive(card.status.state)) fail('sessionActive', 'The card has a live process');
    if (card.hasSession && !req.confirmed)
      confirmation('deleteCardWithSession', { cardIds: [card.id] });
    this.closeShellOf(card.id);
    for (const a of card.attachments) this.previews.delete(a.id);
    for (const note of [...this.notes.values()]) {
      if (note.cardId === card.id) this.notes.delete(note.id);
    }
    this.cards.delete(card.id);
    this.selections.delete(card.id);
    this.storedDirectories.delete(card.id);
    this.sessions.delete(card.id);
    this.metadata.delete(card.id);
    for (const w of this.worktrees.values()) {
      if (w.info.createdByCardId === card.id) w.info.createdByCardId = null;
    }
    this.changed([{ entity: 'card', ids: [card.id], op: 'delete' }]);
  }

  async cardSetTags(req: CardSetTagsRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    card.tagIds = [...new Set(req.tagIds)].filter((t) => this.tags.has(t));
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async cardSetColor(req: CardSetColorRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    if (req.color !== null && !COLOR_RE.test(req.color)) invalid('color', 'format');
    card.color = req.color;
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async cardSetFlag(req: CardSetFlagRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    const message = (req.message ?? '').trim();
    if ([...message].length > 200) invalid('message', 'tooLong');
    if (req.flagged) {
      card.flagged = true;
      card.flagMessage = message === '' ? null : message;
    } else {
      card.flagged = false;
      card.flagMessage = null;
    }
    this.touch(card);
    const changes: DataChange[] = [{ entity: 'card', ids: [card.id], op: 'upsert' }];
    if (req.flagged && message !== '') {
      this.flagMessages = [message, ...this.flagMessages.filter((m) => m !== message)].slice(0, 10);
      changes.push({ entity: 'flagMessages', ids: [], op: 'upsert' });
    }
    this.changed(changes);
    return this.summary(card);
  }

  async cardSetFavourite(req: CardSetFavouriteRequest): Promise<CardSummary> {
    const card = this.requireCard(req.cardId);
    card.favourite = req.favourite;
    this.touch(card);
    this.changed([{ entity: 'card', ids: [card.id], op: 'upsert' }]);
    return this.summary(card);
  }

  async flagMessagesList(): Promise<string[]> {
    return [...this.flagMessages];
  }

  async flagMessageRemove(req: FlagMessageRemoveRequest): Promise<string[]> {
    const message = req.message.trim();
    if (this.flagMessages.includes(message)) {
      this.flagMessages = this.flagMessages.filter((m) => m !== message);
      this.changed([{ entity: 'flagMessages', ids: [], op: 'upsert' }]);
    }
    return [...this.flagMessages];
  }

  async cardsSearch(req: CardsSearchRequest): Promise<CardSummary[]> {
    checkFilter(req.filter);
    const now = this.now();
    return [...this.cards.values()]
      .filter((c) => {
        const board = this.boards.get(c.boardId);
        return matchesFilter(c, board?.archivedAt != null, req.filter, now);
      })
      .sort(cardOrderCompare)
      .map((c) => this.summary(c));
  }

  // ---------------------------------------------------------------- 4.5 tags

  async tagsList(): Promise<Tag[]> {
    return [...this.tags.values()]
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((t) => ({ ...t }));
  }

  private checkTagName(name: string, exceptId?: string): string {
    const trimmed = cleanName(name, 50);
    const lower = trimmed.toLowerCase();
    for (const t of this.tags.values()) {
      if (t.id !== exceptId && t.name.toLowerCase() === lower) invalid('name', 'duplicate');
    }
    return trimmed;
  }

  async tagCreate(req: TagCreateRequest): Promise<Tag> {
    const name = this.checkTagName(req.name);
    if (!COLOR_RE.test(req.color)) invalid('color', 'format');
    const tag: Tag = { id: this.newId(), name, color: req.color };
    this.tags.set(tag.id, tag);
    this.changed([{ entity: 'tag', ids: [tag.id], op: 'upsert' }]);
    return { ...tag };
  }

  async tagUpdate(req: TagUpdateRequest): Promise<Tag> {
    const tag = this.tags.get(req.tagId);
    if (!tag) fail('notFound', 'Tag not found');
    const name = req.name === undefined ? tag.name : this.checkTagName(req.name, tag.id);
    if (req.color !== undefined && !COLOR_RE.test(req.color)) invalid('color', 'format');
    tag.name = name;
    if (req.color !== undefined) tag.color = req.color;
    this.changed([{ entity: 'tag', ids: [tag.id], op: 'upsert' }]);
    return { ...tag };
  }

  async tagDelete(req: TagDeleteRequest): Promise<void> {
    if (!this.tags.delete(req.tagId)) fail('notFound', 'Tag not found');
    const touched: string[] = [];
    for (const card of this.cards.values()) {
      if (card.tagIds.includes(req.tagId)) {
        card.tagIds = card.tagIds.filter((t) => t !== req.tagId);
        touched.push(card.id);
      }
    }
    this.changed([
      { entity: 'tag', ids: [req.tagId], op: 'delete' },
      ...(touched.length > 0
        ? [{ entity: 'card' as const, ids: touched, op: 'upsert' as const }]
        : []),
    ]);
  }

  // ---------------------------------------------------------------- 4.6 views

  private viewFilterCards(filter: View['filter'], boardIds?: BoardId[]): CardSummary[] {
    const now = this.now();
    const narrowed: View['filter'] =
      boardIds && boardIds.length > 0 ? { ...filter, boardIds } : filter;
    return [...this.cards.values()]
      .filter((c) =>
        matchesFilter(c, this.boards.get(c.boardId)?.archivedAt != null, narrowed, now),
      )
      .sort(cardOrderCompare)
      .map((c) => this.summary(c));
  }

  private viewOut(id: ViewId): View {
    const builtin = BUILTIN_FILTERS[id];
    if (!builtin) fail('notFound', 'View not found');
    // Counts ignore Settings.viewSpaceFilter (commands.md 4.6).
    const count = this.viewFilterCards(builtin.filter).length;
    return {
      id,
      name: builtin.name,
      filter: clone(builtin.filter),
      position: builtin.position,
      count,
      highlight: id === 'builtin:needsMe' && count > 0,
    };
  }

  async viewsList(): Promise<View[]> {
    return Object.entries(BUILTIN_FILTERS)
      .sort((a, b) => a[1].position - b[1].position)
      .map(([id]) => this.viewOut(id));
  }

  async viewCards(req: ViewCardsRequest): Promise<CardSummary[]> {
    const builtin = BUILTIN_FILTERS[req.viewId];
    if (!builtin) fail('notFound', 'View not found');
    if ((req.boardIds?.length ?? 0) > 1_000) invalid('boardIds', 'tooLong');
    return this.viewFilterCards(builtin.filter, req.boardIds);
  }

  // ---------------------------------------------------------------- 4.7 sessions

  async agentsList(): Promise<AgentInfo[]> {
    return clone(this.agents);
  }

  /** Test hook: the probe finds another version of an agent (an untested one, for the notice). */
  setAgentVersion(kind: AgentKind, version: string | null, versionTested: boolean): void {
    const agent = this.agents.find((a) => a.kind === kind);
    if (!agent) return;
    agent.version = version;
    agent.versionTested = versionTested;
  }

  private launch(
    card: CardDetail,
    cols: number,
    rows: number,
    fresh: boolean,
    prepared: PreparedInstructions | null,
  ): SessionStartResult {
    const now = this.now();
    if (prepared) {
      const kept = card.notices.filter((n) => n.kind !== 'instructionsStale');
      this.setNotices(card, [...kept, ...prepared.notices]);
    }
    let record = this.sessions.get(card.id)?.[0];
    if (fresh || !record) {
      record = {
        id: this.newId(),
        cardId: card.id,
        agent: card.agent,
        cliSessionId: card.agent === 'claudeCode' ? this.newId() : null,
        cliSessionConfirmedBy: null,
        claudeConfigDir: card.agent === 'claudeCode' ? this.resolveConfigDir(card) : null,
        createdAt: now,
        endedAt: null,
        launches: [],
      };
      const list = this.sessions.get(card.id) ?? [];
      list.unshift(record);
      this.sessions.set(card.id, list);
      card.sessionStartedAt = null;
    }
    record.endedAt = null;
    const launchId = this.newId();
    record.launches.push({
      id: launchId,
      kind: fresh ? 'fresh' : 'resume',
      spawnedAt: now,
      sessionStartAt: null,
      exitedAt: null,
      exit: null,
      degraded: false,
      cliVersion: '2.1.300',
      instructions: prepared?.record ?? null,
    });
    card.hasSession = true;
    card.sessionStartedAt = card.sessionStartedAt ?? now;
    const run: Run = {
      cardId: card.id,
      sessionId: record.id,
      launchId,
      step: 0,
      autoplay: true,
      holdForTrust: this.trustPrompt && fresh,
      timer: null,
      screen: SCRIPT_TEXT.banner() + (this.trustPrompt && fresh ? SCRIPT_TEXT.trustPrompt() : ''),
      cols,
      rows,
      stopping: false,
    };
    this.runs.set(card.id, run);
    this.launchedPrompts.set(card.id, card.draftPrompt);
    const exitCleared: Partial<SessionStatus> = {
      state: 'starting',
      exit: null,
      stuckReason: null,
      toolInFlight: null,
      stopRequestedBy: null,
    };
    this.setStatus(card, exitCleared, 'launched', 'app');
    // The mock's CLI connects Remote Control at once when it was requested at launch.
    this.setRemoteControl(card, { active: card.remoteControl.requested, pending: null });
    if (run.holdForTrust) {
      this.setNotices(card, [...card.notices, { kind: 'answerPromptInTerminal' }]);
      this.notify(card, 'answerPrompt');
    }
    this.recomputeShared();
    this.schedule(run);
    // No sy:data-changed: card state changes are announced by sy:card-status alone (events.md 3).
    const warnings = card.notices.filter(
      (n) =>
        n.kind === 'sharedWorkingDirectory' ||
        n.kind === 'cliVersionUntested' ||
        n.kind === 'instructionsStale',
    );
    return {
      sessionId: record.id,
      launchId,
      status: clone(card.status),
      warnings: clone(warnings),
    };
  }

  private checkLaunchable(card: CardDetail): void {
    this.syncFollowing(card);
    if (card.agent === 'generic' && (!card.genericCommand || card.genericCommand.length === 0)) {
      invalid('genericCommand', 'required');
    }
    if (!card.directories.some((d) => d.role === 'primary'))
      invalid('directories', 'noPrimaryDirectory');
    for (const dir of card.directories) {
      if (!this.inspect(dir.path).exists) fail('directoryNotFound', 'Directory not found');
    }
    if (card.draftPrompt.length > PROMPT_LIMIT) {
      throw makeError('promptTooLong', 'The prompt is too long', {
        kind: 'limit',
        limit: PROMPT_LIMIT,
        actual: card.draftPrompt.length,
      });
    }
  }

  /** commands.md 4.14, step 1: a recorded or resolved profile directory must still exist. */
  private checkProfileDirectory(card: CardDetail, recorded: string | null): void {
    if (card.agent !== 'claudeCode') return;
    const dir = recorded ?? this.resolveConfigDir(card);
    if (dir !== null && !this.inspect(dir).exists) {
      const profile = [...this.claudeProfiles.values()].find((p) => p.configDir === dir);
      fail(
        'directoryNotFound',
        `The Claude profile directory of ${profile?.name ?? dir} is missing`,
      );
    }
  }

  async sessionStart(req: SessionStartRequest): Promise<SessionStartResult> {
    const card = this.requireCard(req.cardId);
    const state = card.status.state;
    if (
      state !== 'draft' &&
      !(card.restartable && (state === 'ended' || state === 'stopped' || state === 'failed'))
    ) {
      fail('invalidState', 'The card cannot be started now');
    }
    this.checkLaunchable(card);
    this.checkProfileDirectory(card, null);
    this.storeFollowingDirectories(card);
    const prepared = this.prepareInstructions(card);
    this.ensureWorktrees(card);
    return this.launch(card, req.cols, req.rows, true, prepared);
  }

  async sessionResume(req: SessionResumeRequest): Promise<SessionStartResult> {
    const card = this.requireCard(req.cardId);
    const state = card.status.state;
    if (state !== 'ended' && state !== 'stopped' && state !== 'failed')
      fail('invalidState', 'The card is not ended, stopped or failed');
    if (!card.resumable) fail('notResumable', 'The card is not resumable');
    for (const dir of card.directories) {
      if (!this.inspect(dir.path).exists) fail('directoryNotFound', 'Directory not found');
    }
    const recorded = this.sessions.get(card.id)?.[0]?.claudeConfigDir ?? null;
    if (recorded !== null) this.checkProfileDirectory(card, recorded);
    const prepared = this.prepareInstructions(card);
    return this.launch(card, req.cols, req.rows, false, prepared);
  }

  async sessionStop(req: SessionStopRequest): Promise<void> {
    const card = this.requireCard(req.cardId);
    const run = this.runs.get(card.id);
    if (!run) fail('sessionNotLive', 'No live session');
    if (run.stopping) return;
    // commands.md 4.7: resolves once the stop signal is sent. The process ends afterwards, and
    // the final state arrives as sy:card-status.
    run.stopping = true;
    if (run.timer !== null) clearTimeout(run.timer);
    run.timer = null;
    this.setStatus(card, { stopRequestedBy: 'user' }, 'stopRequested', 'app');
    setTimeout(() => {
      if (this.runs.get(card.id) !== run) return;
      this.output(run, SCRIPT_TEXT.stopRequested());
      this.finish(
        card,
        run,
        {
          code: null,
          signal: 15,
          stopRequestedBy: 'user',
          sessionEndReason: null,
          reachedSessionStart: true,
          at: this.now(),
        },
        'processExited',
      );
    }, this.stopDelayMs);
  }

  async sessionWrite(req: SessionWriteRequest): Promise<void> {
    const run = this.runs.get(req.cardId);
    const card = this.cards.get(req.cardId);
    if (!run || !card) {
      this.requireCard(req.cardId);
      fail('sessionNotLive', 'No live session');
    }
    let text: string;
    try {
      text = base64ToText(req.data);
    } catch {
      invalid('data', 'base64');
    }
    const enter = text.includes('\r') || text.includes('\n');
    this.output(run, text.replace(/\r/g, '\r\n'));
    if (run.holdForTrust && enter && this.trustDefaultExits && !text.includes('\x1b[B')) {
      this.setNotices(
        card,
        card.notices.filter((n) => n.kind !== 'answerPromptInTerminal'),
      );
      this.finish(
        card,
        run,
        {
          code: 1,
          signal: null,
          stopRequestedBy: null,
          sessionEndReason: null,
          reachedSessionStart: false,
          at: this.now(),
        },
        'processExited',
      );
    } else if (run.holdForTrust && enter) {
      run.holdForTrust = false;
      run.autoplay = true;
      this.setNotices(
        card,
        card.notices.filter((n) => n.kind !== 'answerPromptInTerminal'),
      );
      this.schedule(run);
    } else if (card.status.state === 'needsPermission' && enter) {
      run.autoplay = true;
      this.runStep(run);
    } else if (card.status.state === 'waitingForMe' && enter) {
      this.setStatus(card, { state: 'running' }, 'promptSubmitted', 'hook');
      run.autoplay = true;
      this.schedule(run);
    }
  }

  async sessionResize(req: SessionResizeRequest): Promise<void> {
    const run = this.runs.get(req.cardId);
    if (!run) {
      this.requireCard(req.cardId);
      fail('sessionNotLive', 'No live session');
    }
    for (const [field, value] of [
      ['cols', req.cols],
      ['rows', req.rows],
    ] as const) {
      if (!Number.isInteger(value) || value < 1 || value > 1000) invalid(field, 'range');
    }
    run.cols = req.cols;
    run.rows = req.rows;
    for (const att of this.attachments.values()) {
      if (att.cardId !== req.cardId) continue;
      att.seq += 1;
      att.send({ kind: 'resized', seq: att.seq, cols: req.cols, rows: req.rows });
    }
  }

  async sessionMetadata(req: SessionMetadataRequest): Promise<SessionMetadata | null> {
    this.requireCard(req.cardId);
    const meta = this.metadata.get(req.cardId);
    return meta ? clone(meta) : null;
  }

  async sessionHistory(req: SessionHistoryRequest): Promise<SessionRecord[]> {
    this.requireCard(req.cardId);
    return clone(this.sessions.get(req.cardId) ?? []);
  }

  // ---------------------------------------------------------------- 4.8 terminal

  async terminalAttach(
    req: TerminalAttachRequest,
    onFrame: (frame: TerminalFrame) => void,
  ): Promise<TerminalAttachResult> {
    const run = this.runs.get(req.cardId);
    if (!run) {
      this.requireCard(req.cardId);
      fail('sessionNotLive', 'No live session');
    }
    for (const old of [...this.attachments.values()]) {
      if (old.cardId !== req.cardId) continue;
      old.seq += 1;
      old.send({ kind: 'detached', seq: old.seq, reason: 'replaced' });
      this.attachments.delete(old.id);
    }
    run.cols = req.cols;
    run.rows = req.rows;
    const att: Attachment = {
      id: this.newId(),
      cardId: req.cardId,
      seq: 0,
      send: onFrame,
      sentBytes: 0,
      ackedSeq: 0,
    };
    this.attachments.set(att.id, att);
    // As in the real core, the snapshot is the first frame and may arrive before the
    // promise resolves: it is delivered synchronously here.
    att.seq += 1;
    att.send({
      kind: 'snapshot',
      seq: att.seq,
      cols: req.cols,
      rows: req.rows,
      data: textToBase64(run.screen),
    });
    return { attachmentId: att.id, launchId: run.launchId };
  }

  async terminalDetach(req: TerminalDetachRequest): Promise<void> {
    const att = this.attachments.get(req.attachmentId);
    if (!att) return;
    this.attachments.delete(att.id);
    att.seq += 1;
    att.send({ kind: 'detached', seq: att.seq, reason: 'requested' });
  }

  async terminalAck(req: TerminalAckRequest): Promise<void> {
    const att = this.attachments.get(req.attachmentId);
    if (!att) fail('notFound', 'Attachment not found');
    att.ackedSeq = Math.max(att.ackedSeq, req.seq);
  }

  /** Test hook: the last acknowledged frame seq of an attachment, or null if it is gone. */
  ackedSeq(attachmentId: string): number | null {
    return (
      this.attachments.get(attachmentId)?.ackedSeq ??
      this.shellAttachments.get(attachmentId)?.ackedSeq ??
      null
    );
  }

  // ---------------------------------------------------------------- 4.20 shells

  private busyShells(): CardId[] {
    return [...this.shells.values()].filter((s) => s.busy).map((s) => s.info.cardId);
  }

  private requireShell(cardId: CardId): ShellRun {
    const shell = this.shells.get(cardId);
    if (!shell) fail('notFound', 'No shell is running for the card');
    return shell;
  }

  private shellOutput(shell: ShellRun, text: string): void {
    shell.screen += text;
    for (const att of this.shellAttachments.values()) {
      if (att.cardId !== shell.info.cardId) continue;
      att.seq += 1;
      att.send({ kind: 'output', seq: att.seq, data: textToBase64(text) });
    }
  }

  /** Ends a shell: `exited` to its view, then sy:shell with null (commands.md 4.20, Ending). */
  private endShell(cardId: CardId, how: { code: number | null; signal: number | null }): void {
    const shell = this.shells.get(cardId);
    if (!shell) return;
    this.shells.delete(cardId);
    const exit = {
      code: how.code,
      signal: how.signal,
      stopRequestedBy: null,
      sessionEndReason: null,
      reachedSessionStart: true,
      at: this.now(),
    };
    for (const att of [...this.shellAttachments.values()]) {
      if (att.cardId !== cardId) continue;
      att.seq += 1;
      att.send({ kind: 'exited', seq: att.seq, exit: clone(exit) });
      this.shellAttachments.delete(att.id);
    }
    this.emit('sy:shell', { cardId, shell: null });
  }

  /** The core closes a shell without asking: archive, delete, worktree removal. */
  private closeShellOf(cardId: CardId): void {
    this.endShell(cardId, { code: null, signal: 1 });
  }

  /** Test hook: the shell ends by itself, as after `exit`. */
  exitShell(cardId: CardId, code = 0): void {
    this.requireShell(cardId);
    this.endShell(cardId, { code, signal: null });
  }

  /** Test hook: a command is running in the shell (or ends). `sleep` in the fake prompt does it. */
  setShellBusy(cardId: CardId, busy: boolean): void {
    this.requireShell(cardId).busy = busy;
  }

  async shellsList(): Promise<ShellInfo[]> {
    return [...this.shells.values()]
      .map((s) => clone(s.info))
      .sort((a, b) => a.startedAt - b.startedAt);
  }

  async shellOpen(req: ShellOpenRequest): Promise<ShellInfo> {
    const card = this.requireCard(req.cardId);
    if (card.archivedAt !== null) fail('notFound', 'The card is archived');
    for (const [field, value] of [
      ['cols', req.cols],
      ['rows', req.rows],
    ] as const) {
      if (!Number.isInteger(value) || value < 1 || value > 1000) invalid(field, 'range');
    }
    const running = this.shells.get(card.id);
    if (running) return clone(running.info);
    // The active states of commands.md 4.20: Working and Needs me, `failed` included.
    if (!isLive(card.status.state) && card.status.state !== 'failed') {
      fail('invalidState', 'The card is not in an active state');
    }
    if (!card.directories.some((d) => d.role === 'primary')) {
      invalid('directories', 'noPrimaryDirectory');
    }
    const cwd = this.primaryFolder(card);
    if (cwd === null) fail('pathMissing', "The card's directory does not exist");
    const info: ShellInfo = { cardId: card.id, cwd, program: 'sh', startedAt: this.now() };
    this.shells.set(card.id, {
      info,
      screen: '$ ',
      line: '',
      busy: false,
      cols: req.cols,
      rows: req.rows,
    });
    this.emit('sy:shell', { cardId: card.id, shell: clone(info) });
    return clone(info);
  }

  async shellAttach(
    req: ShellAttachRequest,
    onFrame: (frame: TerminalFrame) => void,
  ): Promise<ShellAttachResult> {
    const shell = this.requireShell(req.cardId);
    for (const old of [...this.shellAttachments.values()]) {
      if (old.cardId !== req.cardId) continue;
      old.seq += 1;
      old.send({ kind: 'detached', seq: old.seq, reason: 'replaced' });
      this.shellAttachments.delete(old.id);
    }
    shell.cols = req.cols;
    shell.rows = req.rows;
    const att: Attachment = {
      id: this.newId(),
      cardId: req.cardId,
      seq: 1,
      send: onFrame,
      sentBytes: 0,
      ackedSeq: 0,
    };
    this.shellAttachments.set(att.id, att);
    // The snapshot is the first frame, delivered before the promise resolves (events.md 4).
    att.send({
      kind: 'snapshot',
      seq: 1,
      cols: req.cols,
      rows: req.rows,
      data: textToBase64(shell.screen),
    });
    return { attachmentId: att.id };
  }

  async shellDetach(req: ShellDetachRequest): Promise<void> {
    const att = this.shellAttachments.get(req.attachmentId);
    if (!att) return;
    this.shellAttachments.delete(att.id);
    att.seq += 1;
    att.send({ kind: 'detached', seq: att.seq, reason: 'requested' });
  }

  async shellAck(req: ShellAckRequest): Promise<void> {
    const att = this.shellAttachments.get(req.attachmentId);
    if (!att) fail('notFound', 'Attachment not found');
    att.ackedSeq = Math.max(att.ackedSeq, req.seq);
  }

  /**
   * The fake prompt: typed characters are echoed, Enter runs the line. `exit` ends the shell,
   * `sleep ...` keeps a command running (busy) until Ctrl-C, anything else prints nothing.
   */
  async shellWrite(req: ShellWriteRequest): Promise<void> {
    const shell = this.requireShell(req.cardId);
    let text: string;
    try {
      text = base64ToText(req.data);
    } catch {
      invalid('data', 'base64');
    }
    for (const ch of text) {
      if (!this.shells.has(req.cardId)) return;
      if (ch === '\x03') {
        shell.line = '';
        shell.busy = false;
        this.shellOutput(shell, '^C\r\n$ ');
      } else if (shell.busy) {
        continue;
      } else if (ch === '\r' || ch === '\n') {
        const line = shell.line.trim();
        shell.line = '';
        if (line === 'exit') {
          this.shellOutput(shell, '\r\n');
          this.endShell(req.cardId, { code: 0, signal: null });
        } else if (line.startsWith('sleep')) {
          shell.busy = true;
          this.shellOutput(shell, '\r\n');
        } else {
          this.shellOutput(shell, '\r\n$ ');
        }
      } else if (ch === '\x7f') {
        if (shell.line.length > 0) {
          shell.line = shell.line.slice(0, -1);
          this.shellOutput(shell, '\b \b');
        }
      } else if (ch >= ' ') {
        shell.line += ch;
        this.shellOutput(shell, ch);
      }
    }
  }

  async shellResize(req: ShellResizeRequest): Promise<void> {
    const shell = this.requireShell(req.cardId);
    for (const [field, value] of [
      ['cols', req.cols],
      ['rows', req.rows],
    ] as const) {
      if (!Number.isInteger(value) || value < 1 || value > 1000) invalid(field, 'range');
    }
    shell.cols = req.cols;
    shell.rows = req.rows;
    for (const att of this.shellAttachments.values()) {
      if (att.cardId !== req.cardId) continue;
      att.seq += 1;
      att.send({ kind: 'resized', seq: att.seq, cols: req.cols, rows: req.rows });
    }
  }

  async shellClose(req: ShellCloseRequest): Promise<void> {
    const shell = this.shells.get(req.cardId);
    if (!shell) return;
    if (shell.busy && !req.confirmed) confirmation('closeBusyShell', { cardIds: [req.cardId] });
    this.endShell(req.cardId, { code: null, signal: 1 });
  }

  // ---------------------------------------------------------------- 4.9 worktrees

  async directoryInspect(req: DirectoryInspectRequest): Promise<DirectoryInfo> {
    return this.inspect(req.path);
  }

  async worktreeList(req: WorktreeListRequest): Promise<WorktreeInfo[]> {
    if (req.cardId !== undefined) this.requireCard(req.cardId);
    return [...this.worktrees.values()]
      .map((w) => w.info)
      .filter((w) => req.includeRemoved === true || w.removedAt === null)
      .filter((w) => req.repoPath === undefined || w.repoPath === req.repoPath)
      .filter((w) => req.cardId === undefined || w.createdByCardId === req.cardId)
      .map((w) => clone(w));
  }

  private requireWorktree(id: WorktreeId): WorktreeRecord {
    const w = this.worktrees.get(id);
    if (!w) fail('notFound', 'Worktree not found');
    return w;
  }

  async worktreeStatus(req: WorktreeStatusRequest): Promise<WorktreeStatus> {
    const w = this.requireWorktree(req.worktreeId);
    return {
      worktreeId: w.info.id,
      exists: w.info.removedAt === null,
      dirty: w.changedFiles > 0,
      changedFiles: w.changedFiles,
      branch: w.info.branch,
    };
  }

  async worktreeCreate(req: WorktreeCreateRequest): Promise<CardDirectory> {
    const card = this.requireCard(req.cardId);
    const dir = card.directories.find((d) => d.id === req.directoryId);
    if (!dir) fail('notFound', 'Directory not found');
    if (dir.mode !== 'newWorktree') invalid('directoryId', 'notNewWorktree');
    if (dir.worktree !== null && dir.worktree.removedAt === null)
      invalid('directoryId', 'worktreeExists');
    this.createWorktreeFor(card, dir, req.recreateBranch === true);
    this.refreshFlags(card);
    this.touch(card);
    this.changed([
      { entity: 'worktree', ids: [dir.worktree?.id ?? ''], op: 'upsert' },
      { entity: 'card', ids: [card.id], op: 'upsert' },
    ]);
    return clone(dir);
  }

  /** The primary directory's folder on disk, or null when it is missing (the mock has no disk). */
  private primaryFolder(card: CardDetail): string | null {
    const primary = card.directories.find((d) => d.role === 'primary');
    if (primary?.mode === 'inPlace') return primary.path;
    if (primary?.worktree && primary.worktree.removedAt === null && primary.worktree.exists) {
      return primary.worktree.path;
    }
    return null;
  }

  /**
   * card_open_terminal (commands.md 4.9): the primary directory, once it exists. The mock has no
   * file system: an in-place directory always exists, a worktree while it is not removed.
   */
  async cardOpenTerminal(req: CardOpenTerminalRequest): Promise<void> {
    const card = this.requireCard(req.cardId);
    const path = this.primaryFolder(card);
    if (path === null) fail('pathMissing', "The card's directory does not exist");
    if (this.terminalOpenFails) fail('openFailed', 'The terminal could not be opened');
    this.openedTerminals.push({ app: this.settings.terminalApp ?? 'Terminal', path });
  }

  async worktreeRemove(req: WorktreeRemoveRequest): Promise<void> {
    const w = this.requireWorktree(req.worktreeId);
    if (w.info.removedAt !== null) return;
    const inUse = [...this.cards.values()].some(
      (c) =>
        isLive(c.status.state) &&
        c.directories.some((d) => d.worktree?.id === w.info.id && d.worktree.removedAt === null),
    );
    if (inUse) fail('worktreeInUse', 'A card using this worktree has a live process');
    const dirty = w.changedFiles > 0;
    const now = this.now();
    const presented = req.confirmation;
    let stored = presented ? this.tokens.get(presented.token) : undefined;
    if (
      !presented ||
      !stored ||
      stored.worktreeId !== w.info.id ||
      stored.kind !== presented.kind ||
      stored.expires < now
    ) {
      stored = undefined;
    }
    if (presented) this.tokens.delete(presented.token); // single use, consumed at step 4
    const issue = (kind: 'removeWorktree' | 'removeDirtyWorktree'): never => {
      const token = this.randomToken();
      this.tokens.set(token, { worktreeId: w.info.id, kind, expires: now + 5 * 60_000 });
      return confirmation(kind, { changedFiles: w.changedFiles, worktreePath: w.info.path, token });
    };
    if (!stored) return issue('removeWorktree');
    if (stored.kind === 'removeWorktree' && dirty) return issue('removeDirtyWorktree');
    this.markRemoved(w, now);
    this.changed([{ entity: 'worktree', ids: [w.info.id], op: 'upsert' }]);
  }

  private markRemoved(w: WorktreeRecord, now: number): void {
    // A shell that started in the worktree ends first (commands.md 4.20).
    for (const [cardId, shell] of [...this.shells]) {
      if (shell.info.cwd === w.info.path) this.closeShellOf(cardId);
    }
    w.info.removedAt = now;
    w.info.exists = false;
    if (w.info.branch.includes('gone')) this.deleteBranch(w.info.repoPath, w.info.branch);
    for (const card of this.cards.values()) {
      if (card.directories.some((d) => d.worktree?.id === w.info.id)) {
        this.refreshFlags(card);
        this.touch(card);
      }
    }
  }

  /**
   * worktrees_remove (commands.md 4.9): the worktrees of a card, of the cards in a column or of
   * every card on a board, behind two single-use tokens bound to the scope and the step.
   */
  async worktreesRemove(req: WorktreesRemoveRequest): Promise<WorktreesRemoveResult> {
    const scope: WorktreesScope = req.scope;
    let cards: CardDetail[];
    if (scope.kind === 'card') {
      cards = [this.requireCard(scope.cardId)];
      if (isLive(cards[0]?.status.state ?? 'draft')) {
        fail('sessionActive', 'The card has a live process');
      }
    } else if (scope.kind === 'cards') {
      if (scope.cardIds.length === 0 || scope.cardIds.length > 1_000) invalid('cardIds', 'count');
      cards = [...new Set(scope.cardIds)].map((id) => this.requireCard(id));
    } else {
      this.requireBoard(scope.boardId);
      cards = [...this.cards.values()].filter((c) => c.boardId === scope.boardId);
    }
    const live = (c: CardDetail) => isLive(c.status.state);
    const skipped = cards.filter(live).map((c) => c.id);
    const liveWorktrees = new Set<WorktreeId>();
    for (const c of this.cards.values()) {
      if (!live(c)) continue;
      for (const d of c.directories) if (d.worktree) liveWorktrees.add(d.worktree.id);
    }
    const items: WorktreeRemovalItem[] = [];
    const seen = new Set<WorktreeId>();
    for (const c of cards) {
      if (live(c)) continue;
      for (const d of c.directories) {
        const record = d.worktree ? this.worktrees.get(d.worktree.id) : undefined;
        if (!record || record.info.removedAt !== null || seen.has(record.info.id)) continue;
        if (liveWorktrees.has(record.info.id)) {
          if (!skipped.includes(c.id)) skipped.push(c.id);
          continue;
        }
        seen.add(record.info.id);
        items.push({
          worktreeId: record.info.id,
          cardId: c.id,
          path: record.info.path,
          branch: record.info.branch,
          dirty: record.changedFiles > 0,
          changedFiles: record.changedFiles,
        });
      }
    }
    const empty = (): WorktreesRemoveResult => ({
      removed: [],
      keptDirty: [],
      skippedCardIds: skipped,
      failed: [],
    });
    if (items.length === 0) return empty();

    const key = JSON.stringify(
      scope.kind === 'cards'
        ? { kind: 'cards', cardIds: [...new Set(scope.cardIds)].sort() }
        : scope,
    );
    const now = this.now();
    const presented = req.confirmation;
    const stored = presented ? this.bulkTokens.get(presented.token) : undefined;
    const valid =
      presented !== undefined &&
      stored !== undefined &&
      stored.scope === key &&
      stored.kind === presented.kind &&
      stored.expires >= now;
    if (presented) this.bulkTokens.delete(presented.token); // single use
    const issue = (
      kind: 'removeWorktrees' | 'removeDirtyWorktrees',
      listed: WorktreeRemovalItem[],
    ): never => {
      const token = this.randomToken();
      this.bulkTokens.set(token, {
        scope: key,
        kind,
        expires: now + 5 * 60_000,
        listed: listed.map((i) => i.worktreeId),
      });
      return confirmation(kind, {
        worktrees: listed,
        ...(skipped.length > 0 ? { cardIds: skipped } : {}),
        changedFiles: listed.reduce((n, i) => n + i.changedFiles, 0),
        token,
      });
    };
    const dirtyItems = items.filter((i) => i.dirty);
    if (!valid || !presented) return issue('removeWorktrees', items);
    const second = presented.kind === 'removeDirtyWorktrees';
    if (!second && dirtyItems.length > 0) return issue('removeDirtyWorktrees', dirtyItems);

    const result = empty();
    for (const item of items) {
      const record = this.worktrees.get(item.worktreeId);
      if (!record || record.info.removedAt !== null) continue;
      // Dirtiness is read again now: only a valid second step that listed it may force a dirty worktree.
      const forcible = second && req.keepDirty !== true && stored.listed.includes(item.worktreeId);
      if (record.changedFiles > 0 && !forcible) {
        result.keptDirty.push(item.worktreeId);
        continue;
      }
      const message = this.removalFailures.get(item.worktreeId);
      if (message !== undefined) {
        result.failed.push({ worktreeId: item.worktreeId, path: item.path, message });
        continue;
      }
      this.markRemoved(record, now);
      result.removed.push(item.worktreeId);
    }
    if (result.removed.length > 0) {
      this.changed([{ entity: 'worktree', ids: result.removed, op: 'upsert' }]);
    }
    return result;
  }

  /** Test hook: the removal of this worktree fails with a git error (null: it works again). */
  failWorktreeRemoval(worktreeId: WorktreeId, message: string | null): void {
    if (message === null) this.removalFailures.delete(worktreeId);
    else this.removalFailures.set(worktreeId, message);
  }

  private randomToken(): string {
    let out = '';
    for (let i = 0; i < 32; i += 1) out += Math.floor(Math.random() * 16).toString(16);
    return out;
  }

  /** Test hook: make a worktree dirty. */
  setWorktreeChangedFiles(worktreeId: WorktreeId, n: number): void {
    this.requireWorktree(worktreeId).changedFiles = n;
  }

  // ---------------------------------------------------------------- 4.10 cost, 4.11 settings

  async costsTotals(req: CostsTotalsRequest): Promise<CostTotal> {
    const scope: CostScope = req.scope;
    let cards: CardSummary[];
    if (scope.kind === 'board') {
      this.requireBoard(scope.boardId);
      cards = [...this.cards.values()]
        .filter((c) => c.boardId === scope.boardId && c.archivedAt === null)
        .map((c) => this.summary(c));
    } else {
      cards = await this.raw('viewCards')({ viewId: scope.viewId, boardIds: scope.boardIds });
    }
    const costs = cards.map((c) => c.costUsd).filter((c): c is number => c !== null);
    const incomplete = [...this.metadata.values()].some(
      (m) => m.cost?.incomplete === true && cards.some((c) => c.id === m.cardId),
    );
    return {
      usd: Math.round(costs.reduce((a, b) => a + b, 0) * 100) / 100,
      cardCount: cards.length,
      cardsWithCost: costs.length,
      incomplete,
    };
  }

  /** Read: a filter ID that names no non-archived board is left out (commands.md 3, Settings). */
  private settingsOut(): Settings {
    const out = clone(this.settings);
    out.viewSpaceFilter = out.viewSpaceFilter.filter((id) => {
      const b = this.boards.get(id);
      return b !== undefined && b.archivedAt === null;
    });
    return out;
  }

  async settingsGet(): Promise<Settings> {
    return this.settingsOut();
  }

  async settingsUpdate(req: SettingsUpdateRequest): Promise<Settings> {
    const p = req.patch;
    const next = clone(this.settings);
    const ranged: [keyof Settings, number | undefined, number, number][] = [
      ['stuckSilenceMinutes', p.stuckSilenceMinutes, 1, 240],
      ['toolTimeoutMinutes', p.toolTimeoutMinutes, 1, 1440],
      ['toolFailureThreshold', p.toolFailureThreshold, 2, 20],
      ['startupNoticeSeconds', p.startupNoticeSeconds, 3, 120],
      ['degradedAfterSeconds', p.degradedAfterSeconds, 10, 600],
    ];
    for (const [field, value, min, max] of ranged) {
      if (value === undefined) continue;
      if (!Number.isInteger(value) || value < min || value > max) invalid(field, 'range');
      (next as unknown as Record<string, number>)[field] = value;
    }
    if (next.degradedAfterSeconds < next.startupNoticeSeconds) {
      invalid('degradedAfterSeconds', 'belowStartupNotice');
    }
    if (p.notifications) Object.assign(next.notifications, p.notifications);
    if (p.defaultAgent !== undefined) next.defaultAgent = p.defaultAgent;
    if (p.defaultModel !== undefined) next.defaultModel = p.defaultModel;
    if (p.defaultPermissionMode !== undefined) next.defaultPermissionMode = p.defaultPermissionMode;
    if (p.defaultClaudeProfileId !== undefined) {
      if (!this.knownProfile(p.defaultClaudeProfileId)) {
        invalid('defaultClaudeProfileId', 'unknownProfile');
      }
      next.defaultClaudeProfileId = p.defaultClaudeProfileId;
    }
    if (p.claudePath !== undefined) {
      // The real core refuses a path that is not an executable file (commands.md 4.11). The mock
      // has no file system: it refuses what can never be one, an empty or relative path.
      if (p.claudePath !== null && !p.claudePath.startsWith('/')) {
        invalid('claudePath', 'notExecutable');
      }
      next.claudePath = p.claudePath;
    }
    if (p.terminalApp !== undefined) {
      // The real core asks the system whether the app is installed (commands.md 4.11).
      if (p.terminalApp !== null && !this.installedApps.has(p.terminalApp.trim())) {
        invalid('terminalApp', 'notInstalled');
      }
      next.terminalApp = p.terminalApp;
    }
    if (p.keepAwake !== undefined) next.keepAwake = p.keepAwake;
    if (p.defaultRemoteControl !== undefined) next.defaultRemoteControl = p.defaultRemoteControl;
    if (p.cardDetail !== undefined) next.cardDetail = p.cardDetail;
    if (p.panelCollapsed !== undefined) next.panelCollapsed = p.panelCollapsed;
    if (p.viewSpaceFilter !== undefined) {
      if (p.viewSpaceFilter.length > 1_000) invalid('viewSpaceFilter', 'tooLong');
      for (const id of p.viewSpaceFilter) {
        const b = this.boards.get(id);
        if (!b || b.archivedAt !== null) invalid('viewSpaceFilter', 'unknownBoard');
      }
      // Reads leave archived boards out, so a write keeps the stored IDs of the boards archived
      // now: the request's list, then those (commands.md section 3).
      const merged = [...new Set(p.viewSpaceFilter)];
      for (const id of this.settings.viewSpaceFilter) {
        if (this.boards.get(id)?.archivedAt != null && !merged.includes(id)) merged.push(id);
      }
      next.viewSpaceFilter = merged.slice(0, 1_000);
    }
    if (p.instructions !== undefined) next.instructions = this.checkInstructions(p.instructions);
    this.settings = next;
    this.changed([{ entity: 'settings', ids: ['settings'], op: 'upsert' }]);
    this.settleAwake();
    return this.settingsOut();
  }

  // ---------------------------------------------------------------- 4.14 Claude profiles

  private knownProfile(id: ClaudeProfileId): boolean {
    return id === BUILTIN_PROFILE || this.claudeProfiles.has(id);
  }

  private sortedProfiles(): ClaudeProfile[] {
    return [...this.claudeProfiles.values()]
      .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()))
      .map((p) => clone(p));
  }

  /** The directory a new session of this card would record: null for the Default profile. */
  private resolveConfigDir(card: CardDetail): string | null {
    const board = this.boards.get(card.boardId);
    const id = board?.claudeProfileId ?? this.settings.defaultClaudeProfileId;
    return this.claudeProfiles.get(id)?.configDir ?? null;
  }

  /** Name: trimmed, 1 to 100 characters, unique ignoring case. Directory: commands.md 4.14. */
  private checkProfileName(name: string, selfId: ClaudeProfileId | null): string {
    const clean = cleanName(name, 100);
    for (const other of this.claudeProfiles.values()) {
      if (other.id !== selfId && other.name.toLowerCase() === clean.toLowerCase()) {
        invalid('name', 'duplicate');
      }
    }
    return clean;
  }

  private checkProfileDir(dir: string): string {
    let path = dir.trim();
    if (path === '~' || path.startsWith('~/')) path = MOCK_HOME + path.slice(1);
    if (!path.startsWith('/')) invalid('configDir', 'notAbsolute');
    const info = this.inspect(path);
    if (!info.exists || !info.isDirectory) fail('directoryNotFound', 'Directory not found');
    return path;
  }

  /** Test hook: a profile with no validation and no event. */
  seedProfile(name: string, configDir: string): ClaudeProfile {
    const now = this.now();
    const profile: ClaudeProfile = {
      id: this.newId(),
      name,
      configDir,
      createdAt: now,
      updatedAt: now,
    };
    this.claudeProfiles.set(profile.id, profile);
    return clone(profile);
  }

  async claudeProfilesList(): Promise<ClaudeProfile[]> {
    return this.sortedProfiles();
  }

  async claudeProfileCreate(req: ClaudeProfileCreateRequest): Promise<ClaudeProfile> {
    const name = this.checkProfileName(req.name, null);
    const configDir = this.checkProfileDir(req.configDir);
    const profile = this.seedProfile(name, configDir);
    this.changed([{ entity: 'claudeProfile', ids: [profile.id], op: 'upsert' }]);
    return profile;
  }

  async claudeProfileUpdate(req: ClaudeProfileUpdateRequest): Promise<ClaudeProfile> {
    const profile = this.claudeProfiles.get(req.profileId);
    if (!profile) fail('notFound', 'Profile not found');
    const name =
      req.patch.name === undefined
        ? profile.name
        : this.checkProfileName(req.patch.name, profile.id);
    const configDir =
      req.patch.configDir === undefined
        ? profile.configDir
        : this.checkProfileDir(req.patch.configDir);
    profile.name = name;
    profile.configDir = configDir;
    profile.updatedAt = this.now();
    this.changed([{ entity: 'claudeProfile', ids: [profile.id], op: 'upsert' }]);
    return clone(profile);
  }

  async claudeProfileDelete(req: ClaudeProfileDeleteRequest): Promise<void> {
    if (!this.claudeProfiles.has(req.profileId)) fail('notFound', 'Profile not found');
    const inUse =
      this.settings.defaultClaudeProfileId === req.profileId ||
      [...this.boards.values()].some((b) => b.claudeProfileId === req.profileId);
    if (inUse) invalid('profileId', 'profileInUse');
    this.claudeProfiles.delete(req.profileId);
    this.changed([{ entity: 'claudeProfile', ids: [req.profileId], op: 'delete' }]);
  }

  async boardSetClaudeProfile(req: BoardSetClaudeProfileRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    if (req.profileId !== null && !this.knownProfile(req.profileId)) {
      fail('notFound', 'Profile not found');
    }
    board.claudeProfileId = req.profileId;
    board.updatedAt = this.now();
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  async boardSetIcon(req: BoardSetIconRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    const text = req.text?.trim() ?? '';
    if ([...text].length > 2) invalid('text', 'must be at most 2 characters');
    if (/[\s\p{Cc}]/u.test(text)) invalid('text', 'must not contain spaces or control characters');
    if (req.color !== null && !COLOR_RE.test(req.color)) invalid('color', 'format');
    board.iconText = text === '' ? null : text;
    board.iconColor = req.color;
    board.updatedAt = this.now();
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  // ---------------------------------------------------------------- 4.15 Instructions

  /**
   * Test and demo hook: the "remote" at `url`. The mock cannot run git; a URL that is not
   * seeded fails its fetch with 'not available in the mock core'. The ref is not distinguished.
   */
  seedInstructionRepository(url: string, repository: FakeRepository): void {
    this.fakeRepositories.set(url, clone(repository));
  }

  /** commands.md 4.15 validation, with the same fields and reasons as the core. */
  private checkInstructions(input: Instructions): Instructions {
    if (utf8Length(input.text) > INSTRUCTIONS_LIMIT_BYTES) invalid('instructions.text', 'tooLong');
    if (input.source === null) return { text: input.text, source: null };
    const url = input.source.url.trim();
    if (url === '' || url.startsWith('-') || /\s/.test(url) || hasControl(url)) {
      invalid('instructions.source.url', 'unsupportedScheme');
    }
    if (utf8Length(url) > 2048) invalid('instructions.source.url', 'tooLong');
    const scheme = /^(https|ssh|file):\/\//.exec(url);
    const scp = /^([^@/:]+@)?[^@/:]+:[^/].*$/.test(url) && !url.includes('://');
    if (!scheme && !scp) invalid('instructions.source.url', 'unsupportedScheme');
    if (scheme && scheme[1] !== 'file' && /^[a-z]+:\/\/[^/@]+:[^/@]*@/.test(url)) {
      invalid('instructions.source.url', 'credentialsInUrl');
    }
    if (scheme?.[1] === 'file' && !url.startsWith('file:///')) {
      invalid('instructions.source.url', 'unsupportedScheme');
    }
    const ref = input.source.ref === null ? '' : input.source.ref.trim();
    if (
      ref.startsWith('-') ||
      /[\s~^:?*[\\]/.test(ref) ||
      hasControl(ref) ||
      ref.includes('..') ||
      ref.includes('@{') ||
      ref.endsWith('/') ||
      ref.endsWith('.')
    ) {
      invalid('instructions.source.ref', 'invalidRef');
    }
    const path = input.source.path.trim().replace(/^\/+|\/+$/g, '');
    if (
      path.includes('\\') ||
      hasControl(path) ||
      path.split('/').some((part) => part === '.' || part === '..')
    ) {
      invalid('instructions.source.path', 'invalidPath');
    }
    return { text: input.text, source: { url, ref: ref === '' ? null : ref, path } };
  }

  private fetchKey(source: InstructionSource): string {
    return `${source.url}\n${source.ref ?? ''}`;
  }

  /** One fetch, as the core does it: a failure keeps the previous commit and time. */
  private fetchInstructionSource(source: InstructionSource): void {
    const key = this.fetchKey(source);
    const previous = this.instructionFetches.get(key);
    const remote = this.fakeRepositories.get(source.url);
    this.instructionFetches.set(
      key,
      remote
        ? { commit: remote.commit, fetchedAt: this.now(), error: null }
        : {
            commit: previous?.commit ?? null,
            fetchedAt: previous?.fetchedAt ?? null,
            error: 'not available in the mock core',
          },
    );
  }

  /** The parts of one level, read from what the cache holds now. */
  private levelParts(
    level: InstructionLevel,
    instructions: Instructions,
  ): { parts: LevelParts; status: ReturnType<typeof sourceStatus> | null } {
    const source = instructions.source;
    if (source === null)
      return { parts: { source, content: null, inline: instructions.text }, status: null };
    const cache = this.instructionFetches.get(this.fetchKey(source));
    const remote = this.fakeRepositories.get(source.url);
    let content: LevelParts['content'] = null;
    let contentError: string | null = null;
    if (cache?.commit && remote) {
      const read = readSource(remote.files, source.path);
      if ('content' in read) content = { text: read.content, commit: cache.commit };
      else contentError = read.error;
    }
    return {
      parts: { source, content, inline: instructions.text },
      status: sourceStatus(level, source, cache, contentError),
    };
  }

  private composeFor(boardId: BoardId | null): InstructionsPreview {
    const global = this.levelParts('global', this.settings.instructions);
    const board = boardId === null ? null : this.requireBoard(boardId);
    const boardParts = board ? this.levelParts('board', board.instructions) : null;
    const ignore = board?.ignoreGlobalInstructions ?? false;
    const text = composeInstructions(
      global.parts,
      boardParts?.parts ?? { source: null, content: null, inline: '' },
      board?.name ?? null,
      ignore,
    );
    const sources = [ignore ? null : global.status, boardParts?.status ?? null].filter(
      (s): s is NonNullable<typeof s> => s !== null,
    );
    return previewOf(text, sources);
  }

  async instructionsPreview(req: InstructionsPreviewRequest): Promise<InstructionsPreview> {
    if (req.boardId !== null) this.requireBoard(req.boardId);
    if (req.refresh) {
      const board = req.boardId === null ? null : this.requireBoard(req.boardId);
      const sources = [
        board?.ignoreGlobalInstructions ? null : this.settings.instructions.source,
        board?.instructions.source ?? null,
      ];
      for (const source of sources) if (source) this.fetchInstructionSource(source);
    }
    return this.composeFor(req.boardId);
  }

  async boardSetInstructions(req: BoardSetInstructionsRequest): Promise<Board> {
    const board = this.requireBoard(req.boardId);
    board.instructions = this.checkInstructions(req.instructions);
    board.ignoreGlobalInstructions = req.ignoreGlobalInstructions;
    board.updatedAt = this.now();
    this.changed([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    return this.boardOut(board);
  }

  /**
   * At launch of a Claude Code card (4.15): fetch each source taking part, compose, refuse over
   * the limit, and describe what the launch passed. Null for any other agent.
   */
  private prepareInstructions(card: CardDetail): PreparedInstructions | null {
    if (card.agent !== 'claudeCode') return null;
    const board = this.requireBoard(card.boardId);
    const levels: [InstructionLevel, Instructions][] = [];
    if (!board.ignoreGlobalInstructions) levels.push(['global', this.settings.instructions]);
    levels.push(['board', board.instructions]);
    for (const [, instructions] of levels) {
      if (instructions.source) this.fetchInstructionSource(instructions.source);
    }
    const preview = this.composeFor(board.id);
    if (preview.overLimit) invalid('instructions', 'tooLarge');
    const notices: CardNotice[] = [];
    for (const [level, instructions] of levels) {
      const source = instructions.source;
      if (!source) continue;
      const status = preview.sources.find((s) => s.level === level);
      if (status?.error) {
        notices.push({
          kind: 'instructionsStale',
          level,
          url: source.url,
          fetchedAt: status.fetchedAt,
          error: status.error,
        });
      }
    }
    const record =
      preview.text === ''
        ? null
        : {
            sha256: fakeDigest(preview.text),
            bytes: preview.bytes,
            sources: preview.sources.map(({ level, url, ref, path, commit }) => ({
              level,
              url,
              ref,
              path,
              commit,
            })),
          };
    return { record, notices };
  }

  // ---------------------------------------------------------------- 4.12 GitHub issues as cards

  /** A card of the board, archived included, has this issue; `repo` compared case-insensitively. */
  private issueOnBoard(boardId: BoardId, repo: string, number: number): boolean {
    const key = repo.toLowerCase();
    return [...this.cards.values()].some(
      (c) =>
        c.boardId === boardId &&
        c.issue !== null &&
        c.issue.number === number &&
        c.issue.repo.toLowerCase() === key,
    );
  }

  private githubError(
    code: 'githubUnavailable' | 'githubFailed',
    problem: GitHubProblem,
    stderrFirstLine: string | null = null,
  ): never {
    fail(code, 'GitHub is not available', { kind: 'github', problem, stderrFirstLine });
  }

  private checkGh(): void {
    if (this.ghUnavailable !== null) this.githubError('githubUnavailable', this.ghUnavailable);
  }

  /** `gh repo view` in the repository folder, then gh's own failures for the lists. */
  private resolveGitHub(repositoryId: RepositoryId): MockGitHubRepository {
    const repository = this.requireRepository(repositoryId);
    this.checkGh();
    const data = this.github.get(repository.path);
    if (!data) this.githubError('githubUnavailable', 'notGitHub');
    if (this.ghFailure !== null) this.githubError('githubFailed', 'failed', this.ghFailure);
    return data;
  }

  async githubRepositoriesList(req: GithubRepositoriesListRequest): Promise<GitHubRepository[]> {
    const board = this.requireBoard(req.boardId);
    this.checkGh();
    return this.reposOf(board.id).map((r) => {
      const data = this.github.get(r.path);
      return data
        ? { repositoryId: r.id, repo: data.repo, problem: null }
        : { repositoryId: r.id, repo: null, problem: 'notGitHub' };
    });
  }

  async githubLabelsList(req: GithubLabelsListRequest): Promise<string[]> {
    const data = this.resolveGitHub(req.repositoryId);
    return [...data.labels].sort((a, b) =>
      a.toLowerCase() < b.toLowerCase() ? -1 : a.toLowerCase() > b.toLowerCase() ? 1 : 0,
    );
  }

  async githubMilestonesList(req: GithubMilestonesListRequest): Promise<GitHubMilestone[]> {
    const data = this.resolveGitHub(req.repositoryId);
    return (data.milestones ?? []).map((m) => ({ ...m }));
  }

  async githubIssuesList(req: GithubIssuesListRequest): Promise<GitHubIssuePage> {
    const limit = req.limit ?? 100;
    if (!Number.isInteger(limit) || limit < 1 || limit > 1000) invalid('limit', 'range');
    if (req.milestone !== undefined && req.noMilestone === true)
      invalid('milestone', 'a milestone and no milestone exclude each other');
    if (req.milestone !== undefined && (!Number.isInteger(req.milestone) || req.milestone < 1))
      invalid('milestone', 'must be a milestone number');
    const repository = this.requireRepository(req.repositoryId);
    const data = this.resolveGitHub(req.repositoryId);
    const wanted = (req.labels ?? []).map((l) => l.toLowerCase());
    const search = (req.search ?? '').trim().toLowerCase();
    const matching = data.issues
      .filter((i) => i.closed !== true && i.pullRequest !== true)
      .filter((i) => {
        const labels = (i.labels ?? []).map((l) => l.toLowerCase());
        return wanted.every((l) => labels.includes(l));
      })
      .filter((i) => search === '' || i.title.toLowerCase().includes(search))
      .filter((i) =>
        req.noMilestone === true
          ? i.milestone === undefined
          : req.milestone === undefined || i.milestone === req.milestone,
      )
      .sort((a, b) => b.createdAt - a.createdAt);
    return {
      repo: data.repo,
      issues: matching.slice(0, limit).map((i) => ({
        number: i.number,
        title: i.title,
        url: issueUrl(data.repo, i.number),
        labels: [...(i.labels ?? [])],
        milestone: data.milestones?.find((m) => m.number === i.milestone)?.title ?? null,
        createdAt: i.createdAt,
        onBoard: this.issueOnBoard(repository.boardId, data.repo, i.number),
      })),
      hasMore: matching.length > limit,
    };
  }

  async issuesImportOptions(req: IssuesImportOptionsRequest): Promise<IssuesImportOptions> {
    this.requireBoard(req.boardId);
    // The default is offered only while the history is empty; it is never stored.
    const templates =
      this.issueTemplates.length > 0 ? [...this.issueTemplates] : [DEFAULT_ISSUE_TEMPLATE];
    return { templates };
  }

  async cardIssueOpen(req: CardIssueOpenRequest): Promise<void> {
    const card = this.requireCard(req.cardId);
    if (card.issue === null) fail('invalidState', 'The card has no issue');
    if (!card.issue.url.startsWith('https://')) fail('internal', 'The issue URL is not https');
    this.openedUrls.push(card.issue.url);
  }

  async issuesImport(req: IssuesImportRequest): Promise<IssuesImportResult> {
    const board = this.requireActiveBoard(req.boardId);
    const repository = this.repositories.get(req.repositoryId);
    if (!repository || repository.boardId !== board.id)
      fail('notFound', 'Repository not in the space');
    if (req.issues.length === 0) invalid('issues', 'empty');
    if (req.issues.length > 100) invalid('issues', 'tooMany');
    if (!REPO_RE.test(req.repo)) invalid('repo', 'format');
    for (const issue of req.issues) {
      if (!Number.isInteger(issue.number) || issue.number < 1) invalid('issues', 'number');
      if (!issue.url.startsWith('https://')) invalid('issues', 'url');
      if (issue.title.trim() === '') invalid('issues', 'title');
    }
    if (req.template.trim() === '') invalid('template', 'empty');
    if (req.template.length > 10_000) invalid('template', 'tooLong');

    const agent: AgentKind =
      this.settings.defaultAgent === 'generic' ? 'claudeCode' : this.settings.defaultAgent;
    const created: CardDetail[] = [];
    const skipped: number[] = [];
    for (const issue of req.issues) {
      if (this.issueOnBoard(board.id, req.repo, issue.number)) {
        skipped.push(issue.number);
        continue;
      }
      const card = this.buildCard({
        boardId: board.id,
        title: importedCardTitle(issue.number, issue.title),
        model: this.settings.defaultModel,
        permissionMode: this.settings.defaultPermissionMode,
        // {{title}} is the trimmed issue title, as in the core.
        draftPrompt: expandIssueTemplate(
          req.template,
          { ...issue, title: issue.title.trim() },
          req.repo,
        ),
        tagIds: [],
        directories: [],
        repositoryIds: [repository.id],
        usesBoardRepositories: true,
        agent,
        issue: { repo: req.repo, number: issue.number, url: issue.url },
      });
      this.cards.set(card.id, card);
      created.push(card);
    }
    this.issueTemplates = pushTemplate(this.issueTemplates, req.template);
    board.updatedAt = this.now();
    const changes: DataChange[] = [];
    if (created.length > 0) {
      changes.push({ entity: 'card', ids: created.map((c) => c.id), op: 'upsert' });
    }
    changes.push({ entity: 'board', ids: [board.id], op: 'upsert' });
    this.changed(changes);
    return { cards: created.map((c) => this.summary(c)), skipped };
  }
}
