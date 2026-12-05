import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MockCore } from '.';
import type { CoreError } from '../types';

const inPlace = [{ role: 'primary' as const, path: '/Users/demo/shop', mode: 'inPlace' as const }];

async function setup(stepMs = 1000) {
  const core = new MockCore({ stepMs });
  const board = await core.boardCreate({ name: 'Platform' });
  const todo = await core.columnCreate({ boardId: board.id, name: 'Todo' });
  const request = {
    boardId: board.id,
    columnId: todo.id,
    title: 'Fix it',
    model: null,
    permissionMode: null,
    directories: inPlace,
  };
  return { core, request };
}

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (error) {
    return error as CoreError;
  }
  throw new Error('expected a rejection');
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('Remote Control in the mocked core (commands.md 4.7)', () => {
  it('offers the capability on Claude Code only', async () => {
    const { core } = await setup();
    const agents = await core.agentsList();
    expect(agents.find((a) => a.kind === 'claudeCode')?.capabilities.remoteControl).toBe(true);
    expect(agents.find((a) => a.kind === 'generic')?.capabilities.remoteControl).toBe(false);
  });

  it('defaults a new card to settings.defaultRemoteControl, and the request overrides it', async () => {
    const { core, request } = await setup();
    expect((await core.cardCreate(request)).remoteControl).toEqual({
      requested: false,
      active: false,
      pending: null,
    });
    await core.settingsUpdate({ patch: { defaultRemoteControl: true } });
    expect((await core.cardCreate(request)).remoteControl.requested).toBe(true);
    expect(
      (await core.cardCreate({ ...request, remoteControl: false })).remoteControl.requested,
    ).toBe(false);
  });

  it('refuses the switch on a Generic card with invalidArgument', async () => {
    const { core, request } = await setup();
    const generic = { ...request, agent: 'generic' as const, genericCommand: ['bash'] };
    const err = await rejection(core.cardCreate({ ...generic, remoteControl: true }));
    expect(err.code).toBe('invalidArgument');
    await core.settingsUpdate({ patch: { defaultRemoteControl: true } });
    expect((await core.cardCreate(generic)).remoteControl.requested).toBe(false);
    const card = await core.cardCreate(request);
    await core.cardUpdate({ cardId: card.id, patch: { agent: 'generic', genericCommand: ['sh'] } });
    expect(
      (await rejection(core.cardUpdate({ cardId: card.id, patch: { remoteControl: true } }))).code,
    ).toBe('invalidArgument');
  });

  it('connects at launch when requested, and clears when the process exits', async () => {
    const { core, request } = await setup();
    const card = await core.cardCreate({ ...request, remoteControl: true });
    const events: unknown[] = [];
    await core.on('sy:card-remote-control', (e) => events.push(e.remoteControl));
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await core.cardGet({ cardId: card.id })).remoteControl).toEqual({
      requested: true,
      active: true,
      pending: null,
    });
    await core.sessionStop({ cardId: card.id });
    await vi.advanceTimersByTimeAsync(10_000);
    expect((await core.cardGet({ cardId: card.id })).remoteControl).toEqual({
      requested: true,
      active: false,
      pending: null,
    });
    expect(events.length).toBe(2);
  });

  it('holds connect until the card waits for the user, then types it', async () => {
    const { core, request } = await setup();
    const card = await core.cardCreate(request);
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(1100); // running
    expect((await core.cardGet({ cardId: card.id })).status.state).toBe('running');
    const log: string[] = [];
    await core.on('sy:card-status', (e) => log.push(`status:${e.status.state}`));
    await core.on('sy:card-remote-control', (e) =>
      log.push(`rc:${e.remoteControl.pending ?? 'none'}:${e.remoteControl.active}`),
    );
    const updated = await core.cardUpdate({ cardId: card.id, patch: { remoteControl: true } });
    expect(updated.remoteControl).toEqual({ requested: true, active: false, pending: 'connect' });
    await vi.advanceTimersByTimeAsync(10_000);
    const waiting = log.indexOf('status:waitingForMe');
    expect(waiting).toBeGreaterThan(0);
    // Held through the turn and a permission dialog, typed when the card waits for the user.
    expect(log.slice(0, waiting).filter((l) => l.startsWith('rc:'))).toEqual(['rc:connect:false']);
    expect(log[waiting + 1]).toBe('rc:none:true');
  });

  it('opens the panel when switched off while connected, and never restarts the session', async () => {
    const { core, request } = await setup();
    const card = await core.cardCreate({ ...request, remoteControl: true });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    await vi.advanceTimersByTimeAsync(1100);
    const log: string[] = [];
    await core.on('sy:card-status', (e) => log.push(`status:${e.status.state}`));
    await core.on('sy:card-remote-control', (e) =>
      log.push(`rc:${e.remoteControl.pending ?? 'none'}:${e.remoteControl.active}`),
    );
    const off = await core.cardUpdate({ cardId: card.id, patch: { remoteControl: false } });
    expect(off.remoteControl).toEqual({ requested: false, active: true, pending: 'openPanel' });
    expect(off.status.state).toBe('running');
    await vi.advanceTimersByTimeAsync(10_000);
    const waiting = log.indexOf('status:waitingForMe');
    expect(waiting).toBeGreaterThan(0);
    // The panel opens; the user disconnects there, so `active` stays until the CLI says otherwise.
    expect(log[waiting + 1]).toBe('rc:none:true');
    expect(log.some((l) => l.startsWith('status:starting'))).toBe(false);
  });

  it('raises and clears the requested-but-not-active notice, with notices events', async () => {
    const { core, request } = await setup();
    const card = await core.cardCreate({ ...request, remoteControl: true });
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    core.simulateRemoteControl(card.id, false, true);
    expect((await core.cardGet({ cardId: card.id })).notices).toContainEqual({
      kind: 'remoteControlInactive',
    });
    core.simulateRemoteControl(card.id, true);
    expect((await core.cardGet({ cardId: card.id })).notices).not.toContainEqual({
      kind: 'remoteControlInactive',
    });
  });
});
