import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import { makeError, toCoreError } from '../core/api';
import { userMessage } from '../domain/errors';
import { clampDrawerWidth, drawerMaxWidth, DRAWER_MIN_WIDTH } from '../domain/layout';
import { cardProfileLabel } from '../domain/profiles';
import type {
  CardDetail,
  CardDirectory,
  CardSummary,
  CostEstimate,
  SessionMetadata,
  TokenCounts,
} from '../core/types';
import {
  COST_LABEL,
  failedBeforeStart,
  formatCost,
  formatElapsed,
  formatStarted,
  isFinishedState,
  isLiveState,
  modelLabel,
  NOTICE_TEXT,
} from '../domain/format';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { groupOf, GROUP_LABEL } from '../domain/columns';
import { openCard as selectOpenCard } from '../state/selectors';
import { FlagIcon, TagChip } from './CardFace';
import { FlagPopover } from './FlagPopover';
import { ColourInput } from './ColourInput';
import { Dialog, PromptDialog } from './Dialog';
import { ClearDialog, useDirtyPrompt } from './WorktreeRemoval';
import { failureError, hasLiveWorktree, removeCardWorktrees } from '../domain/worktrees';
import { Icon } from './icons';
import { IssueChip } from './IssueChip';
import {
  BranchHeader,
  findRestartBlock,
  NoticeList,
  occupiedMessage,
  RecreateBranchDialog,
  RepositoriesSection,
  SetupSection,
} from './DrawerSections';
import { StateBadge } from './StateBadge';
import {
  REMOTE_CONTROL_HELP,
  agentOffersRemoteControl,
  remoteControlHint,
} from '../domain/remoteControl';
import { TerminalView } from './TerminalView';
import { NotesPane } from './NotesPane';
import {
  clampNotesHeight,
  isNotesOpen,
  loadNotesHeight,
  noteCountWarning,
  saveNotesHeight,
  saveNotesOpen,
} from '../domain/notes';
import { NOTES_TOGGLE_EVENT, SHELL_TOGGLE_EVENT } from '../domain/shortcuts';
import {
  canOpenShell,
  clampShellHeight,
  loadShellHeight,
  saveShellHeight,
  shellWarning,
} from '../domain/shell';
import { ShellPane } from './ShellPane';
import { estimateTerminalSize, FALLBACK_SIZE, type TerminalSize } from '../terminal/size';

/** The tooltip of a button disabled while another action of the drawer runs. */
const BUSY_REASON = 'Wait for the current action to finish';

/**
 * Closing the drawer unmounts the control that had focus. Focus goes to the card that was open
 * (if it is still on screen) or else to the board or view, never to the page body.
 */
function restoreFocus(cardId: string | null): void {
  setTimeout(() => {
    const card = cardId
      ? Array.from(document.querySelectorAll<HTMLElement>('[data-card-id]')).find(
          (el) => el.dataset.cardId === cardId,
        )
      : undefined;
    (card ?? document.querySelector<HTMLElement>('main'))?.focus();
  }, 0);
}
const DEFAULT_WIDTH = 560;
const STORAGE_KEY = 'switchyard.drawerWidth';

/** The saved width, as the user left it; what is shown is clamped to the window (`useWindowWidth`). */
function loadWidth(): number {
  const raw = Number(window.localStorage.getItem(STORAGE_KEY));
  return Number.isFinite(raw) && raw >= DRAWER_MIN_WIDTH ? raw : DEFAULT_WIDTH;
}

/** The window's inner width, kept current on resize. */
function useWindowWidth(): number {
  const [width, setWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  return width;
}

/** The detail of the open card: refetched when the card, its state or any data changes. */
export function useCardDetail(card: CardSummary | null): {
  detail: CardDetail | null;
  reload: () => void;
} {
  const core = useCore();
  const { state } = useApp();
  const [detail, setDetail] = useState<CardDetail | null>(null);
  const id = card?.id ?? null;
  const updatedAt = card?.updatedAt;
  const cardState = card?.status.state;
  const version = state.dataVersion;
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (id === null) return;
    let cancelled = false;
    core
      .cardGet({ cardId: id })
      .then((d) => {
        if (!cancelled) setDetail(d);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, id, updatedAt, cardState, version, tick]);
  const reload = useCallback(() => setTick((t) => t + 1), []);
  return { detail: detail !== null && detail.id === id ? detail : null, reload };
}

function useMetadata(cardId: string, stateKey: string): SessionMetadata | null {
  const core = useCore();
  const { state } = useApp();
  const live = state.metadata[cardId] ?? null;
  const [fetched, setFetched] = useState<SessionMetadata | null>(null);
  useEffect(() => {
    let cancelled = false;
    core
      .sessionMetadata({ cardId })
      .then((m) => {
        if (!cancelled) setFetched(m);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, cardId, stateKey]);
  return live ?? fetched;
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div className="tile">
      <div className="tile__label">{label}</div>
      <div className="tile__value">{value}</div>
    </div>
  );
}

function MoveCardDialog({ card, onClose }: { card: CardSummary; onClose: () => void }) {
  const { state, actions } = useApp();
  const [boardId, setBoardId] = useState(card.boardId);
  return (
    <Dialog title="Move card to another space" onClose={onClose}>
      <div className="dialog__body form">
        <label className="field__label" htmlFor="move-board">
          Space
        </label>
        <select
          id="move-board"
          className="input"
          value={boardId}
          onChange={(e) => setBoardId(e.target.value)}
          data-autofocus
        >
          {state.boards.map((b) => (
            <option key={b.id} value={b.id}>
              {b.name}
            </option>
          ))}
        </select>
        <p className="muted">The card keeps its state, so it lands in the matching column.</p>
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn" onClick={onClose}>
          Cancel
        </button>
        <button
          type="button"
          className="btn btn--primary"
          disabled={boardId === card.boardId}
          onClick={() => {
            onClose();
            void actions.moveCard(card.id, boardId);
          }}
        >
          Move card
        </button>
      </div>
    </Dialog>
  );
}

function TagsAndColour({ card, onChanged }: { card: CardDetail; onChanged: () => void }) {
  const core = useCore();
  const { state, actions } = useApp();
  return (
    <div className="tags-colour">
      <div className="tags-colour__tags" role="group" aria-label="Card tags">
        {state.tags.length === 0 && (
          <span className="muted">No tags defined. Create them from a space.</span>
        )}
        {state.tags.map((tag) => {
          const on = card.tagIds.includes(tag.id);
          return (
            <button
              key={tag.id}
              type="button"
              className={on ? 'tag-filter tag-filter--on' : 'tag-filter'}
              aria-pressed={on}
              onClick={() => {
                const tagIds = on
                  ? card.tagIds.filter((t) => t !== tag.id)
                  : [...card.tagIds, tag.id];
                void actions.guard(core.cardSetTags({ cardId: card.id, tagIds })).then(() => {
                  onChanged();
                  void actions.refresh();
                });
              }}
            >
              <TagChip tag={tag} />
            </button>
          );
        })}
      </div>
      <div className="tags-colour__colour">
        <label htmlFor="card-colour" className="field__label">
          Card colour
        </label>
        <ColourInput
          id="card-colour"
          value={card.color ?? '#6366f1'}
          onCommit={(color) =>
            void actions.guard(core.cardSetColor({ cardId: card.id, color })).then(() => {
              onChanged();
              void actions.refresh();
            })
          }
        />
        <button
          type="button"
          className="btn btn--ghost"
          disabled={card.color === null}
          onClick={() =>
            void actions.guard(core.cardSetColor({ cardId: card.id, color: null })).then(() => {
              onChanged();
              void actions.refresh();
            })
          }
          title={card.color === null ? 'The card has no colour' : 'Remove the card colour'}
        >
          <Icon name="noColour" />
          No colour
        </button>
      </div>
    </div>
  );
}

const COST_SOURCE: Record<CostEstimate['source'], string> = {
  statusLine: 'from the CLI status line',
  costState: 'from the CLI cost record',
};
const TOKEN_SOURCE: Record<TokenCounts['source'], string> = {
  costState: 'CLI cost record',
  transcript: 'session transcript',
  costStatePlusTranscript: 'CLI cost record and transcript',
};

/** Details on demand: model, start, active time, tokens and cost with where each figure comes from. */
function SessionDetails({ cardId, stateKey }: { cardId: string; stateKey: string }) {
  const meta = useMetadata(cardId, stateKey);
  const now = useNow();
  if (!meta) return <p className="muted">No session data yet.</p>;
  const tokens = meta.tokens;
  const cost = meta.cost;
  const model = meta.model ? (meta.model.displayName ?? meta.model.id) : null;
  return (
    <dl className="details">
      <dt>Model</dt>
      <dd>{model ?? 'CLI default'}</dd>
      <dt>Started</dt>
      <dd>{meta.startedAt !== null ? formatStarted(meta.startedAt, now) : 'Not started'}</dd>
      <dt>Active duration</dt>
      <dd>{formatElapsed(meta.activeDurationMs)}</dd>
      <dt>{COST_LABEL}</dt>
      <dd>
        {cost ? (
          <>
            {formatCost(cost.usd)}
            {cost.incomplete ? ' (incomplete: the CLI reported an unknown model cost)' : ''}
            <span className="muted">
              {' '}
              {COST_SOURCE[cost.source]}, {cost.final ? 'final' : 'still running'}
            </span>
          </>
        ) : (
          'Not reported'
        )}
      </dd>
      {tokens && (
        <>
          <dt>Input tokens</dt>
          <dd>{tokens.input.toLocaleString()}</dd>
          <dt>Output tokens</dt>
          <dd>{tokens.output.toLocaleString()}</dd>
          <dt>Cache read tokens</dt>
          <dd>{tokens.cacheRead.toLocaleString()}</dd>
          <dt>Cache write tokens</dt>
          <dd>{tokens.cacheCreation.toLocaleString()}</dd>
          {tokens.thinking !== null && (
            <>
              <dt>Thinking tokens</dt>
              <dd>{tokens.thinking.toLocaleString()}</dd>
            </>
          )}
          <dt>Token source</dt>
          <dd>{TOKEN_SOURCE[tokens.source]}</dd>
        </>
      )}
      {meta.context?.usedPercentage != null && (
        <>
          <dt>Context used</dt>
          <dd>{meta.context.usedPercentage}%</dd>
        </>
      )}
      {meta.cliVersion && (
        <>
          <dt>CLI version</dt>
          <dd>{meta.cliVersion}</dd>
        </>
      )}
    </dl>
  );
}

/** The card drawer: resizable, expandable to the full window, terminal taking most of the height. */
export function Drawer() {
  const core = useCore();
  const { state, dispatch, actions } = useApp();
  const now = useNow();
  const summary = selectOpenCard(state);
  const { detail, reload } = useCardDetail(summary);
  const [savedWidth, setWidth] = useState(loadWidth);
  // The card panel never takes the room the single column strip needs (issue #26): a saved width
  // too wide for this window, or for the expanded left panel, is shown narrower, not rewritten.
  const windowWidth = useWindowWidth();
  const panelCollapsed = state.settings?.panelCollapsed ?? false;
  const width = clampDrawerWidth(savedWidth, windowWidth, panelCollapsed);
  const maxWidth = drawerMaxWidth(windowWidth, panelCollapsed);
  const [expanded, setExpanded] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [branchPrompt, setBranchPrompt] = useState<CardDirectory | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [archiving, setArchiving] = useState(false);
  const dirtyPrompt = useDirtyPrompt();
  const [moving, setMoving] = useState(false);
  const [flagging, setFlagging] = useState(false);
  const flagAnchor = useRef<HTMLSpanElement>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const dragRef = useRef<{ startX: number; startWidth: number } | null>(null);
  // The size for a launch: the mounted terminal's fitted size, else an estimate from the pane.
  const termSize = useRef<TerminalSize | null>(null);
  const emptyPane = useRef<HTMLDivElement>(null);
  const drawerRef = useRef<HTMLElement>(null);
  const onTermSize = useCallback((cols: number, rows: number) => {
    termSize.current = { cols, rows };
  }, []);
  // The live fields (state, notices, cost, model) come from the summary the events keep current;
  // the detail adds what only `card_get` carries.
  const card = detail && summary ? { ...detail, ...summary } : (detail ?? summary);
  const cardState = card?.status.state ?? 'draft';
  const live = isLiveState(cardState);
  // One terminal view per launch: the counter grows when the card goes from not live to live.
  const [track, setTrack] = useState({ cardId: '', live: false, n: 0, had: false });
  if (card && (track.cardId !== card.id || track.live !== live)) {
    const same = track.cardId === card.id;
    setTrack({
      cardId: card.id,
      live,
      n: same ? (live && !track.live ? track.n + 1 : track.n) : 0,
      had: live || (same && track.had),
    });
  }
  const showTerminal = card !== null && (live || (track.had && isFinishedState(cardState)));
  // Terminal first (issue #16): the details are hidden while a terminal is shown, and shown when
  // there is none. A flip by the user lasts until another card opens or the terminal comes or goes.
  // The launch counter is in the key, so a flip does not come back with a later terminal.
  const detailsKey = `${card?.id ?? ''}:${showTerminal}:${track.n}`;
  const [detailsOverride, setDetailsOverride] = useState({ key: '', shown: false });
  const detailsShown = detailsOverride.key === detailsKey ? detailsOverride.shown : !showTerminal;
  const detailsId = useId();
  const notesId = useId();
  // The Notes pane (issue #32): open or not is remembered per card, its height for every card.
  const openCardId = state.openCardId;
  const [notesOpen, setNotesOpen] = useState(() => openCardId !== null && isNotesOpen(openCardId));
  const [notesFocus, setNotesFocus] = useState(false);
  const [notesHeight, setNotesHeight] = useState(loadNotesHeight);
  const notesButton = useRef<HTMLButtonElement>(null);
  const toggleNotes = useCallback(() => {
    if (openCardId === null) return;
    if (notesOpen) {
      const pane = drawerRef.current?.querySelector('.notes');
      if (pane?.contains(document.activeElement)) notesButton.current?.focus();
    }
    saveNotesOpen(openCardId, !notesOpen);
    setNotesOpen(!notesOpen);
    setNotesFocus(true);
  }, [openCardId, notesOpen]);
  useEffect(() => {
    window.addEventListener(NOTES_TOGGLE_EVENT, toggleNotes);
    return () => window.removeEventListener(NOTES_TOGGLE_EVENT, toggleNotes);
  }, [toggleNotes]);
  const maxNotesHeight = useCallback(
    () => clampNotesHeight(Infinity, drawerRef.current?.clientHeight ?? 0),
    [],
  );
  const remoteId = useId();

  // The shell pane (issue #37): shown or hidden is remembered per card for this run (in the app
  // state, with the shell), its height for every card, like the Notes pane's.
  const shell = openCardId !== null ? state.shells[openCardId] : undefined;
  const shellVisible =
    shell !== undefined && openCardId !== null && (state.shellShown[openCardId] ?? true);
  const shellId = useId();
  const [shellHeight, setShellHeight] = useState(loadShellHeight);
  const [shellMaximised, setShellMaximised] = useState(false);
  if (shell === undefined && shellMaximised) setShellMaximised(false);
  const shellButton = useRef<HTMLButtonElement>(null);
  const hideShell = useCallback(() => {
    if (openCardId === null) return;
    const pane = drawerRef.current?.querySelector('.shell');
    if (pane?.contains(document.activeElement)) shellButton.current?.focus();
    dispatch({ type: 'shellShown', cardId: openCardId, shown: false });
    setShellMaximised(false);
  }, [openCardId, dispatch]);
  const toggleShell = useCallback(() => {
    if (openCardId === null) return;
    if (shellVisible) hideShell();
    else if (shell !== undefined || canOpenShell(cardState)) void actions.showShell(openCardId);
  }, [openCardId, shellVisible, shell, cardState, hideShell, actions]);
  useEffect(() => {
    window.addEventListener(SHELL_TOGGLE_EVENT, toggleShell);
    return () => window.removeEventListener(SHELL_TOGGLE_EVENT, toggleShell);
  }, [toggleShell]);
  const maxShellHeight = useCallback(
    () => clampShellHeight(Infinity, drawerRef.current?.clientHeight ?? 0),
    [],
  );

  if (!summary || !card) return null;
  const hasShell = shell !== undefined;

  // Exited before the CLI started: say why, in words (from the core's exit summary).
  const notStarted = failedBeforeStart(card);
  const offersRemote = agentOffersRemoteControl(state.agents, card.agent);

  function goToTerminal() {
    const host = drawerRef.current?.querySelector<HTMLElement>('.terminal');
    host?.scrollIntoView?.({ block: 'nearest' });
    host?.querySelector<HTMLElement>('textarea')?.focus();
  }

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = { startX: event.clientX, startWidth: width };
  }
  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const drag = dragRef.current;
    if (!drag) return;
    setWidth(
      clampDrawerWidth(
        drag.startWidth + (drag.startX - event.clientX),
        windowWidth,
        panelCollapsed,
      ),
    );
  }
  function onPointerUp() {
    dragRef.current = null;
    window.localStorage.setItem(STORAGE_KEY, String(width));
  }
  function onHandleKey(event: KeyboardEvent<HTMLDivElement>) {
    const step = event.shiftKey ? 80 : 24;
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      const delta = event.key === 'ArrowLeft' ? step : -step;
      const next = clampDrawerWidth(width + delta, windowWidth, panelCollapsed);
      setWidth(next);
      window.localStorage.setItem(STORAGE_KEY, String(next));
    }
  }

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      const err = toCoreError(e);
      setError(
        err.code === 'sessionActive'
          ? 'Stop the session first.'
          : err.details?.kind === 'validation' && err.details.reason === 'noPrimaryDirectory'
            ? 'Select a repository before starting.'
            : userMessage(err),
      );
    } finally {
      setBusy(false);
      reload();
      void actions.refresh();
    }
  }

  /**
   * Archive or delete. With the checkbox ticked the worktrees are removed first (the dialog was
   * the first confirmation); the card is left untouched when the user cancels the second
   * confirmation or when a removal fails.
   */
  async function clearCard(removeWorktrees: boolean, how: 'archive' | 'delete') {
    await run(async () => {
      if (removeWorktrees) {
        const result = await removeCardWorktrees(core, id, dirtyPrompt.ask);
        if (result === null) return;
        const failure = failureError(result, 'The card');
        if (failure) throw failure;
        if (result.skippedCardIds.length > 0) {
          throw makeError(
            'worktreeInUse',
            'A running card uses one of its worktrees. The card was not changed.',
          );
        }
        if (result.keptDirty.length > 0) {
          actions.info(
            'Worktrees kept',
            `${result.keptDirty.length === 1 ? 'A worktree with uncommitted changes was' : `${result.keptDirty.length} worktrees with uncommitted changes were`} kept on disk.`,
          );
        }
      }
      if (how === 'archive') await core.cardArchive({ cardId: id });
      else await core.cardDelete({ cardId: id, confirmed: true });
      actions.openCard(null);
      restoreFocus(null);
    });
  }

  const id = summary.id;

  function launchSize(): TerminalSize {
    const pane = emptyPane.current;
    return (
      termSize.current ??
      (pane ? estimateTerminalSize(pane.clientWidth, pane.clientHeight) : null) ??
      FALLBACK_SIZE
    );
  }
  /** Start, resume and restart: unsaved edits reach the core first, so the launch uses them. */
  async function launch(kind: 'start' | 'resume'): Promise<void> {
    await actions.flushPending(id);
    const size = launchSize();
    await (kind === 'start'
      ? core.sessionStart({ cardId: id, ...size })
      : core.sessionResume({ cardId: id, ...size }));
  }

  /** Restart; a removed worktree whose branch is gone asks the user instead of recreating silently. */
  async function startOrAsk(current: CardDetail | null): Promise<void> {
    try {
      await launch('start');
    } catch (e) {
      const err = toCoreError(e);
      if ((err.code === 'branchNotFound' || err.code === 'worktreePathOccupied') && current) {
        const block = await findRestartBlock(core, current, err);
        if (block?.kind === 'branchNotFound') {
          setBranchPrompt(block.dir);
          return;
        }
        if (block?.kind === 'worktreePathOccupied') {
          setError(occupiedMessage(block.path));
          return;
        }
      }
      throw e;
    }
  }
  const detailCard = detail;
  const hasWorktree = detailCard !== null && hasLiveWorktree(detailCard.directories);
  const primaryMissing =
    detailCard !== null && !detailCard.directories.some((d) => d.role === 'primary');
  const boardHasNoRepositories =
    (state.boards.find((b) => b.id === card.boardId)?.repositories.length ?? 0) === 0;
  // Why Start is disabled (issue #4, decision 9).
  const startBlock: string | null =
    detailCard === null || !primaryMissing
      ? null
      : detailCard.usesBoardRepositories && boardHasNoRepositories
        ? 'This space has no repositories.'
        : detailCard.usesBoardRepositories
          ? 'Select a repository to start.'
          : 'Add a primary directory to start.';
  const model = modelLabel(card);
  const profileLabel = detailCard
    ? cardProfileLabel(
        {
          hasSession: card.hasSession,
          agent: card.agent,
          claudeConfigDir: detailCard.claudeConfigDir,
        },
        state.claudeProfiles,
      )
    : null;
  const cost = card.costUsd;
  const setupOpenByDefault = !live && !isFinishedState(cardState);
  const style: CSSProperties | undefined = expanded ? undefined : { width };
  const title = card.title;
  const restartButton = (
    <button
      type="button"
      className="btn btn--primary"
      disabled={busy}
      title={busy ? BUSY_REASON : 'Start a new session for this card'}
      onClick={() => void run(() => startOrAsk(detail))}
    >
      <Icon name="restart" />
      Restart session
    </button>
  );

  // Above the details when there is no terminal (so above Prompt and setup on a draft), else
  // between the details and the terminal.
  const notesPane = (
    <div
      id={notesId}
      className="drawer__notes"
      hidden={!notesOpen}
      style={notesOpen ? { height: notesHeight } : undefined}
    >
      {notesOpen && (
        <NotesPane
          key={id}
          cardId={id}
          height={notesHeight}
          focusOnOpen={notesFocus}
          maxHeight={maxNotesHeight}
          onResize={(h, final) => {
            setNotesHeight(h);
            if (final) saveNotesHeight(h);
          }}
        />
      )}
    </div>
  );

  return (
    <aside
      ref={drawerRef}
      className={expanded ? 'drawer drawer--expanded' : 'drawer'}
      style={style}
      aria-label={`Card ${title}`}
    >
      {!expanded && (
        <div
          className="drawer__handle"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize drawer"
          aria-valuenow={width}
          aria-valuemin={DRAWER_MIN_WIDTH}
          aria-valuemax={maxWidth}
          aria-valuetext={`${width} pixels wide`}
          tabIndex={0}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onKeyDown={onHandleKey}
        />
      )}
      <header className="drawer__header">
        <div>
          <h2 className="drawer__title">{title}</h2>
          {state.selection?.kind === 'board' ? (
            <button
              type="button"
              className="drawer__state"
              title={`Show the ${GROUP_LABEL[groupOf(cardState)]} column`}
              onClick={() => {
                setExpanded(false);
                dispatch({ type: 'setColumnFocus', group: groupOf(cardState) });
              }}
            >
              <StateBadge state={cardState} backgroundTasks={card.status.backgroundTasks} />
            </button>
          ) : (
            <StateBadge state={cardState} backgroundTasks={card.status.backgroundTasks} />
          )}
          {card.flagged && (
            <p className="drawer__flag" data-testid="drawer-flag">
              <FlagIcon message={card.flagMessage} />
              {card.flagMessage !== null && (
                <span className="drawer__flag-message">{card.flagMessage}</span>
              )}
            </p>
          )}
          {card.issue !== null && (
            <p className="drawer__issue">
              <IssueChip
                issue={card.issue}
                onOpen={() => void actions.guard(core.cardIssueOpen({ cardId: id }))}
              />
            </p>
          )}
        </div>
        <div className="drawer__buttons">
          {cardState === 'draft' && (
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy || detailCard === null || primaryMissing}
              title={
                busy
                  ? BUSY_REASON
                  : detailCard === null
                    ? 'Loading the card'
                    : (startBlock ?? 'Start the session')
              }
              onClick={() => void run(() => launch('start'))}
            >
              <Icon name="play" />
              Start
            </button>
          )}
          {isFinishedState(cardState) && card.resumable && (
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy}
              title={busy ? BUSY_REASON : 'Resume the session where it stopped'}
              onClick={() => void run(() => launch('resume'))}
            >
              <Icon name="resume" />
              Resume session
            </button>
          )}
          {isFinishedState(cardState) &&
            !card.resumable &&
            card.restartable &&
            !notStarted &&
            restartButton}
          {live && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              title={busy ? BUSY_REASON : 'Stop the session'}
              onClick={() => void run(() => core.sessionStop({ cardId: id }))}
            >
              <Icon name="stop" />
              Stop
            </button>
          )}
          <button
            type="button"
            className="btn btn--ghost"
            aria-pressed={detailsShown}
            aria-controls={detailsId}
            title={detailsShown ? 'Hide the card details' : 'Show the card details'}
            onClick={() => setDetailsOverride({ key: detailsKey, shown: !detailsShown })}
          >
            <Icon name="info" />
            Details
          </button>
          <button
            ref={notesButton}
            type="button"
            className="btn btn--ghost"
            aria-pressed={notesOpen}
            aria-controls={notesId}
            title={notesOpen ? 'Hide the notes (⌥⌘N)' : 'Show the notes (⌥⌘N)'}
            onClick={toggleNotes}
          >
            <Icon name="note" />
            Notes
            {card.noteCount > 0 && <span className="drawer__count"> {card.noteCount}</span>}
          </button>
          <button
            ref={shellButton}
            type="button"
            className="btn btn--ghost"
            aria-pressed={shellVisible}
            aria-controls={shellId}
            disabled={!hasShell && !canOpenShell(cardState)}
            title={
              shellVisible
                ? 'Hide the shell; it keeps running (⌥⌘T)'
                : hasShell
                  ? 'Show the shell (⌥⌘T)'
                  : canOpenShell(cardState)
                    ? 'Open a shell in the worktree (⌥⌘T)'
                    : 'A shell opens while the card is working or needs you'
            }
            onClick={toggleShell}
          >
            <Icon name="terminal" />
            Shell
          </button>
          <button
            type="button"
            className={card.favourite ? 'btn btn--ghost btn--favourite' : 'btn btn--ghost'}
            aria-pressed={card.favourite}
            title={card.favourite ? 'Remove from favourites' : 'Add to favourites'}
            onClick={() => void actions.setFavourite(card.id, !card.favourite)}
          >
            <Icon name={card.favourite ? 'starFilled' : 'star'} />
            Favourite
          </button>
          <span ref={flagAnchor} className="drawer__flag-anchor">
            <button
              type="button"
              className={card.flagged ? 'btn btn--ghost btn--flagged' : 'btn btn--ghost'}
              aria-pressed={card.flagged}
              title={card.flagged ? 'Edit or clear the flag' : 'Flag the card'}
              onClick={() => setFlagging((f) => !f)}
            >
              <Icon name="flag" />
              Flag
            </button>
          </span>
          <button
            type="button"
            className="btn btn--ghost"
            title="Rename the card"
            onClick={() => setRenaming(true)}
          >
            <Icon name="pencil" />
            Rename
          </button>
          <button
            type="button"
            className="btn btn--ghost"
            aria-pressed={expanded}
            title={expanded ? 'Restore the drawer' : 'Expand to the full window'}
            onClick={() => setExpanded((e) => !e)}
          >
            <Icon name={expanded ? 'restore' : 'expand'} />
            {expanded ? 'Restore' : 'Expand'}
          </button>
          <button
            type="button"
            className="btn btn--icon"
            aria-label="Close card"
            title="Close the card"
            onClick={() => {
              actions.openCard(null);
              restoreFocus(id);
            }}
          >
            <Icon name="close" />
          </button>
        </div>
      </header>

      {flagging && (
        <FlagPopover card={card} anchor={flagAnchor} onClose={() => setFlagging(false)} />
      )}

      {(card.notices.length > 0 ||
        notStarted ||
        error !== null ||
        (startBlock !== null && cardState === 'draft')) && (
        <div className="drawer__status">
          <NoticeList notices={card.notices} onGoToTerminal={goToTerminal} />
          {notStarted && (
            <div role="status" className="notice notice--failedBeforeStart">
              {NOTICE_TEXT.failedBeforeStart}
              {detail && <> {restartButton}</>}
            </div>
          )}
          {startBlock !== null && cardState === 'draft' && <p className="muted">{startBlock}</p>}
          {error && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}
        </div>
      )}

      {!showTerminal && notesPane}
      <div
        id={detailsId}
        role="region"
        aria-label="Card details"
        hidden={!detailsShown}
        className={showTerminal ? 'drawer__info drawer__info--compact' : 'drawer__info'}
      >
        <div className="tiles">
          <Tile label="Model" value={model ?? 'CLI default'} />
          <Tile
            label="Started"
            value={
              card.sessionStartedAt ? formatStarted(card.sessionStartedAt, now) : 'Not started'
            }
          />
          <Tile label={COST_LABEL} value={cost !== null ? formatCost(cost) : 'None yet'} />
        </div>

        {profileLabel !== null && (
          <p className="claude-profile">
            Claude profile: <strong>{profileLabel}</strong>
          </p>
        )}

        {detailCard && <BranchHeader card={detailCard} />}
        {detailCard && (
          <RepositoriesSection
            // The live summary knows about a session before the detail is read again.
            card={{ ...detailCard, hasSession: card.hasSession }}
            onChanged={() => {
              reload();
              void actions.refresh();
            }}
          />
        )}

        {offersRemote && (
          <div className="field__check">
            <label className="check" htmlFor={remoteId}>
              <input
                id={remoteId}
                type="checkbox"
                role="switch"
                checked={card.remoteControl.requested}
                disabled={busy}
                aria-describedby={`${remoteId}-help`}
                onChange={(e) => {
                  const remoteControl = e.target.checked;
                  void run(() => core.cardUpdate({ cardId: id, patch: { remoteControl } }));
                }}
              />
              Remote Control
            </label>
            <p id={`${remoteId}-help`} className="muted setting__hint">
              {REMOTE_CONTROL_HELP} {remoteControlHint(card.remoteControl, live)}
            </p>
          </div>
        )}

        <div className="session-actions">
          <button
            type="button"
            className="btn"
            title="Move the card to another space"
            onClick={() => setMoving(true)}
          >
            <Icon name="move" />
            Move to space
          </button>
          <button
            type="button"
            className="btn"
            disabled={live}
            title={live ? 'Stop the session first' : 'Archive the card'}
            onClick={() =>
              hasWorktree || hasShell ? setArchiving(true) : void clearCard(false, 'archive')
            }
          >
            <Icon name="archive" />
            Archive
          </button>
          <button
            type="button"
            className="btn btn--danger"
            disabled={live}
            title={live ? 'Stop the session first' : 'Delete the card'}
            onClick={() => setDeleting(true)}
          >
            <Icon name="trash" />
            Delete
          </button>
        </div>

        {detailCard && (
          <details className="fold" open={setupOpenByDefault}>
            <summary>Prompt and setup</summary>
            <SetupSection
              card={detailCard}
              onChanged={() => {
                reload();
                void actions.refresh();
              }}
            />
          </details>
        )}
        {detailCard && (
          <details className="fold">
            <summary>Tags and colour</summary>
            <TagsAndColour card={detailCard} onChanged={reload} />
          </details>
        )}
        <details className="fold">
          <summary>Session details</summary>
          <SessionDetails cardId={id} stateKey={`${cardState}:${card.liveSeq}`} />
        </details>
      </div>

      {showTerminal && notesPane}
      {/* Hidden, not unmounted, while the shell has the full height: the view stays attached. */}
      <div className="drawer__session" hidden={shellVisible && shellMaximised}>
        {showTerminal ? (
          <TerminalView
            key={`${id}:${track.n}`}
            cardId={id}
            label={title}
            branch={card.branchName}
            remoteActive={card.remoteControl.active}
            onSize={onTermSize}
          />
        ) : (
          <div className="terminal terminal--empty" ref={emptyPane}>
            <p className="muted">
              {cardState === 'draft'
                ? 'The terminal opens when you start the card.'
                : card.resumable
                  ? 'The session ended. Resume it to open the terminal again. Scrollback is not kept.'
                  : 'The session ended. Restart it to open a terminal.'}
            </p>
          </div>
        )}
      </div>
      <div id={shellId} className="drawer__shell" hidden={!shellVisible}>
        {shellVisible && shell !== undefined && (
          <ShellPane
            cardId={id}
            label={title}
            shell={shell}
            height={shellHeight}
            maxHeight={maxShellHeight}
            maximised={shellMaximised}
            onResize={(h, final) => {
              setShellHeight(h);
              if (final) saveShellHeight(h);
            }}
            onMaximise={setShellMaximised}
            onHide={hideShell}
          />
        )}
      </div>

      {renaming && (
        <PromptDialog
          title="Rename card"
          label="Card title"
          initial={title}
          submitLabel="Rename"
          onCancel={() => setRenaming(false)}
          onSubmit={(name) => {
            setRenaming(false);
            void run(() => core.cardUpdate({ cardId: id, patch: { title: name } }));
          }}
        />
      )}
      {branchPrompt && (
        <RecreateBranchDialog
          dir={branchPrompt}
          onCancel={() => setBranchPrompt(null)}
          onRecreate={() => {
            const dir = branchPrompt;
            setBranchPrompt(null);
            void run(async () => {
              await core.worktreeCreate({ cardId: id, directoryId: dir.id, recreateBranch: true });
              await startOrAsk(await core.cardGet({ cardId: id }));
            });
          }}
        />
      )}
      {moving && <MoveCardDialog card={card} onClose={() => setMoving(false)} />}
      {deleting && (
        <ClearDialog
          title="Delete card"
          message={
            (card.hasSession
              ? 'This card has a session. Deleting it removes the card, its session history and its cost record. This cannot be undone.'
              : 'Delete this card? This cannot be undone.') +
            (card.attachmentCount > 0
              ? ` Its ${card.attachmentCount} attached ${card.attachmentCount === 1 ? 'file' : 'files'} will be deleted too.`
              : '') +
            (card.noteCount > 0 ? ` ${noteCountWarning(card.noteCount)}` : '') +
            (hasShell ? ` ${shellWarning(1, true)}` : '')
          }
          confirmLabel="Delete card"
          showCheckbox={hasWorktree}
          defaultChecked
          onCancel={() => setDeleting(false)}
          onConfirm={(remove) => {
            setDeleting(false);
            void clearCard(remove, 'delete');
          }}
        />
      )}
      {archiving && (
        <ClearDialog
          title="Archive card"
          message={`Archive this card? The Archived dialog restores it.${hasShell ? ` ${shellWarning(1, true)}` : ''}`}
          confirmLabel="Archive card"
          danger={false}
          showCheckbox={hasWorktree}
          defaultChecked={false}
          onCancel={() => setArchiving(false)}
          onConfirm={(remove) => {
            setArchiving(false);
            void clearCard(remove, 'archive');
          }}
        />
      )}
      {dirtyPrompt.dialog}
    </aside>
  );
}
