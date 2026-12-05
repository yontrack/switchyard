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

/** Two boards with a scripted running card each; the scripts only move when the test says so. */
function twoBoards() {
  const core = new MockCore({ stepMs: 1_000_000 });
  const one = core.seedBoard('One');
  const two = core.seedBoard('Two');
  const alpha = core.seedCard({
    boardId: one.board.id,
    title: 'Alpha',
    state: 'running',
    directories: inPlace,
  });
  const beta = core.seedCard({
    boardId: two.board.id,
    title: 'Beta',
    state: 'running',
    directories: inPlace,
  });
  return { core, alpha, beta, one };
}

const sidebar = () => within(screen.getByRole('navigation'));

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
    await screen.findByRole('main', { name: 'Space One' });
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
      cardDetail: 'full',
      panelCollapsed: false,
      viewSpaceFilter: [],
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    await screen.findByRole('main', { name: 'Space One' });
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
    expect(await screen.findByRole('main', { name: 'Space Two' })).toBeInTheDocument();
  });
});

describe('cost and metadata', () => {
  it('labels the space total and a view total "API-equivalent estimate"', async () => {
    const core = new MockCore({ stepMs: 1_000_000 });
    const board = core.seedBoard('Work');
    for (const [title, costUsd] of [
      ['Cheap', 1.5],
      ['Dear', 2.25],
    ] as const) {
      core.seedCard({
        boardId: board.board.id,
        title,
        state: 'ended',
        costUsd,
        directories: inPlace,
      });
    }
    render(<App core={core} />);
    const main = await screen.findByRole('main', { name: 'Space Work' });
    const boardTotal = await within(main).findByText('$3.75', { exact: false });
    expect(boardTotal.closest('.cost-total')).toHaveTextContent('$3.75 API-equivalent estimate');
    expect(main.textContent).not.toMatch(/bill|charge|price/i);

    fireEvent.click(sidebar().getByRole('button', { name: /Recently ended/ }));
    const view = await screen.findByRole('main', { name: 'View Recently ended' });
    const viewTotal = await within(view).findByText('$3.75', { exact: false });
    expect(viewTotal.closest('.cost-total')).toHaveTextContent('$3.75 API-equivalent estimate');
    expect(viewTotal.closest('.cost-total')).toHaveAttribute('title', '2 of 2 cards report a cost');
  });

  it('shows model, start, active time, tokens and cost with its source in the details', async () => {
    const { core, alpha } = twoBoards();
    render(<App core={core} />);
    await screen.findByRole('main', { name: 'Space One' });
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
