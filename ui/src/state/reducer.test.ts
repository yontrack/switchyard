import { describe, expect, it } from 'vitest';
import { makeCard, makeStatus } from '../test/factories';
import { initialState, mergeCardRead, reducer, type Action, type AppState } from './reducer';
import { boardCards, focusedGroup, groupCards, groupTotal, viewCardList } from './selectors';
import type { Board, CardStatusEvent } from '../core/types';

const board: Board = {
  id: 'board-1',
  name: 'B',
  position: 0,
  archivedAt: null,
  createdAt: 0,
  updatedAt: 0,
  cardCount: 0,
  repositories: [],
  claudeProfileId: null,
  instructions: { text: '', source: null },
  ignoreGlobalInstructions: false,
  iconText: null,
  iconColor: null,
};

function run(state: AppState, ...actions: Action[]): AppState {
  return actions.reduce(reducer, state);
}

function withBoard(
  cards = [makeCard({ id: 'a', createdAt: 1 }), makeCard({ id: 'b', createdAt: 2 })],
) {
  return run(
    { ...initialState, boards: [board] },
    { type: 'select', selection: { kind: 'board', boardId: board.id } },
    {
      type: 'boardLoaded',
      view: {
        seq: 5,
        board,
        cards,
      },
    },
  );
}

function statusEvent(
  seq: number,
  cardId: string,
  state: Parameters<typeof makeStatus>[0],
): CardStatusEvent {
  return {
    seq,
    cardId,
    sessionId: 's',
    launchId: 'l',
    previousState: 'draft',
    status: makeStatus(state),
    cause: { event: 'launched', source: 'app' },
    at: 0,
  };
}

describe('ordering rules for live status (events.md section 2)', () => {
  it('S7: a launch with a new session id drops the previous session metadata', () => {
    let s = withBoard();
    const metadata = {
      cardId: 'a',
      sessionId: 'old',
      model: null,
      startedAt: 0,
      activeDurationMs: 0,
      cost: { usd: 2, source: 'statusLine' as const, final: true, incomplete: false },
      tokens: null,
      context: null,
      rateLimits: null,
      cliVersion: null,
      observedPermissionMode: null,
      updatedAt: 0,
    };
    s = run(s, { type: 'sessionMetadata', event: { seq: 10, metadata } });
    expect(s.metadata['a']?.sessionId).toBe('old');
    s = run(s, {
      type: 'cardStatus',
      event: { ...statusEvent(11, 'a', 'starting'), sessionId: 'new' },
    });
    expect(s.metadata['a']).toBeUndefined();
  });

  it('N11: events for a card that is not read yet are not lost to an older read', () => {
    let s = run(
      { ...initialState, boards: [board] },
      { type: 'select', selection: { kind: 'board', boardId: board.id } },
      { type: 'cardStatus', event: statusEvent(8, 'late', 'needsPermission') },
      {
        type: 'sessionExited',
        event: {
          seq: 9,
          cardId: 'late',
          sessionId: 's',
          launchId: 'l',
          outcome: 'ended',
          exit: {
            code: 0,
            signal: null,
            stopRequestedBy: null,
            sessionEndReason: null,
            reachedSessionStart: true,
            at: 0,
          },
          resumable: true,
          restartable: false,
        },
      },
    );
    s = run(s, {
      type: 'boardLoaded',
      view: {
        seq: 5,
        board,
        cards: [makeCard({ id: 'late', status: makeStatus('running'), liveSeq: 5 })],
      },
    });
    expect(s.cards['late']?.status.state).toBe('needsPermission');
    expect(s.cards['late']?.resumable).toBe(true);
    expect(s.cards['late']?.liveSeq).toBe(8);
    expect(s.unseen['late']).toBeUndefined();
    // A read that already includes the events is taken as is.
    s = run(
      { ...initialState, boards: [board] },
      { type: 'select', selection: { kind: 'board', boardId: board.id } },
      { type: 'cardStatus', event: statusEvent(8, 'x', 'needsPermission') },
      {
        type: 'boardLoaded',
        view: {
          seq: 12,
          board,
          cards: [makeCard({ id: 'x', status: makeStatus('ended'), liveSeq: 11 })],
        },
      },
    );
    expect(s.cards['x']?.status.state).toBe('ended');
  });

  it('S2: a view read for a view that is no longer selected is ignored', () => {
    let s = run(
      { ...initialState },
      { type: 'select', selection: { kind: 'view', viewId: 'builtin:needsMe' } },
    );
    s = run(s, {
      type: 'viewLoaded',
      viewId: 'builtin:allRunning',
      cards: [makeCard({ id: 'q' })],
    });
    expect(s.viewOrder).toEqual([]);
    s = run(s, { type: 'viewLoaded', viewId: 'builtin:needsMe', cards: [makeCard({ id: 'q' })] });
    expect(s.viewOrder).toEqual(['q']);
  });

  it('S1: an older board read never overwrites a newer live status', () => {
    const read = (state: Parameters<typeof makeStatus>[0], liveSeq: number): Action => ({
      type: 'boardLoaded',
      view: {
        seq: liveSeq,
        board,
        cards: [makeCard({ id: 'a', status: makeStatus(state), liveSeq })],
      },
    });
    let s = run(
      { ...initialState, boards: [board] },
      { type: 'select', selection: { kind: 'board', boardId: board.id } },
      read('running', 5),
    );
    s = run(s, { type: 'cardStatus', event: statusEvent(6, 'a', 'needsPermission') });
    expect(s.cards['a']?.status.state).toBe('needsPermission');
    s = run(s, read('running', 5)); // a board_get that was answered before event 6
    expect(s.cards['a']?.status.state).toBe('needsPermission');
    expect(s.cards['a']?.liveSeq).toBe(6);
    s = run(s, read('stuck', 9)); // a newer read does win
    expect(s.cards['a']?.status.state).toBe('stuck');
  });

  it('S1: a card that left the board is dropped by the next read', () => {
    let s = withBoard();
    s = run(s, {
      type: 'boardLoaded',
      view: { seq: 6, board, cards: [makeCard({ id: 'a' })] },
    });
    expect(Object.keys(s.cards)).toEqual(['a']);
  });

  it('drops events with seq <= the snapshot seq', () => {
    let s = withBoard();
    s = run(s, {
      type: 'snapshot',
      snapshot: {
        seq: 10,
        boards: [board],
        views: [],
        tags: [],
        settings: null as never,
        claudeProfiles: [],
        agents: [],
        startupCard: null,
        startupDialog: null,
        keepAwakeSessions: 0,
      },
    });
    s = run(s, { type: 'cardStatus', event: statusEvent(10, 'a', 'running') });
    expect(s.cards['a']?.status.state).toBe('draft');
    s = run(s, { type: 'cardStatus', event: statusEvent(11, 'a', 'running') });
    expect(s.cards['a']?.status.state).toBe('running');
  });

  it('applies a status event only if its seq is higher than what the card has', () => {
    let s = withBoard();
    s = run(s, { type: 'cardStatus', event: statusEvent(20, 'a', 'needsPermission') });
    s = run(s, { type: 'cardStatus', event: statusEvent(19, 'a', 'running') });
    expect(s.cards['a']?.status.state).toBe('needsPermission');
    expect(s.cards['a']?.liveSeq).toBe(20);
  });

  it('applies a notices event in order and ignores a stale one', () => {
    let s = withBoard();
    s = run(s, {
      type: 'cardNotices',
      event: { seq: 7, cardId: 'a', notices: [{ kind: 'degradedMode' }], at: 0 },
    });
    s = run(s, { type: 'cardNotices', event: { seq: 6, cardId: 'a', notices: [], at: 0 } });
    expect(s.cards['a']?.notices).toEqual([{ kind: 'degradedMode' }]);
  });

  it('applies a Remote Control event by the notices seq rule and keeps it against an older read', () => {
    let s = withBoard();
    const on = { requested: true, active: true, pending: null } as const;
    s = run(s, {
      type: 'cardRemoteControl',
      event: { seq: 9, cardId: 'a', remoteControl: on, at: 0 },
    });
    s = run(s, {
      type: 'cardRemoteControl',
      event: {
        seq: 8,
        cardId: 'a',
        remoteControl: { requested: false, active: false, pending: null },
        at: 0,
      },
    });
    expect(s.cards['a']?.remoteControl).toEqual(on);
    expect(s.cards['a']?.liveSeq).toBe(9);
    const older = makeCard({ id: 'a', title: 'Renamed', liveSeq: 4 });
    const merged = mergeCardRead(s.cards['a'], older, 9);
    expect(merged.title).toBe('Renamed');
    expect(merged.remoteControl).toEqual(on);
  });

  it('takes a read DTO status only when its liveSeq is >= the one we have', () => {
    const existing = makeCard({ id: 'a', status: makeStatus('needsPermission'), liveSeq: 30 });
    const older = makeCard({
      id: 'a',
      title: 'Renamed',
      status: makeStatus('running'),
      liveSeq: 25,
    });
    const merged = mergeCardRead(existing, older, 30);
    expect(merged.title).toBe('Renamed'); // other fields from the latest read
    expect(merged.status.state).toBe('needsPermission'); // status kept
    expect(merged.liveSeq).toBe(30);
    const equal = makeCard({ id: 'a', status: makeStatus('stuck'), liveSeq: 30 });
    expect(mergeCardRead(existing, equal, 30).status.state).toBe('stuck');
  });

  it('keeps the higher seq when a read arrives after an event', () => {
    let s = withBoard();
    s = run(s, { type: 'cardStatus', event: statusEvent(40, 'a', 'waitingForMe') });
    s = run(s, {
      type: 'cardRead',
      card: makeCard({ id: 'a', status: makeStatus('running'), liveSeq: 35 }),
    });
    expect(s.cards['a']?.status.state).toBe('waitingForMe');
    s = run(s, {
      type: 'cardRead',
      card: makeCard({ id: 'a', status: makeStatus('ended'), liveSeq: 41 }),
    });
    expect(s.cards['a']?.status.state).toBe('ended');
  });

  it('applies exit flags and metadata from events', () => {
    let s = withBoard();
    s = run(
      s,
      {
        type: 'sessionExited',
        event: {
          seq: 50,
          cardId: 'a',
          sessionId: 's',
          launchId: 'l',
          outcome: 'ended',
          exit: {
            code: 0,
            signal: null,
            stopRequestedBy: null,
            sessionEndReason: null,
            reachedSessionStart: true,
            at: 0,
          },
          resumable: true,
          restartable: false,
        },
      },
      {
        type: 'sessionMetadata',
        event: {
          seq: 51,
          metadata: {
            cardId: 'a',
            sessionId: 's',
            model: { id: 'opus', displayName: 'Opus' },
            startedAt: 0,
            activeDurationMs: 0,
            cost: { usd: 1.5, source: 'statusLine', final: false, incomplete: false },
            tokens: null,
            context: null,
            rateLimits: null,
            cliVersion: null,
            observedPermissionMode: null,
            updatedAt: 0,
          },
        },
      },
    );
    expect(s.cards['a']?.resumable).toBe(true);
    // The event carries one session's cost; the card's cost (the sum over its sessions) is only read.
    expect(s.cards['a']?.costUsd).toBeNull();
    expect(s.metadata['a']?.cost?.usd).toBe(1.5);
    expect(s.cards['a']?.resolvedModel?.displayName).toBe('Opus');
  });
});

describe('board state and selectors', () => {
  it("replaces a board's cards on reload and keeps other boards' cards", () => {
    let s = withBoard();
    s = run(s, { type: 'cardRead', card: makeCard({ id: 'other', boardId: 'board-9' }) });
    s = run(s, {
      type: 'boardLoaded',
      view: { seq: 6, board, cards: [makeCard({ id: 'a' })] },
    });
    expect(Object.keys(s.cards).sort()).toEqual(['a', 'other']);
  });

  it('groups by state in creation order and narrows by search matches', () => {
    let s = withBoard([
      makeCard({ id: 'a', createdAt: 20 }),
      makeCard({ id: 'b', createdAt: 10 }),
      makeCard({ id: 'c', createdAt: 5, status: makeStatus('running') }),
      makeCard({ id: 'd', createdAt: 5, status: makeStatus('starting') }),
      makeCard({ id: 'e', createdAt: 5, status: makeStatus('failed') }),
      makeCard({ id: 'f', createdAt: 5, status: makeStatus('stopped') }),
      makeCard({ id: 'g', createdAt: 5, status: makeStatus('ended') }),
    ]);
    expect(groupCards(s, 'draft').map((c) => c.id)).toEqual(['b', 'a']);
    // Same creation time: the id breaks the tie.
    expect(groupCards(s, 'working').map((c) => c.id)).toEqual(['c', 'd']);
    expect(groupCards(s, 'needsMe').map((c) => c.id)).toEqual(['e']);
    expect(groupCards(s, 'stopped').map((c) => c.id)).toEqual(['f']);
    expect(groupCards(s, 'ended').map((c) => c.id)).toEqual(['g']);
    s = run(s, { type: 'matches', ids: ['a', 'c'] });
    expect(groupCards(s, 'draft').map((c) => c.id)).toEqual(['a']);
    expect(groupTotal(s, 'draft')).toBe(2);
    expect(boardCards(s)).toHaveLength(7);
    s = run(s, { type: 'matches', ids: null });
    expect(groupCards(s, 'draft')).toHaveLength(2);
  });

  it('a card changes column when its state changes, not its place in the order', () => {
    let s = withBoard([
      makeCard({ id: 'a', createdAt: 1 }),
      makeCard({ id: 'b', createdAt: 2 }),
      makeCard({ id: 'c', createdAt: 3 }),
    ]);
    s = run(s, { type: 'cardStatus', event: statusEvent(9, 'b', 'running') });
    expect(groupCards(s, 'draft').map((c) => c.id)).toEqual(['a', 'c']);
    expect(groupCards(s, 'working').map((c) => c.id)).toEqual(['b']);
    s = run(s, { type: 'cardStatus', event: statusEvent(10, 'a', 'running') });
    expect(groupCards(s, 'working').map((c) => c.id)).toEqual(['a', 'b']);
  });

  it('lists a view in the core order, narrowed by the search', () => {
    let s = run(
      { ...initialState },
      { type: 'select', selection: { kind: 'view', viewId: 'builtin:flagged' } },
      {
        type: 'viewLoaded',
        viewId: 'builtin:flagged',
        cards: [makeCard({ id: 'a' }), makeCard({ id: 'b' })],
      },
    );
    expect(viewCardList(s).map((c) => c.id)).toEqual(['a', 'b']);
    s = run(s, { type: 'matches', ids: ['b'] });
    expect(viewCardList(s).map((c) => c.id)).toEqual(['b']);
  });

  it('opens a space on the card column and does not follow the card afterwards', () => {
    let s = withBoard([makeCard({ id: 'a', createdAt: 1, status: makeStatus('running') })]);
    expect(focusedGroup(s)).toBeNull();
    s = run(s, { type: 'openCard', cardId: 'a' });
    expect(s.columnFocus).toBe('working');
    expect(focusedGroup(s)).toBe('working');
    // The card needs me now: the open column stays.
    s = run(s, { type: 'cardStatus', event: statusEvent(9, 'a', 'needsPermission') });
    expect(focusedGroup(s)).toBe('working');
    s = run(s, { type: 'openCard', cardId: null });
    expect(s.columnFocus).toBeNull();
    expect(focusedGroup(s)).toBeNull();
  });

  it('opens on the card column when the summary arrives after the card was opened', () => {
    // A notification or the start-up card: opened first, read afterwards.
    let s = withBoard([]);
    s = run(s, { type: 'openCard', cardId: 'late' });
    expect(focusedGroup(s)).toBeNull(); // no default column, Draft least of all
    s = run(s, { type: 'switchColumn', delta: 1 });
    expect(s.columnFocus).toBeNull();
    s = run(s, {
      type: 'cardRead',
      card: makeCard({ id: 'late', status: makeStatus('needsPermission') }),
    });
    expect(focusedGroup(s)).toBe('needsMe');
    // Fixed from then on.
    s = run(s, { type: 'cardStatus', event: statusEvent(9, 'late', 'running') });
    expect(focusedGroup(s)).toBe('needsMe');
  });

  it('opens on the card column when the summary comes with the space read', () => {
    let s = run({ ...initialState, boards: [board] }, { type: 'openCard', cardId: 'a' });
    s = run(
      s,
      { type: 'select', selection: { kind: 'board', boardId: board.id } },
      {
        type: 'boardLoaded',
        view: { seq: 5, board, cards: [makeCard({ id: 'a', status: makeStatus('stopped') })] },
      },
    );
    expect(focusedGroup(s)).toBe('stopped');
  });

  it('switches the column one step, stopping at the first and the last', () => {
    let s = withBoard([makeCard({ id: 'a', status: makeStatus('draft') })]);
    s = run(s, { type: 'openCard', cardId: 'a' });
    expect(focusedGroup(s)).toBe('draft');
    s = run(s, { type: 'switchColumn', delta: -1 });
    expect(focusedGroup(s)).toBe('draft');
    s = run(s, { type: 'switchColumn', delta: 1 }, { type: 'switchColumn', delta: 1 });
    expect(focusedGroup(s)).toBe('needsMe');
    s = run(s, { type: 'setColumnFocus', group: 'ended' }, { type: 'switchColumn', delta: 1 });
    expect(focusedGroup(s)).toBe('ended');
    // With no card open there is nothing to switch.
    s = run(s, { type: 'openCard', cardId: null }, { type: 'switchColumn', delta: -1 });
    expect(s.columnFocus).toBeNull();
  });

  it('applies a settings patch at once and keeps the notifications it does not name', () => {
    const base = {
      ...initialState,
      settings: {
        notifications: {
          needsPermission: true,
          waitingForMe: true,
          stuck: true,
          failed: true,
          answerPrompt: true,
        },
        cardDetail: 'full',
        panelCollapsed: false,
        viewSpaceFilter: [],
      } as unknown as NonNullable<AppState['settings']>,
    };
    const s = run(
      base,
      {
        type: 'settingsPatched',
        patch: { cardDetail: 'reduced', notifications: { stuck: false } },
      },
      { type: 'settingsPatched', patch: { panelCollapsed: true, viewSpaceFilter: ['x'] } },
    );
    expect(s.settings).toMatchObject({
      cardDetail: 'reduced',
      panelCollapsed: true,
      viewSpaceFilter: ['x'],
      notifications: { stuck: false, failed: true },
    });
  });

  it('clears the open card when it is removed and stacks toasts', () => {
    let s = withBoard();
    s = run(s, { type: 'openCard', cardId: 'a' }, { type: 'cardRemoved', cardId: 'a' });
    expect(s.openCardId).toBeNull();
    s = run(s, { type: 'error', message: 'x' }, { type: 'error', message: 'y' });
    expect(s.toasts.map((t) => t.body)).toEqual(['x', 'y']);
    s = run(s, { type: 'dismissToast', id: s.toasts[0]?.id ?? -1 });
    expect(s.toasts).toHaveLength(1);
  });

  it('ignores board loads for a board that is no longer selected', () => {
    let s = withBoard();
    s = run(s, { type: 'select', selection: { kind: 'view', viewId: 'builtin:needsMe' } });
    const before = s.cards;
    s = run(s, { type: 'boardLoaded', view: { seq: 1, board, cards: [makeCard()] } });
    expect(s.cards).toBe(before);
  });
});

describe('start-up question toast', () => {
  it('rewords the answer-in-terminal toast', () => {
    const s = run(withBoard(), {
      type: 'notification',
      event: {
        seq: 8,
        cardId: 'a',
        kind: 'answerPrompt',
        title: 'T',
        body: 'raw core text',
        shownBySystem: false,
        at: 0,
      },
    });
    expect(s.toasts[0]?.body).toContain('choose the option that accepts');
  });
});

describe('notes on a space: undo toasts and the new card highlight', () => {
  it('keeps the action of an info toast, and gives none to a plain one', () => {
    const undo = () => undefined;
    let s = run(initialState, { type: 'info', title: 'Note deleted', message: 'Gone.' });
    s = run(s, {
      type: 'info',
      title: 'Task started',
      message: 'X is in Draft.',
      action: { label: 'Undo', run: undo },
    });
    expect(s.toasts[0]?.action).toBeUndefined();
    expect(s.toasts[1]?.action).toEqual({ label: 'Undo', run: undo });
    expect(s.toasts.map((t) => t.kind)).toEqual(['notification', 'notification']);
  });

  it('highlights a card until cleared', () => {
    expect(initialState.highlightCardId).toBeNull();
    let s = run(initialState, { type: 'highlightCard', cardId: 'a' });
    expect(s.highlightCardId).toBe('a');
    s = run(s, { type: 'highlightCard', cardId: null });
    expect(s.highlightCardId).toBeNull();
  });
});
