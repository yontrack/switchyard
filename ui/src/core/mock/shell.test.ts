import { describe, expect, it } from 'vitest';
import { MockCore } from '.';
import { base64ToText, textToBase64 } from '../base64';
import type { CoreError, SessionState, ShellEvent, TerminalFrame } from '../types';

const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];

function setup(state: SessionState = 'running', live = true) {
  const core = new MockCore({ stepMs: 1_000_000 });
  const { board } = core.seedBoard('Work');
  const card = core.seedCard({
    boardId: board.id,
    title: 'Card',
    state,
    directories: inPlace,
    live,
  });
  const events: ShellEvent[] = [];
  void core.on('sy:shell', (e) => events.push(e));
  return { core, board, card, events };
}

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (error) {
    return error as CoreError;
  }
  throw new Error('expected a rejection');
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
const size = { cols: 80, rows: 24 };

/** Attaches and returns the frames as they come, with the attachment. */
async function attach(core: MockCore, cardId: string) {
  const frames: TerminalFrame[] = [];
  const result = await core.shellAttach({ cardId, ...size }, (f) => frames.push(f));
  return { frames, ...result };
}
const text = (frames: TerminalFrame[]) =>
  frames
    .filter((f) => f.kind === 'snapshot' || f.kind === 'output')
    .map((f) => (f.kind === 'snapshot' || f.kind === 'output' ? base64ToText(f.data) : ''))
    .join('');

describe('shell_open and shells_list (commands.md 4.20)', () => {
  it('starts one shell in the primary directory and emits sy:shell once', async () => {
    const { core, card, events } = setup();
    expect(await core.shellsList()).toEqual([]);
    const info = await core.shellOpen({ cardId: card.id, ...size });
    expect(info).toMatchObject({ cardId: card.id, cwd: '/repo', program: 'sh' });
    expect(await core.shellsList()).toEqual([info]);
    // A second open returns the running shell and emits nothing more.
    expect(await core.shellOpen({ cardId: card.id, ...size })).toEqual(info);
    await tick();
    expect(events).toHaveLength(1);
    expect(events[0]).toMatchObject({ cardId: card.id, shell: info });
  });

  it.each<SessionState>([
    'starting',
    'running',
    'needsPermission',
    'waitingForMe',
    'stuck',
    'failed',
  ])('opens in the active state %s', async (state) => {
    const { core, card } = setup(state);
    await core.shellOpen({ cardId: card.id, ...size });
    expect(await core.shellsList()).toHaveLength(1);
  });

  it.each<SessionState>(['draft', 'ended', 'stopped'])(
    'refuses to open in %s with invalidState',
    async (state) => {
      const { core, card } = setup(state);
      expect((await rejection(core.shellOpen({ cardId: card.id, ...size }))).code).toBe(
        'invalidState',
      );
    },
  );

  it('shows a running shell in any state: open returns it', async () => {
    const { core, card } = setup();
    const info = await core.shellOpen({ cardId: card.id, ...size });
    core.crashSession(card.id, 0);
    expect(await core.shellOpen({ cardId: card.id, ...size })).toEqual(info);
  });

  it('validates the size before anything else, and refuses an archived card even with a shell', async () => {
    const { core, card } = setup();
    expect((await rejection(core.shellOpen({ cardId: card.id, cols: 0, rows: 24 }))).code).toBe(
      'invalidArgument',
    );
    await core.shellOpen({ cardId: card.id, ...size });
    expect((await rejection(core.shellOpen({ cardId: card.id, cols: 80, rows: 0 }))).code).toBe(
      'invalidArgument',
    );
    core.crashSession(card.id, 0);
    await core.cardArchive({ cardId: card.id });
    expect((await rejection(core.shellOpen({ cardId: card.id, ...size }))).code).toBe('notFound');
  });

  it('rejects an unknown card', async () => {
    const { core } = setup();
    expect((await rejection(core.shellOpen({ cardId: 'nope', ...size }))).code).toBe('notFound');
  });
});

describe('the shell stream (events.md 4)', () => {
  it('sends the snapshot first, echoes input and ends with exited on exit', async () => {
    const { core, card, events } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    const { frames } = await attach(core, card.id);
    expect(frames[0]).toMatchObject({ kind: 'snapshot', seq: 1, ...size });
    expect(text(frames)).toBe('$ ');
    await core.shellWrite({ cardId: card.id, data: textToBase64('ls') });
    expect(text(frames)).toBe('$ ls');
    await core.shellWrite({ cardId: card.id, data: textToBase64('\r') });
    expect(text(frames)).toBe('$ ls\r\n$ ');
    await core.shellWrite({ cardId: card.id, data: textToBase64('exit\r') });
    const last = frames[frames.length - 1];
    expect(last).toMatchObject({ kind: 'exited', exit: { code: 0, signal: null } });
    expect(frames.map((f) => f.seq)).toEqual(frames.map((_, i) => i + 1));
    expect(await core.shellsList()).toEqual([]);
    await tick();
    expect(events.map((e) => e.shell === null)).toEqual([false, true]);
  });

  it('a later attach shows the screen so far, and replaces the earlier view', async () => {
    const { core, card } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    const first = await attach(core, card.id);
    await core.shellWrite({ cardId: card.id, data: textToBase64('hi') });
    const second = await attach(core, card.id);
    expect(first.frames[first.frames.length - 1]).toMatchObject({
      kind: 'detached',
      reason: 'replaced',
    });
    expect(text(second.frames)).toBe('$ hi');
  });

  it('detach, ack and resize', async () => {
    const { core, card } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    const { frames, attachmentId } = await attach(core, card.id);
    await core.shellAck({ attachmentId, seq: 1 });
    expect(core.ackedSeq(attachmentId)).toBe(1);
    await core.shellResize({ cardId: card.id, cols: 100, rows: 30 });
    expect(frames[frames.length - 1]).toMatchObject({ kind: 'resized', cols: 100, rows: 30 });
    expect((await rejection(core.shellResize({ cardId: card.id, cols: 0, rows: 5 }))).code).toBe(
      'invalidArgument',
    );
    await core.shellDetach({ attachmentId });
    await core.shellDetach({ attachmentId }); // idempotent
    expect(frames[frames.length - 1]).toMatchObject({ kind: 'detached', reason: 'requested' });
    expect((await rejection(core.shellAck({ attachmentId, seq: 2 }))).code).toBe('notFound');
  });

  it('write, resize and attach need a running shell', async () => {
    const { core, card } = setup();
    expect((await rejection(core.shellWrite({ cardId: card.id, data: '' }))).code).toBe('notFound');
    expect((await rejection(core.shellResize({ cardId: card.id, ...size }))).code).toBe('notFound');
    expect((await rejection(core.shellAttach({ cardId: card.id, ...size }, () => {}))).code).toBe(
      'notFound',
    );
  });
});

describe('shell_close', () => {
  it('ends the shell, sends exited and emits sy:shell null; closing none is not an error', async () => {
    const { core, card, events } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    const { frames } = await attach(core, card.id);
    await core.shellClose({ cardId: card.id, confirmed: false });
    expect(frames[frames.length - 1]?.kind).toBe('exited');
    await tick();
    expect(events[events.length - 1]).toMatchObject({ cardId: card.id, shell: null });
    await core.shellClose({ cardId: card.id, confirmed: false });
  });

  it('asks before closing a shell that runs a command', async () => {
    const { core, card } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    await core.shellWrite({ cardId: card.id, data: textToBase64('sleep 100\r') });
    const error = await rejection(core.shellClose({ cardId: card.id, confirmed: false }));
    expect(error.code).toBe('confirmationRequired');
    expect(error.details).toMatchObject({
      kind: 'confirmation',
      confirmation: 'closeBusyShell',
      cardIds: [card.id],
      liveSessionCount: null,
      worktrees: null,
    });
    expect(await core.shellsList()).toHaveLength(1);
    await core.shellClose({ cardId: card.id, confirmed: true });
    expect(await core.shellsList()).toEqual([]);
  });

  it('Ctrl-C ends the command and the shell is idle again', async () => {
    const { core, card } = setup();
    await core.shellOpen({ cardId: card.id, ...size });
    await core.shellWrite({ cardId: card.id, data: textToBase64('sleep 5\r') });
    await core.shellWrite({ cardId: card.id, data: textToBase64('\x03') });
    await core.shellClose({ cardId: card.id, confirmed: false });
    expect(await core.shellsList()).toEqual([]);
  });
});

describe('what ends a shell without asking (commands.md 4.20, Ending)', () => {
  it('archive, delete and space archive close it', async () => {
    const { core, board, card } = setup('running');
    const second = core.seedCard({
      boardId: board.id,
      title: 'Second',
      state: 'running',
      directories: inPlace,
    });
    const third = core.seedCard({
      boardId: board.id,
      title: 'Third',
      state: 'running',
      directories: inPlace,
    });
    for (const c of [card, second, third]) await core.shellOpen({ cardId: c.id, ...size });
    // The sessions end; the shells go on, and the cards can now be archived.
    for (const c of [card, second, third]) core.crashSession(c.id, 0);
    expect(await core.shellsList()).toHaveLength(3);
    await core.cardArchive({ cardId: card.id });
    expect((await core.shellsList()).map((s) => s.cardId)).not.toContain(card.id);
    await core.cardsArchive({ cardIds: [second.id] });
    await core.cardDelete({ cardId: third.id, confirmed: true });
    expect(await core.shellsList()).toEqual([]);
  });

  it('a quit asks when a shell is busy, and closes every shell', async () => {
    const { core, card } = setup('running', false);
    await core.shellOpen({ cardId: card.id, ...size });
    expect(core.requestQuit()).toBe(true);
    await core.shellWrite({ cardId: card.id, data: textToBase64('sleep 9\r') });
    const events: { busyShellCardIds: string[]; liveSessionCount: number }[] = [];
    void core.on('sy:quit-requested', (e) => events.push(e));
    expect(core.requestQuit()).toBe(false);
    await tick();
    expect(events).toEqual([
      expect.objectContaining({ liveSessionCount: 0, busyShellCardIds: [card.id] }),
    ]);
    const error = await rejection(core.appQuit({ confirmed: false }));
    expect(error.details).toMatchObject({
      confirmation: 'quitWithLiveSessions',
      cardIds: [card.id],
    });
    await core.appQuit({ confirmed: true });
    expect(await core.shellsList()).toEqual([]);
  });
});
