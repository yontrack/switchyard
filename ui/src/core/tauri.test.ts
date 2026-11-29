import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
const listen = vi.fn();
class FakeChannel<T> {
  onmessage: (message: T) => void = () => {};
}
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: FakeChannel }));
vi.mock('@tauri-apps/api/event', () => ({ listen }));

const { createTauriCore } = await import('./tauri');

beforeEach(() => {
  invoke.mockReset();
  listen.mockReset();
});

describe('Tauri client wrappers (commands.md section 1)', () => {
  it('passes one request object named req, and nothing for commands without input', async () => {
    invoke.mockResolvedValue(null);
    const core = createTauriCore();
    await core.cardDelete({ cardId: 'c', confirmed: true });
    expect(invoke).toHaveBeenLastCalledWith('card_delete', {
      req: { cardId: 'c', confirmed: true },
    });
    await core.appSnapshot();
    expect(invoke).toHaveBeenLastCalledWith('app_snapshot');
    await core.tagsList();
    expect(invoke).toHaveBeenLastCalledWith('tags_list');
  });

  it('uses snake_case noun_verb command names', async () => {
    invoke.mockResolvedValue(null);
    const core = createTauriCore();
    await core.worktreeRemove({ worktreeId: 'w' });
    await core.cardSetDirectories({ cardId: 'c', directories: [] });
    await core.dialogPickDirectory({});
    await core.sessionStart({ cardId: 'c', cols: 80, rows: 24 });
    expect(invoke.mock.calls.map((c) => c[0])).toEqual([
      'worktree_remove',
      'card_set_directories',
      'dialog_pick_directory',
      'session_start',
    ]);
  });

  it('attaches the terminal with req plus the channel as onFrame and forwards frames', async () => {
    invoke.mockResolvedValue({ attachmentId: 'a', launchId: 'l' });
    const core = createTauriCore();
    const frames: unknown[] = [];
    const result = await core.terminalAttach({ cardId: 'c', cols: 80, rows: 24 }, (f) =>
      frames.push(f),
    );
    expect(result).toEqual({ attachmentId: 'a', launchId: 'l' });
    const [command, args] = invoke.mock.calls[0] ?? [];
    expect(command).toBe('terminal_attach');
    expect(args.req).toEqual({ cardId: 'c', cols: 80, rows: 24 });
    args.onFrame.onmessage({ kind: 'output', seq: 1, data: '' });
    expect(frames).toEqual([{ kind: 'output', seq: 1, data: '' }]);
  });

  it('rejects with the CoreError the core sent, and with an internal error otherwise', async () => {
    const core = createTauriCore();
    const coreError = { code: 'notFound', message: 'Card not found', details: null };
    invoke.mockRejectedValueOnce(coreError);
    await expect(core.cardGet({ cardId: 'x' })).rejects.toEqual(coreError);
    invoke.mockRejectedValueOnce('boom');
    await expect(core.cardGet({ cardId: 'x' })).rejects.toMatchObject({ code: 'internal' });
  });

  it('subscribes to sy: events and hands over the payload', async () => {
    const unlisten = vi.fn();
    let handler: (e: { payload: unknown }) => void = () => {};
    listen.mockImplementation((_name: string, h: typeof handler) => {
      handler = h;
      return Promise.resolve(unlisten);
    });
    const core = createTauriCore();
    const seen: unknown[] = [];
    const off = await core.on('sy:card-status', (p) => seen.push(p));
    expect(listen).toHaveBeenCalledWith('sy:card-status', expect.any(Function));
    handler({ payload: { seq: 3 } });
    expect(seen).toEqual([{ seq: 3 }]);
    off();
    expect(unlisten).toHaveBeenCalled();
  });
});
