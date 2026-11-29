import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import { toCoreError } from '../core/api';
import { userMessage } from '../domain/errors';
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
  formatCost,
  formatElapsed,
  formatStarted,
  isLiveState,
  modelLabel,
  NOTICE_TEXT,
} from '../domain/format';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { openCard as selectOpenCard } from '../state/selectors';
import { TagChip } from './CardFace';
import { ColourInput } from './ColourInput';
import { ConfirmDialog, Dialog, PromptDialog } from './Dialog';
import {
  findRestartBlock,
  NoticeList,
  occupiedMessage,
  RecreateBranchDialog,
  RepositoriesSection,
  SetupSection,
} from './DrawerSections';
import { StateBadge } from './StateBadge';
import { TerminalView } from './TerminalView';
import { estimateTerminalSize, FALLBACK_SIZE, type TerminalSize } from '../terminal/size';

const MIN_WIDTH = 380;
const maxWidth = () => Math.max(MIN_WIDTH, window.innerWidth - 320);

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

function loadWidth(): number {
  const raw = Number(window.localStorage.getItem(STORAGE_KEY));
  return Number.isFinite(raw) && raw >= MIN_WIDTH ? raw : DEFAULT_WIDTH;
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
  const core = useCore();
  const { state, actions } = useApp();
  const [boardId, setBoardId] = useState(card.boardId);
  const [columns, setColumns] = useState<{ id: string; name: string }[]>([]);
  const [columnId, setColumnId] = useState(card.columnId);
  useEffect(() => {
    let cancelled = false;
    core
      .boardGet({ boardId })
      .then((v) => {
        if (cancelled) return;
        setColumns(v.columns.map((c) => ({ id: c.id, name: c.name })));
        setColumnId((current) =>
          v.columns.some((c) => c.id === current) ? current : (v.columns[0]?.id ?? ''),
        );
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [core, boardId]);
  return (
    <Dialog title="Move card to another board" onClose={onClose}>
      <div className="dialog__body form">
        <label className="field__label" htmlFor="move-board">
          Board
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
        <label className="field__label" htmlFor="move-column">
          Column
        </label>
        <select
          id="move-column"
          className="input"
          value={columnId}
          onChange={(e) => setColumnId(e.target.value)}
        >
          {columns.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn" onClick={onClose}>
          Cancel
        </button>
        <button
          type="button"
          className="btn btn--primary"
          disabled={columnId === ''}
          onClick={() => {
            onClose();
            void actions.moveCard(card.id, boardId, columnId, 99_999);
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
          <span className="muted">No tags defined. Create them from the board.</span>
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
        >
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
  const { state, actions } = useApp();
  const now = useNow();
  const summary = selectOpenCard(state);
  const { detail, reload } = useCardDetail(summary);
  const [width, setWidth] = useState(loadWidth);
  const [expanded, setExpanded] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [branchPrompt, setBranchPrompt] = useState<CardDirectory | null>(null);
  const [deleting, setDeleting] = useState(false);
  // "Set working directory" opens the setup section and puts the cursor on the path field.
  const [setupForced, setSetupForced] = useState<string | null>(null);
  const [focusPath, setFocusPath] = useState(0);
  const [moving, setMoving] = useState(false);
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
  const showTerminal =
    card !== null && (live || (track.had && (cardState === 'ended' || cardState === 'failed')));

  useEffect(() => {
    if (focusPath === 0) return;
    drawerRef.current
      ?.querySelector<HTMLInputElement>('input[aria-label="Primary directory path"]')
      ?.focus();
  }, [focusPath]);

  if (!summary || !card) return null;

  // Failed after the start-up question and before ever running: say why, in words.
  const exit = card.status.exit;
  const failedBeforeStart =
    cardState === 'failed' &&
    state.startupPrompt[card.id] === true &&
    exit !== null &&
    exit.code !== null &&
    exit.code !== 0 &&
    exit.stopRequestedBy === null;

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
    const max = maxWidth();
    setWidth(Math.min(max, Math.max(MIN_WIDTH, drag.startWidth + (drag.startX - event.clientX))));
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
      const next = Math.min(maxWidth(), Math.max(MIN_WIDTH, width + delta));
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
            ? 'Add a primary directory before starting.'
            : userMessage(err),
      );
    } finally {
      setBusy(false);
      reload();
      void actions.refresh();
    }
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
  function chooseDirectory() {
    setSetupForced(id);
    setFocusPath((n) => n + 1);
  }
  const primaryMissing =
    detailCard !== null && !detailCard.directories.some((d) => d.role === 'primary');
  const model = modelLabel(card);
  const cost = card.costUsd;
  const setupOpenByDefault = !live && !(cardState === 'ended' || cardState === 'failed');
  const style: CSSProperties | undefined = expanded ? undefined : { width };
  const title = card.title;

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
          aria-valuemin={MIN_WIDTH}
          aria-valuemax={maxWidth()}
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
          <StateBadge state={cardState} />
        </div>
        <div className="drawer__buttons">
          <button type="button" className="btn btn--ghost" onClick={() => setRenaming(true)}>
            Rename
          </button>
          <button
            type="button"
            className="btn btn--ghost"
            aria-pressed={expanded}
            onClick={() => setExpanded((e) => !e)}
          >
            {expanded ? 'Restore' : 'Expand'}
          </button>
          <button
            type="button"
            className="btn btn--icon"
            aria-label="Close card"
            onClick={() => {
              actions.openCard(null);
              restoreFocus(id);
            }}
          >
            ✕
          </button>
        </div>
      </header>

      <div className="tiles">
        <Tile label="Model" value={model ?? 'CLI default'} />
        <Tile
          label="Started"
          value={card.sessionStartedAt ? formatStarted(card.sessionStartedAt, now) : 'Not started'}
        />
        <Tile label={COST_LABEL} value={cost !== null ? formatCost(cost) : 'None yet'} />
      </div>

      <div className={showTerminal ? 'drawer__info drawer__info--compact' : 'drawer__info'}>
        <NoticeList notices={card.notices} onGoToTerminal={goToTerminal} />
        {failedBeforeStart && (
          <div role="status" className="notice notice--failedBeforeStart">
            {NOTICE_TEXT.failedBeforeStart}
            {detail && card.restartable && (
              <>
                {' '}
                <button
                  type="button"
                  className="btn btn--primary"
                  disabled={busy}
                  onClick={() => void run(() => startOrAsk(detail))}
                >
                  Restart session
                </button>
              </>
            )}
          </div>
        )}
        {detailCard && (
          <RepositoriesSection
            card={detailCard}
            onChooseDirectory={chooseDirectory}
            onChanged={() => {
              reload();
              void actions.refresh();
            }}
          />
        )}

        <div className="session-actions">
          {cardState === 'draft' && (
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy || detailCard === null || primaryMissing}
              aria-describedby={primaryMissing ? 'start-needs-directory' : undefined}
              onClick={() => void run(() => launch('start'))}
            >
              Start
            </button>
          )}
          {primaryMissing && cardState === 'draft' && (
            <span id="start-needs-directory" className="session-actions__hint">
              Choose a working directory first.{' '}
              <button type="button" className="btn btn--ghost" onClick={chooseDirectory}>
                Choose directory
              </button>
            </span>
          )}
          {(cardState === 'ended' || cardState === 'failed') && card.resumable && (
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy}
              onClick={() => void run(() => launch('resume'))}
            >
              Resume session
            </button>
          )}
          {(cardState === 'ended' || cardState === 'failed') &&
            !card.resumable &&
            card.restartable && (
              <button
                type="button"
                className="btn btn--primary"
                disabled={busy}
                onClick={() => void run(() => startOrAsk(detail))}
              >
                Restart session
              </button>
            )}
          {live && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void run(() => core.sessionStop({ cardId: id }))}
            >
              Stop
            </button>
          )}
          <button type="button" className="btn" onClick={() => setMoving(true)}>
            Move to board
          </button>
          <button
            type="button"
            className="btn"
            disabled={live}
            title={live ? 'Stop the session first' : undefined}
            onClick={() =>
              void run(() =>
                core.cardArchive({ cardId: id }).then(() => {
                  actions.openCard(null);
                  restoreFocus(null);
                }),
              )
            }
          >
            Archive
          </button>
          <button
            type="button"
            className="btn btn--danger"
            disabled={live}
            title={live ? 'Stop the session first' : undefined}
            onClick={() => setDeleting(true)}
          >
            Delete
          </button>
        </div>
        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        {detailCard && (
          <details className="fold" open={setupOpenByDefault || setupForced === id}>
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

      {showTerminal ? (
        <TerminalView key={`${id}:${track.n}`} cardId={id} label={title} onSize={onTermSize} />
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
        <ConfirmDialog
          title="Delete card"
          message={
            card.hasSession
              ? 'This card has a session. Deleting it removes the card, its session history and its cost record. Worktrees stay on disk. This cannot be undone.'
              : 'Delete this card? This cannot be undone.'
          }
          confirmLabel="Delete card"
          onCancel={() => setDeleting(false)}
          onConfirm={() => {
            setDeleting(false);
            void run(async () => {
              await core.cardDelete({ cardId: id, confirmed: true });
              actions.openCard(null);
              restoreFocus(null);
            });
          }}
        />
      )}
    </aside>
  );
}
