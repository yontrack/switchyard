import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import type { SessionState } from './core/types';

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

const HELP = 'Watch and drive this session from claude.ai or the Claude app.';
const inPlace = [{ role: 'primary' as const, path: '/Users/demo/shop', mode: 'inPlace' as const }];

function setup(
  init: {
    state?: SessionState;
    remote?: { requested: boolean; active?: boolean };
    defaultRemoteControl?: boolean;
  } = {},
) {
  const core = new MockCore({ stepMs: 1_000_000 });
  const seeded = core.seedBoard('Work', ['Todo']);
  const column = seeded.columns[0];
  if (column === undefined) throw new Error('no column');
  const card = core.seedCard({
    boardId: seeded.board.id,
    columnId: column.id,
    title: 'Spec work',
    directories: inPlace,
    ...(init.state ? { state: init.state } : {}),
    ...(init.remote ? { remoteControl: init.remote } : {}),
  });
  if (init.defaultRemoteControl)
    void core.settingsUpdate({ patch: { defaultRemoteControl: true } });
  return { core, card };
}

async function openDrawer() {
  fireEvent.click(await screen.findByRole('button', { name: /^Spec work,/ }));
  return screen.findByRole('complementary', { name: 'Card Spec work' });
}

async function newCardDialog() {
  await screen.findByRole('main', { name: 'Board Work' });
  fireEvent.click(await screen.findByRole('button', { name: 'New card' }));
  return screen.findByRole('dialog', { name: 'New card' });
}

describe('Remote Control: new card dialog', () => {
  it('shows the switch, off by default, and sends the choice', async () => {
    const { core } = setup();
    const create = vi.spyOn(core, 'cardCreate');
    render(<App core={core} />);
    const dialog = await newCardDialog();
    const box = within(dialog).getByRole('switch', { name: 'Remote Control' });
    expect(box).not.toBeChecked();
    expect(within(dialog).getByText(HELP)).toBeVisible();
    fireEvent.change(within(dialog).getByLabelText('Title'), { target: { value: 'Remote one' } });
    fireEvent.click(box);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create card' }));
    await waitFor(() => expect(create).toHaveBeenCalled());
    expect(create.mock.calls[0]?.[0]).toMatchObject({ remoteControl: true });
  });

  it('is prefilled from the default in Settings', async () => {
    const { core } = setup({ defaultRemoteControl: true });
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board Work' });
    const dialog = await newCardDialog();
    expect(within(dialog).getByRole('switch', { name: 'Remote Control' })).toBeChecked();
  });

  it('is hidden for an agent without the capability', async () => {
    const { core } = setup();
    render(<App core={core} />);
    const dialog = await newCardDialog();
    expect(within(dialog).getByRole('switch', { name: 'Remote Control' })).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText('Agent'), { target: { value: 'generic' } });
    expect(within(dialog).queryByRole('switch', { name: 'Remote Control' })).toBeNull();
  });
});

describe('Remote Control: card details', () => {
  it('edits the switch on a card that is not live, with the apply-later hint', async () => {
    const { core, card } = setup({ state: 'draft' });
    const update = vi.spyOn(core, 'cardUpdate');
    render(<App core={core} />);
    const drawer = await openDrawer();
    const box = await within(drawer).findByRole('switch', { name: 'Remote Control' });
    expect(box).not.toBeChecked();
    expect(drawer).toHaveTextContent('Applies when the session starts or resumes.');
    fireEvent.click(box);
    await waitFor(() =>
      expect(update).toHaveBeenCalledWith({ cardId: card.id, patch: { remoteControl: true } }),
    );
    await waitFor(() => expect(box).toBeChecked());
  });

  it('says a live card connects when it waits for the user', async () => {
    const { core } = setup({ state: 'running' });
    render(<App core={core} />);
    const drawer = await openDrawer();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    fireEvent.click(await within(drawer).findByRole('switch', { name: 'Remote Control' }));
    await waitFor(() =>
      expect(drawer).toHaveTextContent('Will turn on when the card is waiting for you.'),
    );
  });

  it('says a live connected card opens the panel when switched off', async () => {
    const { core } = setup({ state: 'running', remote: { requested: true, active: true } });
    render(<App core={core} />);
    const drawer = await openDrawer();
    fireEvent.click(within(drawer).getByRole('button', { name: 'Details' }));
    fireEvent.click(await within(drawer).findByRole('switch', { name: 'Remote Control' }));
    await waitFor(() =>
      expect(drawer).toHaveTextContent(
        'Will open the Remote Control panel when the card is waiting for you; disconnect there.',
      ),
    );
  });

  it('has no switch on a Generic card', async () => {
    const { core, card } = setup({ state: 'draft' });
    await core.cardUpdate({ cardId: card.id, patch: { agent: 'generic', genericCommand: ['sh'] } });
    render(<App core={core} />);
    const drawer = await openDrawer();
    expect(within(drawer).queryByRole('switch', { name: 'Remote Control' })).toBeNull();
  });
});

describe('Remote Control: badge and notice', () => {
  it('shows the badge on the card face and in the terminal header while connected', async () => {
    const { core, card } = setup({ state: 'waitingForMe', remote: { requested: true } });
    render(<App core={core} />);
    const face = await screen.findByRole('button', { name: /^Spec work,/ });
    expect(within(face).queryByText('Remote Control connected')).toBeNull();
    act(() => core.simulateRemoteControl(card.id, true));
    await waitFor(() =>
      expect(within(face).getByText('Remote Control connected')).toBeInTheDocument(),
    );
    fireEvent.click(face);
    const drawer = await screen.findByRole('complementary', { name: 'Card Spec work' });
    const header = drawer.querySelector('.terminal__header');
    expect(header).not.toBeNull();
    expect(within(header as HTMLElement).getByText('Remote Control connected')).toBeInTheDocument();
    act(() => core.simulateRemoteControl(card.id, false));
    await waitFor(() => expect(within(face).queryByText('Remote Control connected')).toBeNull());
  });

  it('shows the requested-but-not-active notice in the card notices', async () => {
    const { core, card } = setup({ state: 'running', remote: { requested: true } });
    render(<App core={core} />);
    const drawer = await openDrawer();
    act(() => core.simulateRemoteControl(card.id, false, true));
    const notices = await within(drawer).findByRole('list', { name: 'Notices' });
    expect(notices).toHaveTextContent(
      "Remote Control requested but not active. See the CLI's message in the terminal.",
    );
    act(() => core.simulateRemoteControl(card.id, true));
    await waitFor(() => expect(within(drawer).queryByRole('list', { name: 'Notices' })).toBeNull());
  });
});

describe('Remote Control: Settings', () => {
  it('sets the default for new cards, sending only that field', async () => {
    const { core } = setup();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board Work' });
    fireEvent.click(
      within(screen.getByRole('navigation')).getByRole('button', { name: 'Settings' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Settings' });
    fireEvent.click(within(dialog).getByRole('tab', { name: 'Notifications and timers' }));
    const box = within(dialog).getByRole('checkbox', {
      name: 'Turn on Remote Control for new cards',
    });
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect(update).toHaveBeenCalledWith({ patch: { defaultRemoteControl: true } });
    expect((await core.settingsGet()).defaultRemoteControl).toBe(true);
  });
});
