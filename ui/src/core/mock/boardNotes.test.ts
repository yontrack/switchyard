import { describe, expect, it } from 'vitest';
import { MockCore } from './core';
import type { CoreEventMap } from '../types';

function scene() {
  let t = 1_000;
  const core = new MockCore({ now: () => (t += 10), noteStartMs: 0 });
  const { board } = core.seedBoard('Work');
  const events: CoreEventMap['sy:data-changed'][] = [];
  void core.on('sy:data-changed', (e) => events.push(e));
  const ids = async () => (await core.boardNotesList({ boardId: board.id })).map((n) => n.body);
  return { core, board, events, ids };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe('mock core: notes on a space (commands.md 4.19)', () => {
  it('creates at the top by default, at an index, or last above the count, with dense positions', async () => {
    const { core, board, ids, events } = scene();
    const a = await core.boardNoteCreate({ boardId: board.id, body: 'a' });
    await core.boardNoteCreate({ boardId: board.id, body: 'b' });
    await core.boardNoteCreate({ boardId: board.id, body: 'c', toIndex: 1 });
    await core.boardNoteCreate({ boardId: board.id, body: 'd', toIndex: 99 });
    expect(await ids()).toEqual(['b', 'c', 'a', 'd']);
    expect((await core.boardNotesList({ boardId: board.id })).map((n) => n.position)).toEqual([
      0, 1, 2, 3,
    ]);
    expect(a.updatedAt).toBe(a.createdAt);
    await tick();
    expect(events[0]?.changes).toEqual([{ entity: 'boardNotes', ids: [board.id], op: 'upsert' }]);
  });

  it('cuts the title of a started note by code points, never inside a surrogate pair', async () => {
    const { core, board } = scene();
    const note = await core.boardNoteCreate({ boardId: board.id, body: '😀'.repeat(60) });
    const result = await core.boardNoteStart({ noteId: note.id });
    expect(result.titleSource).toBe('agent');
    expect(result.card.title).toBe(`Haiku: ${'😀'.repeat(40)}`);
  });

  it('refuses an empty and a too long body, and keeps the body as typed', async () => {
    const { core, board } = scene();
    await expect(core.boardNoteCreate({ boardId: board.id, body: ' \n' })).rejects.toMatchObject({
      code: 'invalidArgument',
      details: { kind: 'validation', field: 'body', reason: 'empty' },
    });
    await expect(
      core.boardNoteCreate({ boardId: board.id, body: 'é'.repeat(32_769) }),
    ).rejects.toMatchObject({ details: { reason: 'tooLong' } });
    expect((await core.boardNoteCreate({ boardId: board.id, body: ' x ' })).body).toBe(' x ');
  });

  it('updates, bumping updatedAt only when the body differs and never moving the note', async () => {
    const { core, board, ids, events } = scene();
    const a = await core.boardNoteCreate({ boardId: board.id, body: 'a' });
    await core.boardNoteCreate({ boardId: board.id, body: 'b' });
    await tick();
    events.length = 0;
    const same = await core.boardNoteUpdate({ noteId: a.id, body: 'a' });
    expect(same.updatedAt).toBe(a.updatedAt);
    await tick();
    expect(events).toEqual([]);
    const changed = await core.boardNoteUpdate({ noteId: a.id, body: 'a2' });
    expect(changed.updatedAt).toBeGreaterThan(a.updatedAt);
    expect(await ids()).toEqual(['b', 'a2']);
    await expect(core.boardNoteUpdate({ noteId: a.id, body: '' })).rejects.toMatchObject({
      details: { reason: 'empty' },
    });
  });

  it('deletes and renumbers, and moves, above the count meaning last', async () => {
    const { core, board, ids } = scene();
    const [a, b, c] = [
      await core.boardNoteCreate({ boardId: board.id, body: 'a', toIndex: 99 }),
      await core.boardNoteCreate({ boardId: board.id, body: 'b', toIndex: 99 }),
      await core.boardNoteCreate({ boardId: board.id, body: 'c', toIndex: 99 }),
    ];
    const moved = await core.boardNoteMove({ noteId: a.id, toIndex: 99 });
    expect(moved.map((n) => n.body)).toEqual(['b', 'c', 'a']);
    expect(moved.map((n) => n.position)).toEqual([0, 1, 2]);
    expect((await core.boardNoteMove({ noteId: c.id, toIndex: 0 })).map((n) => n.body)).toEqual([
      'c',
      'b',
      'a',
    ]);
    await core.boardNoteDelete({ noteId: b.id });
    expect(await ids()).toEqual(['c', 'a']);
    expect((await core.boardNotesList({ boardId: board.id })).map((n) => n.position)).toEqual([
      0, 1,
    ]);
    await expect(core.boardNoteDelete({ noteId: b.id })).rejects.toMatchObject({
      code: 'notFound',
    });
  });

  it('writes nothing on an archived space but still lists its notes', async () => {
    const { core, board, ids } = scene();
    const note = await core.boardNoteCreate({ boardId: board.id, body: 'a' });
    await core.boardArchive({ boardId: board.id });
    await expect(core.boardNoteCreate({ boardId: board.id, body: 'b' })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.boardNoteUpdate({ noteId: note.id, body: 'b' })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.boardNoteDelete({ noteId: note.id })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.boardNoteMove({ noteId: note.id, toIndex: 0 })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.boardNoteStart({ noteId: note.id })).rejects.toMatchObject({
      code: 'notFound',
    });
    expect(await ids()).toEqual(['a']);
  });

  it('starts a note: a Draft Claude Code card with the body as prompt, the note gone, one event', async () => {
    const { core, board, ids, events } = scene();
    await core.boardNoteCreate({ boardId: board.id, body: 'second' });
    const note = await core.boardNoteCreate({
      boardId: board.id,
      body: '\n  Fix the login bug  \nmore detail',
    });
    await tick();
    events.length = 0;
    const result = await core.boardNoteStart({ noteId: note.id });
    expect(result.titleSource).toBe('agent');
    expect(result.card.status.state).toBe('draft');
    expect(result.card.agent).toBe('claudeCode');
    const detail = await core.cardGet({ cardId: result.card.id });
    expect(detail.draftPrompt).toBe('\n  Fix the login bug  \nmore detail');
    expect(detail.boardId).toBe(board.id);
    expect(await ids()).toEqual(['second']);
    await tick();
    expect(events).toHaveLength(1);
    expect(events[0]?.changes).toEqual([
      { entity: 'card', ids: [result.card.id], op: 'upsert' },
      { entity: 'board', ids: [board.id], op: 'upsert' },
      { entity: 'boardNotes', ids: [board.id], op: 'upsert' },
    ]);
  });

  it('titles from the first non-blank line, cut to 80 characters, when the run falls back', async () => {
    const { core, board } = scene();
    core.setNoteTitleSource('firstLine');
    const a = await core.boardNoteCreate({ boardId: board.id, body: '\n\n  Line one \nline two' });
    const first = await core.boardNoteStart({ noteId: a.id });
    expect(first.titleSource).toBe('firstLine');
    expect(first.card.title).toBe('Line one');
    const b = await core.boardNoteCreate({ boardId: board.id, body: 'x'.repeat(100) });
    const second = await core.boardNoteStart({ noteId: b.id });
    expect([...second.card.title]).toHaveLength(80);
    expect(second.card.title.endsWith('…')).toBe(true);
  });

  it('marks the note as starting: edit, delete and a second start are invalidState, move is allowed', async () => {
    const core = new MockCore({ noteStartMs: 20 });
    const { board } = core.seedBoard('Work');
    const note = await core.boardNoteCreate({ boardId: board.id, body: 'a' });
    const running = core.boardNoteStart({ noteId: note.id });
    await tick();
    expect(core.startingNoteIds()).toEqual([note.id]);
    await expect(core.boardNoteUpdate({ noteId: note.id, body: 'b' })).rejects.toMatchObject({
      code: 'invalidState',
    });
    await expect(core.boardNoteDelete({ noteId: note.id })).rejects.toMatchObject({
      code: 'invalidState',
    });
    await expect(core.boardNoteStart({ noteId: note.id })).rejects.toMatchObject({
      code: 'invalidState',
    });
    await core.boardNoteMove({ noteId: note.id, toIndex: 0 });
    await running;
    expect(core.startingNoteIds()).toEqual([]);
  });

  it('moves a card note to the top of its space notes with a new id, the same text and times', async () => {
    const { core, board, events, ids } = scene();
    await core.boardNoteCreate({ boardId: board.id, body: 'existing' });
    const card = core.seedCard({ boardId: board.id, title: 'Card', state: 'draft' });
    const note = core.seedNote(card.id, 'from the card', 500, 600);
    await tick();
    events.length = 0;
    const moved = await core.cardNoteMoveToBoard({ noteId: note.id });
    expect(moved.id).not.toBe(note.id);
    expect([moved.body, moved.createdAt, moved.updatedAt, moved.position]).toEqual([
      'from the card',
      500,
      600,
      0,
    ]);
    expect(await ids()).toEqual(['from the card', 'existing']);
    expect(await core.cardNotesList({ cardId: card.id })).toEqual([]);
    expect((await core.cardGet({ cardId: card.id })).noteCount).toBe(0);
    await tick();
    expect(events[0]?.changes).toEqual([
      { entity: 'card', ids: [card.id], op: 'upsert' },
      { entity: 'cardNotes', ids: [card.id], op: 'upsert' },
      { entity: 'boardNotes', ids: [board.id], op: 'upsert' },
    ]);
    await expect(core.cardNoteMoveToBoard({ noteId: note.id })).rejects.toMatchObject({
      code: 'notFound',
    });
  });
});
