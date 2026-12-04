import { describe, expect, it } from 'vitest';
import { MockCore } from './core';
import type { CoreError, DataChangedEvent } from '../types';

/** The mocked core's rules for Claude profiles (commands.md 4.14, issue #20). */

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (e) {
    return e as CoreError;
  }
  throw new Error('expected a rejection');
}

function validation(error: CoreError): { field: string; reason: string } | null {
  return error.details?.kind === 'validation'
    ? { field: error.details.field, reason: error.details.reason }
    : null;
}

function setup() {
  const core = new MockCore({ stepMs: 1_000_000 });
  const changes: DataChangedEvent['changes'][] = [];
  core.on('sy:data-changed', (e) => changes.push(e.changes));
  return { core, changes };
}

describe('claude profiles in the mocked core', () => {
  it('starts with no profile, the Default as the app default and boards following it', async () => {
    const { core } = setup();
    const { board } = core.seedBoard('B', ['Todo']);
    expect(await core.claudeProfilesList()).toEqual([]);
    expect((await core.appSnapshot()).claudeProfiles).toEqual([]);
    expect((await core.settingsGet()).defaultClaudeProfileId).toBe('builtin:default');
    expect((await core.boardsList({}))[0]?.claudeProfileId).toBeNull();
    expect(board.claudeProfileId).toBeNull();
  });

  it('creates a profile, trims the name, expands ~ and lists by name ignoring case', async () => {
    const { core, changes } = setup();
    const work = await core.claudeProfileCreate({ name: '  work ', configDir: '~/.claude-work' });
    expect(work.name).toBe('work');
    expect(work.configDir).toBe('/Users/demo/.claude-work');
    const home = await core.claudeProfileCreate({ name: 'Alpha', configDir: '~' });
    expect(home.configDir).toBe('/Users/demo');
    expect((await core.claudeProfilesList()).map((p) => p.name)).toEqual(['Alpha', 'work']);
    expect((await core.appSnapshot()).claudeProfiles.map((p) => p.name)).toEqual(['Alpha', 'work']);
    expect(changes[0]).toEqual([{ entity: 'claudeProfile', ids: [work.id], op: 'upsert' }]);
  });

  it('validates the name and the directory with the contract errors', async () => {
    const { core, changes } = setup();
    await core.claudeProfileCreate({ name: 'Work', configDir: '/Users/demo/w' });
    const before = changes.length;
    expect(
      validation(await rejection(core.claudeProfileCreate({ name: '  ', configDir: '/x' }))),
    ).toEqual({ field: 'name', reason: 'empty' });
    expect(
      validation(
        await rejection(core.claudeProfileCreate({ name: 'x'.repeat(101), configDir: '/x' })),
      ),
    ).toEqual({ field: 'name', reason: 'tooLong' });
    expect(
      validation(await rejection(core.claudeProfileCreate({ name: 'WORK', configDir: '/x' }))),
    ).toEqual({ field: 'name', reason: 'duplicate' });
    expect(
      validation(
        await rejection(core.claudeProfileCreate({ name: 'A', configDir: 'relative/dir' })),
      ),
    ).toEqual({ field: 'configDir', reason: 'notAbsolute' });
    expect(
      validation(await rejection(core.claudeProfileCreate({ name: 'A', configDir: '' }))),
    ).toEqual({ field: 'configDir', reason: 'notAbsolute' });
    expect(
      (await rejection(core.claudeProfileCreate({ name: 'A', configDir: '/missing/dir' }))).code,
    ).toBe('directoryNotFound');
    expect(changes.length).toBe(before);
    expect(await core.claudeProfilesList()).toHaveLength(1);
  });

  it('updates the name and the directory, and refuses what create refuses', async () => {
    const { core, changes } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    await core.claudeProfileCreate({ name: 'B', configDir: '/Users/demo/b' });
    // Keeping its own name, in another case, is not a duplicate.
    const renamed = await core.claudeProfileUpdate({ profileId: a.id, patch: { name: 'a' } });
    expect(renamed.name).toBe('a');
    expect(
      validation(
        await rejection(core.claudeProfileUpdate({ profileId: a.id, patch: { name: 'b' } })),
      ),
    ).toEqual({ field: 'name', reason: 'duplicate' });
    const moved = await core.claudeProfileUpdate({ profileId: a.id, patch: { configDir: '~/z' } });
    expect(moved.configDir).toBe('/Users/demo/z');
    expect(moved.name).toBe('a');
    expect(
      (
        await rejection(
          core.claudeProfileUpdate({ profileId: a.id, patch: { configDir: '/missing' } }),
        )
      ).code,
    ).toBe('directoryNotFound');
    expect((await rejection(core.claudeProfileUpdate({ profileId: 'nope', patch: {} }))).code).toBe(
      'notFound',
    );
    expect(changes.at(-1)).toEqual([{ entity: 'claudeProfile', ids: [a.id], op: 'upsert' }]);
  });

  it('deletes an unused profile with a delete event, and refuses an unknown one', async () => {
    const { core, changes } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    await core.claudeProfileDelete({ profileId: a.id });
    expect(await core.claudeProfilesList()).toEqual([]);
    expect(changes.at(-1)).toEqual([{ entity: 'claudeProfile', ids: [a.id], op: 'delete' }]);
    expect((await rejection(core.claudeProfileDelete({ profileId: a.id }))).code).toBe('notFound');
  });

  it('refuses to delete a profile a board uses, archived boards included', async () => {
    const { core } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    const { board } = core.seedBoard('B', ['Todo']);
    core.seedBoard('Other', ['Todo']);
    await core.boardSetClaudeProfile({ boardId: board.id, profileId: a.id });
    const error = await rejection(core.claudeProfileDelete({ profileId: a.id }));
    expect(error.code).toBe('invalidArgument');
    expect(validation(error)).toEqual({ field: 'profileId', reason: 'profileInUse' });
    await core.boardArchive({ boardId: board.id });
    expect(validation(await rejection(core.claudeProfileDelete({ profileId: a.id })))).toEqual({
      field: 'profileId',
      reason: 'profileInUse',
    });
    await core.boardSetClaudeProfile({ boardId: board.id, profileId: null });
    await core.claudeProfileDelete({ profileId: a.id });
  });

  it('refuses to delete the app default profile', async () => {
    const { core, changes } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    const saved = await core.settingsUpdate({ patch: { defaultClaudeProfileId: a.id } });
    expect(saved.defaultClaudeProfileId).toBe(a.id);
    expect(changes.at(-1)).toEqual([{ entity: 'settings', ids: ['settings'], op: 'upsert' }]);
    expect(validation(await rejection(core.claudeProfileDelete({ profileId: a.id })))).toEqual({
      field: 'profileId',
      reason: 'profileInUse',
    });
    await core.settingsUpdate({ patch: { defaultClaudeProfileId: 'builtin:default' } });
    await core.claudeProfileDelete({ profileId: a.id });
  });

  it('refuses an unknown default profile', async () => {
    const { core } = setup();
    const error = await rejection(
      core.settingsUpdate({ patch: { defaultClaudeProfileId: 'nope' } }),
    );
    expect(validation(error)).toEqual({
      field: 'defaultClaudeProfileId',
      reason: 'unknownProfile',
    });
    expect((await core.settingsGet()).defaultClaudeProfileId).toBe('builtin:default');
  });

  it('sets a board profile: a stored one, the built-in Default or null, with a board event', async () => {
    const { core, changes } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    const { board } = core.seedBoard('B', ['Todo']);
    expect(
      (await core.boardSetClaudeProfile({ boardId: board.id, profileId: a.id })).claudeProfileId,
    ).toBe(a.id);
    expect(changes.at(-1)).toEqual([{ entity: 'board', ids: [board.id], op: 'upsert' }]);
    expect(
      (await core.boardSetClaudeProfile({ boardId: board.id, profileId: 'builtin:default' }))
        .claudeProfileId,
    ).toBe('builtin:default');
    expect(
      (await core.boardSetClaudeProfile({ boardId: board.id, profileId: null })).claudeProfileId,
    ).toBeNull();
    expect(
      (await rejection(core.boardSetClaudeProfile({ boardId: board.id, profileId: 'nope' }))).code,
    ).toBe('notFound');
    expect(
      (await rejection(core.boardSetClaudeProfile({ boardId: 'nope', profileId: null }))).code,
    ).toBe('notFound');
  });

  it('records the profile directory at first launch and keeps it on later board changes', async () => {
    const { core } = setup();
    const a = await core.claudeProfileCreate({ name: 'A', configDir: '/Users/demo/a' });
    const { board, columns } = core.seedBoard('B', ['Todo']);
    const column = columns[0];
    if (!column) throw new Error('no column');
    core.seedRepository(board.id, { path: '/Users/demo/projects/shop-web', primary: true });
    await core.boardSetClaudeProfile({ boardId: board.id, profileId: a.id });
    const card = await core.cardCreate({
      boardId: board.id,
      columnId: column.id,
      title: 'T',
      model: null,
      permissionMode: null,
    });
    expect((await core.cardGet({ cardId: card.id })).claudeConfigDir).toBeNull();
    await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
    expect((await core.cardGet({ cardId: card.id })).claudeConfigDir).toBe('/Users/demo/a');
    expect((await core.sessionHistory({ cardId: card.id }))[0]?.claudeConfigDir).toBe(
      '/Users/demo/a',
    );
    await core.boardSetClaudeProfile({ boardId: board.id, profileId: 'builtin:default' });
    expect((await core.cardGet({ cardId: card.id })).claudeConfigDir).toBe('/Users/demo/a');
  });
});
