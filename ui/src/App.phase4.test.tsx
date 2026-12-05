import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { makeError } from './core/api';
import { MockCore } from './core/mock';
import type { SettingsPatch } from './core/types';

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

const REPO = '/Users/demo/projects/shop-web';
const inPlace = [{ role: 'primary' as const, path: REPO, mode: 'inPlace' as const }];

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

/** Two boards with a scripted running card each; the scripts only move when the test says so. */
function twoBoards() {
  const core = new MockCore({ stepMs: 1_000_000 });
  const one = core.seedBoard('One', ['Todo']);
  const two = core.seedBoard('Two', ['Doing']);
  const alpha = core.seedCard({
    boardId: one.board.id,
    columnId: first(one.columns).id,
    title: 'Alpha',
    state: 'running',
    directories: inPlace,
  });
  const beta = core.seedCard({
    boardId: two.board.id,
    columnId: first(two.columns).id,
    title: 'Beta',
    state: 'running',
    directories: inPlace,
  });
  return { core, alpha, beta, one };
}

const sidebar = () => within(screen.getByRole('navigation'));

/** Opens a menu by its trigger and picks an item. */
async function pick(trigger: string, item: string) {
  fireEvent.click(screen.getByRole('button', { name: trigger }));
  fireEvent.click(await screen.findByRole('menuitem', { name: item }));
}

async function createViewFromNeedsMe(name: string, display: 'list' | 'boardByState') {
  fireEvent.click(sidebar().getByRole('button', { name: /Needs me/ }));
  await screen.findByRole('main', { name: 'View Needs me' });
  await pick('View actions', 'Save as custom view…');
  const dialog = await screen.findByRole('dialog', { name: 'Save as view' });
  fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: name } });
  fireEvent.change(within(dialog).getByLabelText('Display'), { target: { value: display } });
  fireEvent.click(within(dialog).getByRole('button', { name: 'Create view' }));
  await screen.findByRole('main', { name: `View ${name}` });
}

describe('custom saved views', () => {
  it('saves the board filter as a view, selects it and counts its cards', async () => {
    const { core, one } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search cards' }), {
      target: { value: 'alp' },
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Save as view' }));
    const dialog = await screen.findByRole('dialog', { name: 'Save as view' });
    // The board's filter is carried over: the text and this board.
    expect(within(dialog).getByLabelText('Text in the title or draft prompt')).toHaveValue('alp');
    expect(within(dialog).getByRole('checkbox', { name: 'One' })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Two' })).not.toBeChecked();
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Alpha work' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create view' }));
    await screen.findByRole('main', { name: 'View Alpha work' });
    const saved = (await core.viewsList()).find((v) => v.name === 'Alpha work');
    expect(saved?.filter).toEqual({ text: 'alp', boardIds: [one.board.id] });
    expect(saved?.display).toBe('list');
    expect(saved?.builtIn).toBe(false);
    // Under the built-in views, with its live count.
    expect(sidebar().getByRole('heading', { name: 'Saved views' })).toBeInTheDocument();
    expect(await sidebar().findByRole('button', { name: /Alpha work/ })).toHaveTextContent('1');
    expect(await screen.findByRole('button', { name: 'Alpha, Running' })).toBeInTheDocument();
  });

  it('follows card state changes in the sidebar count and in a board grouped by state', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await createViewFromNeedsMe('Attention', 'boardByState');
    const view = screen.getByRole('main', { name: 'View Attention' });
    expect(within(view).queryByRole('button', { name: /Alpha/ })).toBeNull();
    expect(sidebar().getByRole('button', { name: /Attention/ })).toHaveTextContent('0');

    await act(async () => core.playNextStep(alpha.id)); // permissionRequested
    const group = await within(view).findByRole('region', { name: 'Needs permission' });
    expect(
      await within(group).findByRole('button', { name: 'Alpha, Needs permission' }),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(sidebar().getByRole('button', { name: /Attention/ })).toHaveTextContent('1'),
    );

    await act(async () => core.playNextStep(alpha.id)); // granted: running again
    await waitFor(() => expect(within(view).queryByRole('button', { name: /Alpha/ })).toBeNull());
    await waitFor(() =>
      expect(sidebar().getByRole('button', { name: /Attention/ })).toHaveTextContent('0'),
    );
  });

  it('edits the name, the filter and the display of a view', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await createViewFromNeedsMe('Mine', 'list');
    await pick('View actions', 'Edit view…');
    const dialog = await screen.findByRole('dialog', { name: 'Edit view' });
    expect(within(dialog).getByLabelText('Name')).toHaveValue('Mine');
    // Needs me's states are carried over.
    expect(within(dialog).getByRole('checkbox', { name: 'Needs permission' })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Running' })).not.toBeChecked();
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Running now' } });
    for (const label of ['Needs permission', 'Waiting for me', 'Stuck', 'Failed']) {
      fireEvent.click(within(dialog).getByRole('checkbox', { name: label }));
    }
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Running' }));
    fireEvent.change(within(dialog).getByLabelText('Display'), {
      target: { value: 'boardByState' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save view' }));
    const view = await screen.findByRole('main', { name: 'View Running now' });
    const saved = (await core.viewsList()).find((v) => v.name === 'Running now');
    expect(saved?.filter).toEqual({ states: ['running'] });
    expect(saved?.display).toBe('boardByState');
    // Two running cards, grouped under Running.
    const group = await within(view).findByRole('region', { name: 'Running' });
    expect(within(group).getAllByRole('button')).toHaveLength(2);
    expect(await sidebar().findByRole('button', { name: /Running now/ })).toHaveTextContent('2');
  });

  it('reorders custom views and keeps the built-in ones first', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await createViewFromNeedsMe('First', 'list');
    await createViewFromNeedsMe('Second', 'list');
    const order = async () => (await core.viewsList()).map((v) => v.name);
    expect((await order()).slice(3)).toEqual(['First', 'Second']);
    // The panel of "Second" is open: move it up.
    await pick('View actions', 'Move up in sidebar');
    await waitFor(async () => expect((await order()).slice(3)).toEqual(['Second', 'First']));
    await waitFor(() => {
      const names = within(screen.getByRole('navigation'))
        .getAllByRole('button')
        .map((b) => b.textContent ?? '');
      expect(names.findIndex((n) => n.startsWith('Second'))).toBeLessThan(
        names.findIndex((n) => n.startsWith('First')),
      );
    });
    // The first one cannot move further up.
    fireEvent.click(screen.getByRole('button', { name: 'View actions' }));
    expect(await screen.findByRole('menuitem', { name: 'Move up in sidebar' })).toBeDisabled();
  });

  it('asks before deleting and then falls back to a board', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    await createViewFromNeedsMe('Doomed', 'list');
    await pick('View actions', 'Delete view');
    let dialog = await screen.findByRole('dialog', { name: 'Delete view' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect((await core.viewsList()).some((v) => v.name === 'Doomed')).toBe(true);
    await pick('View actions', 'Delete view');
    dialog = await screen.findByRole('dialog', { name: 'Delete view' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete view' }));
    await screen.findByRole('main', { name: 'Board One' });
    expect((await core.viewsList()).some((v) => v.name === 'Doomed')).toBe(false);
    expect(sidebar().queryByRole('button', { name: /Doomed/ })).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('offers no edit or delete on a built-in view', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.click(sidebar().getByRole('button', { name: /All running/ }));
    await screen.findByRole('main', { name: 'View All running' });
    fireEvent.click(screen.getByRole('button', { name: 'View actions' }));
    const items = (await screen.findAllByRole('menuitem')).map((i) => i.textContent);
    expect(items).toEqual(['Save as custom view…']);
  });

  it('shows a refused name on the name field and keeps the dialog open', async () => {
    const { core } = twoBoards();
    vi.spyOn(core, 'viewCreate').mockRejectedValue(
      makeError('invalidArgument', 'bad', { kind: 'validation', field: 'name', reason: 'empty' }),
    );
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.click(sidebar().getByRole('button', { name: /Needs me/ }));
    await pick('View actions', 'Save as custom view…');
    const dialog = await screen.findByRole('dialog', { name: 'Save as view' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create view' }));
    const message = await within(dialog).findByText('The name must be 1 to 200 characters.');
    expect(within(dialog).getByLabelText('Name')).toHaveAccessibleDescription(
      message.textContent ?? '',
    );
    expect(within(dialog).getByLabelText('Name')).toBeInvalid();
  });
});

describe('settings screen', () => {
  async function openSettings() {
    fireEvent.click(sidebar().getByRole('button', { name: 'Settings' }));
    return screen.findByRole('dialog', { name: 'Settings' });
  }
  /** The dialog is in tabs: bring one forward before querying by role inside it. */
  function openTab(dialog: HTMLElement, name: string) {
    fireEvent.click(within(dialog).getByRole('tab', { name }));
  }

  it('round-trips every field and sends only what changed', async () => {
    const { core } = twoBoards();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    let dialog = await openSettings();
    expect(within(dialog).getByRole('button', { name: 'Save settings' })).toBeDisabled();

    const number = (label: string, value: string) =>
      fireEvent.change(within(dialog).getByLabelText(label), { target: { value } });
    number('Stuck after silence (minutes)', '8');
    number('Tool timeout (minutes)', '30');
    number('Repeated tool failures', '7');
    number('Start-up notice after (seconds)', '12');
    number('Degraded mode after (seconds)', '90');
    openTab(dialog, 'Notifications and timers');
    for (const label of [
      'Needs permission',
      'Waiting for me',
      'Stuck',
      'Failed',
      'Waiting for an answer in the terminal',
    ]) {
      fireEvent.click(within(dialog).getByRole('checkbox', { name: label }));
    }
    fireEvent.change(within(dialog).getByLabelText('Default agent'), {
      target: { value: 'generic' },
    });
    fireEvent.change(within(dialog).getByLabelText('Default model (empty: CLI default)'), {
      target: { value: 'opus' },
    });
    fireEvent.change(within(dialog).getByLabelText('Default permission mode'), {
      target: { value: 'plan' },
    });
    fireEvent.change(
      within(dialog).getByLabelText('Path of the claude program (empty: find it on the PATH)'),
      { target: { value: '/opt/claude/bin/claude' } },
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());

    expect(update).toHaveBeenCalledTimes(1);
    expect(update).toHaveBeenCalledWith({
      patch: {
        stuckSilenceMinutes: 8,
        toolTimeoutMinutes: 30,
        toolFailureThreshold: 7,
        startupNoticeSeconds: 12,
        degradedAfterSeconds: 90,
        notifications: {
          needsPermission: false,
          waitingForMe: false,
          stuck: false,
          failed: false,
          answerPrompt: false,
        },
        defaultAgent: 'generic',
        defaultModel: 'opus',
        defaultPermissionMode: 'plan',
        claudePath: '/opt/claude/bin/claude',
      },
    });
    expect(await core.settingsGet()).toEqual({
      stuckSilenceMinutes: 8,
      toolTimeoutMinutes: 30,
      toolFailureThreshold: 7,
      startupNoticeSeconds: 12,
      degradedAfterSeconds: 90,
      notifications: {
        needsPermission: false,
        waitingForMe: false,
        stuck: false,
        failed: false,
        answerPrompt: false,
      },
      defaultAgent: 'generic',
      defaultModel: 'opus',
      defaultPermissionMode: 'plan',
      claudePath: '/opt/claude/bin/claude',
      defaultClaudeProfileId: 'builtin:default',
      terminalApp: null,
      keepAwake: false,
      defaultRemoteControl: false,
      instructions: { text: '', source: null },
    });

    // Reopened, the dialog shows what was saved; emptied nullable fields are sent as null.
    dialog = await openSettings();
    // The dialog opens on the tab used last.
    expect(within(dialog).getByRole('tab', { name: 'Notifications and timers' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(within(dialog).getByLabelText('Stuck after silence (minutes)')).toHaveValue('8');
    expect(within(dialog).getByRole('checkbox', { name: 'Stuck' })).not.toBeChecked();
    expect(within(dialog).getByLabelText('Default permission mode')).toHaveValue('plan');
    fireEvent.change(within(dialog).getByLabelText('Default model (empty: CLI default)'), {
      target: { value: '' },
    });
    fireEvent.change(within(dialog).getByLabelText('Default permission mode'), {
      target: { value: '' },
    });
    fireEvent.change(
      within(dialog).getByLabelText('Path of the claude program (empty: find it on the PATH)'),
      { target: { value: '' } },
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2));
    const second: SettingsPatch = update.mock.calls[1]?.[0].patch ?? {};
    expect(second).toEqual({
      defaultModel: null,
      defaultPermissionMode: null,
      claudePath: null,
    });
    expect((await core.settingsGet()).claudePath).toBeNull();
  });

  it('sends one notification switch alone', async () => {
    const { core } = twoBoards();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    openTab(dialog, 'Notifications and timers');
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Stuck' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
    expect(update).toHaveBeenCalledWith({ patch: { notifications: { stuck: false } } });
  });

  it('shows the allowed range of every number and refuses a value outside it', async () => {
    const { core } = twoBoards();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    for (const range of [
      'Whole number from 1 to 240.',
      'Whole number from 1 to 1440.',
      'Whole number from 2 to 20.',
      'Whole number from 3 to 120.',
      'Whole number from 10 to 600.',
    ]) {
      expect(within(dialog).getAllByText(range, { exact: false }).length).toBe(1);
    }
    const silence = within(dialog).getByLabelText('Stuck after silence (minutes)');
    fireEvent.change(silence, { target: { value: '241' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('Whole number from 1 to 240.');
    expect(silence).toBeInvalid();
    expect(silence).toHaveAccessibleDescription(/Whole number from 1 to 240\./);
    expect(update).not.toHaveBeenCalled();
    // The reset button puts the contract's default back.
    fireEvent.change(silence, { target: { value: '9' } });
    fireEvent.click(
      within(dialog).getByRole('button', { name: 'Reset Stuck after silence (minutes) to 5' }),
    );
    expect(silence).toHaveValue('5');
  });

  it('refuses a degraded timer below the start-up notice time', async () => {
    const { core } = twoBoards();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    fireEvent.change(within(dialog).getByLabelText('Start-up notice after (seconds)'), {
      target: { value: '100' },
    });
    fireEvent.change(within(dialog).getByLabelText('Degraded mode after (seconds)'), {
      target: { value: '50' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    const field = within(dialog).getByLabelText('Degraded mode after (seconds)');
    await waitFor(() => expect(field).toBeInvalid());
    expect(within(dialog).getByRole('alert')).toHaveTextContent('at least the start-up notice');
    expect(update).not.toHaveBeenCalled();
  });

  it('puts a validation error of the core on the field it names', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    // Only the core can tell whether the program is usable: the mock refuses a relative path.
    const path = within(dialog).getByLabelText(
      'Path of the claude program (empty: find it on the PATH)',
    );
    fireEvent.change(path, { target: { value: 'claude' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('Not an executable file');
    expect(path).toBeInvalid();
    expect(path).toHaveAccessibleDescription(/Not an executable file/);
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    expect((await core.settingsGet()).claudePath).toBeNull();
    // Editing the field clears its error.
    fireEvent.change(path, { target: { value: '/usr/local/bin/claude' } });
    expect(path).toBeValid();
  });

  it('sets the terminal application, refuses one that is not installed, and resets it', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    let dialog = await openSettings();
    const label = 'Terminal application (empty: Terminal)';
    let field = within(dialog).getByLabelText(label);
    expect(field).toHaveValue('');
    fireEvent.change(field, { target: { value: 'Nope' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'No application of that name or bundle ID is installed.',
    );
    expect(field).toBeInvalid();
    expect((await core.settingsGet()).terminalApp).toBeNull();

    fireEvent.change(field, { target: { value: 'iTerm' } });
    expect(field).toBeValid();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect((await core.settingsGet()).terminalApp).toBe('iTerm');

    dialog = await openSettings();
    field = within(dialog).getByLabelText(label);
    expect(field).toHaveValue('iTerm');
    fireEvent.click(
      within(dialog).getByRole('button', { name: 'Reset Terminal application to Terminal' }),
    );
    expect(field).toHaveValue('');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect((await core.settingsGet()).terminalApp).toBeNull();
  });

  it('maps a numeric validation error of the core to its field with the range', async () => {
    const { core } = twoBoards();
    vi.spyOn(core, 'settingsUpdate').mockRejectedValue(
      makeError('invalidArgument', 'out of range', {
        kind: 'validation',
        field: 'toolTimeoutMinutes',
        reason: 'range',
      }),
    );
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    const field = within(dialog).getByLabelText('Tool timeout (minutes)');
    fireEvent.change(field, { target: { value: '20' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(field).toBeInvalid());
    expect(field).toHaveAccessibleDescription(/Not accepted\. Whole number from 1 to 1440\./);
    expect(within(dialog).getByLabelText('Stuck after silence (minutes)')).toBeValid();
  });

  it('lists the detected agents with their version and flags an untested one', async () => {
    const { core } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    let dialog = await openSettings();
    const agents = await within(dialog).findByRole('list', { name: 'Detected agents' });
    expect(within(agents).getByText(/version 2\.1\.300/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/Untested version/)).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));

    core.setAgentVersion('claudeCode', '3.0.1', false);
    dialog = await openSettings();
    const note = await within(dialog).findByRole('note');
    expect(note).toHaveTextContent('Untested version 3.0.1');
    expect(note).toHaveTextContent('2.1.273 – 2.1.326');
  });

  it('closes on Escape without saving', async () => {
    const { core } = twoBoards();
    const update = vi.spyOn(core, 'settingsUpdate');
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    const dialog = await openSettings();
    fireEvent.change(within(dialog).getByLabelText('Tool timeout (minutes)'), {
      target: { value: '20' },
    });
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull();
    expect(update).not.toHaveBeenCalled();
  });
});

describe('notifications follow the switches', () => {
  it('shows a toast only for a kind that is on, and a click opens the card', async () => {
    const { core, alpha, beta } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    // Turn "Needs permission" off in the settings screen.
    fireEvent.click(sidebar().getByRole('button', { name: 'Settings' }));
    const dialog = await screen.findByRole('dialog', { name: 'Settings' });
    fireEvent.click(within(dialog).getByRole('tab', { name: 'Notifications and timers' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Needs permission' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());

    await act(async () => core.playNextStep(alpha.id)); // needsPermission: switch off
    await act(async () => core.playNextStep(alpha.id)); // granted
    await act(async () => core.playNextStep(alpha.id)); // turnStopped: waitingForMe is on
    const toasts = screen.getByRole('list', { name: 'Notifications' });
    const toast = await within(toasts).findByRole('button', { name: /Alpha/ });
    expect(toast).toHaveTextContent('Waiting for you');
    expect(within(toasts).getAllByRole('status')).toHaveLength(1);

    // The core only sends a kind that is on, so the UI shows whatever it is sent: Beta's event
    // after the switch is turned back on appears without any further check.
    await core.settingsUpdate({ patch: { notifications: { needsPermission: true } } });
    await act(async () => core.playNextStep(beta.id));
    expect(await within(toasts).findByRole('button', { name: /Beta/ })).toHaveTextContent(
      'Needs permission',
    );

    fireEvent.click(await within(toasts).findByRole('button', { name: /Beta/ }));
    expect(await screen.findByRole('complementary', { name: 'Card Beta' })).toBeInTheDocument();
    expect(await screen.findByRole('main', { name: 'Board Two' })).toBeInTheDocument();
  });
});

describe('cost and metadata', () => {
  it('labels the board total and a custom view total "API-equivalent estimate"', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const board = core.seedBoard('Work', ['Todo']);
    for (const [title, costUsd] of [
      ['Cheap', 1.5],
      ['Dear', 2.25],
    ] as const) {
      core.seedCard({
        boardId: board.board.id,
        columnId: first(board.columns).id,
        title,
        state: 'ended',
        costUsd,
        directories: inPlace,
      });
    }
    render(<App core={core} />);
    const main = await screen.findByRole('main', { name: 'Board Work' });
    const boardTotal = await within(main).findByText('$3.75', { exact: false });
    expect(boardTotal.closest('.cost-total')).toHaveTextContent('$3.75 API-equivalent estimate');
    expect(main.textContent).not.toMatch(/bill|charge|price/i);

    await createViewFromRecentlyEnded('Finished');
    const view = screen.getByRole('main', { name: 'View Finished' });
    const viewTotal = await within(view).findByText('$3.75', { exact: false });
    expect(viewTotal.closest('.cost-total')).toHaveTextContent('$3.75 API-equivalent estimate');
    expect(viewTotal.closest('.cost-total')).toHaveAttribute('title', '2 of 2 cards report a cost');
  });

  it('shows model, start, active time, tokens and cost with its source in the details', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Board One' });
    fireEvent.click(await screen.findByRole('button', { name: /^Alpha,/ }));
    const drawer = await screen.findByRole('complementary', { name: 'Card Alpha' });
    await act(async () => core.playNextStep(alpha.id)); // permissionRequested
    await act(async () => core.playNextStep(alpha.id)); // granted: cost 0.12 reported
    const details = within(drawer).getByText('Session details').closest('details');
    expect(details).not.toBeNull();
    const d = within(details as HTMLElement);
    const row = async (term: string) => {
      const dt = await d.findByText(term);
      return dt.nextElementSibling as HTMLElement;
    };
    await waitFor(async () => expect(await row('Input tokens')).toHaveTextContent('4,800'));
    expect(await row('Output tokens')).toHaveTextContent('720');
    expect(await row('Cache read tokens')).toHaveTextContent('10,800');
    expect(await row('Cache write tokens')).toHaveTextContent('960');
    expect(await row('Token source')).toHaveTextContent('CLI cost record');
    expect(await row('API-equivalent estimate')).toHaveTextContent(
      '$0.12 from the CLI status line, still running',
    );
    expect(await row('Model')).toBeInTheDocument();
    expect(await row('Started')).not.toHaveTextContent('Not started');
    expect(await row('Active duration')).toBeInTheDocument();
    expect(details?.textContent ?? '').not.toMatch(/\bbill\b|charge|price/i);
  });
});

async function createViewFromRecentlyEnded(name: string) {
  fireEvent.click(sidebar().getByRole('button', { name: /Recently ended/ }));
  await screen.findByRole('main', { name: 'View Recently ended' });
  await pick('View actions', 'Save as custom view…');
  const dialog = await screen.findByRole('dialog', { name: 'Save as view' });
  fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: name } });
  fireEvent.click(within(dialog).getByRole('button', { name: 'Create view' }));
  await screen.findByRole('main', { name: `View ${name}` });
}
