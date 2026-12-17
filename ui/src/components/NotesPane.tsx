import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
} from 'react';
import { toCoreError } from '../core/api';
import type { CardNote, CoreError } from '../core/types';
import { userMessage } from '../domain/errors';
import {
  exactNoteTime,
  formatNoteTime,
  isBlank,
  NOTE_MAX_BYTES,
  NOTE_SAVE_DELAY_MS,
  NOTES_MIN_HEIGHT,
  noteBytes,
  urlAt,
} from '../domain/notes';
import { useApp, useCore, useNow } from '../state/AppProvider';
import { Icon } from './icons';

/** One note on screen. A note with no `id` is not in the core yet (it has no text, or is being created). */
interface Item {
  /** Stable for the life of the pane, so the field keeps its focus when the core gives an id. */
  key: string;
  id: string | null;
  body: string;
  /** The body the core holds. */
  saved: string;
  createdAt: number | null;
  updatedAt: number | null;
  status: 'idle' | 'saving' | 'saved' | 'error';
  error: string | null;
  /** The core refused the body as too long. */
  refusedAsTooLong: boolean;
}

/** What the save loop of one item is doing. */
interface Slot {
  timer: ReturnType<typeof setTimeout> | null;
  busy: boolean;
  again: boolean;
  leaving: boolean;
  /** Ends with the save loop that is running. */
  done: Promise<void> | null;
}

let keyCounter = 0;
const nextKey = () => `n${(keyCounter += 1)}`;

function draftItem(): Item {
  return {
    key: nextKey(),
    id: null,
    body: '',
    saved: '',
    createdAt: null,
    updatedAt: null,
    status: 'idle',
    error: null,
    refusedAsTooLong: false,
  };
}

function fromNote(note: CardNote): Item {
  return {
    key: nextKey(),
    id: note.id,
    body: note.body,
    saved: note.body,
    createdAt: note.createdAt,
    updatedAt: note.updatedAt,
    status: 'idle',
    error: null,
    refusedAsTooLong: false,
  };
}

function byNewest(a: Item, b: Item): number {
  return (
    (b.createdAt ?? 0) - (a.createdAt ?? 0) ||
    ((b.id ?? '') < (a.id ?? '') ? -1 : (b.id ?? '') > (a.id ?? '') ? 1 : 0)
  );
}

const TOO_LONG = 'This note is over 64 KB. It is not saved until you shorten it.';

function failureText(error: CoreError): { text: string; tooLong: boolean } {
  if (
    error.code === 'invalidArgument' &&
    error.details?.kind === 'validation' &&
    error.details.reason === 'tooLong'
  ) {
    return { text: TOO_LONG, tooLong: true };
  }
  return { text: userMessage(error), tooLong: false };
}

/** The state and the saving of the notes of one card, and what the core says about them. */
function useNotes(cardId: string) {
  const core = useCore();
  const { actions } = useApp();
  const [items, setItems] = useState<Item[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const itemsRef = useRef<Item[] | null>(null);
  const slots = useRef(new Map<string, Slot>());
  const inFlight = useRef(0);
  const reloadWanted = useRef(false);
  const alive = useRef(true);
  // Which data events were caused by our own writes (commands.md 4.17: a UI that made the change
  // itself does not list again). `expected`: events still to come for writes that finished.
  // `early`: events that came while a write was still running. `generation` grows with each write.
  const expected = useRef(0);
  const early = useRef(0);
  const generation = useRef(0);
  const timers = useRef(new Set<ReturnType<typeof setTimeout>>());

  /** A write that cannot be shown in the pane any more is told in a toast, so it is not lost. */
  const lost = useCallback(
    (text: string) => {
      if (!alive.current) actions.info('A note was not saved', text);
    },
    [actions],
  );

  // The ref keeps following the writes after the pane is gone (an id the core gave a note that
  // was being created, what was saved), so a later pass does not send the same text twice; only
  // the React state stops.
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
  const slotOf = (key: string): Slot => {
    let slot = slots.current.get(key);
    if (!slot) {
      slot = { timer: null, busy: false, again: false, leaving: false, done: null };
      slots.current.set(key, slot);
    }
    return slot;
  };

  /** Takes the core's list in without touching a note that has edits the core does not know. */
  const merge = useCallback(
    (notes: CardNote[]) => {
      const local = itemsRef.current;
      if (local === null) {
        commit(notes.length === 0 ? [draftItem()] : notes.map(fromNote));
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
          if (dirty) kept.push(item);
          continue;
        }
        byId.delete(item.id);
        kept.push(
          dirty
            ? { ...item, createdAt: note.createdAt }
            : {
                ...item,
                body: note.body,
                saved: note.body,
                createdAt: note.createdAt,
                updatedAt: note.updatedAt,
              },
        );
      }
      for (const note of byId.values()) kept.push(fromNote(note));
      const drafts = kept.filter((i) => i.id === null);
      const stored = kept.filter((i) => i.id !== null).sort(byNewest);
      const all = [...drafts, ...stored];
      commit(all.length === 0 ? [draftItem()] : all);
    },
    [commit],
  );

  const reload = useCallback(() => {
    void (async () => {
      for (;;) {
        if (inFlight.current > 0) {
          // One of our own writes is running: look again once it is done.
          reloadWanted.current = true;
          return;
        }
        const started = generation.current;
        let notes: CardNote[];
        try {
          notes = await core.cardNotesList({ cardId });
        } catch {
          return;
        }
        // A write finished since the request left: the list may predate it. Ask again.
        if (inFlight.current === 0 && generation.current === started) {
          merge(notes);
          return;
        }
      }
    })();
  }, [core, cardId, merge]);

  /** A write of ours ended. A successful one is followed by one event that is not news. */
  const settle = useCallback(
    (ok: boolean) => {
      inFlight.current -= 1;
      generation.current += 1;
      if (ok) {
        if (early.current > 0) early.current -= 1;
        else {
          expected.current += 1;
          const timer = setTimeout(() => {
            timers.current.delete(timer);
            expected.current = Math.max(0, expected.current - 1);
          }, 2000);
          timers.current.add(timer);
        }
      }
      if (inFlight.current === 0) {
        // Events beyond our own writes' are somebody else's.
        if (early.current > 0) {
          early.current = 0;
          reloadWanted.current = true;
        }
        if (reloadWanted.current) {
          reloadWanted.current = false;
          reload();
        }
      }
    },
    [reload],
  );

  const onEvent = useCallback(() => {
    if (inFlight.current > 0) {
      early.current += 1;
      return;
    }
    if (expected.current > 0) {
      expected.current -= 1;
      return;
    }
    reload();
  }, [reload]);

  /**
   * Writes a note's text to the core: create once it has text, update when it changed, delete
   * when it was emptied and the field is left. One write at a time per note; a later request
   * while one runs makes the loop go round again.
   */
  const save = useCallback(
    (key: string, leaving: boolean): Promise<void> => {
      const slot = slotOf(key);
      if (slot.timer !== null) {
        clearTimeout(slot.timer);
        slot.timer = null;
      }
      slot.leaving ||= leaving;
      if (slot.busy) {
        slot.again = true;
        return slot.done ?? Promise.resolve();
      }
      slot.busy = true;
      slot.done = (async () => {
        do {
          slot.again = false;
          const item = find(key);
          if (!item) break;
          const leave = slot.leaving;
          slot.leaving = false;
          const blank = isBlank(item.body);
          if (blank) {
            if (item.id === null) {
              // Never stored: nothing to delete. Leaving drops it, unless it is the only field.
              if (leave && (itemsRef.current?.length ?? 0) > 1) {
                commit((itemsRef.current ?? []).filter((i) => i.key !== key));
              }
              continue;
            }
            if (!leave) continue; // Wait: a note is only deleted when the field is left.
            patch(key, { status: 'saving', error: null });
            inFlight.current += 1;
            let ok = false;
            try {
              await core.cardNoteDelete({ noteId: item.id });
              ok = true;
              const rest = (itemsRef.current ?? []).filter((i) => i.key !== key);
              commit(rest.length === 0 ? [draftItem()] : rest);
            } catch (e) {
              const { text } = failureText(toCoreError(e));
              patch(key, { status: 'error', error: text });
              lost(text);
            } finally {
              settle(ok);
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
          patch(key, { status: 'saving', error: null, refusedAsTooLong: false });
          inFlight.current += 1;
          let ok = false;
          try {
            const note =
              item.id === null
                ? await core.cardNoteCreate({ cardId, body: sent })
                : await core.cardNoteUpdate({ noteId: item.id, body: sent });
            const now = find(key);
            patch(key, {
              id: note.id,
              saved: sent,
              createdAt: note.createdAt,
              updatedAt: note.updatedAt,
              status: now && now.body === sent ? 'saved' : 'saving',
              error: null,
            });
            ok = true;
            if (find(key)?.body !== sent) slot.again = true;
          } catch (e) {
            const { text, tooLong } = failureText(toCoreError(e));
            patch(key, { status: 'error', error: text, refusedAsTooLong: tooLong });
            lost(text);
          } finally {
            settle(ok);
          }
        } while (slot.again);
        slot.busy = false;
      })();
      return slot.done;
    },
    [core, cardId, commit, patch, settle, lost],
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
        refusedAsTooLong: false,
      });
      schedule(key);
    },
    [patch, schedule],
  );

  const add = useCallback((): string => {
    const list = itemsRef.current ?? [];
    const existing = list.find((i) => i.id === null && isBlank(i.body));
    if (existing) return existing.key;
    const item = draftItem();
    commit([item, ...list]);
    return item.key;
  }, [commit]);

  const remove = useCallback(
    async (key: string) => {
      const item = find(key);
      if (!item || item.id === null) return;
      const slot = slotOf(key);
      if (slot.timer !== null) clearTimeout(slot.timer);
      slot.timer = null;
      inFlight.current += 1;
      let ok = false;
      try {
        await core.cardNoteDelete({ noteId: item.id });
        ok = true;
        const rest = (itemsRef.current ?? []).filter((i) => i.key !== key);
        commit(rest.length === 0 ? [draftItem()] : rest);
      } catch (e) {
        const { text } = failureText(toCoreError(e));
        patch(key, { status: 'error', error: text });
        lost(text);
      } finally {
        settle(ok);
      }
    },
    [core, commit, patch, settle, lost],
  );

  /** Moves a note to the card's space (commands.md 4.17): its saved text goes to the space's notes. */
  const toSpace = useCallback(
    async (key: string) => {
      const first = find(key);
      if (!first || first.id === null) return;
      // The text on screen is what moves: it is saved first.
      const slot = slotOf(key);
      if (slot.timer !== null || first.body !== first.saved) await save(key, false);
      const item = find(key);
      if (!item || item.id === null || item.body !== item.saved) return;
      const noteId = item.id;
      inFlight.current += 1;
      let ok = false;
      try {
        await core.cardNoteMoveToBoard({ noteId });
        ok = true;
        const rest = (itemsRef.current ?? []).filter((i) => i.key !== key);
        commit(rest.length === 0 ? [draftItem()] : rest);
        actions.info(
          'Moved to space notes',
          'The note left this card and is now in the space notes.',
        );
      } catch (e) {
        const { text } = failureText(toCoreError(e));
        patch(key, { status: 'error', error: text });
        actions.error(text);
      } finally {
        settle(ok);
      }
    },
    [core, commit, patch, save, settle, actions],
  );

  const load = useCallback(() => {
    setLoadError(null);
    core
      .cardNotesList({ cardId })
      .then((notes) => merge(notes))
      .catch((e: unknown) => {
        if (itemsRef.current === null) setLoadError(userMessage(e));
      });
  }, [core, cardId, merge]);

  // The first load, and the data events of this card.
  useEffect(() => {
    alive.current = true;
    const slotMap = slots.current;
    const timerSet = timers.current;
    // eslint-disable-next-line react-hooks/set-state-in-effect
    load();
    let off: (() => void) | null = null;
    let closed = false;
    void core
      .on('sy:data-changed', (event) => {
        if (event.changes.some((c) => c.entity === 'cardNotes' && c.ids.includes(cardId))) {
          onEvent();
        }
      })
      .then((unsubscribe) => {
        if (closed) unsubscribe();
        else off = unsubscribe;
      });
    return () => {
      // The pane closes, the drawer closes or another card opens: what was typed is written now.
      closed = true;
      off?.();
      alive.current = false;
      for (const timer of timerSet) clearTimeout(timer);
      for (const [key, slot] of slotMap) {
        if (slot.timer !== null || find(key)?.body !== find(key)?.saved) void save(key, true);
      }
    };
    // The pane is remounted for another card or core; the callbacks follow refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [core, cardId]);

  return { items, loadError, load, edit, save, add, remove, toSpace };
}

/** A textarea that grows with its content. */
function NoteField({
  item,
  label,
  placeholder,
  fieldRef,
  onChange,
  onBlur,
  onLink,
}: {
  item: Item;
  label: string;
  placeholder?: string;
  fieldRef: (el: HTMLTextAreaElement | null) => void;
  onChange: (body: string) => void;
  onBlur: () => void;
  onLink: (url: string) => void;
}) {
  const local = useRef<HTMLTextAreaElement | null>(null);
  useLayoutEffect(() => {
    const el = local.current;
    if (!el) return;
    el.style.height = 'auto';
    if (el.scrollHeight > 0) el.style.height = `${el.scrollHeight}px`;
  }, [item.body]);
  function onClick(event: MouseEvent<HTMLTextAreaElement>) {
    // ⌘-click on a link opens it. A plain click only puts the caret, so typing stays seamless.
    if (!event.metaKey) return;
    const url = urlAt(event.currentTarget.value, event.currentTarget.selectionStart);
    if (url !== null) {
      event.preventDefault();
      onLink(url);
    }
  }
  return (
    <textarea
      ref={(el) => {
        local.current = el;
        fieldRef(el);
      }}
      className="notes__field"
      aria-label={label}
      placeholder={placeholder}
      rows={1}
      value={item.body}
      spellCheck
      onChange={(e) => onChange(e.target.value)}
      onBlur={onBlur}
      onClick={onClick}
    />
  );
}

function Marker({ item }: { item: Item }) {
  if (item.status === 'saving') return <span className="notes__marker">Saving…</span>;
  if (item.status === 'saved') return <span className="notes__marker">Saved</span>;
  return null;
}

export interface NotesPaneProps {
  cardId: string;
  height: number;
  /** Set while the pane is opened by the user: focuses it once its notes are on screen. */
  focusOnOpen: boolean;
  /** The pane's height in pixels while dragging, and once more with `final` when it is let go. */
  onResize: (height: number, final: boolean) => void;
  /** The largest height the drawer allows now. */
  maxHeight: () => number;
}

/** The Notes pane of the drawer (issue #32): a list of private notes, edited in place. */
export function NotesPane({ cardId, height, focusOnOpen, onResize, maxHeight }: NotesPaneProps) {
  const core = useCore();
  const { actions } = useApp();
  const now = useNow();
  const { items, loadError, load, edit, save, add, remove, toSpace } = useNotes(cardId);
  const fields = useRef(new Map<string, HTMLTextAreaElement>());
  const newButton = useRef<HTMLButtonElement>(null);
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const drag = useRef<{ startY: number; startHeight: number } | null>(null);
  const focused = useRef(false);

  // Opened by the user: the empty field takes the focus, or "New note" when there are notes.
  useEffect(() => {
    if (!focusOnOpen || items === null || focused.current) return;
    focused.current = true;
    const only = items.length === 1 && items[0] && items[0].id === null ? items[0] : null;
    if (only) fields.current.get(only.key)?.focus();
    else newButton.current?.focus();
  }, [focusOnOpen, items]);

  useEffect(() => {
    if (focusKey === null) return;
    fields.current.get(focusKey)?.focus();
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setFocusKey(null);
  }, [focusKey, items]);

  function newNote() {
    setFocusKey(add());
  }
  function onKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (event.metaKey && !event.altKey && !event.ctrlKey && event.key === 'Enter') {
      event.preventDefault();
      newNote();
    }
  }

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.current = { startY: event.clientY, startHeight: height };
  }
  function target(startHeight: number, clientY: number, startY: number): number {
    return Math.max(NOTES_MIN_HEIGHT, Math.min(maxHeight(), startHeight + (clientY - startY)));
  }
  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (d) onResize(target(d.startHeight, event.clientY, d.startY), false);
  }
  function onPointerUp(event: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    drag.current = null;
    if (d) onResize(target(d.startHeight, event.clientY, d.startY), true);
  }
  function onHandleKey(event: KeyboardEvent<HTMLDivElement>) {
    const step = event.shiftKey ? 80 : 24;
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    const next = Math.max(
      NOTES_MIN_HEIGHT,
      Math.min(maxHeight(), height + (event.key === 'ArrowDown' ? step : -step)),
    );
    onResize(next, true);
  }

  const empty = items !== null && items.length === 1 && items[0]?.id === null;
  return (
    <section
      className="notes"
      role="region"
      aria-label="Card notes"
      aria-busy={items === null}
      onKeyDown={onKeyDown}
    >
      <div className="notes__bar">
        <button ref={newButton} type="button" className="btn" onClick={newNote}>
          <Icon name="note" />+ New note
        </button>
        <span className="muted notes__hint">
          Private: never sent to Claude. ⌘-click a link to open it.
        </span>
      </div>
      {loadError !== null && (
        <div role="alert" className="form__error notes__loaderror">
          The notes could not be loaded: {loadError}{' '}
          <button type="button" className="btn" onClick={load}>
            Retry
          </button>
        </div>
      )}
      <ul className="notes__list" aria-label="Notes">
        {(items ?? []).map((item, index) => {
          const tooLong = noteBytes(item.body) > NOTE_MAX_BYTES;
          const label = item.id === null && empty ? 'New note' : `Note ${index + 1}`;
          return (
            <li key={item.key} className="notes__item">
              <NoteField
                item={item}
                label={label}
                placeholder={empty ? 'Write a note… saved as you type' : 'Write a note…'}
                fieldRef={(el) => {
                  if (el) fields.current.set(item.key, el);
                  else fields.current.delete(item.key);
                }}
                onChange={(body) => edit(item.key, body)}
                onBlur={() => void save(item.key, true)}
                onLink={(url) => void actions.guard(core.urlOpen({ url }))}
              />
              {item.id !== null && confirming !== item.key && (
                <div className="notes__tools">
                  <button
                    type="button"
                    className="notes__trash"
                    aria-label={`Move ${label.toLowerCase()} to space notes`}
                    title="Move to space notes: the note leaves this card"
                    onClick={() => void toSpace(item.key)}
                  >
                    <Icon name="toSpace" />
                  </button>
                  <button
                    type="button"
                    className="notes__trash"
                    aria-label={`Delete ${label.toLowerCase()}`}
                    title="Delete the note"
                    onClick={() => setConfirming(item.key)}
                  >
                    <Icon name="trash" />
                  </button>
                </div>
              )}
              <div className="notes__meta">
                {item.createdAt !== null && (
                  <span
                    className="muted"
                    title={`Created ${exactNoteTime(item.createdAt)}`}
                    data-testid="note-created"
                  >
                    {formatNoteTime(item.createdAt, now)}
                  </span>
                )}
                {item.createdAt !== null &&
                  item.updatedAt !== null &&
                  item.updatedAt !== item.createdAt && (
                    <span
                      className="muted"
                      title={`Edited ${exactNoteTime(item.updatedAt)}`}
                      data-testid="note-edited"
                    >
                      · edited {formatNoteTime(item.updatedAt, now)}
                    </span>
                  )}
                <Marker item={item} />
                {item.id !== null && confirming === item.key && (
                  <span className="notes__confirm" role="group" aria-label="Delete note?">
                    <span>Delete note?</span>
                    <button
                      type="button"
                      className="btn btn--danger"
                      onClick={() => {
                        setConfirming(null);
                        void remove(item.key);
                      }}
                    >
                      Delete
                    </button>
                    <button type="button" className="btn" onClick={() => setConfirming(null)}>
                      Cancel
                    </button>
                  </span>
                )}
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
            </li>
          );
        })}
      </ul>
      <div
        className="notes__handle"
        role="separator"
        aria-orientation="horizontal"
        aria-label="Resize notes"
        aria-valuenow={height}
        aria-valuemin={NOTES_MIN_HEIGHT}
        aria-valuemax={maxHeight()}
        aria-valuetext={`${height} pixels tall`}
        tabIndex={0}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onKeyDown={onHandleKey}
      />
    </section>
  );
}
