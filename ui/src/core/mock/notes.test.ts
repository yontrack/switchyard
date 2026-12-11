import { describe, expect, it } from 'vitest';
import { MockCore } from './core';
import type { CoreEventMap } from '../types';

function scene() {
  let t = 1_000;
  const core = new MockCore({ now: () => (t += 10) });
  const { board } = core.seedBoard('Work');
  const card = core.seedCard({ boardId: board.id, title: 'Card', state: 'draft' });
  const events: CoreEventMap['sy:data-changed'][] = [];
  void core.on('sy:data-changed', (e) => events.push(e));
  return { core, card, board, events };
}

describe('mock core: notes (commands.md 4.17)', () => {
  it('creates, lists newest first, counts and emits', async () => {
    const { core, card, events } = scene();
    const a = await core.cardNoteCreate({ cardId: card.id, body: 'a' });
    const b = await core.cardNoteCreate({ cardId: card.id, body: ' b ' });
    expect(b.body).toBe(' b ');
    expect(a.updatedAt).toBe(a.createdAt);
    expect((await core.cardNotesList({ cardId: card.id })).map((n) => n.id)).toEqual([b.id, a.id]);
    expect((await core.cardGet({ cardId: card.id })).noteCount).toBe(2);
    await new Promise((r) => setTimeout(r, 0));
    expect(events[0]?.changes).toEqual([
      { entity: 'card', ids: [card.id], op: 'upsert' },
      { entity: 'cardNotes', ids: [card.id], op: 'upsert' },
    ]);
  });

  it('refuses an empty and a too long body, by bytes', async () => {
    const { core, card } = scene();
    await expect(core.cardNoteCreate({ cardId: card.id, body: ' \n' })).rejects.toMatchObject({
      code: 'invalidArgument',
      details: { kind: 'validation', field: 'body', reason: 'empty' },
    });
    await expect(
      core.cardNoteCreate({ cardId: card.id, body: 'é'.repeat(32_769) }),
    ).rejects.toMatchObject({ details: { reason: 'tooLong' } });
    const ok = await core.cardNoteCreate({ cardId: card.id, body: 'é'.repeat(32_768) });
    await expect(core.cardNoteUpdate({ noteId: ok.id, body: '' })).rejects.toMatchObject({
      details: { reason: 'empty' },
    });
  });

  it('bumps updatedAt only when the body differs, and emits only cardNotes', async () => {
    const { core, card, events } = scene();
    const note = await core.cardNoteCreate({ cardId: card.id, body: 'a' });
    await new Promise((r) => setTimeout(r, 0));
    events.length = 0;
    const same = await core.cardNoteUpdate({ noteId: note.id, body: 'a' });
    expect(same.updatedAt).toBe(note.updatedAt);
    const changed = await core.cardNoteUpdate({ noteId: note.id, body: 'b' });
    expect(changed.updatedAt).toBeGreaterThan(note.updatedAt);
    expect(changed.createdAt).toBe(note.createdAt);
    await new Promise((r) => setTimeout(r, 0));
    expect(events.flatMap((e) => e.changes)).toEqual([
      { entity: 'cardNotes', ids: [card.id], op: 'upsert' },
    ]);
  });

  it('refuses writes on an archived card but still lists, and deletes with the card', async () => {
    const { core, card } = scene();
    const note = await core.cardNoteCreate({ cardId: card.id, body: 'a' });
    await core.cardArchive({ cardId: card.id });
    await expect(core.cardNoteCreate({ cardId: card.id, body: 'b' })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.cardNoteUpdate({ noteId: note.id, body: 'b' })).rejects.toMatchObject({
      code: 'notFound',
    });
    await expect(core.cardNoteDelete({ noteId: note.id })).rejects.toMatchObject({
      code: 'notFound',
    });
    expect(await core.cardNotesList({ cardId: card.id })).toHaveLength(1);
    expect((await core.cardGet({ cardId: card.id })).noteCount).toBe(1);
    await core.cardUnarchive({ cardId: card.id });
    await core.cardNoteDelete({ noteId: note.id });
    await expect(core.cardNotesList({ cardId: 'nope' })).rejects.toMatchObject({
      code: 'notFound',
    });
  });

  it('checks the body before the archived state, and never moves updatedAt before createdAt', async () => {
    const { core, card } = scene();
    const note = await core.cardNoteCreate({ cardId: card.id, body: 'a' });
    await core.cardArchive({ cardId: card.id });
    await expect(core.cardNoteCreate({ cardId: card.id, body: ' ' })).rejects.toMatchObject({
      code: 'invalidArgument',
    });
    await expect(core.cardNoteUpdate({ noteId: note.id, body: '' })).rejects.toMatchObject({
      code: 'invalidArgument',
    });
    const early = new MockCore({ now: () => 5 });
    const { board } = early.seedBoard('B');
    const c = early.seedCard({ boardId: board.id, title: 'C', state: 'draft' });
    const seeded = early.seedNote(c.id, 'a', 100);
    const updated = await early.cardNoteUpdate({ noteId: seeded.id, body: 'b' });
    expect(updated.updatedAt).toBeGreaterThanOrEqual(updated.createdAt);
  });
});
