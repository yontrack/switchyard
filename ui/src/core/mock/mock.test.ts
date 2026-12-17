import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MockCore, seedDemo } from '.';
import { base64ToText, textToBase64 } from '../base64';
import type {
  CardCreateRequest,
  CardDetail,
  CardStatusEvent,
  CoreError,
  CoreEventMap,
  CoreEventName,
  SessionState,
  TerminalFrame,
} from '../types';

const REPO = '/Users/demo/projects/shop-web';
const inPlace = [{ role: 'primary' as const, path: REPO, mode: 'inPlace' as const }];

async function setup(opts: { trustPrompt?: boolean } = {}) {
  const core = new MockCore({ stepMs: 1000, ...opts });
  const board = await core.boardCreate({ name: 'Platform' });
  const card = await core.cardCreate(newCard(board.id));
  return { core, board, card };
}

function newCard(boardId: string, extra: Partial<CardCreateRequest> = {}) {
  return {
    boardId,
    title: 'Fix it',
    model: null,
    permissionMode: null,
    directories: inPlace,
    ...extra,
  } satisfies CardCreateRequest;
}

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (error) {
    return error as CoreError;
  }
  throw new Error('expected a rejection');
}

/** `session_stop` resolves when the signal is sent; the process ends on a later tick. */
async function stopped(core: MockCore, cardId: string): Promise<void> {
  await core.sessionStop({ cardId });
  await vi.advanceTimersByTimeAsync(0);
}

async function record<K extends CoreEventName>(core: MockCore, name: K) {
  const events: CoreEventMap[K][] = [];
  await core.on(name, (p) => events.push(p));
  return events;
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('boards, columns and ordering', () => {
  it('validates names: trimmed, 1 to 200 characters', async () => {
    const core = new MockCore();
    const err = await rejection(core.boardCreate({ name: '   ' }));
    expect(err.code).toBe('invalidArgument');
    expect(err.details).toMatchObject({ kind: 'validation', field: 'name' });
    expect((await rejection(core.boardCreate({ name: 'x'.repeat(201) }))).code).toBe(
      'invalidArgument',
    );
    expect((await core.boardCreate({ name: '  Hi  ' })).name).toBe('Hi');
  });

  it('appends boards last, reorders with toIndex and keeps positions dense', async () => {
    const core = new MockCore();
    const a = await core.boardCreate({ name: 'A' });
    const b = await core.boardCreate({ name: 'B' });
    const c = await core.boardCreate({ name: 'C' });
    expect([a.position, b.position, c.position]).toEqual([0, 1, 2]);
    const order = await core.boardReorder({ boardId: c.id, toIndex: 0 });
    expect(order.map((x) => x.name)).toEqual(['C', 'A', 'B']);
    expect(order.map((x) => x.position)).toEqual([0, 1, 2]);
    const last = await core.boardReorder({ boardId: c.id, toIndex: 99 });
    expect(last.map((x) => x.name)).toEqual(['A', 'B', 'C']);
  });

  it('lists a board with its cards in creation order and no column', async () => {
    const { core, board } = await setup();
    await core.cardCreate(newCard(board.id, { title: 'Second' }));
    await core.cardCreate(newCard(board.id, { title: 'Third' }));
    const view = await core.boardGet({ boardId: board.id });
    expect(view.cards.map((c) => c.title)).toEqual(['Fix it', 'Second', 'Third']);
    expect(Object.keys(view).sort()).toEqual(['board', 'cards', 'seq']);
    expect(view.cards.map((c) => c.createdAt)).toEqual(
      [...view.cards.map((c) => c.createdAt)].sort((a, b) => a - b),
    );
  });

  it('refuses to unarchive a card while its board is archived', async () => {
    const { core, board, card } = await setup();
    await core.cardArchive({ cardId: card.id });
    await core.boardArchive({ boardId: board.id });
    expect((await rejection(core.cardUnarchive({ cardId: card.id }))).code).toBe('invalidState');
  });

  it('archives a board unless a card on it is live, and counts only active cards', async () => {
    const { core, board, card } = await setup();
    expect((await core.boardsList({ includeArchived: false }))[0]?.cardCount).toBe(1);
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await rejection(core.boardArchive({ boardId: board.id }))).code).toBe('sessionActive');
    await stopped(core, card.id);
    await core.boardArchive({ boardId: board.id });
    expect(await core.boardsList({})).toHaveLength(0);
    expect(await core.boardsList({ includeArchived: true })).toHaveLength(1);
    expect((await rejection(core.boardGet({ boardId: board.id }))).code).toBe('notFound');
    const back = await core.boardUnarchive({ boardId: board.id });
    expect(back.archivedAt).toBeNull();
  });
});

describe('cards', () => {
  it('creates a draft card last in card order, not flagged', async () => {
    const { core, board, card } = await setup();
    expect(card.status.state).toBe('draft');
    expect(card.hasSession).toBe(false);
    expect(card.liveSeq).toBe(0);
    expect(card.flagged).toBe(false);
    expect(card.flagMessage).toBeNull();
    const last = await core.cardCreate(newCard(board.id, { title: 'Last' }));
    const view = await core.boardGet({ boardId: board.id });
    expect(view.cards.map((c) => c.title)).toEqual(['Fix it', 'Last']);
    expect(last.createdAt).toBeGreaterThanOrEqual(card.createdAt);
  });

  it('rejects a generic card without a command', async () => {
    const { core, board } = await setup();
    const err = await rejection(core.cardCreate(newCard(board.id, { agent: 'generic' })));
    expect(err.details).toMatchObject({ field: 'genericCommand' });
  });

  it('validates directories: missing, not a repository, bad branch', async () => {
    const { core, board } = await setup();
    const make = (directories: CardCreateRequest['directories']) =>
      core.cardCreate(newCard(board.id, { directories }));
    expect(
      (await rejection(make([{ role: 'primary', path: '/missing/dir', mode: 'inPlace' }]))).code,
    ).toBe('directoryNotFound');
    expect(
      (
        await rejection(
          make([{ role: 'primary', path: '/x/plain', mode: 'newWorktree', branchName: 'a' }]),
        )
      ).code,
    ).toBe('notAGitRepository');
    expect(
      (
        await rejection(
          make([{ role: 'primary', path: REPO, mode: 'newWorktree', branchName: 'bad name' }]),
        )
      ).details,
    ).toMatchObject({ field: 'branchName' });
    expect(
      (
        await rejection(
          make([
            { role: 'primary', path: REPO, mode: 'inPlace' },
            { role: 'primary', path: REPO, mode: 'inPlace' },
          ]),
        )
      ).code,
    ).toBe('invalidArgument');
  });

  it('moves a card to another board, keeping its state, and refuses an issue already there', async () => {
    const { core, board, card } = await setup();
    const other = await core.boardCreate({ name: 'Other' });
    const moved = await core.cardMove({ cardId: card.id, toBoardId: other.id });
    expect(moved.boardId).toBe(other.id);
    expect(moved.status.state).toBe('draft');
    expect((await core.boardsList({})).map((x) => x.cardCount)).toEqual([0, 1]);
    // The same board changes nothing; an archived board is not found.
    expect((await core.cardMove({ cardId: card.id, toBoardId: other.id })).boardId).toBe(other.id);
    await core.boardArchive({ boardId: board.id });
    expect((await rejection(core.cardMove({ cardId: card.id, toBoardId: board.id }))).code).toBe(
      'notFound',
    );
  });

  it('a moved card keeps its place in creation order among the destination cards', async () => {
    const { core, board } = await setup();
    const other = await core.boardCreate({ name: 'Other' });
    const early = await core.cardCreate(newCard(board.id, { title: 'Early' }));
    await core.cardCreate(newCard(other.id, { title: 'Late' }));
    await core.cardMove({ cardId: early.id, toBoardId: other.id });
    const view = await core.boardGet({ boardId: other.id });
    expect(view.cards.map((c) => c.title)).toEqual(['Early', 'Late']);
  });

  it('moving a live card keeps its state', async () => {
    const { core, card } = await setup();
    const other = await core.boardCreate({ name: 'Other' });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const moved = await core.cardMove({ cardId: card.id, toBoardId: other.id });
    expect(moved.status.state).toBe('starting');
  });

  it('applies patch rules by state', async () => {
    const { core, card } = await setup();
    await core.cardUpdate({ cardId: card.id, patch: { draftPrompt: 'Do it', model: 'opus' } });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect(
      (await rejection(core.cardUpdate({ cardId: card.id, patch: { draftPrompt: 'x' } }))).code,
    ).toBe('invalidState');
    expect(
      (await rejection(core.cardUpdate({ cardId: card.id, patch: { model: 'sonnet' } }))).code,
    ).toBe('sessionActive');
    expect(
      (await rejection(core.cardUpdate({ cardId: card.id, patch: { agent: 'generic' } }))).code,
    ).toBe('invalidState');
    const renamed = await core.cardUpdate({ cardId: card.id, patch: { title: 'New title' } });
    expect(renamed.title).toBe('New title');
    await stopped(core, card.id);
    // ended + restartable (never confirmed? it was never started, so no evidence): editable
    const ended = await core.cardGet({ cardId: card.id });
    expect(ended.restartable).toBe(true);
    const edited = await core.cardUpdate({ cardId: card.id, patch: { draftPrompt: 'again' } });
    expect(edited.draftPrompt).toBe('again');
  });

  it('locks directories once a session exists', async () => {
    const { core, card } = await setup();
    const ok = await core.cardSetDirectories({
      cardId: card.id,
      directories: [
        ...inPlace,
        { role: 'additional', path: '/Users/demo/projects/shop-api', mode: 'inPlace' },
      ],
    });
    expect(ok.directories.map((d) => d.role)).toEqual(['primary', 'additional']);
    expect(ok.repositoryPaths).toHaveLength(2);
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const err = await rejection(core.cardSetDirectories({ cardId: card.id, directories: inPlace }));
    expect(err.code).toBe('invalidState');
  });

  it('archives, unarchives in its creation-time place, and refuses live cards', async () => {
    const { core, board, card } = await setup();
    const second = await core.cardCreate(newCard(board.id, { title: 'Second' }));
    await core.cardArchive({ cardId: card.id });
    expect((await core.boardGet({ boardId: board.id })).cards).toHaveLength(1);
    const restored = await core.cardUnarchive({ cardId: card.id });
    expect(restored.archivedAt).toBeNull();
    expect((await core.boardGet({ boardId: board.id })).cards.map((c) => c.id)).toEqual([
      card.id,
      second.id,
    ]);
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await rejection(core.cardArchive({ cardId: card.id }))).code).toBe('sessionActive');
  });

  it('archives several cards at once, all or none, and keeps flags', async () => {
    const { core, board, card } = await setup();
    const b = await core.cardCreate(newCard(board.id, { title: 'B' }));
    const c = await core.cardCreate(newCard(board.id, { title: 'C' }));
    await core.cardSetFlag({ cardId: b.id, flagged: true, message: 'keep me' });
    expect((await rejection(core.cardsArchive({ cardIds: [] }))).code).toBe('invalidArgument');
    expect((await rejection(core.cardsArchive({ cardIds: [b.id, 'nope'] }))).code).toBe('notFound');
    await core.sessionStart({ cardId: c.id, cols: 80, rows: 24 });
    expect((await rejection(core.cardsArchive({ cardIds: [b.id, c.id] }))).code).toBe(
      'sessionActive',
    );
    expect((await core.boardGet({ boardId: board.id })).cards).toHaveLength(3);
    const archived = await core.cardsArchive({ cardIds: [b.id, card.id, b.id] });
    expect(archived.map((x) => x.id)).toEqual([card.id, b.id]);
    expect(archived.every((x) => x.archivedAt !== null)).toBe(true);
    expect((await core.cardUnarchive({ cardId: b.id })).flagMessage).toBe('keep me');
    expect((await core.boardsList({}))[0]?.cardCount).toBe(2);
  });

  it('deleting a card with a session needs confirmation; a draft does not', async () => {
    const { core, board, card } = await setup();
    const draft = await core.cardCreate(newCard(board.id, { title: 'Draft' }));
    await core.cardDelete({ cardId: draft.id, confirmed: false });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await rejection(core.cardDelete({ cardId: card.id, confirmed: true }))).code).toBe(
      'sessionActive',
    );
    await stopped(core, card.id);
    const err = await rejection(core.cardDelete({ cardId: card.id, confirmed: false }));
    expect(err.code).toBe('confirmationRequired');
    expect(err.details).toMatchObject({
      kind: 'confirmation',
      confirmation: 'deleteCardWithSession',
    });
    await core.cardDelete({ cardId: card.id, confirmed: true });
    expect((await rejection(core.cardGet({ cardId: card.id }))).code).toBe('notFound');
  });

  it('sets tags and colour with validation', async () => {
    const { core, card } = await setup();
    const t1 = await core.tagCreate({ name: 'backend', color: '#6366f1' });
    const t2 = await core.tagCreate({ name: 'bug', color: '#ef4444' });
    const tagged = await core.cardSetTags({ cardId: card.id, tagIds: [t1.id, t2.id, t1.id] });
    expect(tagged.tagIds).toEqual([t1.id, t2.id]);
    expect((await core.cardSetColor({ cardId: card.id, color: '#112233' })).color).toBe('#112233');
    expect((await rejection(core.cardSetColor({ cardId: card.id, color: 'red' }))).code).toBe(
      'invalidArgument',
    );
    await core.tagDelete({ tagId: t1.id });
    expect((await core.cardGet({ cardId: card.id })).tagIds).toEqual([t2.id]);
  });

  it('tag names: unique ignoring case, max 50', async () => {
    const core = new MockCore();
    await core.tagCreate({ name: 'Bug', color: '#ef4444' });
    expect((await rejection(core.tagCreate({ name: 'bUG', color: '#ef4444' }))).code).toBe(
      'invalidArgument',
    );
    expect((await rejection(core.tagCreate({ name: 'x'.repeat(51), color: '#ef4444' }))).code).toBe(
      'invalidArgument',
    );
  });
});

describe('search and views', () => {
  it('filters by text, tag mode, state, model, repository and orders in view order', async () => {
    const { core, board } = await setup();
    const t1 = await core.tagCreate({ name: 'a', color: '#111111' });
    const t2 = await core.tagCreate({ name: 'b', color: '#222222' });
    const x = await core.cardCreate(
      newCard(board.id, {
        title: 'Alpha',
        draftPrompt: 'refactor billing',
        tagIds: [t1.id, t2.id],
        model: 'opus',
      }),
    );
    await core.cardCreate(newCard(board.id, { title: 'Beta', tagIds: [t1.id] }));
    expect((await core.cardsSearch({ filter: { text: 'BILLING' } })).map((c) => c.id)).toEqual([
      x.id,
    ]);
    expect(
      await core.cardsSearch({ filter: { tagIds: [t1.id, t2.id], tagMode: 'any' } }),
    ).toHaveLength(2);
    expect(
      await core.cardsSearch({ filter: { tagIds: [t1.id, t2.id], tagMode: 'all' } }),
    ).toHaveLength(1);
    expect(await core.cardsSearch({ filter: { models: ['OPUS'] } })).toHaveLength(1);
    expect(await core.cardsSearch({ filter: { states: ['running'] } })).toHaveLength(0);
    expect(await core.cardsSearch({ filter: { repositories: [REPO] } })).toHaveLength(3);
    expect(await core.cardsSearch({ filter: { repositories: ['/other'] } })).toHaveLength(0);
  });

  it('has exactly the seven built-in views, in order, with Needs me highlighted', async () => {
    const core = new MockCore({ seed: seedDemo });
    const views = await core.viewsList();
    expect(views.map((v) => v.id)).toEqual([
      'builtin:needsMe',
      'builtin:working',
      'builtin:stopped',
      'builtin:recentlyEnded',
      'builtin:drafts',
      'builtin:flagged',
      'builtin:favourites',
    ]);
    expect(views.map((v) => v.position)).toEqual([0, 1, 2, 3, 4, 5, 6]);
    expect(views.map((v) => v.count)).toEqual([4, 1, 1, 1, 8, 1, 1]);
    expect(views.map((v) => v.highlight)).toEqual([true, false, false, false, false, false, false]);
    expect(views.some((v) => 'builtIn' in v || 'display' in v)).toBe(false);
    expect((await rejection(core.viewCards({ viewId: 'builtin:allRunning' }))).code).toBe(
      'notFound',
    );
  });

  it('lists a view in creation order and narrows it to the boards asked for', async () => {
    const core = new MockCore({ seed: seedDemo });
    const needs = await core.viewCards({ viewId: 'builtin:needsMe' });
    expect(needs.map((c) => c.title)).toEqual([
      'Fix flaky checkout test',
      'Upgrade build pipeline',
      'Refactor billing module',
      'Crash on rotate',
    ]);
    expect(needs.map((c) => c.createdAt)).toEqual(
      [...needs.map((c) => c.createdAt)].sort((a, b) => a - b),
    );
    const [platform, mobile] = await core.boardsList({});
    const onMobile = await core.viewCards({
      viewId: 'builtin:needsMe',
      boardIds: [mobile?.id ?? ''],
    });
    expect(onMobile.map((c) => c.title)).toEqual(['Crash on rotate']);
    // Empty means every board; an unknown board matches nothing.
    expect(await core.viewCards({ viewId: 'builtin:needsMe', boardIds: [] })).toHaveLength(4);
    expect(await core.viewCards({ viewId: 'builtin:needsMe', boardIds: ['nope'] })).toEqual([]);
    // The counts of views_list ignore the filter.
    expect((await core.viewsList())[0]?.count).toBe(4);
    expect(platform?.name).toBe('Platform');
  });

  it('puts stopped cards in the Stopped view and out of Recently ended', async () => {
    const core = new MockCore({ seed: seedDemo });
    expect((await core.viewCards({ viewId: 'builtin:stopped' })).map((c) => c.title)).toEqual([
      'Cache product pages',
    ]);
    expect((await core.viewCards({ viewId: 'builtin:recentlyEnded' })).map((c) => c.title)).toEqual(
      ['Add CSV export'],
    );
  });

  it('filters by the flagged toggle', async () => {
    const core = new MockCore({ seed: seedDemo });
    const flagged = await core.cardsSearch({ filter: { flagged: true } });
    expect(flagged.map((c) => c.title)).toEqual(['Cache product pages']);
    const unflagged = await core.cardsSearch({ filter: { flagged: false } });
    expect(unflagged.some((c) => c.flagged)).toBe(false);
    expect((await core.cardsSearch({ filter: {} })).length).toBe(flagged.length + unflagged.length);
  });

  it('totals costs per board and per view', async () => {
    const core = new MockCore({ seed: seedDemo });
    const boards = await core.boardsList({});
    const platform = boards[0];
    const total = await core.costsTotals({ scope: { kind: 'board', boardId: platform?.id ?? '' } });
    expect(total.usd).toBeCloseTo(1.82 + 0.42 + 0.9 + 3.1 + 0.61 + 0.27);
    expect(total.cardCount).toBe(9); // eight from the mockup and the issue (#14), plus a stopped one
    expect(total.cardsWithCost).toBe(6);
    const needsMe = await core.costsTotals({ scope: { kind: 'view', viewId: 'builtin:needsMe' } });
    expect(needsMe.cardCount).toBe(4);
    const mobile = boards[1];
    const narrowed = await core.costsTotals({
      scope: { kind: 'view', viewId: 'builtin:needsMe', boardIds: [mobile?.id ?? ''] },
    });
    expect(narrowed.cardCount).toBe(1);
  });
});

describe('snapshot then events', () => {
  it('numbers events strictly by seq and returns the last seq in snapshots', async () => {
    const { core, card } = await setup();
    const all: number[] = [];
    for (const name of [
      'sy:card-status',
      'sy:card-notices',
      'sy:data-changed',
      'sy:notification',
      'sy:session-metadata',
      'sy:session-exited',
    ] as const) {
      await core.on(name, (p) => all.push(p.seq));
    }
    const snap = await core.appSnapshot();
    expect(snap.seq).toBe(core.currentSeq());
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(all.length).toBeGreaterThan(5);
    expect(all.every((s) => s > snap.seq)).toBe(true);
    const sorted = [...all].sort((a, b) => a - b);
    expect(new Set(all).size).toBe(all.length);
    expect(all).toEqual(sorted);
    const view = await core.boardGet({ boardId: card.boardId });
    expect(view.seq).toBe(core.currentSeq());
  });

  it('puts liveSeq on the card of every status event and read', async () => {
    const { core, card } = await setup();
    const statuses = await record(core, 'sy:card-status');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const read = await core.cardGet({ cardId: card.id });
    expect(statuses.at(-1)?.seq).toBe(read.liveSeq);
    await vi.advanceTimersByTimeAsync(1000);
    const after = await core.cardGet({ cardId: card.id });
    expect(after.liveSeq).toBeGreaterThan(read.liveSeq);
  });
});

describe('scripted session', () => {
  it('walks Draft, Starting, Running, Needs permission, Waiting for me, Ended', async () => {
    const { core, card } = await setup();
    const statuses = await record(core, 'sy:card-status');
    const notifications = await record(core, 'sy:notification');
    const exited = await record(core, 'sy:session-exited');
    const result = await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect(result.status.state).toBe('starting');
    await vi.advanceTimersByTimeAsync(10_000);
    const states: SessionState[] = statuses.map((s: CardStatusEvent) => s.status.state);
    expect(states).toEqual([
      'starting',
      'running',
      'needsPermission',
      'running',
      'waitingForMe',
      'ended',
    ]);
    expect(statuses.map((s) => s.previousState)).toEqual([
      'draft',
      'starting',
      'running',
      'needsPermission',
      'running',
      'waitingForMe',
    ]);
    expect(notifications.map((n) => n.kind)).toEqual(['needsPermission', 'waitingForMe']);
    expect(exited).toHaveLength(1);
    expect(exited[0]?.outcome).toBe('ended');
    expect(exited[0]?.resumable).toBe(true);
    const done = await core.cardGet({ cardId: card.id });
    expect(done.status.exit?.code).toBe(0);
    expect(done.resolvedModel).not.toBeNull();
    expect(done.costUsd).toBeGreaterThan(0);
  });

  it('reports model, cost and tokens, and respects notification switches', async () => {
    const { core, card } = await setup();
    await core.settingsUpdate({ patch: { notifications: { needsPermission: false } } });
    const notifications = await record(core, 'sy:notification');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect(await core.sessionMetadata({ cardId: card.id })).toBeNull();
    await vi.advanceTimersByTimeAsync(2500);
    const meta = await core.sessionMetadata({ cardId: card.id });
    expect(meta?.cost?.usd).toBeGreaterThan(0);
    expect(meta?.tokens?.input).toBeGreaterThan(0);
    await vi.advanceTimersByTimeAsync(5000);
    expect(notifications.map((n) => n.kind)).toEqual(['waitingForMe']);
  });

  it('enforces start, stop, write and resume error codes', async () => {
    const { core, card } = await setup();
    const noDir = await core.cardCreate({
      ...newCard(card.boardId),
      directories: [],
    });
    const err = await rejection(core.sessionStart({ cardId: noDir.id, cols: 80, rows: 24 }));
    expect(err.details).toMatchObject({ field: 'directories', reason: 'noPrimaryDirectory' });
    expect((await rejection(core.sessionStop({ cardId: card.id }))).code).toBe('sessionNotLive');
    expect(
      (await rejection(core.sessionWrite({ cardId: card.id, data: textToBase64('x') }))).code,
    ).toBe('sessionNotLive');
    expect(
      (await rejection(core.sessionResume({ cardId: card.id, cols: 80, rows: 24 }))).code,
    ).toBe('invalidState');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await rejection(core.sessionStart({ cardId: card.id, cols: 80, rows: 24 }))).code).toBe(
      'invalidState',
    );
    expect((await rejection(core.sessionResize({ cardId: card.id, cols: 0, rows: 24 }))).code).toBe(
      'invalidArgument',
    );
    expect(
      (await rejection(core.sessionResume({ cardId: card.id, cols: 80, rows: 24 }))).code,
    ).toBe('invalidState');
  });

  it('resumes a card with evidence and restarts one without, keeping history and cost', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    // Stop before the CLI produced any evidence: restartable, not resumable.
    await stopped(core, card.id);
    let c = await core.cardGet({ cardId: card.id });
    expect([c.resumable, c.restartable]).toEqual([false, true]);
    expect(
      (await rejection(core.sessionResume({ cardId: card.id, cols: 80, rows: 24 }))).code,
    ).toBe('notResumable');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 }); // restart
    expect(await core.sessionHistory({ cardId: card.id })).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1100); // evidence arrives with sessionStarted
    await stopped(core, card.id);
    c = await core.cardGet({ cardId: card.id });
    expect([c.resumable, c.restartable]).toEqual([true, false]);
    const first = c.costUsd;
    await core.sessionResume({ cardId: card.id, cols: 80, rows: 24 });
    expect((await core.sessionHistory({ cardId: card.id }))[0]?.launches).toHaveLength(2);
    expect((await core.cardGet({ cardId: card.id })).costUsd).toBe(first);
  });

  it('holds in Starting with the answer-the-prompt notice until Enter', async () => {
    const { core, card } = await setup({ trustPrompt: true });
    const notices = await record(core, 'sy:card-notices');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(5000);
    let c = await core.cardGet({ cardId: card.id });
    expect(c.status.state).toBe('starting');
    expect(c.notices).toEqual([{ kind: 'answerPromptInTerminal' }]);
    await core.sessionWrite({ cardId: card.id, data: textToBase64('1\r') });
    expect((await core.cardGet({ cardId: card.id })).notices).toEqual([]);
    await vi.advanceTimersByTimeAsync(1100);
    c = await core.cardGet({ cardId: card.id });
    expect(c.status.state).toBe('running');
    expect(notices.length).toBeGreaterThanOrEqual(2);
  });

  it('warns when two live cards share an in-place directory, and clears it on exit', async () => {
    const { core, board, card } = await setup();
    const other = await core.cardCreate(newCard(board.id, { title: 'Other' }));
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const result = await core.sessionStart({ cardId: other.id, cols: 80, rows: 24 });
    expect(result.warnings).toEqual([
      { kind: 'sharedWorkingDirectory', path: REPO, otherCardIds: [card.id] },
    ]);
    expect((await core.cardGet({ cardId: card.id })).notices).toEqual([
      { kind: 'sharedWorkingDirectory', path: REPO, otherCardIds: [other.id] },
    ]);
    await stopped(core, other.id);
    expect((await core.cardGet({ cardId: card.id })).notices).toEqual([]);
  });

  it('quit flow: confirmation lists live cards, confirmed quit stops them as appQuit', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const quit = await record(core, 'sy:quit-requested');
    expect(core.requestQuit()).toBe(false);
    await vi.advanceTimersByTimeAsync(0); // events reach listeners on a later tick
    expect(quit[0]).toMatchObject({ liveSessionCount: 1, cardIds: [card.id] });
    const err = await rejection(core.appQuit({ confirmed: false }));
    expect(err.details).toMatchObject({
      confirmation: 'quitWithLiveSessions',
      liveSessionCount: 1,
    });
    await core.appQuit({ confirmed: true });
    const c = await core.cardGet({ cardId: card.id });
    expect(c.status.state).toBe('stopped');
    expect(c.status.exit?.stopRequestedBy).toBe('appQuit');
    expect(c.restartable || c.resumable).toBe(true);
    expect(core.requestQuit()).toBe(true);
  });

  it('a card the user stopped before the quit ends, not stopped', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await core.sessionStop({ cardId: card.id });
    await core.appQuit({ confirmed: true });
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('ended');
  });

  it('resumes or restarts a stopped card like an ended one', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await core.appQuit({ confirmed: true });
    const stoppedCard = await core.cardGet({ cardId: card.id });
    expect(stoppedCard.status.state).toBe('stopped');
    if (stoppedCard.resumable) {
      await core.sessionResume({ cardId: card.id, cols: 80, rows: 24 });
    } else {
      await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    }
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('starting');
  });

  it('marks a crashed session failed', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    core.crashSession(card.id, 2);
    const c = await core.cardGet({ cardId: card.id });
    expect(c.status.state).toBe('failed');
    expect(c.status.exit?.code).toBe(2);
  });
});

describe('terminal channel protocol', () => {
  async function attach(core: MockCore, cardId: string) {
    const frames: TerminalFrame[] = [];
    const result = await core.terminalAttach({ cardId, cols: 100, rows: 30 }, (f) =>
      frames.push(f),
    );
    return { frames, result };
  }

  it('sends snapshot first, then output, then exited, with seq 1.. per attachment', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const { frames } = await attach(core, card.id);
    expect(frames[0]).toMatchObject({ kind: 'snapshot', seq: 1, cols: 100, rows: 30 });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(frames.map((f) => f.seq)).toEqual(frames.map((_, i) => i + 1));
    const kinds = frames.map((f) => f.kind);
    expect(kinds[1]).toBe('output');
    expect(kinds.at(-1)).toBe('exited');
    const text = frames
      .filter((f) => f.kind === 'output')
      .map((f) => base64ToText(f.data))
      .join('');
    expect(text).toContain('Do you want to make this edit?');
  });

  it('snapshot reproduces earlier output for a late attach', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(1100);
    const { frames } = await attach(core, card.id);
    const first = frames[0];
    expect(first?.kind === 'snapshot' && base64ToText(first.data)).toContain(
      'Read tests/checkout.spec.ts',
    );
  });

  it('replaces a previous attachment, detaches idempotently and never stops the session', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const a = await attach(core, card.id);
    const b = await attach(core, card.id);
    expect(a.frames.at(-1)).toMatchObject({ kind: 'detached', reason: 'replaced' });
    await core.terminalDetach({ attachmentId: b.result.attachmentId });
    await core.terminalDetach({ attachmentId: b.result.attachmentId });
    expect(b.frames.at(-1)).toMatchObject({ kind: 'detached', reason: 'requested' });
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('starting');
  });

  it('echoes written input, acks are recorded, unknown acks are notFound, resize sends a frame', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    const { frames, result } = await attach(core, card.id);
    await core.sessionWrite({ cardId: card.id, data: textToBase64('hi') });
    expect(frames.at(-1)).toMatchObject({ kind: 'output' });
    await core.terminalAck({ attachmentId: result.attachmentId, seq: 2 });
    expect(core.ackedSeq(result.attachmentId)).toBe(2);
    expect((await rejection(core.terminalAck({ attachmentId: 'nope', seq: 1 }))).code).toBe(
      'notFound',
    );
    await core.sessionResize({ cardId: card.id, cols: 120, rows: 40 });
    expect(frames.at(-1)).toMatchObject({ kind: 'resized', cols: 120, rows: 40 });
  });

  it('refuses to attach to a card without a live session', async () => {
    const { core, card } = await setup();
    expect(
      (await rejection(core.terminalAttach({ cardId: card.id, cols: 80, rows: 24 }, () => {})))
        .code,
    ).toBe('sessionNotLive');
  });
});

describe('worktrees', () => {
  async function worktreeCard() {
    const ctx = await setup();
    const card = await ctx.core.cardCreate(
      newCard(ctx.board.id, {
        title: 'WT',
        directories: [{ role: 'primary', path: REPO, mode: 'newWorktree', branchName: 'fix/a' }],
      }),
    );
    await ctx.core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await stopped(ctx.core, card.id);
    const detail: CardDetail = await ctx.core.cardGet({ cardId: card.id });
    const worktree = detail.directories[0]?.worktree;
    if (!worktree) throw new Error('worktree not created');
    return { ...ctx, card: detail, worktree };
  }

  it('creates pending worktrees at session start and shows them in the card', async () => {
    const { card, worktree, core } = await worktreeCard();
    expect(worktree.branch).toBe('fix/a');
    expect(card.directories[0]?.effectivePath).toBe(worktree.path);
    expect(await core.worktreeList({ cardId: card.id })).toHaveLength(1);
  });

  it('removes a clean worktree after one confirmation with a single-use token', async () => {
    const { core, worktree, card } = await worktreeCard();
    const first = await rejection(core.worktreeRemove({ worktreeId: worktree.id }));
    expect(first.code).toBe('confirmationRequired');
    expect(first.details).toMatchObject({
      confirmation: 'removeWorktree',
      worktreePath: worktree.path,
    });
    const token = first.details?.kind === 'confirmation' ? (first.details.token ?? '') : '';
    expect(token).toMatch(/^[0-9a-f]{32}$/);
    // a wrong kind is rejected and consumes the token
    const wrong = await rejection(
      core.worktreeRemove({
        worktreeId: worktree.id,
        confirmation: { kind: 'removeDirtyWorktree', token },
      }),
    );
    expect(wrong.details).toMatchObject({ confirmation: 'removeWorktree' });
    const retry = await rejection(
      core.worktreeRemove({
        worktreeId: worktree.id,
        confirmation: { kind: 'removeWorktree', token },
      }),
    );
    expect(retry.code).toBe('confirmationRequired'); // used token no longer valid
    const t2 = retry.details?.kind === 'confirmation' ? (retry.details.token ?? '') : '';
    await core.worktreeRemove({
      worktreeId: worktree.id,
      confirmation: { kind: 'removeWorktree', token: t2 },
    });
    // idempotent afterwards
    await core.worktreeRemove({ worktreeId: worktree.id });
    const after = await core.cardGet({ cardId: card.id });
    expect(after.directories[0]?.worktree?.exists).toBe(false);
    expect([after.resumable, after.restartable]).toEqual([false, true]);
  });

  it('asks a second time when the worktree is dirty', async () => {
    const { core, worktree } = await worktreeCard();
    core.setWorktreeChangedFiles(worktree.id, 3);
    const d1 = await rejection(core.worktreeRemove({ worktreeId: worktree.id }));
    const tok1 = d1.details?.kind === 'confirmation' ? (d1.details.token ?? '') : '';
    const d2 = await rejection(
      core.worktreeRemove({
        worktreeId: worktree.id,
        confirmation: { kind: 'removeWorktree', token: tok1 },
      }),
    );
    expect(d2.details).toMatchObject({ confirmation: 'removeDirtyWorktree', changedFiles: 3 });
    const tok2 = d2.details?.kind === 'confirmation' ? (d2.details.token ?? '') : '';
    expect((await core.worktreeStatus({ worktreeId: worktree.id })).dirty).toBe(true);
    await core.worktreeRemove({
      worktreeId: worktree.id,
      confirmation: { kind: 'removeDirtyWorktree', token: tok2 },
    });
    expect((await core.worktreeList({ includeRemoved: false })).length).toBe(0);
  });

  it('refuses while a card with the worktree is live, before any token', async () => {
    const { core, worktree, card } = await worktreeCard();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await rejection(core.worktreeRemove({ worktreeId: worktree.id }))).code).toBe(
      'worktreeInUse',
    );
  });

  it('recreates a removed worktree on the kept branch and makes the card resumable again', async () => {
    const { core, worktree, card } = await worktreeCard();
    // give the session evidence so resumability is meaningful
    await core.sessionResume({ cardId: card.id, cols: 80, rows: 24 }).catch(() => undefined);
    const t1 = await rejection(core.worktreeRemove({ worktreeId: worktree.id }));
    const token = t1.details?.kind === 'confirmation' ? (t1.details.token ?? '') : '';
    await core.worktreeRemove({
      worktreeId: worktree.id,
      confirmation: { kind: 'removeWorktree', token },
    });
    const dirId = card.directories[0]?.id ?? '';
    const dir = await core.worktreeCreate({ cardId: card.id, directoryId: dirId });
    expect(dir.worktree?.id).toBe(worktree.id);
    expect(dir.worktree?.path).toBe(worktree.path);
    expect(dir.worktree?.removedAt).toBeNull();
    expect(await core.worktreeList({ cardId: card.id })).toHaveLength(1);
    expect(dir.worktree?.branch).toBe('fix/a');
    expect(
      (await rejection(core.worktreeCreate({ cardId: card.id, directoryId: dirId }))).code,
    ).toBe('invalidArgument');
  });

  async function removed(repoPath: string, branchName: string) {
    const ctx = await setup();
    const card = await ctx.core.cardCreate(
      newCard(ctx.board.id, {
        directories: [{ role: 'primary', path: repoPath, mode: 'newWorktree', branchName }],
      }),
    );
    await ctx.core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await stopped(ctx.core, card.id);
    const detail = await ctx.core.cardGet({ cardId: card.id });
    const directory = detail.directories[0];
    if (!directory?.worktree) throw new Error('worktree not created');
    const t1 = await rejection(ctx.core.worktreeRemove({ worktreeId: directory.worktree.id }));
    const token = t1.details?.kind === 'confirmation' ? (t1.details.token ?? '') : '';
    await ctx.core.worktreeRemove({
      worktreeId: directory.worktree.id,
      confirmation: { kind: 'removeWorktree', token },
    });
    return { ...ctx, card, directory, worktree: directory.worktree };
  }

  it('answers branchNotFound unless recreateBranch is true, and changes nothing meanwhile', async () => {
    const { core, card, directory, worktree } = await removed(REPO, 'gone/a');
    const refused = await rejection(
      core.worktreeCreate({ cardId: card.id, directoryId: directory.id }),
    );
    expect(refused.code).toBe('branchNotFound');
    expect(refused.details).toEqual({ kind: 'directory', directoryId: directory.id });
    expect((await core.worktreeList({ includeRemoved: true }))[0]?.removedAt).not.toBeNull();
    // a restart refuses the same way (recreateBranch is absent there)
    const restart = await rejection(core.sessionStart({ cardId: card.id, cols: 80, rows: 24 }));
    expect(restart.code).toBe('branchNotFound');
    expect(restart.details).toEqual({ kind: 'directory', directoryId: directory.id });
    const back = await core.worktreeCreate({
      cardId: card.id,
      directoryId: directory.id,
      recreateBranch: true,
    });
    expect([back.worktree?.id, back.worktree?.path]).toEqual([worktree.id, worktree.path]);
    // the branch exists again: a later recreation needs no flag
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
  });

  it('ignores recreateBranch when the branch exists, and rejects it with no removed worktree', async () => {
    const { core, card, directory } = await removed(REPO, 'fix/b');
    const back = await core.worktreeCreate({
      cardId: card.id,
      directoryId: directory.id,
      recreateBranch: true,
    });
    expect(back.worktree?.removedAt).toBeNull();
    expect(
      (
        await rejection(
          core.worktreeCreate({ cardId: card.id, directoryId: directory.id, recreateBranch: true }),
        )
      ).code,
    ).toBe('invalidArgument');
  });

  it('deleteBranch makes any removed worktree answer branchNotFound', async () => {
    const { core, card, directory } = await removed(REPO, 'fix/c');
    core.deleteBranch(REPO, 'fix/c');
    expect(
      (await rejection(core.worktreeCreate({ cardId: card.id, directoryId: directory.id }))).code,
    ).toBe('branchNotFound');
  });

  it('answers worktreePathOccupied for a repository path containing /occupied, even with recreateBranch', async () => {
    const { core, card, directory } = await removed('/Users/demo/occupied/shop', 'fix/d');
    for (const recreateBranch of [false, true]) {
      const err = await rejection(
        core.worktreeCreate({ cardId: card.id, directoryId: directory.id, recreateBranch }),
      );
      expect(err.code).toBe('worktreePathOccupied');
      expect(err.message).toContain('/mock-data/worktrees/');
      expect(err.details).toEqual({ kind: 'directory', directoryId: directory.id });
    }
    const restart = await rejection(core.sessionStart({ cardId: card.id, cols: 80, rows: 24 }));
    expect(restart.code).toBe('worktreePathOccupied');
    expect(restart.details).toEqual({ kind: 'directory', directoryId: directory.id });
    expect((await core.worktreeList({ includeRemoved: true }))[0]?.removedAt).not.toBeNull();
  });

  it('rejects a branch that already exists on a live worktree of the same repository', async () => {
    const { core, board } = await worktreeCard();
    const other = await core.cardCreate(
      newCard(board.id, {
        directories: [{ role: 'primary', path: REPO, mode: 'newWorktree', branchName: 'fix/a' }],
      }),
    );
    expect(
      (await rejection(core.sessionStart({ cardId: other.id, cols: 80, rows: 24 }))).code,
    ).toBe('branchExists');
  });
});

describe('settings', () => {
  it('validates ranges and the degraded-after rule, and patches notifications by key', async () => {
    const core = new MockCore();
    expect((await rejection(core.settingsUpdate({ patch: { stuckSilenceMinutes: 0 } }))).code).toBe(
      'invalidArgument',
    );
    expect(
      (
        await rejection(
          core.settingsUpdate({ patch: { startupNoticeSeconds: 100, degradedAfterSeconds: 50 } }),
        )
      ).code,
    ).toBe('invalidArgument');
    const next = await core.settingsUpdate({
      patch: { notifications: { stuck: false }, defaultModel: 'opus' },
    });
    expect(next.notifications).toEqual({
      needsPermission: true,
      waitingForMe: true,
      stuck: false,
      failed: true,
      answerPrompt: true,
    });
    expect(next.defaultModel).toBe('opus');
    expect((await core.settingsUpdate({ patch: { defaultModel: null } })).defaultModel).toBeNull();
  });

  it('names the field in a validation error, for every range and rule', async () => {
    const core = new MockCore();
    const cases: [Record<string, number>, string][] = [
      [{ stuckSilenceMinutes: 241 }, 'stuckSilenceMinutes'],
      [{ toolTimeoutMinutes: 0 }, 'toolTimeoutMinutes'],
      [{ toolFailureThreshold: 1 }, 'toolFailureThreshold'],
      [{ startupNoticeSeconds: 2 }, 'startupNoticeSeconds'],
      [{ degradedAfterSeconds: 9 }, 'degradedAfterSeconds'],
      [{ startupNoticeSeconds: 100, degradedAfterSeconds: 50 }, 'degradedAfterSeconds'],
    ];
    for (const [patch, field] of cases) {
      const error = await rejection(core.settingsUpdate({ patch }));
      expect(error.code).toBe('invalidArgument');
      expect(error.details).toMatchObject({ kind: 'validation', field });
    }
    // A refused patch changes nothing.
    expect((await core.settingsGet()).startupNoticeSeconds).toBe(10);
  });

  it('refuses a claude path that cannot be a program, and resets it with null', async () => {
    const core = new MockCore();
    const error = await rejection(core.settingsUpdate({ patch: { claudePath: 'claude' } }));
    expect(error.details).toMatchObject({ kind: 'validation', field: 'claudePath' });
    expect((await core.settingsUpdate({ patch: { claudePath: '/opt/claude' } })).claudePath).toBe(
      '/opt/claude',
    );
    expect((await core.settingsUpdate({ patch: {} })).claudePath).toBe('/opt/claude');
    expect((await core.settingsUpdate({ patch: { claudePath: null } })).claudePath).toBeNull();
  });

  it('reports a changed agent probe', async () => {
    const core = new MockCore();
    core.setAgentVersion('claudeCode', '9.9.9', false);
    const claude = (await core.agentsList()).find((a) => a.kind === 'claudeCode');
    expect(claude).toMatchObject({ version: '9.9.9', versionTested: false });
    expect((await core.appSnapshot()).agents.find((a) => a.kind === 'claudeCode')?.version).toBe(
      '9.9.9',
    );
  });
});

describe('settings of issue #26', () => {
  it('keeps the card detail, the panel state and the shared view space filter', async () => {
    const core = new MockCore();
    const a = await core.boardCreate({ name: 'A' });
    const b = await core.boardCreate({ name: 'B' });
    const defaults = await core.settingsGet();
    expect(defaults).toMatchObject({
      cardDetail: 'full',
      panelCollapsed: false,
      viewSpaceFilter: [],
    });
    const next = await core.settingsUpdate({
      patch: { cardDetail: 'reduced', panelCollapsed: true, viewSpaceFilter: [b.id, a.id, b.id] },
    });
    expect(next).toMatchObject({
      cardDetail: 'reduced',
      panelCollapsed: true,
      viewSpaceFilter: [b.id, a.id],
    });
    expect((await core.appSnapshot()).settings.viewSpaceFilter).toEqual([b.id, a.id]);
  });

  it('refuses an unknown or archived board in the space filter, and leaves archived ones out on read', async () => {
    const core = new MockCore();
    const a = await core.boardCreate({ name: 'A' });
    const b = await core.boardCreate({ name: 'B' });
    const err = await rejection(core.settingsUpdate({ patch: { viewSpaceFilter: ['nope'] } }));
    expect(err.details).toMatchObject({ field: 'viewSpaceFilter', reason: 'unknownBoard' });
    await core.settingsUpdate({ patch: { viewSpaceFilter: [a.id, b.id] } });
    await core.boardArchive({ boardId: a.id });
    expect((await core.settingsGet()).viewSpaceFilter).toEqual([b.id]);
    await core.boardUnarchive({ boardId: a.id });
    expect((await core.settingsGet()).viewSpaceFilter).toEqual([a.id, b.id]);
  });

  it('keeps the archived spaces of the space filter when the filter is written', async () => {
    const core = new MockCore();
    const a = await core.boardCreate({ name: 'A' });
    const b = await core.boardCreate({ name: 'B' });
    const c = await core.boardCreate({ name: 'C' });
    await core.settingsUpdate({ patch: { viewSpaceFilter: [a.id, b.id] } });
    await core.boardArchive({ boardId: a.id });
    // The UI only sees [B] and writes [B, C]: A, archived, is kept after the request's list.
    const written = await core.settingsUpdate({ patch: { viewSpaceFilter: [b.id, c.id] } });
    expect(written.viewSpaceFilter).toEqual([b.id, c.id]);
    await core.boardUnarchive({ boardId: a.id });
    expect((await core.settingsGet()).viewSpaceFilter).toEqual([b.id, c.id, a.id]);
    // A live space left out of the request is dropped (B); the archived one stays (A).
    await core.boardArchive({ boardId: a.id });
    await core.settingsUpdate({ patch: { viewSpaceFilter: [c.id] } });
    await core.boardUnarchive({ boardId: a.id });
    expect((await core.settingsGet()).viewSpaceFilter).toEqual([c.id, a.id]);
  });
});

describe('flags (commands.md 4.16)', () => {
  it('flags with or without a message, trims it, and clears both on unflag', async () => {
    const { core, card } = await setup();
    const events = await record(core, 'sy:data-changed');
    const plain = await core.cardSetFlag({ cardId: card.id, flagged: true });
    expect([plain.flagged, plain.flagMessage]).toEqual([true, null]);
    const withMessage = await core.cardSetFlag({
      cardId: card.id,
      flagged: true,
      message: '  look at this  ',
    });
    expect(withMessage.flagMessage).toBe('look at this');
    expect(
      (await core.cardSetFlag({ cardId: card.id, flagged: true, message: '   ' })).flagMessage,
    ).toBeNull();
    const cleared = await core.cardSetFlag({ cardId: card.id, flagged: false, message: 'ignored' });
    expect([cleared.flagged, cleared.flagMessage]).toEqual([false, null]);
    await vi.advanceTimersByTimeAsync(0);
    expect(events.flatMap((e) => e.changes).some((c) => c.entity === 'card')).toBe(true);
  });

  it('refuses a message over 200 characters and changes nothing', async () => {
    const { core, card } = await setup();
    const err = await rejection(
      core.cardSetFlag({ cardId: card.id, flagged: true, message: 'x'.repeat(201) }),
    );
    expect(err.code).toBe('invalidArgument');
    expect(err.details).toMatchObject({ field: 'message', reason: 'tooLong' });
    expect((await core.cardGet({ cardId: card.id })).flagged).toBe(false);
    const ok = await core.cardSetFlag({ cardId: card.id, flagged: true, message: 'x'.repeat(200) });
    expect(ok.flagMessage).toHaveLength(200);
    expect((await rejection(core.cardSetFlag({ cardId: 'nope', flagged: true }))).code).toBe(
      'notFound',
    );
  });

  it('keeps the 10 most recent distinct messages, most recent first', async () => {
    const { core, card } = await setup();
    const events = await record(core, 'sy:data-changed');
    for (let i = 1; i <= 11; i += 1) {
      await core.cardSetFlag({ cardId: card.id, flagged: true, message: `m${i}` });
    }
    let list = await core.flagMessagesList();
    expect(list).toHaveLength(10);
    expect(list[0]).toBe('m11');
    expect(list).not.toContain('m1');
    // Reusing one moves it to the top; an empty message is never kept.
    await core.cardSetFlag({ cardId: card.id, flagged: true, message: 'm5' });
    await core.cardSetFlag({ cardId: card.id, flagged: true, message: '' });
    list = await core.flagMessagesList();
    expect(list.slice(0, 2)).toEqual(['m5', 'm11']);
    expect(list).toHaveLength(10);
    await vi.advanceTimersByTimeAsync(0);
    expect(
      events.flatMap((e) => e.changes).filter((c) => c.entity === 'flagMessages')[0],
    ).toMatchObject({ ids: [], op: 'upsert' });
  });

  it('removes a recent message without touching the cards that carry it', async () => {
    const { core, card } = await setup();
    await core.cardSetFlag({ cardId: card.id, flagged: true, message: 'keep' });
    await core.cardSetFlag({ cardId: card.id, flagged: true, message: 'drop' });
    const events = await record(core, 'sy:data-changed');
    expect(await core.flagMessageRemove({ message: ' keep ' })).toEqual(['drop']);
    expect(await core.flagMessageRemove({ message: 'unknown' })).toEqual(['drop']);
    expect((await core.cardGet({ cardId: card.id })).flagMessage).toBe('drop');
    await core.flagMessageRemove({ message: 'drop' });
    await vi.advanceTimersByTimeAsync(0);
    expect(
      events.flatMap((e) => e.changes).filter((c) => c.entity === 'flagMessages'),
    ).toHaveLength(2);
  });

  it('survives a state change, an archive and a move', async () => {
    const { core, card } = await setup();
    const other = await core.boardCreate({ name: 'Other' });
    await core.cardSetFlag({ cardId: card.id, flagged: true, message: 'stay' });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await core.appQuit({ confirmed: true });
    expect(await core.cardGet({ cardId: card.id })).toMatchObject({
      flagged: true,
      flagMessage: 'stay',
    });
    await core.cardMove({ cardId: card.id, toBoardId: other.id });
    await core.cardArchive({ cardId: card.id });
    await core.cardUnarchive({ cardId: card.id });
    expect(await core.cardGet({ cardId: card.id })).toMatchObject({
      flagged: true,
      flagMessage: 'stay',
    });
  });
});

describe('asynchrony of the real core', () => {
  it('delivers events after the step that raised them, in seq order', async () => {
    const { core, card } = await setup();
    const seen: number[] = [];
    await core.on('sy:focus-card', (e) => seen.push(e.seq));
    core.focusCard(card.id);
    core.focusCard(card.id);
    expect(seen).toEqual([]); // not synchronously
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toHaveLength(2);
    expect(seen[1]).toBe((seen[0] ?? 0) + 1);
  });

  it('answers a snapshot with a seq whose events may still be on their way', async () => {
    const { core, card } = await setup();
    const seen: number[] = [];
    await core.on('sy:focus-card', (e) => seen.push(e.seq));
    await vi.advanceTimersByTimeAsync(0);
    core.focusCard(card.id);
    const snapshot = await core.appSnapshot();
    expect(snapshot.seq).toBe(core.currentSeq());
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toEqual([snapshot.seq]); // delivered with seq <= snapshot.seq: the UI drops it
  });

  it('runs a command only after its call returns (no synchronous effect)', async () => {
    const core = new MockCore();
    const pending = core.boardCreate({ name: 'Later' });
    expect(core.currentSeq()).toBe(0);
    await pending;
    expect(core.currentSeq()).toBe(1);
  });

  it('delays a command by the configured time', async () => {
    const delayed = new MockCore({ delayMs: { cardUpdate: 500 } });
    const board = await delayed.boardCreate({ name: 'B' });
    const made = await delayed.cardCreate(newCard(board.id));
    let done = false;
    const update = delayed.cardUpdate({ cardId: made.id, patch: { draftPrompt: 'x' } }).then(() => {
      done = true;
    });
    await vi.advanceTimersByTimeAsync(499);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(2);
    await update;
    expect(done).toBe(true);
  });

  it('holdCommand keeps every call waiting until released', async () => {
    const { core, card } = await setup();
    const release = core.holdCommand('cardUpdate');
    let done = false;
    const update = core.cardUpdate({ cardId: card.id, patch: { draftPrompt: 'late' } }).then(() => {
      done = true;
    });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(done).toBe(false);
    release();
    await update;
    expect((await core.cardGet({ cardId: card.id })).draftPrompt).toBe('late');
  });

  it('launching emits no sy:data-changed (card state changes ride on sy:card-status only)', async () => {
    const { core, card } = await setup();
    await vi.advanceTimersByTimeAsync(0); // the setup commands' own events
    const changed = await record(core, 'sy:data-changed');
    const statuses = await record(core, 'sy:card-status');
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(0);
    expect(statuses.map((s) => s.status.state)).toEqual(['starting']);
    expect(changed).toEqual([]);
  });

  it('session_stop resolves when the signal is sent and the session ends afterwards', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await core.sessionStop({ cardId: card.id });
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('starting');
    await vi.advanceTimersByTimeAsync(0);
    const c = await core.cardGet({ cardId: card.id });
    expect(c.status.state).toBe('ended');
    expect(c.status.exit?.stopRequestedBy).toBe('user');
  });

  it('orders the end of a launch as the contract says: status, notification, then session-exited', async () => {
    const { core, card } = await setup();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(0);
    const order: string[] = [];
    for (const name of [
      'sy:card-status',
      'sy:card-notices',
      'sy:notification',
      'sy:session-exited',
    ] as const) {
      await core.on(name, (e) => order.push(`${e.seq}:${name}`));
    }
    core.crashSession(card.id, 3);
    await vi.advanceTimersByTimeAsync(0);
    const names = order.map((o) => o.split(':').slice(1).join(':'));
    expect(names.indexOf('sy:card-status')).toBeLessThan(names.indexOf('sy:notification'));
    expect(names.indexOf('sy:notification')).toBeLessThan(names.indexOf('sy:session-exited'));
    expect(names.at(-1)).toBe('sy:session-exited');
    const seqs = order.map((o) => Number(o.split(':')[0]));
    expect([...seqs].sort((a, b) => a - b)).toEqual(seqs);
  });
});

describe('board repositories and cards that follow their board (commands.md 4.2 and 4.4, revision 4)', () => {
  const WEB = '/Users/demo/projects/shop-web';
  const API = '/Users/demo/projects/shop-api';

  async function boardWith(core: MockCore, repositories: { path: string; primary?: boolean }[]) {
    const board = await core.boardCreate({ name: 'Repos', repositories });
    return { board };
  }
  const draft = (boardId: string, extra: Partial<CardCreateRequest> = {}) => ({
    boardId,
    title: 'Fix the flaky test',
    model: null,
    permissionMode: null,
    ...extra,
  });

  it('creates a board with its repositories in one call and validates them first', async () => {
    const core = new MockCore();
    const board = await core.boardCreate({
      name: 'B',
      repositories: [
        { path: WEB, displayName: '  Web  ', primary: true },
        { path: API, branchPrefix: 'feat/', baseRef: ' origin/main ' },
      ],
    });
    expect(
      board.repositories.map((r) => [r.position, r.displayName, r.branchPrefix, r.baseRef]),
    ).toEqual([
      [0, 'Web', 'sy/', null],
      [1, null, 'feat/', 'origin/main'],
    ]);
    expect(board.repositories.map((r) => r.primary)).toEqual([true, false]);
    expect((await core.boardsList({})).at(0)?.repositories).toHaveLength(2);

    const before = (await core.boardsList({})).length;
    expect(
      (await rejection(core.boardCreate({ name: 'X', repositories: [{ path: '/plain/x' }] }))).code,
    ).toBe('notAGitRepository');
    expect(
      (await rejection(core.boardCreate({ name: 'X', repositories: [{ path: '/missing/x' }] })))
        .code,
    ).toBe('directoryNotFound');
    expect(
      (
        await rejection(
          core.boardCreate({
            name: 'X',
            repositories: [
              { path: WEB, primary: true },
              { path: API, primary: true },
            ],
          }),
        )
      ).code,
    ).toBe('invalidArgument');
    expect((await core.boardsList({})).length).toBe(before);
  });

  it('adds, updates, reorders, sets the primary and removes, answering the whole board', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: WEB, primary: true }]);
    const added = await core.boardRepositoryAdd({ boardId: board.id, repository: { path: API } });
    expect(added.repositories.map((r) => r.position)).toEqual([0, 1]);
    const [web, api] = added.repositories;
    if (!web || !api) throw new Error('missing');
    expect(
      (
        await rejection(
          core.boardRepositoryAdd({ boardId: board.id, repository: { path: '/plain/x' } }),
        )
      ).code,
    ).toBe('notAGitRepository');
    expect(
      (
        await rejection(
          core.boardRepositoryAdd({
            boardId: board.id,
            repository: { path: WEB, branchPrefix: 'a b/' },
          }),
        )
      ).details,
    ).toMatchObject({ field: 'branchPrefix' });

    const updated = await core.boardRepositoryUpdate({
      repositoryId: api.id,
      patch: { displayName: 'API', baseRef: 'develop', branchPrefix: '' },
    });
    expect(updated.repositories[1]).toMatchObject({
      displayName: 'API',
      baseRef: 'develop',
      branchPrefix: '',
    });
    const cleared = await core.boardRepositoryUpdate({
      repositoryId: api.id,
      patch: { displayName: null, baseRef: null },
    });
    expect(cleared.repositories[1]).toMatchObject({
      displayName: null,
      baseRef: null,
      branchPrefix: '',
    });

    const reordered = await core.boardRepositoryReorder({ repositoryId: api.id, toIndex: 0 });
    expect(reordered.repositories.map((r) => [r.id, r.position])).toEqual([
      [api.id, 0],
      [web.id, 1],
    ]);

    const moved = await core.boardRepositorySetPrimary({ boardId: board.id, repositoryId: api.id });
    expect(moved.repositories.map((r) => r.primary)).toEqual([true, false]);
    const none = await core.boardRepositorySetPrimary({ boardId: board.id, repositoryId: null });
    expect(none.repositories.some((r) => r.primary)).toBe(false);
    const other = await core.boardCreate({ name: 'Other', repositories: [{ path: WEB }] });
    const foreign = other.repositories[0];
    if (!foreign) throw new Error('missing');
    expect(
      (
        await rejection(
          core.boardRepositorySetPrimary({ boardId: board.id, repositoryId: foreign.id }),
        )
      ).code,
    ).toBe('notFound');

    const removed = await core.boardRepositoryRemove({ repositoryId: api.id });
    expect(removed.repositories.map((r) => [r.id, r.position])).toEqual([[web.id, 0]]);
    expect((await rejection(core.boardRepositoryRemove({ repositoryId: api.id }))).code).toBe(
      'notFound',
    );
  });

  it('preselects the primary on a new card and computes its directories (rule 8, branch rule)', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: WEB }, { path: API, primary: true }]);
    const [web, api] = board.repositories;
    if (!web || !api) throw new Error('missing');
    const card = await core.cardCreate(draft(board.id));
    expect(card.usesBoardRepositories).toBe(true);
    expect(
      card.directories.map((d) => [d.role, d.boardRepositoryId, d.branchName, d.mode, d.path]),
    ).toEqual([['primary', api.id, 'sy/fix-the-flaky-test', 'newWorktree', API]]);
    expect(card.branchName).toBe('sy/fix-the-flaky-test');
    expect(card.primaryPath).toBe(API);

    // The board primary is the session directory when checked; otherwise the first in board order.
    const both = await core.cardSetRepositories({
      cardId: card.id,
      repositoryIds: [web.id, api.id],
    });
    expect(both.directories.map((d) => [d.role, d.boardRepositoryId])).toEqual([
      ['primary', api.id],
      ['additional', web.id],
    ]);
    const onlyWeb = await core.cardSetRepositories({ cardId: card.id, repositoryIds: [web.id] });
    expect(onlyWeb.directories.map((d) => [d.role, d.boardRepositoryId])).toEqual([
      ['primary', web.id],
    ]);
    const noPrimaryBoard = await core.boardRepositorySetPrimary({
      boardId: board.id,
      repositoryId: null,
    });
    expect(noPrimaryBoard.repositories.some((r) => r.primary)).toBe(false);
    const empty = await core.cardSetRepositories({ cardId: card.id, repositoryIds: [] });
    expect(empty.directories).toEqual([]);
    expect(empty.primaryPath).toBeNull();
    expect(empty.branchName).toBeNull();

    // An explicit empty selection stays empty; absent means the primary, when there is one.
    const unchecked = await core.cardCreate(draft(board.id, { repositoryIds: [] }));
    expect(unchecked.directories).toEqual([]);
    const noDefault = await core.cardCreate(draft(board.id));
    expect(noDefault.directories).toEqual([]);
    const unknown = await rejection(core.cardCreate(draft(board.id, { repositoryIds: ['nope'] })));
    expect(unknown.code).toBe('notFound');
    const mixed = await rejection(
      core.cardCreate(draft(board.id, { repositoryIds: [web.id], directories: inPlace })),
    );
    expect(mixed.code).toBe('invalidArgument');
  });

  it('follows the title, the settings and the removal of repositories while a draft (rule 18)', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: WEB, primary: true }, { path: API }]);
    const [web, api] = board.repositories;
    if (!web || !api) throw new Error('missing');
    const card = await core.cardCreate(draft(board.id, { repositoryIds: [web.id, api.id] }));
    const events = await record(core, 'sy:data-changed');

    await core.cardUpdate({ cardId: card.id, patch: { title: 'Brand new title' } });
    expect((await core.cardGet({ cardId: card.id })).branchName).toBe('sy/brand-new-title');
    await core.boardRepositoryUpdate({
      repositoryId: web.id,
      patch: { branchPrefix: 'wip/', baseRef: 'develop' },
    });
    const edited = await core.cardGet({ cardId: card.id });
    expect(edited.directories[0]).toMatchObject({
      branchName: 'wip/brand-new-title',
      baseRef: 'develop',
    });
    expect(edited.directories[1]).toMatchObject({ branchName: 'sy/brand-new-title' });
    await vi.advanceTimersByTimeAsync(0);
    expect(events.at(-1)?.changes).toEqual([
      { entity: 'board', ids: [board.id], op: 'upsert' },
      { entity: 'card', ids: [card.id], op: 'upsert' },
    ]);

    await core.boardRepositoryRemove({ repositoryId: web.id });
    const after = await core.cardGet({ cardId: card.id });
    expect(after.directories.map((d) => d.boardRepositoryId)).toEqual([api.id]);
    expect(after.directories[0]?.role).toBe('primary');
  });

  it('transliterates the slug, cuts it on a dash and falls back to the card id (branch rule)', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: WEB, primary: true }]);
    const title = async (t: string) =>
      (await core.cardCreate(draft(board.id, { title: t }))).branchName;
    expect(await title("Café déjà vu: l'été!")).toBe('sy/cafe-deja-vu-l-ete');
    expect(await title('  --Hello__World--  ')).toBe('sy/hello-world');
    expect(await title(`${'abcdefghi '.repeat(8)}`)).toBe(
      'sy/abcdefghi-abcdefghi-abcdefghi-abcdefghi-abcdefghi',
    );
    expect(await title('x'.repeat(80))).toBe(`sy/${'x'.repeat(50)}`);
    const empty = await core.cardCreate(draft(board.id, { title: '!!!' }));
    expect(empty.branchName).toBe(`sy/card-${empty.id.slice(0, 8)}`);
  });

  it('resets the selection to the new board primary when a draft moves to another board', async () => {
    const core = new MockCore();
    const a = await boardWith(core, [{ path: WEB, primary: true }]);
    const b = await boardWith(core, [{ path: API }, { path: WEB, primary: true }]);
    const card = await core.cardCreate(draft(a.board.id));
    await core.cardMove({ cardId: card.id, toBoardId: b.board.id });
    const moved = await core.cardGet({ cardId: card.id });
    expect(moved.directories.map((d) => d.boardRepositoryId)).toEqual([
      b.board.repositories[1]?.id,
    ]);
    const c = await boardWith(core, [{ path: API }]);
    await core.cardMove({ cardId: card.id, toBoardId: c.board.id });
    expect((await core.cardGet({ cardId: card.id })).directories).toEqual([]);
  });

  it('stores the directories at start with a free branch (-2, -3) and locks them', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: WEB, primary: true }]);
    const first = await core.cardCreate(draft(board.id));
    const second = await core.cardCreate(draft(board.id));
    await core.sessionStart({ cardId: first.id, cols: 80, rows: 24 });
    await core.sessionStart({ cardId: second.id, cols: 80, rows: 24 });
    const a = await core.cardGet({ cardId: first.id });
    const b = await core.cardGet({ cardId: second.id });
    expect(a.branchName).toBe('sy/fix-the-flaky-test');
    expect(b.branchName).toBe('sy/fix-the-flaky-test-2');
    expect(b.directories[0]?.worktree?.branch).toBe('sy/fix-the-flaky-test-2');
    // Locked: a title change no longer moves the branch, and the selection cannot change.
    await core.cardUpdate({ cardId: first.id, patch: { title: 'Something else' } });
    expect((await core.cardGet({ cardId: first.id })).branchName).toBe('sy/fix-the-flaky-test');
    expect(
      (await rejection(core.cardSetRepositories({ cardId: first.id, repositoryIds: [] }))).code,
    ).toBe('invalidState');
    // Removing the repository is never blocked by a started card; the link goes.
    await core.boardRepositoryRemove({ repositoryId: board.repositories[0]?.id ?? '' });
    const kept = await core.cardGet({ cardId: first.id });
    expect(kept.directories[0]).toMatchObject({ boardRepositoryId: null, path: WEB });
  });

  it('starts only with a repository selected (noPrimaryDirectory)', async () => {
    const core = new MockCore();
    const empty = await boardWith(core, []);
    const card = await core.cardCreate(draft(empty.board.id));
    const err = await rejection(core.sessionStart({ cardId: card.id, cols: 80, rows: 24 }));
    expect(err.details).toMatchObject({
      kind: 'validation',
      field: 'directories',
      reason: 'noPrimaryDirectory',
    });
  });

  it('keeps cards created before revision 4 on their stored directories until "use board repositories"', async () => {
    const core = new MockCore();
    const { board } = await boardWith(core, [{ path: API, primary: true }]);
    const legacy = await core.cardCreate(draft(board.id, { directories: inPlace }));
    expect(legacy.usesBoardRepositories).toBe(false);
    expect(legacy.directories[0]).toMatchObject({
      boardRepositoryId: null,
      path: REPO,
      mode: 'inPlace',
    });
    expect(legacy.branchName).toBeNull();
    // Board changes do not reach it.
    await core.boardRepositoryRemove({ repositoryId: board.repositories[0]?.id ?? '' });
    expect((await core.cardGet({ cardId: legacy.id })).directories[0]?.path).toBe(REPO);
    const added = await core.boardRepositoryAdd({
      boardId: board.id,
      repository: { path: API, primary: true },
    });
    const switched = await core.cardSetRepositories({
      cardId: legacy.id,
      repositoryIds: [added.repositories[0]?.id ?? ''],
    });
    expect(switched.usesBoardRepositories).toBe(true);
    expect(switched.directories.map((d) => d.path)).toEqual([API]);
    // card_set_directories (legacy) switches it back to explicit directories.
    const back = await core.cardSetDirectories({ cardId: legacy.id, directories: inPlace });
    expect(back.usesBoardRepositories).toBe(false);
    expect(back.directories[0]?.boardRepositoryId).toBeNull();
  });

  it('seeds a demo board with repositories and a card created before this change', async () => {
    const core = new MockCore({ seed: seedDemo });
    const [platform] = await core.boardsList({});
    expect(platform?.repositories.filter((r) => r.primary)).toHaveLength(1);
    const cards = await core.cardsSearch({ filter: {} });
    const details = await Promise.all(cards.map((c) => core.cardGet({ cardId: c.id })));
    expect(details.some((d) => !d.usesBoardRepositories && d.directories.length > 0)).toBe(true);
    expect(details.some((d) => d.usesBoardRepositories && d.directories.length > 0)).toBe(true);
  });
});

describe('worktrees_remove (commands.md 4.9, issue #17)', () => {
  /** Three cards, each with its own worktree, none started; C is ended and the others are drafts. */
  async function wtSetup() {
    const { core, board } = await setup();
    const make = async (title: string, branch: string) => {
      const card = await core.cardCreate(
        newCard(board.id, {
          title,
          directories: [{ role: 'primary', path: REPO, mode: 'newWorktree', branchName: branch }],
        }),
      );
      const dir = (await core.cardGet({ cardId: card.id })).directories[0];
      const created = await core.worktreeCreate({ cardId: card.id, directoryId: dir?.id ?? '' });
      return { card, worktree: created.worktree as NonNullable<typeof created.worktree> };
    };
    const a = await make('A', 'fix/a');
    const b = await make('B', 'fix/b');
    const c = await make('C', 'fix/c');
    return { core, board, a, b, c };
  }

  type Core = Awaited<ReturnType<typeof wtSetup>>['core'];
  type Scope = Parameters<Core['worktreesRemove']>[0]['scope'];

  async function step(
    core: Core,
    scope: Scope,
    kind?: 'removeWorktrees' | 'removeDirtyWorktrees',
    token?: string,
  ) {
    const confirmation = kind && token !== undefined ? { kind, token } : undefined;
    const err = await rejection(
      core.worktreesRemove(confirmation ? { scope, confirmation } : { scope }),
    );
    expect(err.code).toBe('confirmationRequired');
    const d = err.details;
    if (d?.kind !== 'confirmation' || d.token === null) throw new Error('no token');
    return { kind: d.confirmation, token: d.token, details: d };
  }

  it('lists the worktrees of a board with the first token, and removes them with it', async () => {
    const { core, board, a, b, c } = await wtSetup();
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    expect(t1.kind).toBe('removeWorktrees');
    expect(t1.details.worktrees?.map((w) => w.worktreeId).sort()).toEqual(
      [a.worktree.id, b.worktree.id, c.worktree.id].sort(),
    );
    expect(t1.details.worktrees?.every((w) => !w.dirty)).toBe(true);
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    expect(result.removed).toHaveLength(3);
    expect(result.failed).toEqual([]);
    expect(await core.worktreeList({})).toHaveLength(0);
    // Nothing is left: the next call answers at once, without a token.
    expect(await core.worktreesRemove({ scope })).toEqual({
      removed: [],
      keptDirty: [],
      skippedCardIds: [],
      failed: [],
    });
  });

  it('limits the cards scope to the listed cards', async () => {
    const { core, a, b, c } = await wtSetup();
    const scope: Scope = { kind: 'cards', cardIds: [b.card.id, a.card.id, a.card.id] };
    const t1 = await step(core, scope);
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    expect(result.removed.sort()).toEqual([a.worktree.id, b.worktree.id].sort());
    expect(await core.worktreeList({})).toHaveLength(1);
    expect((await core.worktreeList({}))[0]?.id).toBe(c.worktree.id);
  });

  it('includes archived cards for a board and for a listed card', async () => {
    const { core, board, a, b } = await wtSetup();
    await core.cardArchive({ cardId: a.card.id });
    const listed = await step(core, { kind: 'cards', cardIds: [a.card.id, b.card.id] });
    expect(listed.details.worktrees).toHaveLength(2);
    const whole = await step(core, { kind: 'board', boardId: board.id });
    expect(whole.details.worktrees).toHaveLength(3);
  });

  it('asks a second time when a worktree is dirty, listing only the dirty ones', async () => {
    const { core, board, a } = await wtSetup();
    core.setWorktreeChangedFiles(a.worktree.id, 4);
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    expect(t1.details.worktrees?.find((w) => w.worktreeId === a.worktree.id)).toMatchObject({
      dirty: true,
      changedFiles: 4,
    });
    expect(t1.details.changedFiles).toBe(4);
    const t2 = await step(core, scope, 'removeWorktrees', t1.token);
    expect(t2.kind).toBe('removeDirtyWorktrees');
    expect(t2.details.worktrees?.map((w) => w.worktreeId)).toEqual([a.worktree.id]);
    expect(await core.worktreeList({})).toHaveLength(3); // nothing removed yet
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeDirtyWorktrees', token: t2.token },
    });
    expect(result.removed).toHaveLength(3);
    expect(result.keptDirty).toEqual([]);
  });

  it('keeps the dirty worktrees with keepDirty and removes the clean ones', async () => {
    const { core, board, a, b, c } = await wtSetup();
    core.setWorktreeChangedFiles(a.worktree.id, 1);
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    const t2 = await step(core, scope, 'removeWorktrees', t1.token);
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeDirtyWorktrees', token: t2.token },
      keepDirty: true,
    });
    expect(result.keptDirty).toEqual([a.worktree.id]);
    expect(result.removed.sort()).toEqual([b.worktree.id, c.worktree.id].sort());
    expect((await core.worktreeList({})).map((w) => w.id)).toEqual([a.worktree.id]);
  });

  it('does not force a worktree that became dirty after the first step', async () => {
    const { core, board, a } = await wtSetup();
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    core.setWorktreeChangedFiles(a.worktree.id, 2);
    // T1 on a now dirty board: the core asks the second question instead of removing.
    const t2 = await step(core, scope, 'removeWorktrees', t1.token);
    expect(t2.kind).toBe('removeDirtyWorktrees');
  });

  it('single-use tokens, bound to the scope and the step: no step can be skipped', async () => {
    const { core, board, a } = await wtSetup();
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    // The token of another scope is refused: a new first token is issued.
    const other = await step(
      core,
      { kind: 'cards', cardIds: [a.card.id] },
      'removeWorktrees',
      t1.token,
    );
    expect(other.kind).toBe('removeWorktrees');
    expect(other.token).not.toBe(t1.token);
    // A dirty-step kind with a first-step token is refused.
    const fresh = await step(core, scope);
    expect((await step(core, scope, 'removeDirtyWorktrees', fresh.token)).kind).toBe(
      'removeWorktrees',
    );
    // Once used, a token is dead.
    const t = await step(core, scope);
    await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t.token },
    });
    expect(await core.worktreeList({})).toHaveLength(0);
  });

  it('expires a token after five minutes', async () => {
    const { core, board } = await wtSetup();
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    await vi.advanceTimersByTimeAsync(5 * 60_000 + 1);
    expect((await step(core, scope, 'removeWorktrees', t1.token)).token).not.toBe(t1.token);
    expect(await core.worktreeList({})).toHaveLength(3);
  });

  it('skips and lists a live card, and refuses scope card for it', async () => {
    const { core, board, a } = await wtSetup();
    await core.sessionStart({ cardId: a.card.id, cols: 80, rows: 24 });
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    expect(t1.details.cardIds).toEqual([a.card.id]);
    expect(t1.details.worktrees?.map((w) => w.worktreeId)).not.toContain(a.worktree.id);
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    expect(result.skippedCardIds).toEqual([a.card.id]);
    expect(result.removed).toHaveLength(2);
    expect(
      (await rejection(core.worktreesRemove({ scope: { kind: 'card', cardId: a.card.id } }))).code,
    ).toBe('sessionActive');
  });

  it('reports a failed removal and continues with the others', async () => {
    const { core, board, a, b, c } = await wtSetup();
    core.failWorktreeRemoval(b.worktree.id, 'fatal: cannot remove a locked working tree');
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    const result = await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    expect(result.removed.sort()).toEqual([a.worktree.id, c.worktree.id].sort());
    expect(result.failed).toEqual([
      {
        worktreeId: b.worktree.id,
        path: b.worktree.path,
        message: 'fatal: cannot remove a locked working tree',
      },
    ]);
  });

  it('keeps the branch and lets the next worktree_create revive the worktree', async () => {
    const { core, a } = await wtSetup();
    const scope = { kind: 'card', cardId: a.card.id } as const;
    const t1 = await step(core, scope);
    await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    const detail = await core.cardGet({ cardId: a.card.id });
    expect(detail.directories[0]?.worktree?.removedAt).not.toBeNull();
    const again = await core.worktreeCreate({
      cardId: a.card.id,
      directoryId: detail.directories[0]?.id ?? '',
    });
    expect(again.worktree?.id).toBe(a.worktree.id);
    expect(again.worktree?.removedAt).toBeNull();
  });

  it('answers notFound for an unknown card, listed card or board, and refuses a bad list', async () => {
    const { core } = await wtSetup();
    expect(
      (await rejection(core.worktreesRemove({ scope: { kind: 'cards', cardIds: [] } }))).code,
    ).toBe('invalidArgument');
    const scopes: Scope[] = [
      { kind: 'card', cardId: 'nope' },
      { kind: 'cards', cardIds: ['nope'] },
      { kind: 'board', boardId: 'nope' },
    ];
    for (const scope of scopes) {
      expect((await rejection(core.worktreesRemove({ scope }))).code).toBe('notFound');
    }
  });

  it('emits one sy:data-changed for the removed worktrees', async () => {
    const { core, board } = await wtSetup();
    const events = await record(core, 'sy:data-changed');
    const scope = { kind: 'board', boardId: board.id } as const;
    const t1 = await step(core, scope);
    await core.worktreesRemove({
      scope,
      confirmation: { kind: 'removeWorktrees', token: t1.token },
    });
    const changes = events.flatMap((e) => e.changes).filter((c) => c.entity === 'worktree');
    expect(changes).toHaveLength(1);
    expect(changes[0]?.ids).toHaveLength(3);
  });
});
