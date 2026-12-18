/**
 * Contract fixtures, UI side (docs/contracts/README.md section 5).
 *
 * `fixtures/contract/**` holds literal wire JSON written from the contract text. This file checks
 * every case against the TypeScript types of `types.ts`:
 *
 *  - Compile time: each schema below is declared as `Schema<T>` for a type of `types.ts`. The shape
 *    helpers are exhaustive and exact, so `tsc` fails when a field, a union member or an enum value
 *    of `types.ts` has no schema entry, or when the schema names one `types.ts` does not have.
 *  - Run time: the schemas are strict (no missing field, no unknown field, no wrong type), so a
 *    fixture that the types cannot represent fails the test.
 *  - Coverage: every union member and enum value must have a fixture, and every fixture file must
 *    belong to a known type. A missing fixture fails a test.
 *
 * The schemas follow the contract text. A disagreement between `types.ts` and the contract that is
 * not yet fixed is recorded as an `it.fails` test in `KNOWN_GAPS` at the end of the file.
 */
import { describe, expect, it } from 'vitest';
import typesSource from './types.ts?raw';
import { MockCore, seedDemo } from './mock';
import type * as T from './types';

function first<V>(list: readonly V[]): V {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

// ---- a tiny exact schema language ----

interface Schema<V> {
  readonly check: (value: unknown, path: string) => string[];
  // Invariant phantom members: Schema<A> is assignable to Schema<B> only when A and B are equal.
  readonly _in?: (value: V) => void;
  readonly _out?: () => V;
}
/** What the registry and the runner need: a schema with its type erased. */
interface Checker {
  readonly check: (value: unknown, path: string) => string[];
}
interface EnumInfo extends Checker {
  readonly values: readonly string[];
}
interface UnionInfo extends Checker {
  readonly kinds: readonly string[];
  readonly variants: Readonly<Record<string, Checker>>;
}
interface Optional<V> {
  readonly optional: Schema<V>;
}
type Shape<O> = {
  [K in keyof O]-?: Pick<O, K> extends Required<Pick<O, K>>
    ? Schema<O[K]>
    : Optional<Exclude<O[K], undefined>>;
};
type Variant<U extends { kind: string }, K extends U['kind']> = Extract<U, { kind: K }>;

interface EnumSchema<V extends string> extends Schema<V> {
  readonly values: readonly V[];
}
interface UnionSchema<U extends { kind: string }> extends Schema<U> {
  readonly kinds: readonly U['kind'][];
  readonly variants: Readonly<Record<string, Checker>>;
}

/** Ids are lowercase UUIDs on the wire (commands.md section 1); relaxed for the mock core. */
let strictIds = true;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const BASE64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/;

function make<V>(check: (value: unknown, path: string) => string[]): Schema<V> {
  return { check };
}
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
function show(value: unknown): string {
  return JSON.stringify(value) ?? String(value);
}

const str = make<string>((v, p) =>
  typeof v === 'string' ? [] : [`${p}: expected string, got ${show(v)}`],
);
const bool = make<boolean>((v, p) =>
  typeof v === 'boolean' ? [] : [`${p}: expected boolean, got ${show(v)}`],
);
/** A JSON number that Rust may hold as f64 (money, percentages): any finite number. */
const num = make<number>((v, p) =>
  typeof v === 'number' && Number.isFinite(v) ? [] : [`${p}: expected number, got ${show(v)}`],
);
/** A JSON integer (counts, positions, epoch milliseconds, sequence numbers). */
const int = make<number>((v, p) =>
  typeof v === 'number' && Number.isInteger(v) ? [] : [`${p}: expected integer, got ${show(v)}`],
);
/** A JSON integer that Rust holds unsigned (issue numbers, list limits): 0 or more. */
const uint = make<number>((v, p) =>
  typeof v === 'number' && Number.isInteger(v) && v >= 0
    ? []
    : [`${p}: expected unsigned integer, got ${show(v)}`],
);
const id = make<string>((v, p) => {
  if (typeof v !== 'string') return [`${p}: expected id string, got ${show(v)}`];
  if (strictIds) return UUID.test(v) ? [] : [`${p}: expected a lowercase UUID, got ${show(v)}`];
  return v.length > 0 ? [] : [`${p}: empty id`];
});
const viewId = make<string>((v, p) =>
  typeof v === 'string' && v.startsWith('builtin:') ? [] : id.check(v, p),
);
const color = make<string>((v, p) =>
  typeof v === 'string' && /^#[0-9a-f]{6}$/.test(v)
    ? []
    : [`${p}: expected #rrggbb lowercase, got ${show(v)}`],
);
const base64 = make<string>((v, p) => {
  if (typeof v !== 'string' || !BASE64.test(v))
    return [`${p}: expected padded base64, got ${show(v)}`];
  return [];
});
const hexToken = make<string>((v, p) =>
  typeof v === 'string' && /^[0-9a-f]{32}$/.test(v)
    ? []
    : [`${p}: expected 128 bit lowercase hex, got ${show(v)}`],
);

function lit<L extends string>(expected: L): Schema<L> {
  return make<L>((v, p) =>
    v === expected ? [] : [`${p}: expected ${show(expected)}, got ${show(v)}`],
  );
}
function nullable<V>(inner: Schema<V>): Schema<V | null> {
  return make<V | null>((v, p) => (v === null ? [] : inner.check(v, p)));
}
function arr<V>(inner: Schema<V>): Schema<V[]> {
  return make<V[]>((v, p) =>
    Array.isArray(v)
      ? v.flatMap((item, i) => inner.check(item, `${p}[${i}]`))
      : [`${p}: expected array, got ${show(v)}`],
  );
}
function opt<V>(schema: Schema<V>): Optional<V> {
  return { optional: schema };
}
/** Every member of `V` must be a key, and no other key is allowed. */
function enumOf<V extends string>(members: Record<V, true>): EnumSchema<V> {
  const values = Object.keys(members) as V[];
  return {
    values,
    check: (v, p) =>
      typeof v === 'string' && (values as string[]).includes(v)
        ? []
        : [`${p}: ${show(v)} is not one of ${values.join(', ')}`],
  };
}
/** An exact object: every required key present, optional keys may be absent, nothing else. */
function obj<O extends object>(shape: Shape<O>): Schema<O> {
  const entries = Object.entries(shape as Record<string, Schema<unknown> | Optional<unknown>>);
  return make<O>((v, p) => {
    if (!isRecord(v)) return [`${p}: expected object, got ${show(v)}`];
    const errors: string[] = [];
    for (const [key, field] of entries) {
      const present = Object.prototype.hasOwnProperty.call(v, key);
      if ('optional' in field) {
        if (present) errors.push(...field.optional.check(v[key], `${p}.${key}`));
      } else if (!present) {
        errors.push(`${p}.${key}: missing`);
      } else {
        errors.push(...field.check(v[key], `${p}.${key}`));
      }
    }
    for (const key of Object.keys(v)) {
      if (!entries.some(([k]) => k === key)) errors.push(`${p}.${key}: unknown field`);
    }
    return errors;
  });
}
/** A union tagged by `kind`; one entry per member, so a member missing from `types.ts` or here fails tsc. */
function union<U extends { kind: string }>(variants: {
  [K in U['kind']]: Schema<Variant<U, K>>;
}): UnionSchema<U> {
  const table = variants as Record<string, Checker>;
  return {
    kinds: Object.keys(table) as U['kind'][],
    variants: table,
    check: (v, p) => {
      if (!isRecord(v)) return [`${p}: expected object, got ${show(v)}`];
      const variant = typeof v.kind === 'string' ? table[v.kind] : undefined;
      return variant
        ? variant.check(v, p)
        : [`${p}.kind: ${show(v.kind)} is not a declared member`];
    },
  };
}

// ---- enums (one `true` per member of the union in types.ts) ----

const sessionState = enumOf<T.SessionState>({
  draft: true,
  starting: true,
  running: true,
  needsPermission: true,
  waitingForMe: true,
  stuck: true,
  failed: true,
  ended: true,
  stopped: true,
});
const cardDetailMode = enumOf<T.CardDetailMode>({ full: true, reduced: true });
const agentKind = enumOf<T.AgentKind>({ claudeCode: true, generic: true });
const remoteControlStatus = obj<T.RemoteControlStatus>({
  requested: bool,
  active: bool,
  pending: nullable(enumOf<'connect' | 'openPanel'>({ connect: true, openPanel: true })),
});
const permissionMode = enumOf<T.PermissionMode>({
  default: true,
  acceptEdits: true,
  auto: true,
  bypassPermissions: true,
  dontAsk: true,
  plan: true,
});
const notificationKind = enumOf<T.NotificationKind>({
  needsPermission: true,
  waitingForMe: true,
  stuck: true,
  failed: true,
  answerPrompt: true,
});
const stopRequester = enumOf<T.StopRequester>({ user: true, appQuit: true });
const signalMode = enumOf<T.SignalMode>({ hooks: true, activity: true });
const errorCode = enumOf<T.ErrorCode>({
  tooManyAttachments: true,
  attachmentTooLarge: true,
  notFound: true,
  invalidArgument: true,
  invalidState: true,
  confirmationRequired: true,
  sessionActive: true,
  sessionNotLive: true,
  notResumable: true,
  agentUnavailable: true,
  spawnFailed: true,
  directoryNotFound: true,
  notAGitRepository: true,
  gitFailed: true,
  branchExists: true,
  branchNotFound: true,
  worktreePathOccupied: true,
  worktreeInUse: true,
  promptTooLong: true,
  githubUnavailable: true,
  githubFailed: true,
  pathMissing: true,
  openFailed: true,
  storage: true,
  internal: true,
});
const confirmationKind = enumOf<T.ConfirmationKind>({
  deleteCardWithSession: true,
  removeWorktree: true,
  removeDirtyWorktree: true,
  removeWorktrees: true,
  removeDirtyWorktrees: true,
  quitWithLiveSessions: true,
  closeBusyShell: true,
});
const gitHubProblem = enumOf<T.GitHubProblem>({
  ghNotFound: true,
  notAuthenticated: true,
  notGitHub: true,
  failed: true,
});
const directoryMode = enumOf<T.DirectoryMode>({ inPlace: true, newWorktree: true });
const directoryRole = enumOf<'primary' | 'additional'>({ primary: true, additional: true });
const dataEntity = enumOf<T.DataEntity>({
  board: true,
  card: true,
  tag: true,
  settings: true,
  worktree: true,
  claudeProfile: true,
  flagMessages: true,
  cardNotes: true,
  boardNotes: true,
});
const machineEventType = enumOf<T.MachineEventType>({
  launched: true,
  sessionStarted: true,
  promptSubmitted: true,
  toolStarted: true,
  toolSucceeded: true,
  toolFailed: true,
  toolBatchFinished: true,
  permissionRequested: true,
  permissionDenied: true,
  turnStopped: true,
  turnFailed: true,
  idlePrompt: true,
  quotaAutoResumed: true,
  sessionEnded: true,
  otherHook: true,
  statusLine: true,
  transcriptRejected: true,
  transcriptInterrupted: true,
  terminalBusy: true,
  terminalQuiet: true,
  stopRequested: true,
  processExited: true,
  processLost: true,
  timerFired: true,
  transcriptActivity: true,
});
const tokenSource = enumOf<T.TokenCounts['source']>({
  costState: true,
  transcript: true,
  costStatePlusTranscript: true,
});
const costSource = enumOf<T.CostEstimate['source']>({ statusLine: true, costState: true });
const evidenceKind = enumOf<NonNullable<T.SessionRecord['cliSessionConfirmedBy']>>({
  sessionStart: true,
  hook: true,
  statusLine: true,
  transcript: true,
});
const launchRecordKind = enumOf<T.LaunchRecord['kind']>({ fresh: true, resume: true });
const tagMode = enumOf<NonNullable<T.CardFilter['tagMode']>>({ any: true, all: true });
const worktreeConfirmationKind = enumOf<T.WorktreeRemoveConfirmation['kind']>({
  removeWorktree: true,
  removeDirtyWorktree: true,
});
const causeSource = enumOf<T.CardStatusEvent['cause']['source']>({
  hook: true,
  statusLine: true,
  transcript: true,
  terminal: true,
  process: true,
  timer: true,
  app: true,
});
const exitOutcome = enumOf<T.SessionExitedEvent['outcome']>({
  ended: true,
  stopped: true,
  failed: true,
});
const dataChangeOp = enumOf<T.DataChange['op']>({ upsert: true, delete: true });
const focusReason = enumOf<T.FocusCardEvent['reason']>({ notificationActivated: true });
const detachReason = enumOf<T.DetachReason>({ replaced: true, requested: true, sessionGone: true });

// ---- unions ----

const stuckReason = union<T.StuckReason>({
  silence: obj<Variant<T.StuckReason, 'silence'>>({ kind: lit('silence'), since: nullable(int) }),
  toolTimeout: obj<Variant<T.StuckReason, 'toolTimeout'>>({
    kind: lit('toolTimeout'),
    toolName: nullable(str),
    since: int,
  }),
  repeatedToolFailures: obj<Variant<T.StuckReason, 'repeatedToolFailures'>>({
    kind: lit('repeatedToolFailures'),
    count: int,
  }),
  rateLimit: obj<Variant<T.StuckReason, 'rateLimit'>>({ kind: lit('rateLimit') }),
});
const instructionLevel = enumOf<T.InstructionLevel>({ global: true, board: true });
const instructionSource = obj<T.InstructionSource>({ url: str, ref: nullable(str), path: str });
const instructions = obj<T.Instructions>({ text: str, source: nullable(instructionSource) });
const instructionSourceStatus = obj<T.InstructionSourceStatus>({
  level: instructionLevel,
  url: str,
  ref: nullable(str),
  path: str,
  commit: nullable(str),
  fetchedAt: nullable(int),
  error: nullable(str),
});
const instructionsPreview = obj<T.InstructionsPreview>({
  text: str,
  bytes: int,
  overWarning: bool,
  overLimit: bool,
  sources: arr(instructionSourceStatus),
});
const launchInstructions = obj<T.LaunchInstructions>({
  sha256: str,
  bytes: int,
  sources: arr(
    obj<T.LaunchInstructions['sources'][number]>({
      level: instructionLevel,
      url: str,
      ref: nullable(str),
      path: str,
      commit: nullable(str),
    }),
  ),
});
const cardNotice = union<T.CardNotice>({
  answerPromptInTerminal: obj<Variant<T.CardNotice, 'answerPromptInTerminal'>>({
    kind: lit('answerPromptInTerminal'),
  }),
  degradedMode: obj<Variant<T.CardNotice, 'degradedMode'>>({ kind: lit('degradedMode') }),
  permissionDenied: obj<Variant<T.CardNotice, 'permissionDenied'>>({
    kind: lit('permissionDenied'),
    toolName: str,
    reason: nullable(str),
    at: int,
  }),
  turnError: obj<Variant<T.CardNotice, 'turnError'>>({
    kind: lit('turnError'),
    error: str,
    at: int,
  }),
  sharedWorkingDirectory: obj<Variant<T.CardNotice, 'sharedWorkingDirectory'>>({
    kind: lit('sharedWorkingDirectory'),
    path: str,
    otherCardIds: arr(id),
  }),
  cliVersionUntested: obj<Variant<T.CardNotice, 'cliVersionUntested'>>({
    kind: lit('cliVersionUntested'),
    found: str,
    testedRange: str,
  }),
  transcriptUnavailable: obj<Variant<T.CardNotice, 'transcriptUnavailable'>>({
    kind: lit('transcriptUnavailable'),
  }),
  instructionsStale: obj<Variant<T.CardNotice, 'instructionsStale'>>({
    kind: lit('instructionsStale'),
    level: instructionLevel,
    url: str,
    fetchedAt: nullable(int),
    error: str,
  }),
  remoteControlInactive: obj<Variant<T.CardNotice, 'remoteControlInactive'>>({
    kind: lit('remoteControlInactive'),
  }),
});
const worktreeRemovalItem = obj<T.WorktreeRemovalItem>({
  worktreeId: id,
  cardId: id,
  path: str,
  branch: str,
  dirty: bool,
  changedFiles: int,
});
const worktreesScope = union<T.WorktreesScope>({
  card: obj<Variant<T.WorktreesScope, 'card'>>({ kind: lit('card'), cardId: id }),
  cards: obj<Variant<T.WorktreesScope, 'cards'>>({ kind: lit('cards'), cardIds: arr(id) }),
  board: obj<Variant<T.WorktreesScope, 'board'>>({ kind: lit('board'), boardId: id }),
});
const worktreesConfirmationKind = enumOf<T.WorktreesRemoveConfirmation['kind']>({
  removeWorktrees: true,
  removeDirtyWorktrees: true,
});
const worktreesRemoveConfirmation = obj<T.WorktreesRemoveConfirmation>({
  kind: worktreesConfirmationKind,
  token: hexToken,
});
const worktreeRemovalFailure = obj<T.WorktreeRemovalFailure>({
  worktreeId: id,
  path: str,
  message: str,
});
const worktreesRemoveResult = obj<T.WorktreesRemoveResult>({
  removed: arr(id),
  keptDirty: arr(id),
  skippedCardIds: arr(id),
  failed: arr(worktreeRemovalFailure),
});
const worktreesRemoveRequest = obj<T.WorktreesRemoveRequest>({
  scope: worktreesScope,
  confirmation: opt(worktreesRemoveConfirmation),
  keepDirty: opt(bool),
});
const errorDetails = union<T.ErrorDetails>({
  validation: obj<Variant<T.ErrorDetails, 'validation'>>({
    kind: lit('validation'),
    field: str,
    reason: str,
  }),
  confirmation: obj<Variant<T.ErrorDetails, 'confirmation'>>({
    kind: lit('confirmation'),
    confirmation: confirmationKind,
    liveSessionCount: nullable(int),
    cardIds: nullable(arr(id)),
    changedFiles: nullable(int),
    worktreePath: nullable(str),
    token: nullable(hexToken),
    // The wire always carries it: null unless worktrees_remove answered.
    worktrees: nullable(arr(worktreeRemovalItem)),
  }),
  git: obj<Variant<T.ErrorDetails, 'git'>>({
    kind: lit('git'),
    exitCode: nullable(int),
    stderrFirstLine: str,
  }),
  limit: obj<Variant<T.ErrorDetails, 'limit'>>({ kind: lit('limit'), limit: int, actual: int }),
  directory: obj<Variant<T.ErrorDetails, 'directory'>>({ kind: lit('directory'), directoryId: id }),
  github: obj<Variant<T.ErrorDetails, 'github'>>({
    kind: lit('github'),
    problem: gitHubProblem,
    stderrFirstLine: nullable(str),
  }),
});
const costScope = union<T.CostScope>({
  board: obj<Variant<T.CostScope, 'board'>>({ kind: lit('board'), boardId: id }),
  view: obj<Variant<T.CostScope, 'view'>>({
    kind: lit('view'),
    viewId,
    boardIds: opt(arr(id)),
  }),
});
const startupSettingsTab = enumOf<T.StartupSettingsTab>({
  general: true,
  profiles: true,
  instructions: true,
  notifications: true,
  tools: true,
});
const startupDialog = union<T.StartupDialog>({
  settings: obj<Variant<T.StartupDialog, 'settings'>>({
    kind: lit('settings'),
    tab: startupSettingsTab,
  }),
  boardSettings: obj<Variant<T.StartupDialog, 'boardSettings'>>({
    kind: lit('boardSettings'),
    boardId: id,
  }),
  instructionsPreview: obj<Variant<T.StartupDialog, 'instructionsPreview'>>({
    kind: lit('instructionsPreview'),
    boardId: id,
  }),
});

// ---- structs ----

const coreError = obj<T.CoreError>({
  code: errorCode,
  message: str,
  details: nullable(errorDetails),
});
const toolInFlight = obj<NonNullable<T.SessionStatus['toolInFlight']>>({
  toolName: nullable(str),
  since: int,
});
const exitSummary = obj<T.ExitSummary>({
  code: nullable(int),
  signal: nullable(int),
  stopRequestedBy: nullable(stopRequester),
  sessionEndReason: nullable(str),
  reachedSessionStart: bool,
  at: int,
});
const sessionStatus = obj<T.SessionStatus>({
  state: sessionState,
  since: int,
  toolInFlight: nullable(toolInFlight),
  stuckReason: nullable(stuckReason),
  mode: signalMode,
  lastSignalAt: nullable(int),
  stopRequestedBy: nullable(stopRequester),
  exit: nullable(exitSummary),
  backgroundTasks: int,
});
const boardRepository = obj<T.BoardRepository>({
  id,
  boardId: id,
  position: int,
  path: str,
  displayName: nullable(str),
  baseRef: nullable(str),
  branchPrefix: str,
  primary: bool,
});
const board = obj<T.Board>({
  id,
  name: str,
  position: int,
  archivedAt: nullable(int),
  createdAt: int,
  updatedAt: int,
  cardCount: int,
  repositories: arr(boardRepository),
  claudeProfileId: nullable(str),
  instructions,
  ignoreGlobalInstructions: bool,
  iconText: nullable(str),
  iconColor: nullable(color),
});
const tag = obj<T.Tag>({ id, name: str, color });
const cardIssue = obj<T.CardIssue>({ repo: str, number: int, url: str });
const issueToImport = obj<T.IssueToImport>({ number: uint, title: str, url: str });
const modelInfo = obj<T.ModelInfo>({ id: str, displayName: nullable(str) });
const cardSummaryShape = {
  id,
  boardId: id,
  flagged: bool,
  flagMessage: nullable(str),
  favourite: bool,
  title: str,
  color: nullable(color),
  tagIds: arr(id),
  agent: agentKind,
  model: nullable(str),
  resolvedModel: nullable(modelInfo),
  status: sessionStatus,
  notices: arr(cardNotice),
  sessionStartedAt: nullable(int),
  primaryPath: nullable(str),
  branchName: nullable(str),
  issue: nullable(cardIssue),
  attachmentCount: uint,
  noteCount: uint,
  remoteControl: remoteControlStatus,
  repositoryPaths: arr(str),
  costUsd: nullable(num),
  hasSession: bool,
  resumable: bool,
  restartable: bool,
  liveSeq: int,
  archivedAt: nullable(int),
  createdAt: int,
  updatedAt: int,
};
const attachmentKind = enumOf<T.AttachmentKind>({ image: true, pdf: true, other: true });
const attachmentWarning = enumOf<T.AttachmentWarning>({
  unreadableFormat: true,
  textTooLarge: true,
});
const cardAttachment = obj<T.CardAttachment>({
  id,
  name: str,
  path: str,
  sizeBytes: uint,
  kind: attachmentKind,
  warning: nullable(attachmentWarning),
  createdAt: int,
});
const cardNote = obj<T.CardNote>({
  id,
  cardId: id,
  body: str,
  createdAt: int,
  updatedAt: int,
});
const cardSummary = obj<T.CardSummary>(cardSummaryShape);
const boardNote = obj<T.BoardNote>({
  id,
  boardId: id,
  body: str,
  position: uint,
  createdAt: int,
  updatedAt: int,
});
const titleSource = enumOf<T.TitleSource>({ agent: true, firstLine: true });
const boardNoteStartResult = obj<T.BoardNoteStartResult>({
  card: cardSummary,
  titleSource,
});
const attachmentSource = union<T.AttachmentSource>({
  path: obj<Variant<T.AttachmentSource, 'path'>>({ kind: lit('path'), path: str }),
  bytes: obj<Variant<T.AttachmentSource, 'bytes'>>({ kind: lit('bytes'), name: str, data: str }),
});
const attachmentPreview = obj<T.AttachmentPreview>({ mimeType: str, data: str });
const worktreeInfo = obj<T.WorktreeInfo>({
  id,
  repoPath: str,
  path: str,
  branch: str,
  baseRef: str,
  createdByCardId: nullable(id),
  createdAt: int,
  removedAt: nullable(int),
  exists: bool,
});
const cardDirectory = obj<T.CardDirectory>({
  id,
  role: directoryRole,
  position: int,
  path: str,
  mode: directoryMode,
  branchName: nullable(str),
  baseRef: nullable(str),
  worktree: nullable(worktreeInfo),
  effectivePath: str,
  boardRepositoryId: nullable(id),
});
const cardDirectoryInput = obj<T.CardDirectoryInput>({
  role: directoryRole,
  path: str,
  mode: directoryMode,
  branchName: opt(str),
  baseRef: opt(str),
});
const cardDetail = obj<T.CardDetail>({
  ...cardSummaryShape,
  draftPrompt: str,
  permissionMode: nullable(permissionMode),
  genericCommand: nullable(arr(str)),
  directories: arr(cardDirectory),
  usesBoardRepositories: bool,
  claudeConfigDir: nullable(str),
  attachments: arr(cardAttachment),
  createdAt: int,
});
const worktreeStatus = obj<T.WorktreeStatus>({
  worktreeId: id,
  exists: bool,
  dirty: bool,
  changedFiles: int,
  branch: nullable(str),
});
const tokenCounts = obj<T.TokenCounts>({
  input: int,
  output: int,
  cacheRead: int,
  cacheCreation: int,
  thinking: nullable(int),
  source: tokenSource,
});
const costEstimate = obj<T.CostEstimate>({
  usd: num,
  source: costSource,
  final: bool,
  incomplete: bool,
});
const contextUsage = obj<NonNullable<T.SessionMetadata['context']>>({
  windowSize: nullable(int),
  usedPercentage: nullable(num),
});
const rateLimitUsage = obj<NonNullable<T.SessionMetadata['rateLimits']>>({
  fiveHourUsedPercentage: nullable(num),
  sevenDayUsedPercentage: nullable(num),
});
const sessionMetadata = obj<T.SessionMetadata>({
  cardId: id,
  sessionId: id,
  model: nullable(modelInfo),
  startedAt: nullable(int),
  activeDurationMs: int,
  cost: nullable(costEstimate),
  tokens: nullable(tokenCounts),
  context: nullable(contextUsage),
  rateLimits: nullable(rateLimitUsage),
  cliVersion: nullable(str),
  observedPermissionMode: nullable(permissionMode),
  updatedAt: int,
});
const launchRecord = obj<T.LaunchRecord>({
  id,
  kind: launchRecordKind,
  spawnedAt: int,
  sessionStartAt: nullable(int),
  exitedAt: nullable(int),
  exit: nullable(exitSummary),
  degraded: bool,
  cliVersion: nullable(str),
  instructions: nullable(launchInstructions),
});
const sessionRecord = obj<T.SessionRecord>({
  id,
  cardId: id,
  agent: agentKind,
  cliSessionId: nullable(str),
  cliSessionConfirmedBy: nullable(evidenceKind),
  claudeConfigDir: nullable(str),
  createdAt: int,
  endedAt: nullable(int),
  launches: arr(launchRecord),
});
const cardFilter = obj<T.CardFilter>({
  text: opt(str),
  tagIds: opt(arr(id)),
  tagMode: opt(tagMode),
  states: opt(arr(sessionState)),
  models: opt(arr(str)),
  repositories: opt(arr(str)),
  boardIds: opt(arr(id)),
  endedWithinMs: opt(int),
  includeArchived: opt(bool),
  flagged: opt(bool),
  favourite: opt(bool),
});
const view = obj<T.View>({
  id: viewId,
  name: str,
  filter: cardFilter,
  position: int,
  count: int,
  highlight: bool,
});
const adapterCapabilities = obj<T.AdapterCapabilities>({
  hooks: bool,
  resume: bool,
  modelSelection: bool,
  permissionModes: bool,
  additionalDirs: bool,
  initialPrompt: bool,
  cost: bool,
  transcript: bool,
  attachments: bool,
  remoteControl: bool,
});
const agentInfo = obj<T.AgentInfo>({
  kind: agentKind,
  displayName: str,
  available: bool,
  programPath: nullable(str),
  version: nullable(str),
  versionTested: bool,
  testedRange: nullable(str),
  capabilities: adapterCapabilities,
});
const notificationSwitches = obj<Record<T.NotificationKind, boolean>>({
  needsPermission: bool,
  waitingForMe: bool,
  stuck: bool,
  failed: bool,
  answerPrompt: bool,
});
const notificationSwitchesPatch = obj<Partial<Record<T.NotificationKind, boolean>>>({
  needsPermission: opt(bool),
  waitingForMe: opt(bool),
  stuck: opt(bool),
  failed: opt(bool),
  answerPrompt: opt(bool),
});
const claudeProfile = obj<T.ClaudeProfile>({
  id: str,
  name: str,
  configDir: str,
  createdAt: int,
  updatedAt: int,
});
const claudeProfilePatch = obj<T.ClaudeProfilePatch>({ name: opt(str), configDir: opt(str) });
const settings = obj<T.Settings>({
  stuckSilenceMinutes: int,
  toolTimeoutMinutes: int,
  toolFailureThreshold: int,
  startupNoticeSeconds: int,
  degradedAfterSeconds: int,
  notifications: notificationSwitches,
  defaultAgent: agentKind,
  defaultModel: nullable(str),
  defaultPermissionMode: nullable(permissionMode),
  claudePath: nullable(str),
  defaultClaudeProfileId: str,
  terminalApp: nullable(str),
  keepAwake: bool,
  instructions,
  defaultRemoteControl: bool,
  cardDetail: cardDetailMode,
  panelCollapsed: bool,
  viewSpaceFilter: arr(id),
});
const costTotal = obj<T.CostTotal>({
  usd: num,
  cardCount: int,
  cardsWithCost: int,
  incomplete: bool,
});
const settingsPatch = obj<T.SettingsPatch>({
  stuckSilenceMinutes: opt(int),
  toolTimeoutMinutes: opt(int),
  toolFailureThreshold: opt(int),
  startupNoticeSeconds: opt(int),
  degradedAfterSeconds: opt(int),
  notifications: opt(notificationSwitchesPatch),
  defaultAgent: opt(agentKind),
  defaultModel: opt(nullable(str)),
  defaultPermissionMode: opt(nullable(permissionMode)),
  claudePath: opt(nullable(str)),
  defaultClaudeProfileId: opt(str),
  terminalApp: opt(nullable(str)),
  keepAwake: opt(bool),
  instructions: opt(instructions),
  defaultRemoteControl: opt(bool),
  cardDetail: opt(cardDetailMode),
  panelCollapsed: opt(bool),
  viewSpaceFilter: opt(arr(id)),
});
const cardPatch = obj<T.CardPatch>({
  title: opt(str),
  draftPrompt: opt(str),
  agent: opt(agentKind),
  genericCommand: opt(nullable(arr(str))),
  model: opt(nullable(str)),
  permissionMode: opt(nullable(permissionMode)),
  remoteControl: opt(bool),
});
const boardRepositoryInput = obj<T.BoardRepositoryInput>({
  path: str,
  displayName: opt(str),
  baseRef: opt(str),
  branchPrefix: opt(str),
  primary: opt(bool),
});
const boardRepositoryPatch = obj<T.BoardRepositoryPatch>({
  displayName: opt(nullable(str)),
  baseRef: opt(nullable(str)),
  branchPrefix: opt(str),
});
const appSnapshot = obj<T.AppSnapshot>({
  seq: int,
  boards: arr(board),
  views: arr(view),
  tags: arr(tag),
  settings,
  claudeProfiles: arr(claudeProfile),
  agents: arr(agentInfo),
  startupCard: nullable(id),
  startupDialog: nullable(startupDialog),
  keepAwakeSessions: int,
});
const boardView = obj<T.BoardView>({
  seq: int,
  board,
  cards: arr(cardSummary),
});
const sessionStartResult = obj<T.SessionStartResult>({
  sessionId: id,
  launchId: id,
  status: sessionStatus,
  warnings: arr(cardNotice),
});
const terminalAttachResult = obj<T.TerminalAttachResult>({ attachmentId: id, launchId: id });
const directoryInfo = obj<T.DirectoryInfo>({
  path: str,
  exists: bool,
  isDirectory: bool,
  gitRoot: nullable(str),
  currentBranch: nullable(str),
  isWorktree: bool,
});
const worktreeRemoveConfirmation = obj<T.WorktreeRemoveConfirmation>({
  kind: worktreeConfirmationKind,
  token: hexToken,
});

// ---- events and terminal frames ----

const statusCause = obj<T.CardStatusEvent['cause']>({
  event: machineEventType,
  source: causeSource,
});
const cardStatusEvent = obj<T.CardStatusEvent>({
  seq: int,
  cardId: id,
  sessionId: id,
  launchId: id,
  previousState: sessionState,
  status: sessionStatus,
  cause: statusCause,
  at: int,
});
const cardNoticesEvent = obj<T.CardNoticesEvent>({
  seq: int,
  cardId: id,
  notices: arr(cardNotice),
  at: int,
});
const cardRemoteControlEvent = obj<T.CardRemoteControlEvent>({
  seq: int,
  cardId: id,
  remoteControl: remoteControlStatus,
  at: int,
});
const sessionMetadataEvent = obj<T.SessionMetadataEvent>({ seq: int, metadata: sessionMetadata });
const sessionExitedEvent = obj<T.SessionExitedEvent>({
  seq: int,
  cardId: id,
  sessionId: id,
  launchId: id,
  outcome: exitOutcome,
  exit: exitSummary,
  resumable: bool,
  restartable: bool,
});
const notificationEvent = obj<T.NotificationEvent>({
  seq: int,
  cardId: id,
  kind: notificationKind,
  title: str,
  body: str,
  shownBySystem: bool,
  at: int,
});
const focusCardEvent = obj<T.FocusCardEvent>({
  seq: int,
  cardId: id,
  reason: focusReason,
  at: int,
});
const dataChange = obj<T.DataChange>({ entity: dataEntity, ids: arr(str), op: dataChangeOp });
const dataChangedEvent = obj<T.DataChangedEvent>({ seq: int, changes: arr(dataChange) });
const shellInfo = obj<T.ShellInfo>({ cardId: id, cwd: str, program: str, startedAt: int });
const shellEvent = obj<T.ShellEvent>({ seq: int, cardId: id, shell: nullable(shellInfo) });
const keepAwakeEvent = obj<T.KeepAwakeEvent>({ seq: int, sessions: int });
const quitRequestedEvent = obj<T.QuitRequestedEvent>({
  seq: int,
  liveSessionCount: int,
  cardIds: arr(id),
  busyShellCardIds: arr(id),
});
const terminalFrame = union<T.TerminalFrame>({
  snapshot: obj<Variant<T.TerminalFrame, 'snapshot'>>({
    kind: lit('snapshot'),
    seq: int,
    cols: int,
    rows: int,
    data: base64,
  }),
  output: obj<Variant<T.TerminalFrame, 'output'>>({ kind: lit('output'), seq: int, data: base64 }),
  resized: obj<Variant<T.TerminalFrame, 'resized'>>({
    kind: lit('resized'),
    seq: int,
    cols: int,
    rows: int,
  }),
  exited: obj<Variant<T.TerminalFrame, 'exited'>>({
    kind: lit('exited'),
    seq: int,
    exit: exitSummary,
  }),
  detached: obj<Variant<T.TerminalFrame, 'detached'>>({
    kind: lit('detached'),
    seq: int,
    reason: detachReason,
  }),
});

// ---- requests (one per command with input, commands.md section 4) ----

const requests = {
  AppQuitRequest: obj<T.AppQuitRequest>({ confirmed: bool }),
  DialogPickDirectoryRequest: obj<T.DialogPickDirectoryRequest>({ title: opt(str) }),
  BoardsListRequest: obj<T.BoardsListRequest>({ includeArchived: opt(bool) }),
  BoardGetRequest: obj<T.BoardGetRequest>({ boardId: id }),
  BoardCreateRequest: obj<T.BoardCreateRequest>({
    name: str,
    repositories: opt(arr(boardRepositoryInput)),
  }),
  BoardRepositoryAddRequest: obj<T.BoardRepositoryAddRequest>({
    boardId: id,
    repository: boardRepositoryInput,
  }),
  BoardRepositoryUpdateRequest: obj<T.BoardRepositoryUpdateRequest>({
    repositoryId: id,
    patch: boardRepositoryPatch,
  }),
  BoardRepositoryRemoveRequest: obj<T.BoardRepositoryRemoveRequest>({ repositoryId: id }),
  BoardRepositoryReorderRequest: obj<T.BoardRepositoryReorderRequest>({
    repositoryId: id,
    toIndex: int,
  }),
  BoardRepositorySetPrimaryRequest: obj<T.BoardRepositorySetPrimaryRequest>({
    boardId: id,
    repositoryId: nullable(id),
  }),
  BoardSetIconRequest: obj<T.BoardSetIconRequest>({
    boardId: id,
    text: nullable(str),
    color: nullable(color),
  }),
  BoardSetClaudeProfileRequest: obj<T.BoardSetClaudeProfileRequest>({
    boardId: id,
    profileId: nullable(str),
  }),
  BoardSetInstructionsRequest: obj<T.BoardSetInstructionsRequest>({
    boardId: id,
    instructions,
    ignoreGlobalInstructions: bool,
  }),
  InstructionsPreviewRequest: obj<T.InstructionsPreviewRequest>({
    boardId: nullable(id),
    refresh: opt(bool),
  }),
  ClaudeProfileCreateRequest: obj<T.ClaudeProfileCreateRequest>({ name: str, configDir: str }),
  ClaudeProfileUpdateRequest: obj<T.ClaudeProfileUpdateRequest>({
    profileId: str,
    patch: claudeProfilePatch,
  }),
  ClaudeProfileDeleteRequest: obj<T.ClaudeProfileDeleteRequest>({ profileId: str }),
  BoardRenameRequest: obj<T.BoardRenameRequest>({ boardId: id, name: str }),
  BoardReorderRequest: obj<T.BoardReorderRequest>({ boardId: id, toIndex: int }),
  BoardArchiveRequest: obj<T.BoardArchiveRequest>({ boardId: id }),
  BoardUnarchiveRequest: obj<T.BoardUnarchiveRequest>({ boardId: id }),
  CardGetRequest: obj<T.CardGetRequest>({ cardId: id }),
  CardCreateRequest: obj<T.CardCreateRequest>({
    boardId: id,
    title: str,
    model: nullable(str),
    permissionMode: nullable(permissionMode),
    draftPrompt: opt(str),
    agent: opt(agentKind),
    genericCommand: opt(arr(str)),
    color: opt(color),
    tagIds: opt(arr(id)),
    repositoryIds: opt(arr(id)),
    directories: opt(arr(cardDirectoryInput)),
    remoteControl: opt(bool),
  }),
  CardUpdateRequest: obj<T.CardUpdateRequest>({ cardId: id, patch: cardPatch }),
  CardSetRepositoriesRequest: obj<T.CardSetRepositoriesRequest>({
    cardId: id,
    repositoryIds: arr(id),
  }),
  CardSetDirectoriesRequest: obj<T.CardSetDirectoriesRequest>({
    cardId: id,
    directories: arr(cardDirectoryInput),
  }),
  CardMoveRequest: obj<T.CardMoveRequest>({ cardId: id, toBoardId: id }),
  CardArchiveRequest: obj<T.CardArchiveRequest>({ cardId: id }),
  CardsArchiveRequest: obj<T.CardsArchiveRequest>({ cardIds: arr(id) }),
  CardUnarchiveRequest: obj<T.CardUnarchiveRequest>({ cardId: id }),
  CardSetFlagRequest: obj<T.CardSetFlagRequest>({
    cardId: id,
    flagged: bool,
    message: opt(nullable(str)),
  }),
  FlagMessageRemoveRequest: obj<T.FlagMessageRemoveRequest>({ message: str }),
  CardSetFavouriteRequest: obj<T.CardSetFavouriteRequest>({ cardId: id, favourite: bool }),
  CardNotesListRequest: obj<T.CardNotesListRequest>({ cardId: id }),
  CardNoteCreateRequest: obj<T.CardNoteCreateRequest>({ cardId: id, body: str }),
  CardNoteUpdateRequest: obj<T.CardNoteUpdateRequest>({ noteId: id, body: str }),
  CardNoteDeleteRequest: obj<T.CardNoteDeleteRequest>({ noteId: id }),
  CardNoteMoveToBoardRequest: obj<T.CardNoteMoveToBoardRequest>({ noteId: id }),
  BoardNotesListRequest: obj<T.BoardNotesListRequest>({ boardId: id }),
  BoardNoteCreateRequest: obj<T.BoardNoteCreateRequest>({
    boardId: id,
    body: str,
    toIndex: opt(uint),
  }),
  BoardNoteUpdateRequest: obj<T.BoardNoteUpdateRequest>({ noteId: id, body: str }),
  BoardNoteDeleteRequest: obj<T.BoardNoteDeleteRequest>({ noteId: id }),
  BoardNoteMoveRequest: obj<T.BoardNoteMoveRequest>({ noteId: id, toIndex: uint }),
  BoardNoteStartRequest: obj<T.BoardNoteStartRequest>({ noteId: id }),
  CardDeleteRequest: obj<T.CardDeleteRequest>({ cardId: id, confirmed: bool }),
  CardSetTagsRequest: obj<T.CardSetTagsRequest>({ cardId: id, tagIds: arr(id) }),
  CardSetColorRequest: obj<T.CardSetColorRequest>({ cardId: id, color: nullable(color) }),
  CardsSearchRequest: obj<T.CardsSearchRequest>({ filter: cardFilter }),
  TagCreateRequest: obj<T.TagCreateRequest>({ name: str, color }),
  TagUpdateRequest: obj<T.TagUpdateRequest>({ tagId: id, name: opt(str), color: opt(color) }),
  TagDeleteRequest: obj<T.TagDeleteRequest>({ tagId: id }),
  ViewCardsRequest: obj<T.ViewCardsRequest>({ viewId, boardIds: opt(arr(id)) }),
  SessionStartRequest: obj<T.SessionStartRequest>({ cardId: id, cols: int, rows: int }),
  SessionResumeRequest: obj<T.SessionResumeRequest>({
    cardId: id,
    cols: int,
    rows: int,
    prompt: opt(str),
  }),
  SessionStopRequest: obj<T.SessionStopRequest>({ cardId: id }),
  SessionWriteRequest: obj<T.SessionWriteRequest>({ cardId: id, data: base64 }),
  SessionResizeRequest: obj<T.SessionResizeRequest>({ cardId: id, cols: int, rows: int }),
  SessionMetadataRequest: obj<T.SessionMetadataRequest>({ cardId: id }),
  SessionHistoryRequest: obj<T.SessionHistoryRequest>({ cardId: id }),
  TerminalAttachRequest: obj<T.TerminalAttachRequest>({ cardId: id, cols: int, rows: int }),
  TerminalDetachRequest: obj<T.TerminalDetachRequest>({ attachmentId: id }),
  TerminalAckRequest: obj<T.TerminalAckRequest>({ attachmentId: id, seq: int }),
  DirectoryInspectRequest: obj<T.DirectoryInspectRequest>({ path: str }),
  WorktreeListRequest: obj<T.WorktreeListRequest>({
    repoPath: opt(str),
    cardId: opt(id),
    includeRemoved: opt(bool),
  }),
  WorktreeStatusRequest: obj<T.WorktreeStatusRequest>({ worktreeId: id }),
  WorktreeCreateRequest: obj<T.WorktreeCreateRequest>({
    cardId: id,
    directoryId: id,
    recreateBranch: opt(bool),
  }),
  WorktreeRemoveRequest: obj<T.WorktreeRemoveRequest>({
    worktreeId: id,
    confirmation: opt(worktreeRemoveConfirmation),
  }),
  WorktreesRemoveRequest: worktreesRemoveRequest,
  CostsTotalsRequest: obj<T.CostsTotalsRequest>({ scope: costScope }),
  SettingsUpdateRequest: obj<T.SettingsUpdateRequest>({ patch: settingsPatch }),
  GithubRepositoriesListRequest: obj<T.GithubRepositoriesListRequest>({ boardId: id }),
  GithubLabelsListRequest: obj<T.GithubLabelsListRequest>({ repositoryId: id }),
  GithubMilestonesListRequest: obj<T.GithubMilestonesListRequest>({ repositoryId: id }),
  GithubIssuesListRequest: obj<T.GithubIssuesListRequest>({
    repositoryId: id,
    labels: opt(arr(str)),
    milestone: opt(uint),
    noMilestone: opt(bool),
    search: opt(str),
    limit: opt(uint),
  }),
  IssuesImportOptionsRequest: obj<T.IssuesImportOptionsRequest>({ boardId: id }),
  CardIssueOpenRequest: obj<T.CardIssueOpenRequest>({ cardId: id }),
  CardOpenTerminalRequest: obj<T.CardOpenTerminalRequest>({ cardId: id }),
  ShellOpenRequest: obj<T.ShellOpenRequest>({ cardId: id, cols: int, rows: int }),
  ShellAttachRequest: obj<T.ShellAttachRequest>({ cardId: id, cols: int, rows: int }),
  ShellAttachResult: obj<T.ShellAttachResult>({ attachmentId: id }),
  ShellDetachRequest: obj<T.ShellDetachRequest>({ attachmentId: id }),
  ShellAckRequest: obj<T.ShellAckRequest>({ attachmentId: id, seq: int }),
  ShellWriteRequest: obj<T.ShellWriteRequest>({ cardId: id, data: str }),
  ShellResizeRequest: obj<T.ShellResizeRequest>({ cardId: id, cols: int, rows: int }),
  ShellCloseRequest: obj<T.ShellCloseRequest>({ cardId: id, confirmed: bool }),
  ShellInfo: shellInfo,
  DialogPickFilesRequest: obj<T.DialogPickFilesRequest>({ title: opt(str) }),
  UrlOpenRequest: obj<T.UrlOpenRequest>({ url: str }),
  CardAttachmentsAddRequest: obj<T.CardAttachmentsAddRequest>({
    cardId: id,
    files: arr(attachmentSource),
  }),
  CardAttachmentRemoveRequest: obj<T.CardAttachmentRemoveRequest>({
    cardId: id,
    attachmentId: id,
  }),
  CardAttachmentPreviewRequest: obj<T.CardAttachmentPreviewRequest>({
    cardId: id,
    attachmentId: id,
  }),
  IssuesImportRequest: obj<T.IssuesImportRequest>({
    boardId: id,
    repositoryId: id,
    repo: str,
    issues: arr(issueToImport),
    template: str,
  }),
};

// ---- GitHub issues imported as cards (commands.md 4.12) ----

const gitHubRepository = obj<T.GitHubRepository>({
  repositoryId: id,
  repo: nullable(str),
  problem: nullable(gitHubProblem),
});
const gitHubIssue = obj<T.GitHubIssue>({
  number: int,
  title: str,
  url: str,
  labels: arr(str),
  milestone: nullable(str),
  createdAt: int,
  onBoard: bool,
});
const gitHubMilestone = obj<T.GitHubMilestone>({ number: uint, title: str });
const gitHubIssuePage = obj<T.GitHubIssuePage>({
  repo: str,
  issues: arr(gitHubIssue),
  hasMore: bool,
});
const issuesImportOptions = obj<T.IssuesImportOptions>({
  templates: arr(str),
});
const issuesImportResult = obj<T.IssuesImportResult>({
  cards: arr(cardSummary),
  skipped: arr(int),
});

// ---- registry: fixture file stem to schema ----

const enumSchemas: Record<string, EnumInfo> = {
  SessionState: sessionState,
  AgentKind: agentKind,
  PermissionMode: permissionMode,
  NotificationKind: notificationKind,
  StopRequester: stopRequester,
  SignalMode: signalMode,
  ErrorCode: errorCode,
  GitHubProblem: gitHubProblem,
  ConfirmationKind: confirmationKind,
  DirectoryMode: directoryMode,
  DirectoryRole: directoryRole,
  CardDetailMode: cardDetailMode,
  TitleSource: titleSource,
  DataEntity: dataEntity,
  MachineEventType: machineEventType,
  TokenSource: tokenSource,
  CostSource: costSource,
  EvidenceKind: evidenceKind,
  LaunchRecordKind: launchRecordKind,
  TagMode: tagMode,
  WorktreeConfirmationKind: worktreeConfirmationKind,
  WorktreesConfirmationKind: worktreesConfirmationKind,
  CauseSource: causeSource,
  ExitOutcome: exitOutcome,
  DataChangeOp: dataChangeOp,
  FocusReason: focusReason,
  DetachReason: detachReason,
  AttachmentKind: attachmentKind,
  AttachmentWarning: attachmentWarning,
};
const unionSchemas: Record<string, UnionInfo> = {
  StuckReason: stuckReason,
  CardNotice: cardNotice,
  ErrorDetails: errorDetails,
  WorktreesScope: worktreesScope,
  CostScope: costScope,
  StartupDialog: startupDialog,
  TerminalFrame: terminalFrame,
  AttachmentSource: attachmentSource,
};
const structSchemas: Record<string, Checker> = {
  CoreError: coreError,
  CardAttachment: cardAttachment,
  CardNote: cardNote,
  BoardNote: boardNote,
  BoardNoteStartResult: boardNoteStartResult,
  AttachmentPreview: attachmentPreview,
  ToolInFlight: toolInFlight,
  ExitSummary: exitSummary,
  SessionStatus: sessionStatus,
  Board: board,
  BoardRepository: boardRepository,
  BoardRepositoryInput: boardRepositoryInput,
  BoardRepositoryPatch: boardRepositoryPatch,
  Tag: tag,
  ModelInfo: modelInfo,
  CardSummary: cardSummary,
  WorktreeInfo: worktreeInfo,
  WorktreeStatus: worktreeStatus,
  CardDirectory: cardDirectory,
  CardDirectoryInput: cardDirectoryInput,
  CardDetail: cardDetail,
  TokenCounts: tokenCounts,
  CostEstimate: costEstimate,
  ContextUsage: contextUsage,
  RateLimitUsage: rateLimitUsage,
  SessionMetadata: sessionMetadata,
  LaunchRecord: launchRecord,
  SessionRecord: sessionRecord,
  CardFilter: cardFilter,
  View: view,
  AdapterCapabilities: adapterCapabilities,
  AgentInfo: agentInfo,
  NotificationSwitches: notificationSwitches,
  NotificationSwitchesPatch: notificationSwitchesPatch,
  Settings: settings,
  ClaudeProfile: claudeProfile,
  Instructions: instructions,
  InstructionSource: instructionSource,
  InstructionsPreview: instructionsPreview,
  ClaudeProfilePatch: claudeProfilePatch,
  CostTotal: costTotal,
  SettingsPatch: settingsPatch,
  CardPatch: cardPatch,
  AppSnapshot: appSnapshot,
  BoardView: boardView,
  SessionStartResult: sessionStartResult,
  TerminalAttachResult: terminalAttachResult,
  DirectoryInfo: directoryInfo,
  WorktreeRemoveConfirmation: worktreeRemoveConfirmation,
  WorktreesRemoveConfirmation: worktreesRemoveConfirmation,
  WorktreesRemoveResult: worktreesRemoveResult,
  WorktreeRemovalItem: worktreeRemovalItem,
  WorktreeRemovalFailure: worktreeRemovalFailure,
  StatusCause: statusCause,
  CardStatusEvent: cardStatusEvent,
  CardNoticesEvent: cardNoticesEvent,
  CardRemoteControlEvent: cardRemoteControlEvent,
  RemoteControlStatus: remoteControlStatus,
  SessionMetadataEvent: sessionMetadataEvent,
  SessionExitedEvent: sessionExitedEvent,
  NotificationEvent: notificationEvent,
  FocusCardEvent: focusCardEvent,
  DataChange: dataChange,
  DataChangedEvent: dataChangedEvent,
  QuitRequestedEvent: quitRequestedEvent,
  KeepAwakeEvent: keepAwakeEvent,
  ShellEvent: shellEvent,
  CardIssue: cardIssue,
  IssueToImport: issueToImport,
  GitHubRepository: gitHubRepository,
  GitHubIssue: gitHubIssue,
  GitHubIssuePage: gitHubIssuePage,
  GitHubMilestone: gitHubMilestone,
  IssuesImportOptions: issuesImportOptions,
  IssuesImportResult: issuesImportResult,
  ...(requests as Record<string, Checker>),
};

/** Expected fixture file stems and the schema each is checked with. */
const expected = new Map<string, Checker>();
for (const [name, schema] of Object.entries(enumSchemas)) expected.set(name, schema);
for (const [name, schema] of Object.entries(structSchemas)) expected.set(name, schema);
for (const [name, schema] of Object.entries(unionSchemas)) {
  for (const kind of schema.kinds)
    expected.set(`${name}.${kind}`, schema.variants[kind] as Checker);
}

// ---- fixtures ----

interface Case {
  name: string;
  value: unknown;
}
interface InvalidCase extends Case {
  reason: string;
}
const fixtureModules = import.meta.glob<Case[]>('../../../fixtures/contract/*.json', {
  eager: true,
  import: 'default',
});
const invalidModules = import.meta.glob<InvalidCase[]>(
  '../../../fixtures/contract/invalid/*.json',
  { eager: true, import: 'default' },
);
const stem = (path: string): string => path.slice(path.lastIndexOf('/') + 1).replace(/\.json$/, '');
const fixtures = new Map(
  Object.entries(fixtureModules).map(([path, cases]) => [stem(path), cases]),
);
const invalid = new Map(Object.entries(invalidModules).map(([path, cases]) => [stem(path), cases]));
const typeOf = (name: string): string => name.split('.')[0] ?? name;

function problems(schema: Checker, value: unknown): string[] {
  return schema.check(value, '$');
}

describe('contract fixtures: layout', () => {
  it('finds the fixture directory', () => {
    expect(fixtures.size).toBeGreaterThan(100);
  });

  it.each([...expected.keys()])('has a fixture file for %s', (name) => {
    expect(fixtures.has(name), `fixtures/contract/${name}.json is missing`).toBe(true);
  });

  it('has no fixture file for an unknown type or union member', () => {
    const unknown = [...fixtures.keys()].filter((name) => !expected.has(name));
    expect(unknown).toEqual([]);
  });

  it.each([...fixtures.entries()])(
    '%s is a non-empty array of uniquely named {name, value} cases',
    (_name, cases) => {
      expect(Array.isArray(cases)).toBe(true);
      expect(cases.length).toBeGreaterThan(0);
      for (const c of cases) expect(Object.keys(c).sort()).toEqual(['name', 'value']);
      const names = cases.map((c) => c.name);
      expect(new Set(names).size).toBe(names.length);
    },
  );

  it('keeps the invalid cases next to a known type', () => {
    expect(
      [...invalid.keys()].filter(
        (name) => !expected.has(name) && !expected.has(typeOf(name)) && !(name in unionSchemas),
      ),
    ).toEqual([]);
  });
});

describe('contract fixtures: every case matches the types of types.ts', () => {
  for (const [name, cases] of fixtures) {
    const schema = expected.get(name);
    if (!schema) continue;
    describe(name, () => {
      it.each(cases)('$name', ({ value }) => {
        expect(problems(schema, value)).toEqual([]);
      });
    });
  }
});

describe('contract fixtures: invalid cases are rejected by the types', () => {
  for (const [name, cases] of invalid) {
    const schema = expected.get(name) ?? unionSchemas[typeOf(name)] ?? expected.get(typeOf(name));
    it.each(cases)(`${name}: $name`, ({ value }) => {
      expect(schema, `no schema for ${name}`).toBeDefined();
      expect(problems(schema as Checker, value).length).toBeGreaterThan(0);
    });
  }
});

describe('contract fixtures: coverage of unions and enums', () => {
  it.each(Object.entries(enumSchemas))('%s fixtures cover every member', (name, schema) => {
    const covered = (fixtures.get(name) ?? []).map((c) => c.value);
    const seen = [...new Set(covered)].sort();
    expect(seen).toEqual([...schema.values].sort());
    expect(seen.every((v) => schema.values.includes(v as never))).toBe(true);
  });

  it.each(Object.entries(unionSchemas))('%s has a fixture for every member', (name, schema) => {
    for (const kind of schema.kinds) {
      const cases = fixtures.get(`${name}.${kind}`) ?? [];
      expect(cases.length, `${name}.${kind}.json has no case`).toBeGreaterThan(0);
      for (const c of cases) expect((c.value as { kind: string }).kind).toBe(kind);
    }
  });

  const values = (name: string): Record<string, unknown>[] =>
    (fixtures.get(name) ?? []).map((c) => c.value as Record<string, unknown>);

  it('CoreError covers every error code and every details shape', () => {
    const errors = values('CoreError');
    expect(new Set(errors.map((e) => e.code))).toEqual(new Set(errorCode.values));
    const kinds = errors.map((e) => (e.details as { kind: string } | null)?.kind).filter(Boolean);
    expect(new Set(kinds)).toEqual(new Set(errorDetails.kinds));
    expect(errorDetails.kinds).toHaveLength(6);
    for (const code of ['branchNotFound', 'worktreePathOccupied']) {
      const withDirectory = errors.filter(
        (e) => e.code === code && (e.details as { kind?: string } | null)?.kind === 'directory',
      );
      expect(withDirectory.length, `${code} needs a case with directory details`).toBeGreaterThan(
        0,
      );
    }
    expect(errors.some((e) => e.details === null)).toBe(true);
    const confirmations = errors
      .map((e) => e.details as { kind: string; confirmation?: string } | null)
      .filter((d) => d?.kind === 'confirmation');
    expect(confirmations.length).toBeGreaterThan(0);
    for (const code of ['githubUnavailable', 'githubFailed']) {
      const withGitHub = errors.filter(
        (e) => e.code === code && (e.details as { kind?: string } | null)?.kind === 'github',
      );
      expect(withGitHub.length, `${code} needs a case with github details`).toBeGreaterThan(0);
    }
  });

  it('CardSummary shows an imported card (issue set) and a card created by hand (issue null)', () => {
    const cards = values('CardSummary');
    expect(cards.some((c) => c.issue === null)).toBe(true);
    expect(cards.some((c) => c.issue !== null)).toBe(true);
  });

  it('GitHubRepository shows a resolved repository and one that is not on GitHub', () => {
    const repos = values('GitHubRepository') as unknown as T.GitHubRepository[];
    expect(repos.some((r) => r.repo !== null && r.problem === null)).toBe(true);
    expect(repos.some((r) => r.repo === null && r.problem !== null)).toBe(true);
    for (const r of repos) expect(r.repo === null).toBe(r.problem !== null);
  });

  it('SessionStatus covers all 9 states, every stuck reason, tool in flight and exit summaries', () => {
    const statuses = values('SessionStatus') as unknown as T.SessionStatus[];
    expect(new Set(statuses.map((s) => s.state))).toEqual(new Set(sessionState.values));
    expect(new Set(statuses.map((s) => s.stuckReason?.kind).filter(Boolean))).toEqual(
      new Set(stuckReason.kinds),
    );
    expect(statuses.some((s) => s.toolInFlight !== null)).toBe(true);
    expect(statuses.some((s) => s.toolInFlight === null)).toBe(true);
    expect(statuses.some((s) => s.exit !== null)).toBe(true);
    expect(statuses.some((s) => s.mode === 'activity')).toBe(true);
    for (const s of statuses) {
      // commands.md section 3: stuckReason is non-null iff state is 'stuck'.
      expect(s.stuckReason !== null).toBe(s.state === 'stuck');
    }
  });

  it('CardStatusEvent causes cover every source', () => {
    const sources = (fixtures.get('StatusCause') ?? []).map(
      (c) => (c.value as { source: string }).source,
    );
    expect(new Set(sources)).toEqual(new Set(causeSource.values));
  });

  it('NotificationEvent covers every notification kind', () => {
    expect(new Set(values('NotificationEvent').map((e) => e.kind))).toEqual(
      new Set(notificationKind.values),
    );
  });

  it('keeps the tri-state cases: absent, null and a value', () => {
    const patches = values('CardPatch');
    expect(patches.some((p) => !('model' in p))).toBe(true);
    expect(patches.some((p) => p.model === null)).toBe(true);
    expect(patches.some((p) => typeof p.model === 'string')).toBe(true);
    const settingsPatches = values('SettingsPatch');
    expect(settingsPatches.some((p) => p.defaultModel === null)).toBe(true);
    expect(settingsPatches.some((p) => !('defaultModel' in p))).toBe(true);
  });
});

describe('contract fixtures: the mocked core returns the same shapes', () => {
  it('app snapshot, boards and cards of the demo seed validate', async () => {
    strictIds = false; // the mock mints its own ids
    try {
      const core = new MockCore({ seed: seedDemo });
      const snapshot = await core.appSnapshot();
      expect(problems(appSnapshot, snapshot)).toEqual([]);
      expect(snapshot.boards.length).toBeGreaterThan(0);
      for (const b of snapshot.boards) {
        const full = await core.boardGet({ boardId: b.id });
        expect(problems(boardView, full)).toEqual([]);
        for (const c of full.cards)
          expect(problems(cardDetail, await core.cardGet({ cardId: c.id }))).toEqual([]);
      }
      expect(problems(settings, await core.settingsGet())).toEqual([]);
      for (const v of await core.viewsList()) expect(problems(view, v)).toEqual([]);
      // Issue #14: the GitHub commands of the seeded mock and an import.
      const platform = first(snapshot.boards);
      const repos = await core.githubRepositoriesList({ boardId: platform.id });
      for (const r of repos) expect(problems(gitHubRepository, r)).toEqual([]);
      const github = repos.find((r) => r.repo !== null);
      expect(github).toBeDefined();
      if (!github?.repo) return;
      expect(
        (await core.githubLabelsList({ repositoryId: github.repositoryId })).every(
          (l) => typeof l === 'string',
        ),
      ).toBe(true);
      for (const m of await core.githubMilestonesList({ repositoryId: github.repositoryId }))
        expect(problems(gitHubMilestone, m)).toEqual([]);
      const page = await core.githubIssuesList({ repositoryId: github.repositoryId, limit: 2 });
      expect(problems(gitHubIssuePage, page)).toEqual([]);
      const options = await core.issuesImportOptions({ boardId: platform.id });
      expect(problems(issuesImportOptions, options)).toEqual([]);
      const issue = page.issues.find((i) => !i.onBoard);
      if (!issue) throw new Error('no issue to import');
      const result = await core.issuesImport({
        boardId: platform.id,
        repositoryId: github.repositoryId,
        repo: github.repo,
        issues: [{ number: issue.number, title: issue.title, url: issue.url }],
        template: first(options.templates),
      });
      expect(problems(issuesImportResult, result)).toEqual([]);
      expect(problems(cardDetail, await core.cardGet({ cardId: first(result.cards).id }))).toEqual(
        [],
      );
    } finally {
      strictIds = true;
    }
  });
});

describe('contract fixtures: the mocked core returns the space note shapes', () => {
  it('lists, creates, moves, starts and moves a card note to the space', async () => {
    strictIds = false; // the mock mints its own ids
    try {
      const core = new MockCore({ noteStartMs: 0 });
      const { board } = core.seedBoard('Work');
      const card = core.seedCard({ boardId: board.id, title: 'Card', state: 'draft' });
      const a = await core.boardNoteCreate({ boardId: board.id, body: 'a\nb' });
      const b = await core.boardNoteCreate({ boardId: board.id, body: 'b', toIndex: 5 });
      expect(problems(boardNote, a)).toEqual([]);
      expect(problems(boardNote, b)).toEqual([]);
      for (const n of await core.boardNoteMove({ noteId: a.id, toIndex: 1 }))
        expect(problems(boardNote, n)).toEqual([]);
      const cardNote = await core.seedNote(card.id, 'from the card');
      expect(problems(boardNote, await core.cardNoteMoveToBoard({ noteId: cardNote.id }))).toEqual(
        [],
      );
      const started = await core.boardNoteStart({ noteId: a.id });
      expect(problems(boardNoteStartResult, started)).toEqual([]);
      core.setNoteTitleSource('firstLine');
      const second = await core.boardNoteStart({ noteId: b.id });
      expect(problems(boardNoteStartResult, second)).toEqual([]);
      expect(second.titleSource).toBe('firstLine');
    } finally {
      strictIds = true;
    }
  });
});

// ---- disagreements between types.ts and the contract (reported, not fixed here) ----
//
// Each test below states what the contract requires of types.ts. The ones in KNOWN_GAPS fail today
// and are marked `it.fails`; once types.ts is corrected the marker fails the run, which says: delete
// the entry. The schemas above follow the contract text.

const KNOWN_GAPS = new Set<string>([]);

function declaredIn(source: string, header: RegExp): string {
  const start = source.search(header);
  if (start < 0) return '';
  const end = source.indexOf('\n}', start);
  const semi = source.indexOf(';\n', start);
  return source.slice(start, end > 0 ? end : semi);
}

describe('types.ts matches the contract text', () => {
  const errorCodeBlock = declaredIn(typesSource, /export type ErrorCode =/).split(';')[0] ?? '';
  const worktreeCreateBlock = declaredIn(typesSource, /export interface WorktreeCreateRequest/);

  const checks: [string, boolean][] = [
    ...errorCode.values
      .filter((code) => code === 'branchNotFound' || code === 'worktreePathOccupied')
      .map((code): [string, boolean] => [
        `ErrorCode '${code}' (${code === 'branchNotFound' ? 'commands.md:68' : 'commands.md:69'}; types.ts:40-58)`,
        errorCodeBlock.includes(`'${code}'`),
      ]),
    [
      'WorktreeCreateRequest.recreateBranch (commands.md:526; types.ts:605-608)',
      /recreateBranch\?:\s*boolean/.test(worktreeCreateBlock),
    ],
  ];

  for (const [name, declared] of checks) {
    const run = KNOWN_GAPS.has(name) ? it.fails : it;
    run(name, () => {
      expect(declared).toBe(true);
    });
  }
});

describe('worktrees_remove, revision 16', () => {
  const W = '0190a0b0-0000-7000-8000-000000000040';
  const C = '0190a0b0-0000-7000-8000-000000000010';
  const item = {
    worktreeId: W,
    cardId: C,
    path: '/data/worktrees/repo-ab12cd/feature-x',
    branch: 'card/feature-x',
    dirty: true,
    changedFiles: 3,
  };
  const t1 = '0123456789abcdef0123456789abcdef';
  const rejection = async (promise: Promise<unknown>): Promise<T.CoreError> => {
    try {
      await promise;
    } catch (error) {
      return error as T.CoreError;
    }
    throw new Error('expected a rejection');
  };
  const ok = (schema: Checker, value: unknown) => expect(problems(schema, value)).toEqual([]);
  const bad = (schema: Checker, value: unknown) =>
    expect(problems(schema, value).length).toBeGreaterThan(0);

  it('accepts the three scopes, the tokens and keepDirty on a request', () => {
    ok(worktreesRemoveRequest, { scope: { kind: 'card', cardId: C } });
    ok(worktreesRemoveRequest, {
      scope: { kind: 'cards', cardIds: [C] },
      confirmation: { kind: 'removeWorktrees', token: t1 },
    });
    ok(worktreesRemoveRequest, {
      scope: { kind: 'board', boardId: C },
      confirmation: { kind: 'removeDirtyWorktrees', token: t1 },
      keepDirty: true,
    });
  });

  it('rejects an unknown scope, a worktree_remove kind and a short token', () => {
    bad(worktreesRemoveRequest, { scope: { kind: 'view', viewId: C } });
    bad(worktreesRemoveRequest, {
      scope: { kind: 'card', cardId: C },
      confirmation: { kind: 'removeWorktree', token: t1 },
    });
    bad(worktreesRemoveRequest, {
      scope: { kind: 'card', cardId: C },
      confirmation: { kind: 'removeWorktrees', token: 'abc' },
    });
  });

  it('accepts a result with every list filled and rejects a missing one', () => {
    const result = {
      removed: [W],
      keptDirty: [],
      skippedCardIds: [C],
      failed: [{ worktreeId: W, path: '/p', message: 'fatal: locked' }],
    };
    ok(worktreesRemoveResult, result);
    bad(worktreesRemoveResult, { removed: [], keptDirty: [], skippedCardIds: [] });
  });

  it('accepts the confirmation details that carry the worktrees, and null for the others', () => {
    const details = {
      kind: 'confirmation',
      confirmation: 'removeDirtyWorktrees',
      liveSessionCount: null,
      cardIds: null,
      changedFiles: 3,
      worktreePath: null,
      token: t1,
      worktrees: [item],
    };
    ok(errorDetails, details);
    ok(errorDetails, { ...details, confirmation: 'removeWorktrees', worktrees: [] });
    ok(errorDetails, { ...details, confirmation: 'quitWithLiveSessions', worktrees: null });
    bad(errorDetails, { ...details, worktrees: [{ ...item, dirty: 'yes' }] });
  });

  it('the mocked core answers with the same shapes', async () => {
    strictIds = false; // the mock mints its own ids
    try {
      const core = new MockCore();
      const board = await core.boardCreate({ name: 'B' });
      const card = await core.cardCreate({
        boardId: board.id,
        title: 'T',
        model: null,
        permissionMode: null,
        directories: [
          { role: 'primary', path: '/r/app', mode: 'newWorktree', branchName: 'fix/a' },
        ],
      });
      const dir = (await core.cardGet({ cardId: card.id })).directories[0];
      const made = await core.worktreeCreate({ cardId: card.id, directoryId: dir?.id ?? '' });
      core.setWorktreeChangedFiles(made.worktree?.id ?? '', 2);
      const scope = { kind: 'board', boardId: board.id } as const;
      const first = await rejection(core.worktreesRemove({ scope }));
      expect(problems(coreError, first)).toEqual([]);
      const d1 = first.details;
      if (d1?.kind !== 'confirmation') throw new Error('expected confirmation details');
      expect(d1.confirmation).toBe('removeWorktrees');
      const second = await rejection(
        core.worktreesRemove({
          scope,
          confirmation: { kind: 'removeWorktrees', token: d1.token ?? '' },
        }),
      );
      expect(problems(coreError, second)).toEqual([]);
      const d2 = second.details;
      if (d2?.kind !== 'confirmation') throw new Error('expected confirmation details');
      expect(d2.confirmation).toBe('removeDirtyWorktrees');
      const result = await core.worktreesRemove({
        scope,
        confirmation: { kind: 'removeDirtyWorktrees', token: d2.token ?? '' },
      });
      expect(problems(worktreesRemoveResult, result)).toEqual([]);
      expect(result.removed).toHaveLength(1);
    } finally {
      strictIds = true;
    }
  });
});
