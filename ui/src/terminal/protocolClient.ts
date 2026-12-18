import type { CoreApi } from '../core/api';
import { base64ToBytes } from '../core/base64';
import type { CardId, DetachReason, ExitSummary, TerminalFrame } from '../core/types';

/** The slice of xterm.js the protocol client needs. Lets tests run without a DOM terminal. */
export interface TerminalLike {
  write(data: Uint8Array, callback?: () => void): void;
  reset(): void;
  resize(cols: number, rows: number): void;
}

/**
 * What the client talks to: a card's session (`terminal_*`, `session_*`) or its shell
 * (`shell_*`). The frames and the flow control are the same (commands.md 4.20).
 */
export interface TerminalTarget {
  attach(
    cardId: CardId,
    cols: number,
    rows: number,
    onFrame: (frame: TerminalFrame) => void,
  ): Promise<{ attachmentId: string }>;
  detach(attachmentId: string): Promise<void>;
  ack(attachmentId: string, seq: number): Promise<void>;
  write(cardId: CardId, data: string): Promise<void>;
  resize(cardId: CardId, cols: number, rows: number): Promise<void>;
}

export function sessionTarget(core: CoreApi): TerminalTarget {
  return {
    attach: (cardId, cols, rows, onFrame) => core.terminalAttach({ cardId, cols, rows }, onFrame),
    detach: (attachmentId) => core.terminalDetach({ attachmentId }),
    ack: (attachmentId, seq) => core.terminalAck({ attachmentId, seq }),
    write: (cardId, data) => core.sessionWrite({ cardId, data }),
    resize: (cardId, cols, rows) => core.sessionResize({ cardId, cols, rows }),
  };
}

export function shellTarget(core: CoreApi): TerminalTarget {
  return {
    attach: (cardId, cols, rows, onFrame) => core.shellAttach({ cardId, cols, rows }, onFrame),
    detach: (attachmentId) => core.shellDetach({ attachmentId }),
    ack: (attachmentId, seq) => core.shellAck({ attachmentId, seq }),
    write: (cardId, data) => core.shellWrite({ cardId, data }),
    resize: (cardId, cols, rows) => core.shellResize({ cardId, cols, rows }),
  };
}

export type TerminalClientState = 'idle' | 'attaching' | 'attached' | 'exited' | 'detached';

export interface TerminalClientEvents {
  onState?: (state: TerminalClientState) => void;
  onExit?: (exit: ExitSummary) => void;
  onDetached?: (reason: DetachReason) => void;
}

/** events.md section 4, rule 5: ack at least every 256 KiB or every 100 ms while frames are pending. */
export const ACK_BYTES = 256 * 1024;
export const ACK_INTERVAL_MS = 100;
const EMPTY = new Uint8Array(0);

/**
 * Client side of the terminal channel protocol (events.md section 4): ordered frames, the
 * snapshot first, acknowledgements after xterm.js has consumed a frame, a resync when a frame
 * is missing, and input through `session_write`. Closing the view calls `dispose`, which only
 * detaches; it never stops the session.
 */
export class TerminalProtocolClient {
  private state: TerminalClientState = 'idle';
  private attachmentId: string | null = null;
  private lastSeq = 0;
  private lastWrittenSeq = 0;
  private lastAckedSeq = 0;
  private unackedBytes = 0;
  private ackTimer: ReturnType<typeof setTimeout> | null = null;
  private generation = 0;
  private disposed = false;
  /** The size the view wants: the last `attach` or `resize` call. */
  private cols = 80;
  private rows = 24;
  /** The size the core has applied to the PTY, as far as this client knows. */
  private coreCols = 80;
  private coreRows = 24;
  /** Number of times a frame gap forced a fresh attach (diagnostics, tests). */
  resyncs = 0;

  constructor(
    core: CoreApi | TerminalTarget,
    private readonly term: TerminalLike,
    private readonly cardId: CardId,
    private readonly events: TerminalClientEvents = {},
  ) {
    this.target = 'attach' in core ? core : sessionTarget(core);
  }

  private readonly target: TerminalTarget;

  getState(): TerminalClientState {
    return this.state;
  }

  private setState(state: TerminalClientState): void {
    if (this.state === state) return;
    this.state = state;
    this.events.onState?.(state);
  }

  /** Attach (or re-attach: the core replaces the previous attachment). */
  async attach(cols: number, rows: number): Promise<void> {
    if (this.disposed) return;
    this.cols = cols;
    this.rows = rows;
    this.coreCols = cols; // attach applies the view's size (commands.md 4.8)
    this.coreRows = rows;
    const generation = (this.generation += 1);
    this.attachmentId = null;
    this.lastSeq = 0;
    this.lastWrittenSeq = 0;
    this.lastAckedSeq = 0;
    this.unackedBytes = 0;
    this.clearAckTimer();
    this.setState('attaching');
    try {
      const result = await this.target.attach(this.cardId, cols, rows, (frame) => {
        if (generation === this.generation) this.handleFrame(frame);
      });
      if (generation !== this.generation) {
        // Superseded or disposed while the call was in flight.
        if (this.disposed) await this.target.detach(result.attachmentId);
        return;
      }
      this.attachmentId = result.attachmentId;
      // Frames delivered before the promise resolved may be waiting for an id to acknowledge.
      this.flushAck();
      // A resize asked for while attaching takes effect now.
      this.syncSize();
    } catch (error) {
      if (generation === this.generation) this.setState('detached');
      throw error;
    }
  }

  /** Apply one frame, enforcing order. Public for tests. */
  handleFrame(frame: TerminalFrame): void {
    if (this.disposed) return;
    if (frame.seq <= this.lastSeq) return; // duplicate or stale
    if (frame.seq !== this.lastSeq + 1) {
      this.resync();
      return;
    }
    this.lastSeq = frame.seq;
    switch (frame.kind) {
      case 'snapshot':
        this.term.reset();
        this.term.resize(frame.cols, frame.rows);
        this.coreCols = frame.cols;
        this.coreRows = frame.rows;
        this.write(frame.seq, base64ToBytes(frame.data));
        if (this.state === 'attaching') this.setState('attached');
        this.syncSize();
        break;
      case 'output':
        if (this.state === 'attaching') this.setState('attached');
        this.write(frame.seq, base64ToBytes(frame.data));
        break;
      case 'resized':
        this.coreCols = frame.cols;
        this.coreRows = frame.rows;
        // Behind the writes already queued: the earlier output is parsed at the old size, and
        // the frame is acknowledged only after them (events.md section 4, rule 5).
        this.term.write(EMPTY, () => {
          this.term.resize(frame.cols, frame.rows);
          this.markWritten(frame.seq, 0);
        });
        break;
      case 'exited':
        // The last screen stays visible, read-only. The ack waits for the queued writes.
        this.term.write(EMPTY, () => this.markWritten(frame.seq, 0));
        this.setState('exited');
        this.events.onExit?.(frame.exit);
        break;
      case 'detached':
        this.clearAckTimer();
        this.setState('detached');
        this.events.onDetached?.(frame.reason);
        break;
    }
  }

  private write(seq: number, bytes: Uint8Array): void {
    this.term.write(bytes, () => this.markWritten(seq, bytes.length));
  }

  private markWritten(seq: number, bytes: number): void {
    this.lastWrittenSeq = Math.max(this.lastWrittenSeq, seq);
    this.unackedBytes += bytes;
    if (this.unackedBytes >= ACK_BYTES) {
      this.flushAck();
    } else if (this.ackTimer === null) {
      this.ackTimer = setTimeout(() => {
        this.ackTimer = null;
        this.flushAck();
      }, ACK_INTERVAL_MS);
    }
  }

  private clearAckTimer(): void {
    if (this.ackTimer !== null) clearTimeout(this.ackTimer);
    this.ackTimer = null;
  }

  private flushAck(): void {
    this.clearAckTimer();
    if (this.attachmentId === null || this.lastWrittenSeq <= this.lastAckedSeq) return;
    if (this.state === 'detached') return;
    const seq = this.lastWrittenSeq;
    this.lastAckedSeq = seq;
    this.unackedBytes = 0;
    // A late ack for a finished attachment is harmless (notFound).
    this.target.ack(this.attachmentId, seq).catch(() => undefined);
  }

  private resync(): void {
    this.resyncs += 1;
    void this.attach(this.cols, this.rows).catch(() => undefined);
  }

  /** `data` is base64, as produced from xterm.js `onData`/`onBinary`. Ignored unless attached. */
  sendInput(data: string): void {
    if (this.state !== 'attached' && this.state !== 'attaching') return;
    this.target.write(this.cardId, data).catch(() => undefined);
  }

  /** Propagates the view's size. Only the attached view should call it. */
  resize(cols: number, rows: number): void {
    if (cols === this.cols && rows === this.rows) return;
    this.cols = cols;
    this.rows = rows;
    this.syncSize();
  }

  /** Tells the core the size the view wants once the attachment is live (not while attaching). */
  private syncSize(): void {
    if (this.state !== 'attached') return;
    if (this.cols === this.coreCols && this.rows === this.coreRows) return;
    this.coreCols = this.cols;
    this.coreRows = this.rows;
    this.target.resize(this.cardId, this.cols, this.rows).catch(() => undefined);
  }

  /** Detaches the view. Never stops the session. */
  async dispose(): Promise<void> {
    if (this.disposed) return;
    this.disposed = true;
    this.generation += 1;
    this.clearAckTimer();
    const id = this.attachmentId;
    this.attachmentId = null;
    if (id !== null && this.state !== 'exited' && this.state !== 'detached') {
      await this.target.detach(id).catch(() => undefined);
    }
  }
}
