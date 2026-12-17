import type { BoardNoteStartResult } from '../core/types';

/** Notes on a space (commands.md 4.19). The body cap and the save delay are those of card notes. */
export { NOTE_MAX_BYTES, NOTE_SAVE_DELAY_MS } from './notes';

/** How long the new Draft card is highlighted after a note became it. */
export const ARRIVED_HIGHLIGHT_MS = 2000;
/** How far a pointer must travel before a press on a note is a drag, not a click. */
export const DRAG_THRESHOLD_PX = 5;

export const BOARD_NOTE_BUSY_TEXT = 'Haiku is naming the card…';

/** The toast that says a note became a Draft card (and, when it fell back, why the title is plain). */
export function startedToast(result: BoardNoteStartResult): { title: string; body: string } {
  const inDraft = `${result.card.title} is in Draft.`;
  return result.titleSource === 'firstLine'
    ? {
        title: 'Task started',
        body: `Haiku did not answer, so the card is titled from the note's first line. ${inDraft}`,
      }
    : { title: 'Task started', body: inDraft };
}

/**
 * Where a note dropped at `pointerY` lands, as the index it has once it left its old place.
 * `midpoints` are the vertical centres of the other notes, top to bottom.
 */
export function dropIndex(midpoints: readonly number[], pointerY: number): number {
  let index = 0;
  for (const mid of midpoints) if (pointerY > mid) index += 1;
  return index;
}

/** `list` with the item at `from` moved to `to` (an index in the result). */
export function reorder<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list];
  const [item] = next.splice(from, 1);
  if (item === undefined) return next;
  next.splice(Math.min(Math.max(0, to), next.length), 0, item);
  return next;
}

/**
 * Which events are news. A write of ours is followed by one `sy:data-changed` that carries no
 * news to the screen that made it (commands.md 4.19: a UI that made the change does not list
 * again). `begin` and `end` bracket each write; `event` says whether to list again now.
 */
export class WriteTracker {
  private inFlight = 0;
  private early = 0;
  private expected = 0;
  private reloadWanted = false;
  private generation = 0;
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();

  constructor(private readonly reload: () => void) {}

  get busy(): boolean {
    return this.inFlight > 0;
  }
  /** Changes with every finished write: a list read that started earlier may predate it. */
  get stamp(): number {
    return this.generation;
  }

  begin(): void {
    this.inFlight += 1;
  }

  /** A write ended. A successful one is followed by one event that is not news. */
  end(ok: boolean): void {
    this.inFlight -= 1;
    this.generation += 1;
    if (ok) {
      if (this.early > 0) this.early -= 1;
      else {
        this.expected += 1;
        const timer = setTimeout(() => {
          this.timers.delete(timer);
          this.expected = Math.max(0, this.expected - 1);
        }, 2000);
        this.timers.add(timer);
      }
    }
    if (this.inFlight === 0) {
      // Events beyond our own writes' are somebody else's.
      if (this.early > 0) {
        this.early = 0;
        this.reloadWanted = true;
      }
      if (this.reloadWanted) {
        this.reloadWanted = false;
        this.reload();
      }
    }
  }

  /** A data event for the shown space arrived. */
  event(): void {
    if (this.inFlight > 0) {
      this.early += 1;
      return;
    }
    if (this.expected > 0) {
      this.expected -= 1;
      return;
    }
    this.reload();
  }

  /** A list read must be asked for again once the running writes are done. */
  later(): void {
    this.reloadWanted = true;
  }

  dispose(): void {
    for (const timer of this.timers) clearTimeout(timer);
    this.timers.clear();
  }
}
