import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MockCore } from '../core/mock';
import { base64ToText, bytesToBase64, textToBase64 } from '../core/base64';
import type { TerminalFrame } from '../core/types';
import {
  ACK_BYTES,
  ACK_INTERVAL_MS,
  TerminalProtocolClient,
  shellTarget,
  type TerminalLike,
} from './protocolClient';

class FakeTerm implements TerminalLike {
  log: string[] = [];
  text = '';
  /** When false, write callbacks are held until `flush`. */
  autoFlush = true;
  private pending: (() => void)[] = [];
  write(data: Uint8Array, callback?: () => void): void {
    const chunk = new TextDecoder().decode(data);
    this.log.push(`write:${chunk.length}`);
    this.text += chunk;
    if (callback) {
      if (this.autoFlush) callback();
      else this.pending.push(callback);
    }
  }
  reset(): void {
    this.log.push('reset');
    this.text = '';
  }
  resize(cols: number, rows: number): void {
    this.log.push(`resize:${cols}x${rows}`);
  }
  flush(): void {
    for (const cb of this.pending.splice(0)) cb();
  }
  /** Runs the oldest `n` held write callbacks, in order. */
  flushNext(n: number): void {
    for (const cb of this.pending.splice(0, n)) cb();
  }
}

async function liveCard() {
  const core = new MockCore({ stepMs: 1000 });
  const board = await core.boardCreate({ name: 'B' });
  const card = await core.cardCreate({
    boardId: board.id,
    title: 'T',
    model: null,
    permissionMode: null,
    directories: [{ role: 'primary', path: '/repo', mode: 'inPlace' }],
  });
  await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
  return { core, card };
}

const output = (seq: number, text: string): TerminalFrame => ({
  kind: 'output',
  seq,
  data: textToBase64(text),
});

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('TerminalProtocolClient', () => {
  it('applies the snapshot (reset, size, bytes) and then output in order', async () => {
    const { core, card } = await liveCard();
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(100, 30);
    expect(client.getState()).toBe('attached');
    expect(term.log.slice(0, 2)).toEqual(['reset', 'resize:100x30']);
    expect(term.text).toContain('Fake agent');
    await vi.advanceTimersByTimeAsync(1100);
    expect(term.text).toContain('Read tests/checkout.spec.ts');
  });

  it('acknowledges frames that arrived before the attach call resolved', async () => {
    const { core, card } = await liveCard();
    const ack = vi.spyOn(core, 'terminalAck');
    const client = new TerminalProtocolClient(core, new FakeTerm(), card.id);
    await client.attach(80, 24); // the mock sends the snapshot synchronously, before resolving
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS + 1);
    expect(ack).toHaveBeenCalledTimes(1);
    expect(ack.mock.calls[0]?.[0]).toMatchObject({ seq: 1 });
  });

  it('acks after xterm consumed the frame, every 100 ms, covering the latest frame', async () => {
    const { core, card } = await liveCard();
    const ack = vi.spyOn(core, 'terminalAck');
    const term = new FakeTerm();
    term.autoFlush = false;
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(80, 24);
    await vi.advanceTimersByTimeAsync(500);
    expect(ack).not.toHaveBeenCalled(); // xterm has not consumed anything yet
    term.flush();
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS);
    expect(ack).toHaveBeenCalledTimes(1);
    client.handleFrame(output(2, 'a'));
    client.handleFrame(output(3, 'b'));
    term.flush();
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS);
    expect(ack).toHaveBeenLastCalledWith({ attachmentId: expect.any(String), seq: 3 });
  });

  it('acks at once past 256 KiB', async () => {
    const { core, card } = await liveCard();
    const ack = vi.spyOn(core, 'terminalAck');
    const client = new TerminalProtocolClient(core, new FakeTerm(), card.id);
    await client.attach(80, 24);
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS);
    ack.mockClear();
    const big = bytesToBase64(new Uint8Array(ACK_BYTES).fill(65));
    client.handleFrame({ kind: 'output', seq: 2, data: big });
    expect(ack).toHaveBeenCalledTimes(1);
    expect(ack).toHaveBeenCalledWith({ attachmentId: expect.any(String), seq: 2 });
  });

  it('drops duplicate frames and re-attaches (resyncs) on a gap', async () => {
    const { core, card } = await liveCard();
    const attach = vi.spyOn(core, 'terminalAttach');
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(80, 24);
    client.handleFrame(output(2, 'X'));
    client.handleFrame(output(2, 'X')); // duplicate
    expect(term.text.match(/X/g)).toHaveLength(1);
    client.handleFrame(output(9, 'lost')); // gap
    expect(client.resyncs).toBe(1);
    expect(attach).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(0);
    expect(term.text).not.toContain('lost');
    expect(term.log.filter((l) => l === 'reset')).toHaveLength(2); // a fresh snapshot replaced the screen
  });

  it('shows the last screen read-only after exit and does not detach on dispose', async () => {
    const { core, card } = await liveCard();
    const onExit = vi.fn();
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id, { onExit });
    await client.attach(80, 24);
    const detach = vi.spyOn(core, 'terminalDetach');
    const write = vi.spyOn(core, 'sessionWrite');
    await vi.advanceTimersByTimeAsync(10_000);
    expect(client.getState()).toBe('exited');
    expect(onExit).toHaveBeenCalledWith(expect.objectContaining({ code: 0 }));
    expect(term.text).toContain('Session ended.');
    client.sendInput(textToBase64('x'));
    expect(write).not.toHaveBeenCalled();
    await client.dispose();
    expect(detach).not.toHaveBeenCalled();
  });

  it('closing the view detaches but never stops the session', async () => {
    const { core, card } = await liveCard();
    const client = new TerminalProtocolClient(core, new FakeTerm(), card.id);
    await client.attach(80, 24);
    const stop = vi.spyOn(core, 'sessionStop');
    const detach = vi.spyOn(core, 'terminalDetach');
    await client.dispose();
    expect(detach).toHaveBeenCalledTimes(1);
    expect(stop).not.toHaveBeenCalled();
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('starting');
    await client.dispose(); // idempotent
    expect(detach).toHaveBeenCalledTimes(1);
  });

  it('detaches an attachment that resolves after dispose', async () => {
    const { core, card } = await liveCard();
    const detach = vi.spyOn(core, 'terminalDetach');
    const client = new TerminalProtocolClient(core, new FakeTerm(), card.id);
    const pending = client.attach(80, 24);
    await client.dispose();
    await pending;
    expect(detach).toHaveBeenCalledTimes(1);
  });

  it('sends keyboard input through session_write and resize through session_resize', async () => {
    const { core, card } = await liveCard();
    const write = vi.spyOn(core, 'sessionWrite');
    const resize = vi.spyOn(core, 'sessionResize');
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(80, 24);
    client.sendInput(textToBase64('ls\r'));
    expect(write).toHaveBeenCalledWith({ cardId: card.id, data: textToBase64('ls\r') });
    client.resize(80, 24); // unchanged: no call
    expect(resize).not.toHaveBeenCalled();
    client.resize(132, 43);
    expect(resize).toHaveBeenCalledWith({ cardId: card.id, cols: 132, rows: 43 });
    await vi.advanceTimersByTimeAsync(0);
    expect(term.log).toContain('resize:132x43'); // the core's resized frame
  });

  it('goes read-only when another view replaces this attachment', async () => {
    const { core, card } = await liveCard();
    const onDetached = vi.fn();
    const client = new TerminalProtocolClient(core, new FakeTerm(), card.id, { onDetached });
    await client.attach(80, 24);
    await core.terminalAttach({ cardId: card.id, cols: 80, rows: 24 }, () => {});
    expect(onDetached).toHaveBeenCalledWith('replaced');
    expect(client.getState()).toBe('detached');
  });

  it('decodes binary-safe base64 into bytes, including partial UTF-8', async () => {
    const { core, card } = await liveCard();
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(80, 24);
    const bytes = new TextEncoder().encode('é');
    client.handleFrame({ kind: 'output', seq: 2, data: bytesToBase64(bytes) });
    expect(term.text.endsWith('é')).toBe(true);
    expect(base64ToText(bytesToBase64(bytes))).toBe('é');
  });

  it('N1: acks a resized or exited frame only after the writes queued before it have run', async () => {
    const { core, card } = await liveCard();
    const term = new FakeTerm();
    term.autoFlush = false;
    const client = new TerminalProtocolClient(core, term, card.id);
    await client.attach(80, 24); // the snapshot is write 1
    const ack = vi.spyOn(core, 'terminalAck');
    client.handleFrame(output(2, 'a'));
    client.handleFrame({ kind: 'resized', seq: 3, cols: 100, rows: 30 });
    client.handleFrame({
      kind: 'exited',
      seq: 4,
      exit: {
        code: 0,
        signal: null,
        stopRequestedBy: null,
        sessionEndReason: null,
        reachedSessionStart: true,
        at: 0,
      },
    });
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS * 3);
    expect(ack).not.toHaveBeenCalled(); // xterm has written nothing yet
    expect(term.log).not.toContain('resize:100x30'); // the resize follows the earlier output
    term.flushNext(2); // snapshot and output
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS + 1);
    expect(ack.mock.calls.map((c) => c[0].seq)).toEqual([2]);
    term.flush(); // resized, then exited
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS + 1);
    expect(ack.mock.calls.map((c) => c[0].seq)).toEqual([2, 4]);
    expect(term.log).toContain('resize:100x30');
  });

  it('N3: a resize asked for while attaching takes effect once the attachment is live', async () => {
    const { core, card } = await liveCard();
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(core, term, card.id);
    const resize = vi.spyOn(core, 'sessionResize');
    const attaching = client.attach(100, 30);
    client.resize(132, 43);
    expect(resize).not.toHaveBeenCalled(); // nothing to resize yet
    await attaching;
    await vi.advanceTimersByTimeAsync(0);
    expect(resize).toHaveBeenCalledTimes(1);
    expect(resize).toHaveBeenCalledWith({ cardId: card.id, cols: 132, rows: 43 });
    expect(term.log).toContain('resize:132x43'); // the core's resized frame
  });
});

describe('TerminalProtocolClient on a shell (commands.md 4.20)', () => {
  it('attaches, writes, resizes, acknowledges and detaches through the shell_* commands', async () => {
    const { core, card } = await liveCard();
    await core.shellOpen({ cardId: card.id, cols: 80, rows: 24 });
    const term = new FakeTerm();
    const client = new TerminalProtocolClient(shellTarget(core), term, card.id);
    const ack = vi.spyOn(core, 'shellAck');
    const write = vi.spyOn(core, 'shellWrite');
    const resize = vi.spyOn(core, 'shellResize');
    const detach = vi.spyOn(core, 'shellDetach');
    const session = vi.spyOn(core, 'sessionWrite');
    await client.attach(80, 24);
    expect(client.getState()).toBe('attached');
    expect(term.text).toBe('$ ');
    client.sendInput(textToBase64('ls'));
    await vi.advanceTimersByTimeAsync(ACK_INTERVAL_MS);
    expect(write).toHaveBeenCalledWith({ cardId: card.id, data: textToBase64('ls') });
    expect(session).not.toHaveBeenCalled();
    expect(term.text).toBe('$ ls');
    expect(ack).toHaveBeenCalled();
    client.resize(100, 30);
    expect(resize).toHaveBeenCalledWith({ cardId: card.id, cols: 100, rows: 30 });
    await client.dispose();
    expect(detach).toHaveBeenCalledTimes(1);
  });

  it('reports exited when the shell ends', async () => {
    const { core, card } = await liveCard();
    await core.shellOpen({ cardId: card.id, cols: 80, rows: 24 });
    const exits: (number | null)[] = [];
    const client = new TerminalProtocolClient(shellTarget(core), new FakeTerm(), card.id, {
      onExit: (e) => exits.push(e.code),
    });
    await client.attach(80, 24);
    await core.shellWrite({ cardId: card.id, data: textToBase64('exit\r') });
    expect(client.getState()).toBe('exited');
    expect(exits).toEqual([0]);
  });
});
