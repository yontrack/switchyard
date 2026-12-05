import { describe, expect, it } from 'vitest';
import { MockCore } from './core';
import { composeInstructions, readSource } from './instructions';
import type { CoreError } from '../types';

/** The mocked core's rules for instructions (commands.md 4.15, issue #10). */

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (e) {
    return e as CoreError;
  }
  throw new Error('expected a rejection');
}

const RULES = 'git@github.com:acme/ai-rules.git';
const COMMIT = '3b18e512dba79e4c8300dd08aeb37f8e728b8dad';

function setup() {
  const core = new MockCore({ stepMs: 1_000_000 });
  const { board } = core.seedBoard('Backlog 📋', ['Todo']);
  core.seedInstructionRepository(RULES, {
    commit: COMMIT,
    files: {
      'switchyard/backend.md': "Use the repository's Makefile.\n\n",
      'global/b.md': 'B',
      'global/a.md': 'A',
      'global/notes.txt': 'ignored',
      'global/deep/c.md': 'not recursive',
    },
  });
  return { core, board };
}

describe('composition (commands.md 4.15)', () => {
  const none = { source: null, content: null, inline: '' };

  it('is empty when every part is empty', () => {
    expect(composeInstructions(none, none, 'B', false)).toBe('');
    expect(composeInstructions(none, { ...none, inline: ' \n ' }, 'B', false)).toBe('');
  });

  it('gives the global level alone a heading and the trimmed text, ending in one newline', () => {
    expect(composeInstructions({ ...none, inline: '\n Be brief. \n\n' }, none, 'B', false)).toBe(
      '## Global instructions\n\nBe brief.\n',
    );
  });

  it('matches the contract fixture when both levels take part', () => {
    const text = composeInstructions(
      { ...none, inline: 'Answer in British English.' },
      {
        source: { url: RULES, ref: 'main', path: 'switchyard/backend.md' },
        content: { text: "Use the repository's Makefile.\n\n", commit: COMMIT },
        inline: '',
      },
      'Backlog 📋',
      false,
    );
    expect(text).toBe(
      "Board instructions override global instructions where they conflict.\n\n## Global instructions\n\nAnswer in British English.\n\n## Board instructions — Backlog 📋\n\nSource: git@github.com:acme/ai-rules.git @ main (3b18e512dba7), switchyard/backend.md\n\nUse the repository's Makefile.\n",
    );
  });

  it('drops the global parts and the override line when the board ignores them', () => {
    expect(
      composeInstructions({ ...none, inline: 'G' }, { ...none, inline: 'Bd' }, 'B', true),
    ).toBe('## Board instructions — B\n\nBd\n');
  });

  it('names the default branch and the root', () => {
    const text = composeInstructions(
      {
        source: { url: 'https://x/y.git', ref: null, path: '' },
        content: { text: 'T', commit: COMMIT },
        inline: '',
      },
      none,
      'B',
      false,
    );
    expect(text).toContain('Source: https://x/y.git @ default branch (3b18e512dba7), /');
  });

  it('reads a file, or the .md files directly in a folder sorted by name', () => {
    const files = {
      'a/z.md': 'Z',
      'a/b.md': 'B',
      'a/x.txt': 'no',
      'a/d/e.md': 'deep',
      'f.md': 'F',
    };
    expect(readSource(files, 'a')).toEqual({ content: 'B\n\nZ' });
    expect(readSource(files, 'f.md')).toEqual({ content: 'F' });
    expect(readSource(files, '')).toEqual({ content: 'F' });
    expect('error' in readSource(files, 'missing')).toBe(true);
  });
});

describe('instructions in the mocked core', () => {
  it('starts empty at both levels', async () => {
    const { core, board } = setup();
    expect((await core.settingsGet()).instructions).toEqual({ text: '', source: null });
    expect(board.instructions).toEqual({ text: '', source: null });
    expect(board.ignoreGlobalInstructions).toBe(false);
    expect(await core.instructionsPreview({ boardId: null })).toEqual({
      text: '',
      bytes: 0,
      overWarning: false,
      overLimit: false,
      sources: [],
    });
  });

  it('saves global instructions with the settings and emits settings', async () => {
    const { core } = setup();
    const events: string[] = [];
    core.on('sy:data-changed', (e) => events.push(...e.changes.map((c) => c.entity)));
    const saved = await core.settingsUpdate({
      patch: { instructions: { text: 'Be brief.', source: null } },
    });
    expect(saved.instructions.text).toBe('Be brief.');
    expect(events).toContain('settings');
    expect((await core.instructionsPreview({ boardId: null })).text).toBe(
      '## Global instructions\n\nBe brief.\n',
    );
  });

  it('saves board instructions and the ignore switch, and emits a board upsert', async () => {
    const { core, board } = setup();
    const events: string[] = [];
    core.on('sy:data-changed', (e) => events.push(...e.changes.map((c) => c.entity)));
    await core.settingsUpdate({ patch: { instructions: { text: 'G', source: null } } });
    const saved = await core.boardSetInstructions({
      boardId: board.id,
      instructions: { text: 'Bd', source: null },
      ignoreGlobalInstructions: true,
    });
    expect(saved.ignoreGlobalInstructions).toBe(true);
    expect(events).toContain('board');
    expect((await core.instructionsPreview({ boardId: board.id })).text).toBe(
      '## Board instructions — Backlog 📋\n\nBd\n',
    );
    expect((await core.boardsList({}))[0]?.instructions.text).toBe('Bd');
  });

  it('fails for an unknown board', async () => {
    const { core } = setup();
    const error = await rejection(core.instructionsPreview({ boardId: 'nope' }));
    expect(error.code).toBe('notFound');
  });

  it('fetches a source only on refresh, and a refresh fills the commit and the time', async () => {
    const { core, board } = setup();
    await core.boardSetInstructions({
      boardId: board.id,
      instructions: {
        text: '',
        source: { url: RULES, ref: 'main', path: 'switchyard/backend.md' },
      },
      ignoreGlobalInstructions: false,
    });
    const cached = await core.instructionsPreview({ boardId: board.id });
    expect(cached.text).toBe('');
    expect(cached.sources[0]).toMatchObject({ commit: null, fetchedAt: null, error: null });
    const fresh = await core.instructionsPreview({ boardId: board.id, refresh: true });
    expect(fresh.sources[0]).toMatchObject({ level: 'board', commit: COMMIT, error: null });
    expect(fresh.sources[0]?.fetchedAt).toBeGreaterThan(0);
    expect(fresh.text).toContain('Source: git@github.com:acme/ai-rules.git @ main (3b18e512dba7)');
  });

  it('reports an unknown URL as not available in the mock core', async () => {
    const { core } = setup();
    await core.settingsUpdate({
      patch: {
        instructions: { text: '', source: { url: 'https://x/y.git', ref: null, path: '' } },
      },
    });
    const preview = await core.instructionsPreview({ boardId: null, refresh: true });
    expect(preview.sources).toEqual([
      {
        level: 'global',
        url: 'https://x/y.git',
        ref: null,
        path: '',
        commit: null,
        fetchedAt: null,
        error: 'not available in the mock core',
      },
    ]);
  });

  it('leaves an ignored global source out of the board preview', async () => {
    const { core, board } = setup();
    await core.settingsUpdate({
      patch: { instructions: { text: '', source: { url: RULES, ref: null, path: 'global' } } },
    });
    await core.boardSetInstructions({
      boardId: board.id,
      instructions: { text: '', source: null },
      ignoreGlobalInstructions: true,
    });
    expect((await core.instructionsPreview({ boardId: board.id })).sources).toEqual([]);
    expect((await core.instructionsPreview({ boardId: null })).sources).toHaveLength(1);
  });

  it('normalises the source on save', async () => {
    const { core } = setup();
    const saved = await core.settingsUpdate({
      patch: {
        instructions: {
          text: ' kept as given ',
          source: { url: ` ${RULES} `, ref: ' ', path: '/a/b/' },
        },
      },
    });
    expect(saved.instructions).toEqual({
      text: ' kept as given ',
      source: { url: RULES, ref: null, path: 'a/b' },
    });
  });

  it.each([
    ['http://x/y.git', 'instructions.source.url', 'unsupportedScheme'],
    ['git://x/y.git', 'instructions.source.url', 'unsupportedScheme'],
    ['ext::sh -c id', 'instructions.source.url', 'unsupportedScheme'],
    ['-oProxy=x', 'instructions.source.url', 'unsupportedScheme'],
    ['', 'instructions.source.url', 'unsupportedScheme'],
    ['file://relative', 'instructions.source.url', 'unsupportedScheme'],
    ['https://user:secret@github.com/a/b.git', 'instructions.source.url', 'credentialsInUrl'],
  ])('refuses the URL %j', async (url, field, reason) => {
    const { core, board } = setup();
    const error = await rejection(
      core.boardSetInstructions({
        boardId: board.id,
        instructions: { text: '', source: { url, ref: null, path: '' } },
        ignoreGlobalInstructions: false,
      }),
    );
    expect(error.code).toBe('invalidArgument');
    expect(error.details).toEqual({ kind: 'validation', field, reason });
  });

  it('accepts ssh, scp-style, https and file URLs', async () => {
    const { core } = setup();
    for (const url of [
      'https://github.com/a/b.git',
      'ssh://git@host:22/a/b.git',
      'git@github.com:a/b.git',
      'file:///Users/dev/rules',
    ]) {
      const saved = await core.settingsUpdate({
        patch: { instructions: { text: '', source: { url, ref: null, path: '' } } },
      });
      expect(saved.instructions.source?.url).toBe(url);
    }
  });

  it('refuses a bad ref, a bad path and a text over 256 KB', async () => {
    const { core } = setup();
    const attempt = (instructions: { text: string; ref?: string; path?: string }) =>
      rejection(
        core.settingsUpdate({
          patch: {
            instructions: {
              text: instructions.text,
              source: { url: RULES, ref: instructions.ref ?? null, path: instructions.path ?? '' },
            },
          },
        }),
      );
    expect((await attempt({ text: '', ref: '-x' })).details).toMatchObject({
      field: 'instructions.source.ref',
      reason: 'invalidRef',
    });
    expect((await attempt({ text: '', ref: 'a..b' })).details).toMatchObject({
      reason: 'invalidRef',
    });
    expect((await attempt({ text: '', path: 'a/../b' })).details).toMatchObject({
      field: 'instructions.source.path',
      reason: 'invalidPath',
    });
    expect((await attempt({ text: 'x'.repeat(262_145) })).details).toMatchObject({
      field: 'instructions.text',
      reason: 'tooLong',
    });
  });

  it('flags the size: a warning over 32 KB and the limit over 256 KB', async () => {
    const { core } = setup();
    await core.settingsUpdate({
      patch: { instructions: { text: 'x'.repeat(40_000), source: null } },
    });
    const warned = await core.instructionsPreview({ boardId: null });
    expect(warned).toMatchObject({ overWarning: true, overLimit: false });
    expect(warned.bytes).toBe(new TextEncoder().encode(warned.text).length);
    await core.settingsUpdate({
      patch: { instructions: { text: 'x'.repeat(262_144), source: null } },
    });
    expect(await core.instructionsPreview({ boardId: null })).toMatchObject({
      overWarning: true,
      overLimit: true,
    });
  });

  describe('at launch', () => {
    async function card(core: MockCore, boardId: string) {
      const column = (await core.boardGet({ boardId })).columns[0];
      if (!column) throw new Error('no column');
      core.seedRepository(boardId, { path: '/Users/demo/projects/shop-web', primary: true });
      return core.cardCreate({
        boardId,
        columnId: column.id,
        title: 'T',
        model: null,
        permissionMode: null,
      });
    }

    it('records the launch instructions and raises no notice when every fetch worked', async () => {
      const { core, board } = setup();
      await core.boardSetInstructions({
        boardId: board.id,
        instructions: {
          text: 'Hi',
          source: { url: RULES, ref: 'main', path: 'switchyard/backend.md' },
        },
        ignoreGlobalInstructions: false,
      });
      const c = await card(core, board.id);
      const result = await core.sessionStart({ cardId: c.id, cols: 80, rows: 24 });
      expect(result.warnings).toEqual([]);
      const launch = (await core.sessionHistory({ cardId: c.id }))[0]?.launches[0];
      expect(launch?.instructions?.sha256).toMatch(/^[0-9a-f]{64}$/);
      expect(launch?.instructions?.sources).toEqual([
        { level: 'board', url: RULES, ref: 'main', path: 'switchyard/backend.md', commit: COMMIT },
      ]);
    });

    it('records null when there are no instructions', async () => {
      const { core, board } = setup();
      const c = await card(core, board.id);
      await core.sessionStart({ cardId: c.id, cols: 80, rows: 24 });
      expect(
        (await core.sessionHistory({ cardId: c.id }))[0]?.launches[0]?.instructions,
      ).toBeNull();
    });

    it('raises instructionsStale for a source that cannot be fetched, with no cached copy', async () => {
      const { core, board } = setup();
      await core.settingsUpdate({
        patch: {
          instructions: { text: '', source: { url: 'https://x/y.git', ref: null, path: '' } },
        },
      });
      const c = await card(core, board.id);
      const result = await core.sessionStart({ cardId: c.id, cols: 80, rows: 24 });
      expect(result.warnings).toContainEqual({
        kind: 'instructionsStale',
        level: 'global',
        url: 'https://x/y.git',
        fetchedAt: null,
        error: 'not available in the mock core',
      });
      expect((await core.cardGet({ cardId: c.id })).notices.map((n) => n.kind)).toContain(
        'instructionsStale',
      );
    });

    it('refuses to start over 256 KB with tooLarge', async () => {
      const { core, board } = setup();
      await core.boardSetInstructions({
        boardId: board.id,
        instructions: { text: 'x'.repeat(262_000), source: null },
        ignoreGlobalInstructions: false,
      });
      await core.settingsUpdate({
        patch: { instructions: { text: 'y'.repeat(1_000), source: null } },
      });
      const c = await card(core, board.id);
      const error = await rejection(core.sessionStart({ cardId: c.id, cols: 80, rows: 24 }));
      expect(error.details).toEqual({
        kind: 'validation',
        field: 'instructions',
        reason: 'tooLarge',
      });
    });
  });
});
