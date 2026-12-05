import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';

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

afterEach(cleanup);

const LABEL = 'Keep the computer awake while a session is working';
const inPlace = [{ role: 'primary' as const, path: '/Users/demo/shop', mode: 'inPlace' as const }];

/** Two boards with a running card each, and a waiting one; scripts move only when told to. */
async function seeded(keepAwake: boolean) {
  const core = new MockCore({ stepMs: 1_000_000 });
  if (keepAwake) await core.settingsUpdate({ patch: { keepAwake: true } });
  const one = core.seedBoard('One', ['Todo']);
  const two = core.seedBoard('Two', ['Doing']);
  const col = (b: typeof one) => b.columns[0]?.id ?? '';
  core.seedCard({
    boardId: one.board.id,
    columnId: col(one),
    title: 'Alpha',
    state: 'running',
    directories: inPlace,
  });
  core.seedCard({
    boardId: two.board.id,
    columnId: col(two),
    title: 'Beta',
    state: 'running',
    directories: inPlace,
  });
  core.seedCard({
    boardId: two.board.id,
    columnId: col(two),
    title: 'Gamma',
    state: 'waitingForMe',
    directories: inPlace,
  });
  return core;
}

const sidebar = () => within(screen.getByRole('navigation'));

async function openSettings() {
  fireEvent.click(sidebar().getByRole('button', { name: 'Settings' }));
  const dialog = await screen.findByRole('dialog', { name: 'Settings' });
  fireEvent.click(within(dialog).getByRole('tab', { name: 'Notifications and timers' }));
  return dialog;
}

describe('keep the computer awake', () => {
  it('is off by default and switched on from Settings, sending only that switch', async () => {
    const core = await seeded(false);
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    const box = within(dialog).getByRole('checkbox', { name: LABEL });
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect(update).toHaveBeenCalledWith({ patch: { keepAwake: true } });
    expect((await core.settingsGet()).keepAwake).toBe(true);
  });

  it('shows the indicator, counting working sessions on every board, only while it is on', async () => {
    const core = await seeded(true);
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    // Two running cards across two boards; the one waiting for me does not count.
    const indicator = await sidebar().findByRole('status', { name: /awake/ });
    expect(indicator).toHaveAccessibleName('Keeping the computer awake: 2 sessions working');

    const dialog = await openSettings();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: LABEL }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(sidebar().queryByRole('status', { name: /awake/ })).toBeNull());
  });

  it('shows no indicator while the setting is off', async () => {
    const core = await seeded(false);
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    expect(sidebar().queryByRole('status', { name: /awake/ })).toBeNull();
  });
});
