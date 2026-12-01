import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import { emitFileDrop } from './core/dragdrop';
import type { CardDetail, AttachmentSource } from './core/types';

// xterm.js needs a real DOM and canvas; the protocol client is tested separately.
vi.mock('@xterm/xterm', () => {
  class Terminal {
    cols = 100;
    rows = 30;
    loadAddon(): void {}
    open(): void {}
    write(_data: Uint8Array, cb?: () => void): void {
      cb?.();
    }
    reset(): void {}
    resize(): void {}
    onData() {
      return { dispose() {} };
    }
    onBinary() {
      return { dispose() {} };
    }
    attachCustomKeyEventHandler(): void {}
    getSelection(): string {
      return '';
    }
    paste(): void {}
    dispose(): void {}
  }
  return { Terminal };
});
vi.mock('@xterm/addon-fit', () => ({
  FitAddon: class {
    fit(): void {}
  },
}));
vi.mock('@xterm/xterm/css/xterm.css', () => ({}));

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const inPlace = [{ role: 'primary' as const, path: '/repo', mode: 'inPlace' as const }];
const paths = (...names: string[]): AttachmentSource[] =>
  names.map((n) => ({ kind: 'path', path: `/Users/demo/${n}` }));

async function setup(
  init: { state?: 'draft' | 'running'; files?: string[]; generic?: boolean } = {},
) {
  const core = new MockCore({ stepMs: 1_000_000 });
  const seeded = core.seedBoard('Work', ['Todo']);
  const column = seeded.columns[0];
  if (column === undefined) throw new Error('no column');
  const card: CardDetail = core.seedCard({
    boardId: seeded.board.id,
    columnId: column.id,
    title: 'Spec work',
    directories: inPlace,
  });
  if (init.generic) {
    await core.cardUpdate({
      cardId: card.id,
      patch: { agent: 'generic', genericCommand: ['bash'] },
    });
  }
  if (init.files && init.files.length > 0) {
    await core.cardAttachmentsAdd({ cardId: card.id, files: paths(...init.files) });
  }
  if (init.state === 'running') await core.sessionStart({ cardId: card.id, cols: 80, rows: 24 });
  render(<App core={core} />);
  return { core, cardId: card.id };
}

async function openDrawer() {
  fireEvent.click(await screen.findByRole('button', { name: /^Spec work,/ }));
  return screen.findByRole('complementary', { name: 'Card Spec work' });
}

const attachmentsOf = async (core: MockCore, cardId: string) =>
  (await core.cardGet({ cardId })).attachments;

describe('attachments on the draft prompt (issue #6)', () => {
  it('attaches through the file picker, with an icon, a thumbnail and a count on the card', async () => {
    const { core, cardId } = await setup();
    const drawer = await openDrawer();
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Attach files' }));
    const strip = await within(drawer).findByRole('group', { name: 'Attachments' });
    expect(await within(strip).findByText('spec.pdf')).toBeVisible();
    expect(within(strip).getByText('screenshot.png')).toBeVisible();
    // The image shows a thumbnail built from card_attachment_preview.
    const thumb = await within(strip).findByRole('img', { name: 'screenshot.png' });
    expect(thumb.getAttribute('src')).toMatch(/^data:image\/png;base64,/);
    expect((await attachmentsOf(core, cardId)).map((a) => a.name)).toEqual([
      'spec.pdf',
      'screenshot.png',
    ]);
    // The card face on the board carries a paperclip and the count.
    const face = screen.getByRole('button', { name: /^Spec work,/ });
    await waitFor(() => expect(within(face).getByText('2')).toBeVisible());
    expect(within(face).getByText('Attachments:')).toBeInTheDocument();
  });

  it('names a second pick of the same file with a numeric suffix', async () => {
    const { core, cardId } = await setup();
    const drawer = await openDrawer();
    const attach = await within(drawer).findByRole('button', { name: 'Attach files' });
    fireEvent.click(attach);
    await within(drawer).findByText('spec.pdf');
    fireEvent.click(attach);
    await within(drawer).findByText('spec (2).pdf');
    expect((await attachmentsOf(core, cardId)).length).toBe(4);
  });

  it('turns a pasted image into pasted-<yyyyMMdd-HHmmss> in local time and keeps text paste alone', async () => {
    const { core, cardId } = await setup();
    const drawer = await openDrawer();
    const box = await within(drawer).findByRole('textbox', { name: 'Draft prompt' });
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 10, 30, 9, 15, 4));
    const image = new File([new Uint8Array([137, 80, 78, 71])], 'image.png', { type: 'image/png' });
    const notPrevented = fireEvent.paste(box, {
      clipboardData: { files: [image], getData: () => '' },
    });
    expect(notPrevented).toBe(false);
    vi.useRealTimers();
    await within(drawer).findByText('pasted-20261130-091504.png');
    const [added] = await attachmentsOf(core, cardId);
    expect(added?.kind).toBe('image');

    // A text paste is not intercepted.
    const textAllowed = fireEvent.paste(box, {
      clipboardData: { files: [], getData: () => 'hello' },
    });
    expect(textAllowed).toBe(true);
    expect((await attachmentsOf(core, cardId)).length).toBe(1);
  });

  it('keeps the real extension of a pasted image that is not a PNG', async () => {
    const { core, cardId } = await setup();
    const drawer = await openDrawer();
    const box = await within(drawer).findByRole('textbox', { name: 'Draft prompt' });
    const image = new File([new Uint8Array([1, 2, 3])], 'x.jpg', { type: 'image/jpeg' });
    fireEvent.paste(box, { clipboardData: { files: [image], getData: () => '' } });
    await waitFor(async () =>
      expect((await attachmentsOf(core, cardId))[0]?.name).toMatch(/^pasted-\d{8}-\d{6}\.jpg$/),
    );
  });

  it('removes an attachment from its chip', async () => {
    const { core, cardId } = await setup({ files: ['spec.pdf', 'notes.txt'] });
    const drawer = await openDrawer();
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Remove spec.pdf' }));
    await waitFor(() => expect(within(drawer).queryByText('spec.pdf')).toBeNull());
    expect(within(drawer).getByText('notes.txt')).toBeVisible();
    expect((await attachmentsOf(core, cardId)).map((a) => a.name)).toEqual(['notes.txt']);
  });

  it('warns on a format the agent cannot read, with the reason in the tooltip', async () => {
    await setup({ files: ['photo.heic', 'notes.txt'] });
    const drawer = await openDrawer();
    const warning = await within(drawer).findByRole('img', {
      name: /can't read this format; only its path is passed/,
    });
    expect(warning).toHaveAttribute(
      'title',
      "The agent can't read this format; only its path is passed.",
    );
    expect(within(drawer).getAllByRole('img', { name: /^Warning:/ })).toHaveLength(1);
  });

  it('shows the limit errors: too many files, and a file over 20 MiB', async () => {
    const names = Array.from({ length: 19 }, (_, i) => `f${i}.txt`);
    const { core, cardId } = await setup({ files: names });
    const drawer = await openDrawer();
    // The picker adds two files to the 19 already there.
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Attach files' }));
    expect(await within(drawer).findByRole('alert')).toHaveTextContent(
      'Too many attachments: the request would leave 21, the limit is 20 per card.',
    );
    expect((await attachmentsOf(core, cardId)).length).toBe(19);

    // A file over the limit, dropped on the prompt.
    await core.cardAttachmentRemove({
      cardId,
      attachmentId: (await attachmentsOf(core, cardId))[0]?.id ?? '',
    });
    act(() => emitFileDrop({ type: 'drop', paths: ['/Users/demo/huge.bin'], x: 0, y: 0 }));
    expect(
      await within(drawer).findByText(/too large to attach: 20\.0 MiB, the limit is 20 MiB/),
    ).toBeVisible();
  });

  it('accepts files dropped on the prompt, with a highlight while dragging over it', async () => {
    const { core, cardId } = await setup();
    const drawer = await openDrawer();
    await within(drawer).findByRole('textbox', { name: 'Draft prompt' });
    act(() => emitFileDrop({ type: 'over', paths: [], x: 0, y: 0 }));
    expect(within(drawer).getByText('Drop to attach')).toBeInTheDocument();
    act(() => emitFileDrop({ type: 'leave', paths: [], x: null, y: null }));
    expect(within(drawer).queryByText('Drop to attach')).toBeNull();
    // Away from the prompt section: nothing happens.
    act(() => emitFileDrop({ type: 'drop', paths: ['/Users/demo/a.png'], x: 5000, y: 5000 }));
    act(() => emitFileDrop({ type: 'drop', paths: ['/Users/demo/b.png'], x: 0, y: 0 }));
    await within(drawer).findByText('b.png');
    expect((await attachmentsOf(core, cardId)).map((a) => a.name)).toEqual(['b.png']);
  });

  it('is read-only once the session has started: no remove, attach, paste or drop', async () => {
    const { core, cardId } = await setup({ state: 'running', files: ['spec.pdf'] });
    const drawer = await openDrawer();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    // The fold is closed for a live card; its content is still in the page.
    expect(await within(drawer).findByText('spec.pdf')).toBeInTheDocument();
    expect(within(drawer).queryByRole('button', { name: 'Attach files' })).toBeNull();
    expect(within(drawer).queryByRole('button', { name: 'Remove spec.pdf' })).toBeNull();
    act(() => emitFileDrop({ type: 'drop', paths: ['/Users/demo/late.png'], x: 0, y: 0 }));
    expect((await attachmentsOf(core, cardId)).length).toBe(1);
  });

  it('hides the controls and the chips for an agent without the attachments capability', async () => {
    await setup({ generic: true, files: ['spec.pdf'] });
    const drawer = await openDrawer();
    await within(drawer).findByRole('textbox', { name: 'Draft prompt' });
    expect(within(drawer).queryByRole('button', { name: 'Attach files' })).toBeNull();
    expect(within(drawer).queryByRole('group', { name: 'Attachments' })).toBeNull();
  });

  it('shows no paperclip on a card without attachments', async () => {
    await setup();
    const face = await screen.findByRole('button', { name: /^Spec work,/ });
    expect(within(face).queryByText('Attachments:')).toBeNull();
  });

  it('mentions the attached files in the delete confirmation', async () => {
    const { core, cardId } = await setup({ files: ['spec.pdf', 'notes.txt'] });
    const drawer = await openDrawer();
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('Its 2 attached files will be deleted too.');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete card' }));
    await waitFor(() =>
      expect(core.cardGet({ cardId })).rejects.toMatchObject({ code: 'notFound' }),
    );
  });

  it('adds no attachment sentence to the delete confirmation of a card without any', async () => {
    await setup();
    const drawer = await openDrawer();
    fireEvent.click(await within(drawer).findByRole('button', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).not.toHaveTextContent('attached');
  });
});
