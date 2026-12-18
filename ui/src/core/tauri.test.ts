import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
const listen = vi.fn();
class FakeChannel<T> {
  onmessage: (message: T) => void = () => {};
}
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: FakeChannel }));
vi.mock('@tauri-apps/api/event', () => ({ listen }));

const { createTauriCore } = await import('./tauri');
import commandsDoc from '../../../docs/contracts/commands.md?raw';
import eventsDoc from '../../../docs/contracts/events.md?raw';
import { COMMAND_NAMES, EVENT_NAMES, NO_REQUEST_COMMANDS, type CommandMethod } from './names';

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
    await core.worktreesRemove({ scope: { kind: 'cards', cardIds: ['k'] }, keepDirty: true });
    expect(invoke).toHaveBeenLastCalledWith('worktrees_remove', {
      req: { scope: { kind: 'cards', cardIds: ['k'] }, keepDirty: true },
    });
    await core.cardSetDirectories({ cardId: 'c', directories: [] });
    await core.dialogPickDirectory({});
    await core.sessionStart({ cardId: 'c', cols: 80, rows: 24 });
    expect(invoke.mock.calls.map((c) => c[0])).toEqual([
      'worktree_remove',
      'worktrees_remove',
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

describe('command and event names against the contract', () => {
  it('lists exactly the commands of commands.md section 4 (the single source in names.ts)', () => {
    const section4 = commandsDoc.slice(
      commandsDoc.indexOf('## 4. Commands'),
      commandsDoc.indexOf('## 5. '),
    );
    const fromContract = [...section4.matchAll(/^\| `([a-z_]+)` \|/gm)].map((m) => m[1]).sort();
    expect(fromContract.length).toBe(98);
    expect(Object.values(COMMAND_NAMES).sort()).toEqual(fromContract);
  });

  it('lists exactly the events of events.md section 3', () => {
    const section3 = eventsDoc.slice(
      eventsDoc.indexOf('## 3. Events'),
      eventsDoc.indexOf('## 4. '),
    );
    const fromContract = [...section3.matchAll(/^### `(sy:[a-z-]+)`/gm)].map((m) => m[1]).sort();
    expect(Object.keys(EVENT_NAMES).sort()).toEqual(fromContract);
  });

  it('tauri.ts invokes every command by its contract name, with the { req } shape', async () => {
    invoke.mockResolvedValue(null);
    const core = createTauriCore();
    const methods = Object.keys(COMMAND_NAMES) as CommandMethod[];
    for (const method of methods) {
      invoke.mockClear();
      const call = core[method] as (...args: unknown[]) => Promise<unknown>;
      const request = { sample: method };
      const channelled = method === 'terminalAttach' || method === 'shellAttach';
      await (channelled ? call(request, () => {}) : call(request));
      const [name, args] = invoke.mock.calls[0] ?? [];
      expect(name, method).toBe(COMMAND_NAMES[method]);
      if (NO_REQUEST_COMMANDS.includes(method)) {
        expect(args, method).toBeUndefined();
      } else if (method === 'terminalAttach' || method === 'shellAttach') {
        expect(args.req, method).toEqual(request);
        expect(args.onFrame, method).toBeDefined();
      } else {
        expect(args, method).toEqual({ req: request });
      }
    }
  });

  it('tauri.ts listens to every sy: event by its contract name', async () => {
    listen.mockResolvedValue(() => {});
    const core = createTauriCore();
    for (const name of Object.keys(EVENT_NAMES) as (keyof typeof EVENT_NAMES)[]) {
      await core.on(name, () => {});
    }
    expect(listen.mock.calls.map((c) => c[0]).sort()).toEqual(Object.keys(EVENT_NAMES).sort());
  });
});
