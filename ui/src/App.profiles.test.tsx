import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';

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

async function renderApp(seed?: (core: MockCore, boardId: string) => void) {
  const core = new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      const { board } = c.seedBoard('Work');
      seed?.(c, board.id);
    },
  });
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Space Work' });
  return core;
}

async function openSettings(): Promise<HTMLElement> {
  const sidebar = within(screen.getByRole('navigation', { name: 'Spaces and views' }));
  fireEvent.click(sidebar.getByRole('button', { name: 'Settings' }));
  const dialog = await screen.findByRole('dialog', { name: 'Settings' });
  // The dialog is in tabs; the profiles have their own.
  fireEvent.click(within(dialog).getByRole('tab', { name: 'Claude profiles' }));
  return dialog;
}

describe('Claude profiles in Settings', () => {
  it('adds a profile with a name and a typed directory, and lists it', async () => {
    const core = await renderApp();
    const dialog = await openSettings();
    const section = within(within(dialog).getByRole('region', { name: 'Claude profiles' }));
    fireEvent.change(section.getByLabelText('Profile name'), { target: { value: 'Work' } });
    fireEvent.change(section.getByLabelText('Configuration directory'), {
      target: { value: '~/.claude-work' },
    });
    fireEvent.click(section.getByRole('button', { name: 'Add profile' }));
    const row = await section.findByRole('listitem', { name: 'Claude profile Work' });
    expect(within(row).getByText('/Users/demo/.claude-work')).toBeTruthy();
    expect((await core.claudeProfilesList()).map((p) => p.name)).toEqual(['Work']);
  });

  it('fills the directory from the picker', async () => {
    await renderApp();
    const dialog = await openSettings();
    const section = within(within(dialog).getByRole('region', { name: 'Claude profiles' }));
    fireEvent.click(section.getByRole('button', { name: 'Browse…' }));
    await waitFor(() =>
      expect((section.getByLabelText('Configuration directory') as HTMLInputElement).value).toBe(
        '/Users/demo/projects/shop-web',
      ),
    );
  });

  it('shows the core validation errors inline', async () => {
    const core = await renderApp();
    await core.claudeProfileCreate({ name: 'Work', configDir: '/Users/demo/w' });
    const dialog = await openSettings();
    const section = within(within(dialog).getByRole('region', { name: 'Claude profiles' }));
    const add = section.getByRole('group', { name: 'Add a Claude profile' });
    fireEvent.change(within(add).getByLabelText('Profile name'), { target: { value: 'work' } });
    fireEvent.change(within(add).getByLabelText('Configuration directory'), {
      target: { value: 'relative' },
    });
    fireEvent.click(within(add).getByRole('button', { name: 'Add profile' }));
    expect(
      (await within(add).findByText('Another profile already has this name.')).getAttribute('role'),
    ).toBe('alert');
    fireEvent.change(within(add).getByLabelText('Profile name'), { target: { value: 'Other' } });
    fireEvent.click(within(add).getByRole('button', { name: 'Add profile' }));
    expect(
      await within(add).findByText('Enter an absolute path, or one starting with ~.'),
    ).toBeTruthy();
    fireEvent.change(within(add).getByLabelText('Configuration directory'), {
      target: { value: '/missing/dir' },
    });
    fireEvent.click(within(add).getByRole('button', { name: 'Add profile' }));
    expect(
      await within(add).findByText('That directory does not exist, or is not a directory.'),
    ).toBeTruthy();
    expect(await core.claudeProfilesList()).toHaveLength(1);
  });

  it('renames a profile and changes its directory', async () => {
    const core = await renderApp((c) => {
      c.seedProfile('Work', '/Users/demo/w');
    });
    const dialog = await openSettings();
    const row = await within(dialog).findByRole('listitem', { name: 'Claude profile Work' });
    fireEvent.click(within(row).getByRole('button', { name: 'Rename Work' }));
    fireEvent.change(within(row).getByLabelText('New name of Work'), {
      target: { value: 'Office' },
    });
    fireEvent.click(within(row).getByRole('button', { name: 'Save profile' }));
    const renamed = await within(dialog).findByRole('listitem', { name: 'Claude profile Office' });
    fireEvent.click(
      within(renamed).getByRole('button', { name: 'Change the directory of Office' }),
    );
    fireEvent.change(within(renamed).getByLabelText('New directory of Office'), {
      target: { value: '/Users/demo/office' },
    });
    fireEvent.click(within(renamed).getByRole('button', { name: 'Save profile' }));
    await waitFor(async () =>
      expect((await core.claudeProfilesList())[0]).toMatchObject({
        name: 'Office',
        configDir: '/Users/demo/office',
      }),
    );
  });

  it('deletes an unused profile', async () => {
    const core = await renderApp((c) => {
      c.seedProfile('Work', '/Users/demo/w');
    });
    const dialog = await openSettings();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Delete Work' }));
    await waitFor(async () => expect(await core.claudeProfilesList()).toEqual([]));
    expect(within(dialog).queryByRole('listitem', { name: 'Claude profile Work' })).toBeNull();
  });

  it('refuses to delete a profile in use and names the boards that use it', async () => {
    let profileId = '';
    const core = await renderApp((c, boardId) => {
      profileId = c.seedProfile('Work', '/Users/demo/w').id;
      c.seedBoard('Docs');
      void boardId;
    });
    const boards = await core.boardsList({});
    await core.boardSetClaudeProfile({ boardId: boards[0]?.id ?? '', profileId });
    // The app state catches up through the data-changed event: the header chip shows it.
    await screen.findByText(profileChip('Work'));
    const dialog = await openSettings();
    const row = await within(dialog).findByRole('listitem', { name: 'Claude profile Work' });
    fireEvent.click(within(row).getByRole('button', { name: 'Delete Work' }));
    const alert = await within(row).findByRole('alert');
    expect(alert.textContent).toContain('Work cannot be deleted');
    expect(alert.textContent).toContain('space Work');
    expect(await core.claudeProfilesList()).toHaveLength(1);
  });

  it('saves the app-wide default profile with the settings', async () => {
    const core = await renderApp((c) => {
      c.seedProfile('Work', '/Users/demo/w');
    });
    const dialog = await openSettings();
    const select = within(dialog).getByLabelText('Default Claude profile') as HTMLSelectElement;
    expect([...select.options].map((o) => o.text)).toEqual(['Default', 'Work']);
    fireEvent.change(select, { target: { value: select.options[1]?.value ?? '' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(async () =>
      expect((await core.settingsGet()).defaultClaudeProfileId).toBe(
        (await core.claudeProfilesList())[0]?.id,
      ),
    );
  });
});

/** The header chip of a space's Claude profile: its text, with the hidden "Claude profile". */
const profileChip =
  (name: string) =>
  (_: string, el: Element | null): boolean =>
    el?.classList.contains('chip--profile') === true && el.textContent === `Claude profile ${name}`;

describe('Claude profile of a board', () => {
  it('picks the profile in Space settings, and the header chip follows', async () => {
    const core = await renderApp((c) => {
      c.seedProfile('Work', '/Users/demo/w');
    });
    const main = screen.getByRole('main', { name: 'Space Work' });
    expect(main.querySelector('.chip--profile')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Space settings' }));
    const dialog = await screen.findByRole('dialog', { name: /Space settings/ });
    const select = within(dialog).getByLabelText('Claude profile') as HTMLSelectElement;
    expect([...select.options].map((o) => o.text)).toEqual([
      'App default (Default)',
      'Default',
      'Work',
    ]);
    fireEvent.change(select, { target: { value: select.options[2]?.value ?? '' } });
    await waitFor(async () =>
      expect((await core.boardsList({}))[0]?.claudeProfileId).toBe(
        (await core.claudeProfilesList())[0]?.id,
      ),
    );
    expect(await within(main).findByText(profileChip('Work'))).toBeTruthy();
    fireEvent.change(select, { target: { value: 'builtin:default' } });
    await waitFor(() => expect(within(main).queryByText(profileChip('Work'))).toBeNull());
  });

  it('shows the chip of the app default profile for a board that follows it', async () => {
    const core = await renderApp((c) => {
      c.seedProfile('Lab', '/Users/demo/lab');
    });
    const lab = (await core.claudeProfilesList())[0];
    await core.settingsUpdate({ patch: { defaultClaudeProfileId: lab?.id ?? '' } });
    const main = screen.getByRole('main', { name: 'Space Work' });
    expect(await within(main).findByText(profileChip('Lab'))).toBeTruthy();
  });
});
