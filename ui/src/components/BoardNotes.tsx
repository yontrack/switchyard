import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import { toCoreError } from '../core/api';
import type { BoardNote, CoreError } from '../core/types';
import {
  ARRIVED_HIGHLIGHT_MS,
  BOARD_NOTE_BUSY_TEXT,
  DRAG_THRESHOLD_PX,
  dropIndex,
  NOTE_MAX_BYTES,
  NOTE_SAVE_DELAY_MS,
  reorder,
  startedToast,
  WriteTracker,
} from '../domain/boardNotes';
import { userMessage } from '../domain/errors';
import { isBlank, noteBytes } from '../domain/notes';
import { NEW_BOARD_NOTE_EVENT } from '../domain/shortcuts';
import { useApp, useCore, useStartingNotes } from '../state/AppProvider';
import { Icon } from './icons';
import { Menu } from './Menu';

/** One note on screen. A note with no `id` is not in the core yet (it has no text, or is being created). */
interface Item {
  /** Stable for the life of the column, so the field keeps its focus when the core gives an id. */
  key: string;
  id: string | null;
  body: string;
  /** The body the core holds. */
  saved: string;
  position: number;
  status: 'idle' | 'saving' | 'saved' | 'error';
  error: string | null;
  /** A write failed with notFound: the core no longer has the note. */
  gone: boolean;
  /** It came from elsewhere (a card note moved here, an Undo): shown with a brief highlight. */
  arrived: boolean;
}

/** What the save loop of one item is doing. */
interface Slot {
  timer: ReturnType<typeof setTimeout> | null;
  busy: boolean;
  again: boolean;
  leaving: boolean;
  /** The note is being deleted: no more saves. */
  deleting: boolean;
  done: Promise<void> | null;
}

let keyCounter = 0;
const nextKey = () => `bn${(keyCounter += 1)}`;

function draftItem(): Item {
  return {
    key: nextKey(),
    id: null,
    body: '',
    saved: '',
    position: -1,
    status: 'idle',
    error: null,
    gone: false,
    arrived: false,
  };
}

function fromNote(note: BoardNote, arrived: boolean): Item {
  return {
    key: nextKey(),
    id: note.id,
    body: note.body,
    saved: note.body,
    position: note.position,
    status: 'idle',
    error: null,
    gone: false,
    arrived,
  };
}

const TOO_LONG = 'This note is over 64 KB. It is not saved until you shorten it.';

function failureText(error: CoreError): string {
  if (
    error.code === 'invalidArgument' &&
    error.details?.kind === 'validation' &&
    error.details.reason === 'tooLong'
  ) {
    return TOO_LONG;
  }
  return userMessage(error);
}

/** The state and the saving of the notes of one space, and what the core says about them. */
function useBoardNotes(boardId: string) {
  const core = useCore();
  const { actions } = useApp();
  const startingNotes = useStartingNotes();
  useSyncExternalStore(startingNotes.subscribe, startingNotes.snapshot);
  const [items, setItems] = useState<Item[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const itemsRef = useRef<Item[] | null>(null);
  const slots = useRef(new Map<string, Slot>());
  const alive = useRef(true);
  const reloadRef = useRef<() => void>(() => undefined);
  const trackerRef = useRef<WriteTracker | null>(null);
  trackerRef.current ??= new WriteTracker(() => reloadRef.current());
  const tracker = trackerRef.current;

  const commit = useCallback((next: Item[]) => {
    itemsRef.current = next;
    if (alive.current) setItems(next);
  }, []);
  const patch = useCallback(
    (key: string, change: Partial<Item>) => {
      const list = itemsRef.current;
      if (list === null) return;
      commit(list.map((i) => (i.key === key ? { ...i, ...change } : i)));
    },
    [commit],
  );
  const find = (key: string) => itemsRef.current?.find((i) => i.key === key);
  /** Its title run is going on (the mark outlives the column): it cannot be edited or deleted. */
  const isStarting = useCallback((item: Item) => startingNotes.has(item.id), [startingNotes]);
  const slotOf = (key: string): Slot => {
    let slot = slots.current.get(key);
    if (!slot) {
      slot = {
        timer: null,
        busy: false,
        again: false,
        leaving: false,
        deleting: false,
        done: null,
      };
      slots.current.set(key, slot);
    }
    return slot;
  };

  /** A write that cannot be shown any more is told in a toast, so it is not lost. */
  const lost = useCallback(
    (text: string) => {
      if (!alive.current) actions.info('A note was not saved', text);
    },
    [actions],
  );

  /** Takes the core's list in without touching a note that has edits the core does not know. */
  const merge = useCallback(
    (notes: BoardNote[]) => {
      const local = itemsRef.current;
      if (local === null) {
        commit(notes.map((n) => fromNote(n, false)));
        return;
      }
      const byId = new Map(notes.map((n) => [n.id, n]));
      const kept: Item[] = [];
      for (const item of local) {
        if (item.id === null) {
          kept.push(item);
          continue;
        }
        const note = byId.get(item.id);
        const dirty = item.body !== item.saved || slotOf(item.key).busy;
        if (!note) {
          // Gone from the core: started (the card has it now), deleted elsewhere, or a write
          // found it missing. Only text that may still be on its way is kept.
          if (dirty && !item.gone && !startingNotes.has(item.id)) kept.push(item);
          continue;
        }
        byId.delete(item.id);
        kept.push(
          dirty
            ? { ...item, position: note.position }
            : { ...item, body: note.body, saved: note.body, position: note.position },
        );
      }
      for (const note of byId.values()) kept.push(fromNote(note, true));
      const drafts = kept.filter((i) => i.id === null);
      const stored = kept.filter((i) => i.id !== null).sort((a, b) => a.position - b.position);
      commit([...drafts, ...stored]);
    },
    [commit, startingNotes],
  );

  const reload = useCallback(() => {
    void (async () => {
      for (;;) {
        if (tracker.busy) {
          // One of our own writes is running: look again once it is done.
          tracker.later();
          return;
        }
        const started = tracker.stamp;
        let notes: BoardNote[];
        try {
          notes = await core.boardNotesList({ boardId });
        } catch {
          return;
        }
        // A write finished since the request left: the list may predate it. Ask again.
        if (!tracker.busy && tracker.stamp === started) {
          merge(notes);
          return;
        }
      }
    })();
  }, [core, boardId, merge, tracker]);
  useEffect(() => {
    reloadRef.current = reload;
  }, [reload]);

  /** Runs one write of ours; the event that follows it is not news. */
  const write = useCallback(
    async <T,>(
      run: () => Promise<T>,
      emits = true,
    ): Promise<{ ok: true; value: T } | { ok: false; error: CoreError }> => {
      tracker.begin();
      let ok = false;
      try {
        const value = await run();
        ok = true;
        return { ok: true, value };
      } catch (e) {
        return { ok: false, error: toCoreError(e) };
      } finally {
        tracker.end(ok, emits);
      }
    },
    [tracker],
  );

  /**
   * Writes a note's text to the core: create once it has text, update when it changed, delete
   * when it was emptied and the field is left. One write at a time per note; a later request
   * while one runs makes the loop go round again. The promise ends with the loop.
   */
  const save = useCallback(
    (key: string, leaving: boolean): Promise<void> => {
      const slot = slotOf(key);
      if (slot.timer !== null) {
        clearTimeout(slot.timer);
        slot.timer = null;
      }
      slot.leaving ||= leaving;
      if (slot.deleting) return slot.done ?? Promise.resolve();
      if (slot.busy) {
        slot.again = true;
        return slot.done ?? Promise.resolve();
      }
      slot.busy = true;
      slot.done = (async () => {
        do {
          slot.again = false;
          const item = find(key);
          if (!item || isStarting(item) || slot.deleting) break;
          const leave = slot.leaving;
          slot.leaving = false;
          if (isBlank(item.body)) {
            if (item.id === null) {
              // Never stored: nothing to delete. Leaving drops it.
              if (leave) commit((itemsRef.current ?? []).filter((i) => i.key !== key));
              continue;
            }
            if (!leave) continue; // Wait: a note is only deleted when the field is left.
            patch(key, { status: 'saving', error: null });
            const noteId = item.id;
            const result = await write(() => core.boardNoteDelete({ noteId }));
            if (result.ok) {
              commit((itemsRef.current ?? []).filter((i) => i.key !== key));
            } else {
              const text = failureText(result.error);
              patch(key, { status: 'error', error: text, gone: result.error.code === 'notFound' });
              lost(text);
              if (result.error.code === 'notFound') reloadRef.current();
            }
            continue;
          }
          if (noteBytes(item.body) > NOTE_MAX_BYTES) {
            patch(key, { status: 'idle', error: null });
            if (leave) lost(TOO_LONG);
            continue;
          }
          if (item.id !== null && item.body === item.saved) {
            if (item.status === 'saving') patch(key, { status: 'saved' });
            continue;
          }
          const sent = item.body;
          patch(key, { status: 'saving', error: null });
          // An update with the body the core holds emits no event (commands.md 4.19).
          const result = await write(
            () =>
              item.id === null
                ? core.boardNoteCreate({ boardId, body: sent })
                : core.boardNoteUpdate({ noteId: item.id, body: sent }),
            item.id === null || sent !== item.saved,
          );
          if (result.ok) {
            const note = result.value;
            const now = find(key);
            patch(key, {
              id: note.id,
              saved: sent,
              position: note.position,
              status: now && now.body === sent ? 'saved' : 'saving',
              error: null,
            });
            if (find(key)?.body !== sent) slot.again = true;
          } else {
            const text = failureText(result.error);
            const missing = result.error.code === 'notFound' && item.id !== null;
            patch(key, { status: 'error', error: text, gone: missing });
            lost(text);
            // The core no longer has the note: list again, which drops it.
            if (missing) reloadRef.current();
          }
        } while (slot.again && !slot.deleting);
        slot.busy = false;
      })();
      return slot.done;
    },
    [core, boardId, commit, patch, write, lost, isStarting],
  );

  const schedule = useCallback(
    (key: string) => {
      const slot = slotOf(key);
      if (slot.timer !== null) clearTimeout(slot.timer);
      slot.timer = setTimeout(() => {
        slot.timer = null;
        void save(key, false);
      }, NOTE_SAVE_DELAY_MS);
    },
    [save],
  );

  const edit = useCallback(
    (key: string, body: string) => {
      patch(key, {
        body,
        // Nothing is saved for a blank note, or past the cap: no "Saving…" then.
        status: isBlank(body) || noteBytes(body) > NOTE_MAX_BYTES ? 'idle' : 'saving',
        error: null,
      });
      schedule(key);
    },
    [patch, schedule],
  );

  /** A new note, empty and only on screen, at the top; or the empty one already there. */
  const add = useCallback((): string => {
    const list = itemsRef.current ?? [];
    const existing = list.find((i) => i.id === null && isBlank(i.body));
    if (existing) return existing.key;
    const item = draftItem();
    commit([item, ...list]);
    return item.key;
  }, [commit]);

  /** Moves a stored note to `toIndex` among the stored notes. */
  const move = useCallback(
    async (key: string, toIndex: number) => {
      const list = itemsRef.current ?? [];
      const stored = list.filter((i) => i.id !== null);
      const from = stored.findIndex((i) => i.key === key);
      const item = stored[from];
      if (item?.id == null || from < 0 || toIndex === from) return;
      const drafts = list.filter((i) => i.id === null);
      const next = reorder(stored, from, toIndex).map((i, position) => ({ ...i, position }));
      commit([...drafts, ...next]);
      const noteId = item.id;
      const result = await write(() => core.boardNoteMove({ noteId, toIndex }));
      if (result.ok) merge(result.value);
      else {
        actions.error(userMessage(result.error));
        reload();
      }
    },
    [core, commit, write, merge, reload, actions],
  );

  const remove = useCallback(
    async (key: string) => {
      const first = find(key);
      if (!first || isStarting(first)) return;
      const slot = slotOf(key);
      if (slot.timer !== null) clearTimeout(slot.timer);
      slot.timer = null;
      if (slot.busy) {
        // A create or an update is in flight: wait for it, then delete what it made.
        slot.deleting = true;
        slot.again = false;
        await slot.done;
        slot.deleting = false;
      }
      const item = find(key);
      if (!item || isStarting(item)) return;
      if (item.id === null) {
        commit((itemsRef.current ?? []).filter((i) => i.key !== key));
        return;
      }
      const noteId = item.id;
      const index = (itemsRef.current ?? []).filter((i) => i.id !== null).indexOf(item);
      const body = isBlank(item.body) ? item.saved : item.body;
      const result = await write(() => core.boardNoteDelete({ noteId }));
      if (!result.ok) {
        const text = failureText(result.error);
        patch(key, { status: 'error', error: text });
        actions.error(text);
        reload();
        return;
      }
      commit((itemsRef.current ?? []).filter((i) => i.key !== key));
      actions.info('Note deleted', 'The note is gone.', {
        label: 'Undo',
        run: () => {
          void actions.guard(core.boardNoteCreate({ boardId, body, toIndex: index }));
        },
      });
    },
    [core, boardId, commit, patch, write, reload, actions, isStarting],
  );

  /** Turns the note into a Draft card titled by Haiku (commands.md 4.19). */
  const start = useCallback(
    async (key: string) => {
      const first = find(key);
      if (!first || isStarting(first) || isBlank(first.body)) return;
      // The text on screen is what the card gets: it is saved first.
      await save(key, false);
      const item = find(key);
      if (!item || item.id === null || isStarting(item) || item.body !== item.saved) return;
      const noteId = item.id;
      const index = (itemsRef.current ?? []).filter((i) => i.id !== null).indexOf(item);
      const body = item.saved;
      patch(key, { error: null });
      // The mark lives above the column: it holds across a remount, and until the answer.
      startingNotes.add(noteId);
      const result = await write(() => core.boardNoteStart({ noteId }));
      if (!result.ok) {
        startingNotes.remove(noteId);
        actions.error(userMessage(result.error));
        reload();
        return;
      }
      const { card } = result.value;
      commit((itemsRef.current ?? []).filter((i) => i.key !== key));
      startingNotes.remove(noteId);
      startingNotes.highlight(actions.highlightCard, card.id, ARRIVED_HIGHLIGHT_MS);
      const toast = startedToast(result.value);
      actions.info(toast.title, toast.body, {
        label: 'Undo',
        run: () => {
          void (async () => {
            const gone = await actions.guard(
              core.cardDelete({ cardId: card.id, confirmed: false }).then(() => true),
            );
            if (gone) await actions.guard(core.boardNoteCreate({ boardId, body, toIndex: index }));
            await actions.refresh();
          })();
        },
      });
    },
    [core, boardId, commit, patch, save, write, reload, actions, startingNotes, isStarting],
  );

  const load = useCallback(() => {
    setLoadError(null);
    core
      .boardNotesList({ boardId })
      .then((notes) => merge(notes))
      .catch((e: unknown) => {
        if (itemsRef.current === null) setLoadError(userMessage(e));
      });
  }, [core, boardId, merge]);

  // The first load, and the data events of this space.
  useEffect(() => {
    alive.current = true;
    const slotMap = slots.current;
    // eslint-disable-next-line react-hooks/set-state-in-effect
    load();
    let off: (() => void) | null = null;
    let closed = false;
    void core
      .on('sy:data-changed', (event) => {
        if (event.changes.some((c) => c.entity === 'boardNotes' && c.ids.includes(boardId))) {
          tracker.event();
        }
      })
      .then((unsubscribe) => {
        if (closed) unsubscribe();
        else off = unsubscribe;
      });
    return () => {
      // Another space opens or the card panel does: what was typed is written now.
      closed = true;
      off?.();
      alive.current = false;
      tracker.dispose();
      for (const [key, slot] of slotMap) {
        if (slot.timer !== null || find(key)?.body !== find(key)?.saved) void save(key, true);
      }
    };
    // The column is remounted for another space or core; the callbacks follow refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [core, boardId]);

  return { items, loadError, isStarting, load, edit, save, add, move, remove, start };
}

/** A textarea that grows with its content. */
function NoteField({
  body,
  label,
  fieldRef,
  onChange,
  onKeyDown,
  onBlur,
}: {
  body: string;
  label: string;
  fieldRef: (el: HTMLTextAreaElement | null) => void;
  onChange: (body: string) => void;
  onKeyDown: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
  onBlur: (event: React.FocusEvent<HTMLTextAreaElement>) => void;
}) {
  const local = useRef<HTMLTextAreaElement | null>(null);
  useLayoutEffect(() => {
    const el = local.current;
    if (!el) return;
    el.style.height = 'auto';
    if (el.scrollHeight > 0) el.style.height = `${el.scrollHeight}px`;
  }, [body]);
  return (
    <textarea
      ref={(el) => {
        local.current = el;
        fieldRef(el);
      }}
      className="note__field"
      aria-label={label}
      placeholder="Write anything… saved as you type"
      rows={1}
      value={body}
      spellCheck
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
    />
  );
}

interface DragState {
  key: string;
  /** Where the note would land among the stored notes without it, as an index of the result. */
  to: number;
}

/**
 * The Notes column of a space's board (commands.md 4.19, issue: notes on a space): a list of
 * free-text notes, edited in place, that can be turned into Draft cards. Only on a space's board
 * with no card open.
 */
export function NotesColumn({ boardId }: { boardId: string }) {
  const { items, loadError, isStarting, load, edit, save, add, move, remove, start } =
    useBoardNotes(boardId);
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [drag, setDrag] = useState<DragState | null>(null);
  const fields = useRef(new Map<string, HTMLTextAreaElement>());
  const listRef = useRef<HTMLUListElement>(null);
  const press = useRef<{ key: string; startY: number; active: boolean } | null>(null);
  const suppressClick = useRef(false);
  const newButton = useRef<HTMLButtonElement>(null);
  const [refocusKey, setRefocusKey] = useState<string | null>(null);

  const all = items ?? [];
  const stored = all.filter((i) => i.id !== null);
  const count = stored.length;

  function newNote() {
    const key = add();
    setEditingKey(key);
    setFocusKey(key);
  }

  // ⌥⌘J (App.tsx) adds a note.
  const newNoteRef = useRef(newNote);
  useEffect(() => {
    newNoteRef.current = newNote;
  });
  useEffect(() => {
    const onNew = () => newNoteRef.current();
    window.addEventListener(NEW_BOARD_NOTE_EVENT, onNew);
    return () => window.removeEventListener(NEW_BOARD_NOTE_EVENT, onNew);
  }, []);

  // The field takes the focus, the caret at the end, when a note goes into edit mode.
  useEffect(() => {
    if (focusKey === null) return;
    const field = fields.current.get(focusKey);
    if (!field) return;
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
    setFocusKey(null);
  }, [focusKey, items]);

  // After a keyboard move the note keeps the focus.
  useEffect(() => {
    if (refocusKey === null) return;
    listRef.current
      ?.querySelector<HTMLElement>(`[data-note-key="${refocusKey}"] [data-note-text]`)
      ?.focus();
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setRefocusKey(null);
  }, [refocusKey, items]);

  function keyboardMove(key: string, delta: -1 | 1) {
    const from = stored.findIndex((i) => i.key === key);
    const to = from + delta;
    if (from < 0 || to < 0 || to >= stored.length) return;
    setRefocusKey(key);
    void move(key, to);
  }

  function onFieldKeyDown(key: string, event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      event.currentTarget.blur();
    } else if (event.metaKey && !event.altKey && !event.ctrlKey && event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      setEditingKey(null);
      void start(key);
    } else if (event.altKey && !event.metaKey && !event.ctrlKey && event.key.startsWith('Arrow')) {
      if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
        event.preventDefault();
        keyboardMove(key, event.key === 'ArrowUp' ? -1 : 1);
      }
    }
  }

  function onTextKeyDown(key: string, event: KeyboardEvent<HTMLDivElement>) {
    if (event.altKey && !event.metaKey && !event.ctrlKey) {
      if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
        event.preventDefault();
        keyboardMove(key, event.key === 'ArrowUp' ? -1 : 1);
      }
      return;
    }
    if (event.metaKey && event.key === 'Enter') {
      event.preventDefault();
      void start(key);
      return;
    }
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      beginEdit(key);
    }
  }

  function beginEdit(key: string) {
    const item = all.find((i) => i.key === key);
    if (!item || isStarting(item)) return;
    setEditingKey(key);
    setFocusKey(key);
  }

  // ---- dragging with the pointer (Tauri's native drag and drop swallows HTML5 drag events) ----

  function targetIndex(key: string, clientY: number): number {
    const mids: number[] = [];
    listRef.current?.querySelectorAll<HTMLElement>('[data-stored-note]').forEach((el) => {
      if (el.dataset.noteKey === key) return;
      const rect = el.getBoundingClientRect();
      mids.push(rect.top + rect.height / 2);
    });
    return dropIndex(mids, clientY);
  }

  function onPointerDown(key: string, event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0) return;
    const item = all.find((i) => i.key === key);
    if (!item || item.id === null || isStarting(item)) return;
    press.current = { key, startY: event.clientY, active: false };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  }
  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const p = press.current;
    if (!p) return;
    if (!p.active && Math.abs(event.clientY - p.startY) < DRAG_THRESHOLD_PX) return;
    p.active = true;
    setDrag({ key: p.key, to: targetIndex(p.key, event.clientY) });
  }
  function onPointerUp(event: PointerEvent<HTMLDivElement>) {
    const p = press.current;
    press.current = null;
    if (!p?.active) return;
    // The click that follows the release is the end of a drag, not a click to edit.
    suppressClick.current = true;
    setTimeout(() => {
      suppressClick.current = false;
    }, 0);
    const to = targetIndex(p.key, event.clientY);
    setDrag(null);
    void move(p.key, to);
  }
  function onPointerCancel() {
    press.current = null;
    setDrag(null);
  }

  const dropBefore =
    drag !== null ? (stored.filter((i) => i.key !== drag.key)[drag.to]?.key ?? null) : null;
  const dropAfter =
    drag !== null && dropBefore === null
      ? (stored.filter((i) => i.key !== drag.key).at(-1)?.key ?? null)
      : null;

  return (
    <section className="column column--notes" aria-label="Column Notes" data-group="notes">
      <header className="column__header">
        <h2 className="column__name">Notes</h2>
        <span className="column__count" aria-hidden="true">
          {count}
        </span>
        <span className="visually-hidden">{count === 1 ? '1 note' : `${count} notes`}</span>
      </header>
      <button
        ref={newButton}
        type="button"
        className="btn notes-new"
        aria-keyshortcuts="Alt+Meta+J"
        title="New note (⌥⌘J)"
        onClick={newNote}
      >
        + New note{' '}
        <span className="notes-new__kbd" aria-hidden="true">
          ⌥⌘J
        </span>
      </button>
      {loadError !== null && (
        <div role="alert" className="form__error">
          The notes could not be loaded: {loadError}{' '}
          <button type="button" className="btn" onClick={load}>
            Retry
          </button>
        </div>
      )}
      <ul className="column__cards notes-list" aria-label="Space notes" ref={listRef}>
        {all.map((item, index) => {
          const starting = isStarting(item);
          const editing = editingKey === item.key && !starting;
          const storedIndex = stored.indexOf(item);
          const label = item.id === null ? 'New note' : `Note ${storedIndex + 1}`;
          const tooLong = noteBytes(item.body) > NOTE_MAX_BYTES;
          const classes = [
            'note',
            editing ? 'note--editing' : '',
            starting ? 'note--busy' : '',
            item.arrived ? 'note--arrived' : '',
            drag?.key === item.key ? 'note--dragging' : '',
            dropBefore === item.key ? 'note--drop-before' : '',
            dropAfter === item.key ? 'note--drop-after' : '',
          ]
            .filter(Boolean)
            .join(' ');
          return (
            <li
              key={item.key}
              className={classes}
              aria-label={label}
              aria-busy={starting || undefined}
              data-note-key={item.key}
              data-stored-note={item.id !== null ? '' : undefined}
              data-index={index}
            >
              {editing ? (
                <NoteField
                  body={item.body}
                  label={label}
                  fieldRef={(el) => {
                    if (el) fields.current.set(item.key, el);
                    else fields.current.delete(item.key);
                  }}
                  onChange={(body) => edit(item.key, body)}
                  onKeyDown={(e) => onFieldKeyDown(item.key, e)}
                  onBlur={(e) => {
                    // Focus moving to this note's own buttons does not finish the edit.
                    if (e.currentTarget.closest('li')?.contains(e.relatedTarget as Node | null)) {
                      void save(item.key, false);
                      return;
                    }
                    setEditingKey((current) => (current === item.key ? null : current));
                    void save(item.key, true);
                  }}
                />
              ) : (
                <div
                  role="button"
                  tabIndex={starting ? -1 : 0}
                  className="note__text"
                  data-note-text=""
                  title="Click to edit. Alt+Up and Alt+Down move the note."
                  aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                  onKeyDown={(e) => onTextKeyDown(item.key, e)}
                  onPointerDown={(e) => onPointerDown(item.key, e)}
                  onPointerMove={onPointerMove}
                  onPointerUp={onPointerUp}
                  onPointerCancel={onPointerCancel}
                  onClick={() => {
                    if (suppressClick.current) return;
                    beginEdit(item.key);
                  }}
                >
                  {item.body}
                </div>
              )}
              <div className="note__actions">
                <button
                  type="button"
                  className="btn note__start"
                  disabled={isBlank(item.body) || starting}
                  title="Turn the note into a Draft card; Haiku writes its title (⌘↩)"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => {
                    setEditingKey(null);
                    void start(item.key);
                  }}
                >
                  Start task
                </button>
                <span className="note__spacer" />
                {editing && item.status === 'saving' && (
                  <span className="note__saved">Saving…</span>
                )}
                {editing && item.status === 'saved' && <span className="note__saved">Saved</span>}
                {item.id !== null && (
                  <Menu
                    label={`${label} actions`}
                    trigger="⋯"
                    items={[
                      {
                        label: 'Move up',
                        disabled: storedIndex <= 0,
                        onSelect: () => keyboardMove(item.key, -1),
                      },
                      {
                        label: 'Move down',
                        disabled: storedIndex < 0 || storedIndex >= stored.length - 1,
                        onSelect: () => keyboardMove(item.key, 1),
                      },
                    ]}
                  />
                )}
                <button
                  type="button"
                  className="btn btn--ghost btn--icon"
                  aria-label="Delete note"
                  title="Delete note"
                  disabled={starting}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => void remove(item.key)}
                >
                  <Icon name="trash" />
                </button>
              </div>
              {tooLong && (
                <p role="alert" className="form__error">
                  {TOO_LONG}
                </p>
              )}
              {item.error !== null && !tooLong && (
                <p role="alert" className="form__error">
                  {item.error} Your text is kept here.
                </p>
              )}
              {starting && (
                <div className="note__busy" role="status">
                  <span className="spinner" aria-hidden="true" />
                  {BOARD_NOTE_BUSY_TEXT}
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {items !== null && all.length === 0 && (
        <p className="muted notes-empty">
          Jot something down. Start task turns a note into a Draft card.
        </p>
      )}
    </section>
  );
}
