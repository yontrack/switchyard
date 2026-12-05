/**
 * Files dropped on the window (issue #6). Tauri 2 delivers them through the webview's native
 * drag and drop event, with physical-pixel positions; the browser's own drop event carries no
 * paths. This wraps it so that the mock and the tests, which have no Tauri, still work:
 * `emitFileDrop` is the test door.
 */
export interface FileDropEvent {
  type: 'enter' | 'over' | 'drop' | 'leave';
  /** Absolute paths: set for `enter` and `drop`. */
  paths: string[];
  /** CSS pixels, relative to the viewport; absent for `leave`. */
  x: number | null;
  y: number | null;
}

type Handler = (event: FileDropEvent) => void;
const handlers = new Set<Handler>();
let started: Promise<void> | null = null;

function hasTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function startNative(): Promise<void> {
  started ??= (async () => {
    if (!hasTauri()) return;
    try {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      await getCurrentWebview().onDragDropEvent((event) => {
        const p = event.payload;
        const ratio = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
        const position = p.type === 'leave' ? null : p.position;
        emitFileDrop({
          type: p.type,
          paths: p.type === 'enter' || p.type === 'drop' ? p.paths : [],
          x: position ? position.x / ratio : null,
          y: position ? position.y / ratio : null,
        });
      });
    } catch {
      started = null;
    }
  })();
  return started;
}

/** Subscribes to dropped files; returns the unsubscribe function. */
export function onFileDrop(handler: Handler): () => void {
  handlers.add(handler);
  void startNative();
  return () => {
    handlers.delete(handler);
  };
}

export function emitFileDrop(event: FileDropEvent): void {
  for (const h of [...handlers]) h(event);
}
