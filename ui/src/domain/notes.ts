import { formatAgo, formatClock } from './format';

/** The cap of a note body: 64 KiB of UTF-8 (commands.md 4.17). The core enforces it too. */
export const NOTE_MAX_BYTES = 65_536;
/** The debounce of the automatic save. */
export const NOTE_SAVE_DELAY_MS = 400;

export const NOTES_OPEN_KEY = 'switchyard.notesOpen';
export const NOTES_HEIGHT_KEY = 'switchyard.notesHeight';
export const NOTES_DEFAULT_HEIGHT = 220;
export const NOTES_MIN_HEIGHT = 96;
/** The pane never takes more than this share of the drawer. */
export const NOTES_MAX_SHARE = 0.4;
/** The open states kept in the storage; the oldest go first. */
const MAX_REMEMBERED = 200;

const encoder = new TextEncoder();

export function noteBytes(body: string): number {
  return encoder.encode(body).length;
}

export function isBlank(body: string): boolean {
  return body.trim() === '';
}

/** The ids of the cards whose pane is open. A missing, unreadable or malformed value is empty. */
export function loadNotesOpen(): string[] {
  try {
    const raw = window.localStorage.getItem(NOTES_OPEN_KEY);
    if (raw === null) return [];
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((v): v is string => typeof v === 'string') : [];
  } catch {
    return [];
  }
}

export function isNotesOpen(cardId: string): boolean {
  return loadNotesOpen().includes(cardId);
}

export function saveNotesOpen(cardId: string, open: boolean): void {
  try {
    const rest = loadNotesOpen().filter((id) => id !== cardId);
    const next = open ? [...rest, cardId] : rest;
    window.localStorage.setItem(NOTES_OPEN_KEY, JSON.stringify(next.slice(-MAX_REMEMBERED)));
  } catch {
    // Storage unavailable: the pane still works, it is just not remembered.
  }
}

export function loadNotesHeight(): number {
  try {
    const raw = Number(window.localStorage.getItem(NOTES_HEIGHT_KEY));
    return Number.isFinite(raw) && raw >= NOTES_MIN_HEIGHT ? raw : NOTES_DEFAULT_HEIGHT;
  } catch {
    return NOTES_DEFAULT_HEIGHT;
  }
}

export function saveNotesHeight(height: number): void {
  try {
    window.localStorage.setItem(NOTES_HEIGHT_KEY, String(Math.round(height)));
  } catch {
    // Not remembered.
  }
}

/** The height the pane shows: the saved one kept between the minimum and 40% of the drawer. */
export function clampNotesHeight(height: number, drawerHeight: number): number {
  const max = drawerHeight > 0 ? Math.floor(drawerHeight * NOTES_MAX_SHARE) : Infinity;
  return Math.max(Math.min(height, Math.max(max, NOTES_MIN_HEIGHT)), NOTES_MIN_HEIGHT);
}

const URL_RE = /https?:\/\/[^\s<>"'`]+/gi;

/** The URL under a caret offset of the text, without trailing punctuation, or null. */
export function urlAt(text: string, offset: number): string | null {
  for (const match of text.matchAll(URL_RE)) {
    const start = match.index;
    const url = match[0].replace(/[.,;:!?)\]}]+$/, '');
    if (offset >= start && offset <= start + url.length && url.length > 'https://'.length) {
      return url;
    }
  }
  return null;
}

/** "5 min ago" up to one day, then the date and the time. */
export function formatNoteTime(ms: number, now: number): string {
  if (now - ms < 24 * 3_600_000) return formatAgo(ms, now);
  const d = new Date(ms);
  const sameYear = d.getFullYear() === new Date(now).getFullYear();
  const date = d.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    ...(sameYear ? {} : { year: 'numeric' }),
  });
  return `${date} ${formatClock(ms)}`;
}

/** The exact time, for the tooltip. */
export function exactNoteTime(ms: number): string {
  return new Date(ms).toLocaleString();
}

/** "This card has 3 notes, which will be deleted." for the delete confirmation. */
export function noteCountWarning(count: number): string {
  return count === 1
    ? 'This card has 1 note, which will be deleted.'
    : `This card has ${count} notes, which will be deleted.`;
}

export function notesLabel(count: number): string {
  return count === 1 ? '1 note' : `${count} notes`;
}
