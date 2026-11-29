import type { BoardId } from '../core/types';

const ANY = 'switchyard.lastDirectory';
const forBoard = (boardId: BoardId) => `${ANY}.${boardId}`;

/** The directory last used for a card on this board, else the last one used anywhere, else ''. */
export function lastDirectory(boardId: BoardId): string {
  try {
    return window.localStorage.getItem(forBoard(boardId)) ?? window.localStorage.getItem(ANY) ?? '';
  } catch {
    return '';
  }
}

export function rememberDirectory(boardId: BoardId, path: string): void {
  try {
    window.localStorage.setItem(forBoard(boardId), path);
    window.localStorage.setItem(ANY, path);
  } catch {
    // Storage may be unavailable; the prefill is a convenience only.
  }
}
