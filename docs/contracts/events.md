# Contract: core-to-UI event protocol

Status: draft for Gate 1, revision 9 (`sy:shell` and busy shells in `sy:quit-requested`, issue #37, 2026-12-18); revision 8 (the `boardNotes` data entity, 2026-12-17); revision 7 (the `cardNotes` data entity, issue #32, 2026-12-11); revision 6 (the `stopped` state in `sy:session-exited`, the `flagMessages` data entity, no column or view entities, view counts over every board, issue #26, 2026-12-05); revision 5 (`sy:card-remote-control`, issue #12, 2026-12-05); revision 4 (`sy:keep-awake`, issue #11, 2026-12-05). Owner of the code: core-engineer (`core/crates/app` produces `CoreEvent` values through `EventSink`, `commands.md` §5; `core/src/events/` is the Tauri `EventSink`). Consumer: ui-engineer. Types and wire conventions: `commands.md` §1 and §3.

## 1. Two transports

| Transport | Used for | Why |
| --- | --- | --- |
| Tauri events (`AppHandle::emit` in the Tauri `EventSink`, JS `listen` from `@tauri-apps/api/event`) | Everything except terminal bytes: small, occasional, JSON | The Tauri docs say the event system "is not designed for low latency or high throughput"; it suits these. |
| Tauri `Channel<TerminalFrame>` passed to `terminal_attach` | Terminal output for one attached view | The Tauri docs say channels "are designed to be fast and deliver ordered data". |

Event names are prefixed `sy:`. Every event is emitted to all webviews (`emit`). There is one window in version 1.

## 2. Ordering and the sequence number

- One emitter task in the core serialises every Tauri event. Each payload carries `seq: number`, strictly increasing by 1 per event over the app run, starting at 1. The UI may use gaps for diagnostics only; it must not depend on receiving every seq.
- `app_snapshot` and `board_get` return the `seq` of the last event assigned before their read (rule 4 below); that event may still be in the emitter queue. Start-up protocol for the UI: (1) register all listeners, (2) call `app_snapshot`, (3) drop any event with `seq ≤ snapshot.seq`, (4) apply the rest in order. The same applies to `board_get` for its board.
- Per card, the core guarantees this order: `sy:card-status` for a transition, then the `sy:card-notices` it changed, then the `sy:notification` it raised. `sy:session-exited` follows the final `sy:card-status` (`ended`, `stopped` or `failed`) of that launch.
- `sy:data-changed` is emitted after the database commit it describes.
- **One lock for live status and every `seq`.** The core has exactly **one** lock for this, global to the `AppCore`, not one per card (call it the live hub). It guards: the `seq` counter; every card's live record (the last `SessionStatus`, the merged notices, `liveSeq`); and the sending side of the single emitter queue. Rules:
  1. **Every event of §3, of every kind and for every card,** is given its `seq` and pushed onto the emitter queue inside one critical section of this lock. Queue order is therefore `seq` order across all cards.
  2. **A step that changes a card's status or notices** does, in that same critical section: assign the next `seq`, update the live record (`liveSeq = seq`), enqueue the event. Two cards' session tasks never interleave inside it.
  3. **The emitter task** pops events in order and calls `EventSink::emit` outside the lock.
  4. **Reads.** `app_snapshot`, `board_get` and every command that returns a card DTO (`card_get`, `cards_search`, `view_cards`, `card_move`, `card_create`, `card_update` and the others) take, in one critical section of the same lock, the current `seq` (the last one assigned; `AppSnapshot.seq`, `BoardView.seq`) and a copy of the live records they need; they read the database only after releasing it. Filters on `states` and `endedWithinMs` use the copy. A card created after the copy takes its own record under the lock again.
  5. The lock is never held across I/O, a database transaction or an `.await`.

  A read therefore returns either the state before an event together with the older `liveSeq`, or the state after it together with its `seq`. Reading `seq` before the database is safe because `sy:data-changed` gets its `seq` only after its commit: any event with `seq ≤ snapshot.seq` is already visible to the read. Persistence of a step follows in the same session task and may lag; it is used only at the next start-up.
- **UI rule.** Per card, the UI keeps the status, notices and the highest `seq` it has (`liveSeq` from a read, or `seq` from a `sy:card-status`/`sy:card-notices` event). It applies an incoming event only if its `seq` is higher, and an incoming card DTO's status and notices only if its `liveSeq` is greater than or equal to the one it has. Other DTO fields are always taken from the latest read.
- The core emits `sy:card-status` within 1 s of the signal that caused it (requirement: badge within one second). The machine step and the emit are synchronous in the session task.

## 3. Events

### `sy:card-status`

Emitted when a machine step returns `changed: true` (`state-machine.md` §3: any status field other than `lastSignalAt` changed). Not emitted for ignored or stale inputs. **Signal refresh:** a step that only changed `lastSignalAt` (`signal_changed` without `changed`) emits nothing at once; the core emits one `sy:card-status` carrying the current status, with `previousState` equal to `status.state` and the `cause` of the latest such step, at most once per 15 s per card, and only while a step has changed `lastSignalAt` since the last emitted status. The UI shows "silent for N min" only after 60 s, so its error stays below 15 s.

```ts
interface CardStatusEvent {
  seq: number;
  cardId: CardId; sessionId: SessionId; launchId: LaunchId;
  previousState: SessionState;
  status: SessionStatus;
  cause: { event: MachineEventType; source: 'hook' | 'statusLine' | 'transcript' | 'terminal' | 'process' | 'timer' | 'app' };
  at: EpochMs;
}
type MachineEventType = 'launched' | 'sessionStarted' | 'promptSubmitted' | 'toolStarted' | 'toolSucceeded' | 'toolFailed'
  | 'toolBatchFinished' | 'permissionRequested' | 'permissionDenied' | 'turnStopped' | 'turnFailed' | 'idlePrompt'
  | 'quotaAutoResumed' | 'sessionEnded' | 'otherHook' | 'statusLine' | 'transcriptRejected' | 'transcriptInterrupted'
  | 'terminalBusy' | 'terminalQuiet' | 'stopRequested' | 'processExited' | 'processLost' | 'timerFired'
  | 'transcriptActivity';
```

`cause.source` by event: hook events (E2 to E15) `hook`; `statusLine` `statusLine`; `transcriptRejected`, `transcriptInterrupted`, `transcriptActivity` `transcript`; `terminalBusy`, `terminalQuiet` `terminal`; `processExited`, `processLost` `process`; `timerFired` `timer`; `launched`, `stopRequested` `app`.

### `sy:card-notices`

The card's full notice list changed. It replaces the previous list. This event carries the degraded-mode notice (`degradedMode`), the trust-dialog notice (`answerPromptInTerminal`), the shared-working-directory warning (`sharedWorkingDirectory`), and the others in `CardNotice`.

```ts
interface CardNoticesEvent { seq: number; cardId: CardId; notices: CardNotice[]; at: EpochMs }
```

Shared working directory rule: when a card enters a live state, and whenever a live card's process exits, the core recomputes, for every live card, the set of effective in-place directories (primary and additional with `mode: 'inPlace'`, canonicalised by the platform module). Two live cards that share one such path both get a `sharedWorkingDirectory` notice naming the path and the other cards. Worktree directories never conflict. The notice disappears when the overlap ends.

### `sy:card-remote-control`

The card's `RemoteControlStatus` (`commands.md` §3, §4.7) changed. It replaces the previous value. Same `seq` and `liveSeq` rules as `sy:card-notices` (§2): the live record holds it, and a card DTO carries it with its `liveSeq`.

```ts
interface CardRemoteControlEvent { seq: number; cardId: CardId; remoteControl: RemoteControlStatus; at: EpochMs }
```

### `sy:session-metadata`

Model, cost, tokens, context or rate limits changed. Throttled to at most one event per card per 500 ms; the last value in a burst is always delivered.

```ts
interface SessionMetadataEvent { seq: number; metadata: SessionMetadata }
```

### `sy:session-exited`

The process of a launch exited, after the final `sy:card-status`.

```ts
interface SessionExitedEvent {
  seq: number; cardId: CardId; sessionId: SessionId; launchId: LaunchId;
  outcome: 'ended' | 'stopped' | 'failed'; // the card's state after the exit (stopped: an app quit, T28e)
  exit: ExitSummary;
  resumable: boolean;    // CardSummary.resumable after this exit (commands.md §4.7)
  restartable: boolean;  // CardSummary.restartable after this exit
}
```

### `sy:notification`

The machine emitted `Notify` and the setting for that kind is on. The core shows the desktop notification itself (`SystemNotifier`; in the app, the Tauri notification plugin), so it works while the window is hidden, then emits this event so the UI can show it in-app. Clicking the in-app notification opens the card (UI only).

```ts
interface NotificationEvent {
  seq: number; cardId: CardId; kind: NotificationKind;
  title: string;   // card title
  body: string;    // fixed text per kind, e.g. "Needs permission"; never prompt or terminal content
  shownBySystem: boolean; // false if the OS refused (permission not granted)
  at: EpochMs;
}
```

Fixed bodies: `needsPermission` "Needs permission", `waitingForMe` "Waiting for you", `stuck` "Stuck: <reason>" (reason text from `StuckReason.kind`: "silent", "tool running too long", "repeated tool failures", "rate limited"), `failed` "Failed (exit <code or signal>)", `answerPrompt` "Answer the prompt in the terminal".

### `sy:focus-card`

The user probably clicked a system notification: open this card's drawer.

```ts
interface FocusCardEvent { seq: number; cardId: CardId; reason: 'notificationActivated'; at: EpochMs }
```

The Tauri notification plugin reports actions on mobile only (D: plugin docs, "The Actions API is only available on mobile platforms"), so on the desktop the core cannot see which notification was clicked. Clicking one brings the app to the front (macOS: O by convention, U for Switchyard). Rule: when the main window gains focus (`AppCore::window_focus_changed(true)`) and a system notification was shown while the window was unfocused, less than 60 s ago, the core emits `sy:focus-card` for the card of the most recent such notification, once. U: checked in the Phase 3 manual run; a later Tauri version that reports desktop clicks replaces the heuristic behind the same event.

### `sy:data-changed`

Persistent data changed, by a command or by the core itself (card counts, cost totals). The UI refetches what it shows. Batched per transaction.

```ts
interface DataChangedEvent { seq: number; changes: DataChange[] }
interface DataChange { entity: DataEntity; ids: string[]; op: 'upsert' | 'delete' }
```

`DataEntity` is defined in `commands.md` §3: `board`, `card`, `tag`, `settings`, `worktree`, `claudeProfile`, `flagMessages`, `cardNotes`, `boardNotes` (issue #26 removed `column` and `view`). `cardNotes` has `ids: [cardId]`: that card's notes changed (`commands.md` §4.17). `boardNotes` has `ids: [boardId]`: that space's notes changed (`commands.md` §4.19). `flagMessages` always has `ids: []`: the recent flag messages changed, and the UI calls `flag_messages_list` (`commands.md` §4.16). A flag change on a card is a `card` upsert.

Card state changes do not emit `sy:data-changed`: `sy:card-status` is enough; the UI moves the card to the column of its new state (`commands.md` §3, state groups). View counts and totals are derived; the UI recomputes them after `sy:card-status`, `sy:session-metadata` or `sy:data-changed` by calling `views_list` or `costs_totals`, throttled on its side. View counts always cover every board, whatever `Settings.viewSpaceFilter` holds.

### `sy:quit-requested`

The user tried to quit or close the window with live sessions or busy shells (`commands.md` §4.20).

```ts
interface QuitRequestedEvent {
  seq: number;
  liveSessionCount: number;
  cardIds: CardId[];          // the cards with a live session
  busyShellCardIds: CardId[]; // the cards whose shell is running a command (commands.md §4.20), possibly also in cardIds
}
```

The UI shows a confirmation, then calls `app_quit { confirmed: true }`, or does nothing to cancel.

### `sy:shell`

A card's shell (`commands.md` §4.20) started or ended. Emitted once when `shell_open` starts a shell (not when it returns one already running), and once when the shell ends, whatever the cause.

```ts
interface ShellEvent { seq: number; cardId: CardId; shell: ShellInfo | null } // null: the shell ended
```

Rust: `CoreEvent::Shell(ShellEvent)`. It carries no state-machine output and never comes with `sy:data-changed`.

### `sy:keep-awake`

The number of sessions keeping the computer awake changed (`Settings.keepAwake`, `commands.md` §5 `PowerControl`): sessions in `starting`, `running` or `stuck` while the setting is on (never `stopped` or any other state), `0` while it is off. The hub recounts at the end of each critical section and emits this in the same section as the `sy:card-status` or settings change that moved the count, so it follows that event. The starting value is `AppSnapshot.keepAwakeSessions`.

```ts
interface KeepAwakeEvent { seq: number; sessions: number }
```

The UI shows an indicator while `sessions > 0`.

## 4. Terminal stream

### Frames

```ts
type TerminalFrame =
  | { kind: 'snapshot'; seq: number; cols: number; rows: number; data: string } // base64; replaces the view's content
  | { kind: 'output';   seq: number; data: string }                             // base64 PTY bytes, in order
  | { kind: 'resized';  seq: number; cols: number; rows: number }
  | { kind: 'exited';   seq: number; exit: ExitSummary }                        // last frame of the launch
  | { kind: 'detached'; seq: number; reason: 'replaced' | 'requested' | 'sessionGone' };
```

Rust: `#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")] enum TerminalFrame`. `seq` is per attachment, starting at 1, strictly increasing.

### Rules

1. **Binary safety.** `data` is base64 of raw PTY bytes. The UI decodes to `Uint8Array` and calls `term.write(bytes)`. The core never decodes, splits by character, or transcodes. A frame may end in the middle of a UTF-8 sequence or an escape sequence; xterm.js handles that across writes.
2. **Coalescing.** The core reads the PTY continuously in its own thread. For an attached view, it batches bytes into an `output` frame every 8 ms or at 64 KiB, whichever comes first.
3. **The core always reads.** The PTY reader never blocks on the UI. With no view attached, output still feeds the session's in-memory screen model, so the CLI never stalls on a full PTY buffer.
4. **Current screen on attach.** The core keeps a headless terminal emulator per live session (in memory only; crate choice is the core engineer's, for example `vt100` or `alacritty_terminal`), fed with every PTY byte, with an in-memory scrollback of 5,000 lines. The first frame of every attachment is a `snapshot`: a byte sequence that, written into a freshly reset xterm.js of `cols × rows`, reproduces the scrollback, the screen, cursor position and visibility, text attributes, the alternate screen, and the input modes the CLI set (bracketed paste, application cursor keys, mouse reporting). `output` frames follow with only bytes read after the snapshot. Attach also applies the view's size to the PTY; the CLI redraws on resize (spike report §1: within 18 to 20 ms), which repairs anything the snapshot missed. Nothing of this is persisted (requirement: no scrollback persistence in version 1).
5. **Flow control.** The UI calls `terminal_ack { attachmentId, seq }` after xterm.js's write callback has run for that frame, at least every 256 KiB or every 100 ms while frames are pending. The core tracks unacknowledged bytes per attachment. Above 2 MiB unacknowledged, it stops sending `output` frames to that attachment (the PTY is still read and the screen model still updated). When the UI has acknowledged everything sent, the core sends a new `snapshot` and resumes `output`. The UI therefore never falls behind by more than 2 MiB and never blocks the CLI.
6. **Input.** Keystrokes, paste and xterm.js's own replies to terminal queries (DA1, cursor position, XTVERSION) go through `session_write`, base64-encoded from xterm.js `onData` (UTF-8) or `onBinary` (bytes). Copy is handled by xterm.js in the UI.
7. **Terminal queries with no view attached.** The CLI sends DA1 `ESC [ c`, kitty `ESC [ ? u` and XTVERSION `ESC [ > 0 q` at start-up (spike report §1). When no view is attached, the core answers DA1 with `ESC [ ? 1 ; 2 c` and cursor position requests `ESC [ 6 n` from its screen model, and ignores the rest. When a view is attached, the core does not answer: xterm.js does. Windows ConPTY may hang without a cursor-position answer (spike report, Windows notes; not run).
8. **Resize.** `session_resize` resizes the PTY and the screen model, and the core sends a `resized` frame. Only the attached view should call it.
9. **Exit.** On process exit the core flushes pending output, sends `exited`, and closes the attachment. The UI keeps the last screen visible, read-only.

### Mock core

The UI's mock core (`README.md` §5) must emit the same frame kinds in the same order: `snapshot` first, then `output`, then `exited`. It may ignore acknowledgements.
