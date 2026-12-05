import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { MockCore } from './core/mock';
import { SETTINGS_TAB_KEY } from './domain/settingsTabs';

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
  vi.restoreAllMocks();
});

const RULES = 'git@github.com:acme/ai-rules.git';
const COMMIT = '3b18e512dba79e4c8300dd08aeb37f8e728b8dad';

async function renderApp(seed?: (core: MockCore, boardId: string) => void) {
  const core = new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      const { board } = c.seedBoard('Work', ['Todo']);
      c.seedInstructionRepository(RULES, {
        commit: COMMIT,
        files: { 'rules/backend.md': 'Use the Makefile.' },
      });
      seed?.(c, board.id);
    },
  });
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Board Work' });
  return core;
}

async function openSettings(tab?: string): Promise<HTMLElement> {
  const sidebar = within(screen.getByRole('navigation', { name: 'Boards and views' }));
  fireEvent.click(sidebar.getByRole('button', { name: 'Settings' }));
  const dialog = await screen.findByRole('dialog', { name: 'Settings' });
  if (tab) fireEvent.click(within(dialog).getByRole('tab', { name: tab }));
  return dialog;
}

async function openBoardSettings(): Promise<HTMLElement> {
  fireEvent.click(screen.getByRole('button', { name: 'Board settings' }));
  return screen.findByRole('dialog', { name: /Board settings/ });
}

const TABS = [
  'General',
  'Claude profiles',
  'Instructions',
  'Notifications and timers',
  'External tools',
];

describe('Settings in tabs', () => {
  it('offers the sections as accessible tabs, one panel each', async () => {
    await renderApp();
    const dialog = await openSettings();
    const list = within(dialog).getByRole('tablist', { name: 'Settings sections' });
    const tabs = within(list).getAllByRole('tab');
    expect(tabs.map((t) => t.textContent)).toEqual(TABS);
    for (const tab of tabs) {
      const panelId = tab.getAttribute('aria-controls') ?? '';
      const panel = document.getElementById(panelId);
      expect(panel).toHaveAttribute('role', 'tabpanel');
      expect(panel).toHaveAttribute('aria-labelledby', tab.id);
    }
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(within(dialog).getByRole('tabpanel', { name: 'General' })).toBeVisible();
    expect(within(dialog).getAllByRole('tabpanel')).toHaveLength(1); // the others are hidden
  });

  it('keeps only the selected tab in the tab order', async () => {
    await renderApp();
    const dialog = await openSettings();
    const tabs = within(dialog).getAllByRole('tab');
    expect(tabs.map((t) => t.tabIndex)).toEqual([0, -1, -1, -1, -1]);
    fireEvent.click(tabs[3] as HTMLElement);
    expect(tabs.map((t) => t.tabIndex)).toEqual([-1, -1, -1, 0, -1]);
  });

  it('moves with Left and Right (wrapping), Home and End, and moves the focus too', async () => {
    await renderApp();
    const dialog = await openSettings();
    const tab = (name: string) => within(dialog).getByRole('tab', { name });
    const press = (key: string) => fireEvent.keyDown(document.activeElement as Element, { key });
    tab('General').focus();
    press('ArrowRight');
    expect(tab('Claude profiles')).toHaveAttribute('aria-selected', 'true');
    expect(tab('Claude profiles')).toHaveFocus();
    press('ArrowLeft');
    press('ArrowLeft'); // wraps from the first to the last
    expect(tab('External tools')).toHaveAttribute('aria-selected', 'true');
    expect(tab('External tools')).toHaveFocus();
    press('ArrowRight'); // wraps from the last to the first
    expect(tab('General')).toHaveAttribute('aria-selected', 'true');
    press('End');
    expect(tab('External tools')).toHaveFocus();
    press('Home');
    expect(tab('General')).toHaveFocus();
    expect(within(dialog).getByRole('tabpanel', { name: 'General' })).toBeVisible();
  });

  it('remembers the last tab, and works when the storage refuses to be read or written', async () => {
    await renderApp();
    let dialog = await openSettings('Instructions');
    expect(window.localStorage.getItem(SETTINGS_TAB_KEY)).toBe('instructions');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    dialog = await openSettings();
    expect(within(dialog).getByRole('tab', { name: 'Instructions' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));

    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full');
    });
    dialog = await openSettings();
    expect(within(dialog).getByRole('tab', { name: 'General' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    fireEvent.click(within(dialog).getByRole('tab', { name: 'External tools' }));
    expect(within(dialog).getByRole('tab', { name: 'External tools' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('brings the tab of a field the core refused into view', async () => {
    await renderApp();
    const dialog = await openSettings('General');
    fireEvent.change(
      within(dialog).getByLabelText('Path of the claude program (empty: find it on the PATH)'),
      { target: { value: 'claude' } },
    );
    fireEvent.click(within(dialog).getByRole('tab', { name: 'External tools' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() =>
      expect(within(dialog).getByRole('tab', { name: 'General' })).toHaveAttribute(
        'aria-selected',
        'true',
      ),
    );
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Not an executable file');
  });
});

describe('Global instructions in Settings', () => {
  it('saves inline text with the settings and says when changes apply', async () => {
    const core = await renderApp();
    const update = vi.spyOn(core, 'settingsUpdate');
    const dialog = await openSettings('Instructions');
    expect(
      within(dialog).getByText(
        'Changes apply to new sessions and to resumes. Running sessions keep the instructions they started with.',
      ),
    ).toBeInTheDocument();
    const text = within(dialog).getByLabelText('Inline instructions (Markdown)');
    expect(text).toHaveClass('instructions__text');
    fireEvent.change(text, { target: { value: 'Answer in British English.\n' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect(update).toHaveBeenCalledWith({
      patch: { instructions: { text: 'Answer in British English.\n', source: null } },
    });
    expect((await core.settingsGet()).instructions.text).toBe('Answer in British English.\n');
  });

  it('saves a repository source, then fetches it', async () => {
    const core = await renderApp();
    const preview = vi.spyOn(core, 'instructionsPreview');
    const dialog = await openSettings('Instructions');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Use a repository' }));
    const url = within(dialog).getByLabelText('Repository URL');
    const ref = within(dialog).getByLabelText('Ref (branch or tag)');
    const path = within(dialog).getByLabelText('Path in the repository (a file or a folder)');
    expect(ref).toHaveAttribute('placeholder', 'default branch');
    expect(path).toHaveAttribute('placeholder', 'repository root');
    fireEvent.change(url, { target: { value: `  ${RULES}  ` } });
    fireEvent.change(path, { target: { value: 'rules/backend.md' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect((await core.settingsGet()).instructions).toEqual({
      text: '',
      source: { url: RULES, ref: null, path: 'rules/backend.md' },
    });
    expect(preview).toHaveBeenCalledWith({ boardId: null, refresh: true });
    const after = await core.instructionsPreview({ boardId: null });
    expect(after.sources[0]?.commit).toBe(COMMIT);
  });

  it('does not fetch when the source was not changed', async () => {
    const core = await renderApp((c) => {
      void c.settingsUpdate({
        patch: { instructions: { text: '', source: { url: RULES, ref: null, path: '' } } },
      });
    });
    const dialog = await openSettings('Instructions');
    const preview = vi.spyOn(core, 'instructionsPreview');
    fireEvent.change(within(dialog).getByLabelText('Inline instructions (Markdown)'), {
      target: { value: 'More.' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    expect(preview).not.toHaveBeenCalledWith({ boardId: null, refresh: true });
  });

  it('removes the repository and sends no source', async () => {
    const core = await renderApp((c) => {
      void c.settingsUpdate({
        patch: { instructions: { text: 'Keep', source: { url: RULES, ref: 'main', path: '' } } },
      });
    });
    const update = vi.spyOn(core, 'settingsUpdate');
    const dialog = await openSettings('Instructions');
    expect(within(dialog).getByLabelText('Ref (branch or tag)')).toHaveValue('main');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove repository' }));
    expect(within(dialog).getByRole('button', { name: 'Use a repository' })).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
    expect(update).toHaveBeenCalledWith({
      patch: { instructions: { text: 'Keep', source: null } },
    });
  });

  it('shows a core validation error next to the URL field, in words', async () => {
    const core = await renderApp();
    const dialog = await openSettings('Instructions');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Use a repository' }));
    const url = within(dialog).getByLabelText('Repository URL');
    fireEvent.change(url, { target: { value: 'https://me:secret@github.com/acme/rules.git' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent(
      'Remove the password from the URL; Switchyard uses your git credentials.',
    );
    expect(url).toBeInvalid();
    expect(url).toHaveAccessibleDescription(/Remove the password/);
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    expect((await core.settingsGet()).instructions.source).toBeNull();
    // Typing again clears the message.
    fireEvent.change(url, { target: { value: 'http://github.com/acme/rules.git' } });
    expect(url).toBeValid();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Use an https://');
  });

  it('shows the ref and path errors on their own fields, and asks for an empty URL locally', async () => {
    const core = await renderApp();
    const update = vi.spyOn(core, 'settingsUpdate');
    const dialog = await openSettings('Instructions');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Use a repository' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Enter the repository URL');
    expect(update).not.toHaveBeenCalled();
    fireEvent.change(within(dialog).getByLabelText('Repository URL'), { target: { value: RULES } });
    fireEvent.change(within(dialog).getByLabelText('Ref (branch or tag)'), {
      target: { value: 'a..b' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    await waitFor(() => expect(within(dialog).getByLabelText('Ref (branch or tag)')).toBeInvalid());
    expect(within(dialog).getByLabelText('Ref (branch or tag)')).toHaveAccessibleDescription(
      /Not a valid branch or tag name/,
    );
  });

  it('shows the short commit, the fetch time and the error of the source, and Refresh fetches', async () => {
    const core = await renderApp((c) => {
      void c.settingsUpdate({
        patch: {
          instructions: { text: '', source: { url: RULES, ref: null, path: 'rules/backend.md' } },
        },
      });
    });
    const dialog = await openSettings('Instructions');
    await within(dialog).findByText('not fetched yet');
    const preview = vi.spyOn(core, 'instructionsPreview');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Refresh' }));
    expect(await within(dialog).findByText('3b18e512dba7')).toBeInTheDocument();
    expect(preview).toHaveBeenCalledWith({ boardId: null, refresh: true });
    expect(within(dialog).getByText(/fetched .* ago/)).toBeInTheDocument();
    expect(within(dialog).queryByText(COMMIT)).toBeNull(); // only the first 12 characters

    // A source that cannot be fetched shows git's error.
    fireEvent.change(within(dialog).getByLabelText('Repository URL'), {
      target: { value: 'https://github.com/acme/unknown.git' },
    });
    expect(within(dialog).getByRole('button', { name: 'Refresh' })).toBeDisabled(); // unsaved
  });

  it('shows the error of a source whose fetch failed', async () => {
    const core = await renderApp((c) => {
      void c.settingsUpdate({
        patch: {
          instructions: { text: '', source: { url: 'https://x/unknown.git', ref: null, path: '' } },
        },
      });
    });
    const dialog = await openSettings('Instructions');
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Refresh' }));
    expect(await within(dialog).findByText(/not available in the mock core/)).toBeInTheDocument();
    expect((await core.instructionsPreview({ boardId: null })).sources[0]?.error).not.toBeNull();
  });

  it('warns over 32 KB and, stronger, over 256 KB', async () => {
    await renderApp((c) => {
      void c.settingsUpdate({
        patch: { instructions: { text: 'x'.repeat(40_000), source: null } },
      });
    });
    let dialog = await openSettings('Instructions');
    expect(
      await within(dialog).findByText('over 32 KB: these instructions are sent with every request'),
    ).toBeInTheDocument();
    expect(within(dialog).queryByText('over 256 KB: sessions will not start')).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    cleanup();

    await renderApp((c) => {
      void c.settingsUpdate({
        patch: { instructions: { text: 'x'.repeat(262_144), source: null } },
      });
    });
    dialog = await openSettings('Instructions');
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('over 256 KB: sessions will not start');
  });
});

describe('Board instructions in Board settings', () => {
  it('saves inline text and the repository of the board, then fetches it', async () => {
    const core = await renderApp();
    const preview = vi.spyOn(core, 'instructionsPreview');
    const dialog = await openBoardSettings();
    const section = within(within(dialog).getByRole('form', { name: 'Board instructions' }));
    expect(section.getByRole('button', { name: 'Save instructions' })).toBeDisabled();
    fireEvent.change(section.getByLabelText('Inline instructions (Markdown)'), {
      target: { value: 'Board tweak.' },
    });
    fireEvent.click(section.getByRole('button', { name: 'Use a repository' }));
    fireEvent.change(section.getByLabelText('Repository URL'), { target: { value: RULES } });
    fireEvent.change(section.getByLabelText('Ref (branch or tag)'), { target: { value: 'main' } });
    fireEvent.change(section.getByLabelText('Path in the repository (a file or a folder)'), {
      target: { value: 'rules/backend.md' },
    });
    fireEvent.click(section.getByRole('button', { name: 'Save instructions' }));
    await waitFor(async () =>
      expect((await core.boardsList({}))[0]?.instructions).toEqual({
        text: 'Board tweak.',
        source: { url: RULES, ref: 'main', path: 'rules/backend.md' },
      }),
    );
    await waitFor(() =>
      expect(preview).toHaveBeenCalledWith({ boardId: expect.any(String), refresh: true }),
    );
    expect(await section.findByText('3b18e512dba7')).toBeInTheDocument();
    expect(section.getByRole('button', { name: 'Save instructions' })).toBeDisabled();
  });

  it('has the Ignore global instructions switch, off by default, and saves it', async () => {
    const core = await renderApp();
    const dialog = await openBoardSettings();
    const section = within(within(dialog).getByRole('form', { name: 'Board instructions' }));
    const ignore = section.getByRole('switch', { name: 'Ignore global instructions' });
    expect(ignore).not.toBeChecked();
    fireEvent.click(ignore);
    expect(ignore).toBeChecked();
    fireEvent.click(section.getByRole('button', { name: 'Save instructions' }));
    await waitFor(async () =>
      expect((await core.boardsList({}))[0]?.ignoreGlobalInstructions).toBe(true),
    );
    expect(await core.boardsList({})).toHaveLength(1);
    await waitFor(() => expect(ignore).toBeChecked());
    expect(section.getByRole('button', { name: 'Save instructions' })).toBeDisabled();
  });

  it('shows a core validation error next to the URL and keeps the edit', async () => {
    const core = await renderApp();
    const dialog = await openBoardSettings();
    const section = within(within(dialog).getByRole('form', { name: 'Board instructions' }));
    fireEvent.click(section.getByRole('button', { name: 'Use a repository' }));
    const url = section.getByLabelText('Repository URL');
    fireEvent.change(url, { target: { value: 'git://github.com/acme/rules.git' } });
    fireEvent.click(section.getByRole('button', { name: 'Save instructions' }));
    expect(await section.findByRole('alert')).toHaveTextContent('Use an https://');
    expect(url).toBeInvalid();
    expect(url).toHaveValue('git://github.com/acme/rules.git');
    expect((await core.boardsList({}))[0]?.instructions.source).toBeNull();
  });

  it('previews the effective instructions read-only, with its size and sources', async () => {
    const core = await renderApp((c, boardId) => {
      void c.settingsUpdate({ patch: { instructions: { text: 'Global rule.', source: null } } });
      void c
        .boardSetInstructions({
          boardId,
          instructions: { text: '', source: { url: RULES, ref: 'main', path: 'rules/backend.md' } },
          ignoreGlobalInstructions: false,
        })
        .then(() => c.instructionsPreview({ boardId, refresh: true }));
    });
    const dialog = await openBoardSettings();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Preview effective instructions' }));
    const view = await screen.findByRole('dialog', { name: 'Effective instructions: Work' });
    const text = within(view).getByLabelText('Effective instructions');
    expect(text.tagName).toBe('PRE');
    expect(text.textContent).toBe(
      (await core.instructionsPreview({ boardId: (await core.boardsList({}))[0]?.id ?? '' })).text,
    );
    expect(text).toHaveTextContent('Board instructions override global instructions');
    expect(text).toHaveTextContent('Use the Makefile.');
    expect(within(view).getByText(/bytes/)).toBeInTheDocument();
    const sources = within(view).getByRole('list', { name: 'Sources' });
    expect(sources).toHaveTextContent('Board');
    expect(sources).toHaveTextContent(`${RULES} @ main`);
    expect(sources).toHaveTextContent('rules/backend.md');
    expect(sources).toHaveTextContent('3b18e512dba7');
    expect(sources).toHaveTextContent('fetched');
    fireEvent.click(within(view).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog', { name: 'Effective instructions: Work' })).toBeNull();
    expect(screen.getByRole('dialog', { name: /Board settings/ })).toBeInTheDocument();
  });

  it('shows an empty state when nothing applies', async () => {
    await renderApp();
    const dialog = await openBoardSettings();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Preview effective instructions' }));
    const view = await screen.findByRole('dialog', { name: 'Effective instructions: Work' });
    expect(within(view).getByText(/No instructions apply/)).toBeInTheDocument();
    expect(within(view).queryByLabelText('Effective instructions')).toBeNull();
    expect(within(view).getByText('No repository takes part.')).toBeInTheDocument();
  });

  it('lists a source that failed with its error, and warns about the size in the preview', async () => {
    await renderApp((c, boardId) => {
      void c
        .boardSetInstructions({
          boardId,
          instructions: {
            text: 'y'.repeat(40_000),
            source: { url: 'https://x/unknown.git', ref: null, path: '' },
          },
          ignoreGlobalInstructions: false,
        })
        .then(() => c.instructionsPreview({ boardId, refresh: true }));
    });
    const dialog = await openBoardSettings();
    // The editor itself warns.
    expect(
      await within(dialog).findByText('over 32 KB: these instructions are sent with every request'),
    ).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Preview effective instructions' }));
    const view = await screen.findByRole('dialog', { name: 'Effective instructions: Work' });
    expect(within(view).getByText(/over 32 KB/)).toBeInTheDocument();
    expect(within(view).getByRole('list', { name: 'Sources' })).toHaveTextContent(
      'not available in the mock core',
    );
    expect(within(view).getByRole('list', { name: 'Sources' })).toHaveTextContent('default branch');
  });

  it('treats a path typed with outer slashes as the saved source: not dirty, Refresh enabled', async () => {
    await renderApp((c, boardId) => {
      void c.boardSetInstructions({
        boardId,
        instructions: { text: '', source: { url: RULES, ref: null, path: 'rules' } },
        ignoreGlobalInstructions: false,
      });
    });
    const dialog = await openBoardSettings();
    const section = within(within(dialog).getByRole('form', { name: 'Board instructions' }));
    const pathField = await section.findByLabelText('Path in the repository (a file or a folder)');
    fireEvent.change(pathField, { target: { value: '/rules/' } });
    expect(section.getByRole('button', { name: 'Save instructions' })).toBeDisabled();
    expect(section.getByRole('button', { name: 'Refresh' })).toBeEnabled();
  });

  it('keeps the refreshed preview when the initial one resolves after it', async () => {
    const core = await renderApp((c, boardId) => {
      void c.boardSetInstructions({
        boardId,
        instructions: { text: '', source: { url: RULES, ref: null, path: 'rules/backend.md' } },
        ignoreGlobalInstructions: false,
      });
    });
    const real = core.instructionsPreview.bind(core);
    const stale = await real({ boardId: null });
    let release: (p: typeof stale) => void = () => {};
    const slow = new Promise<typeof stale>((resolve) => {
      release = resolve;
    });
    let first = true;
    vi.spyOn(core, 'instructionsPreview').mockImplementation((req) => {
      if (first) {
        first = false;
        return slow;
      }
      return real(req);
    });
    const dialog = await openBoardSettings();
    const section = within(within(dialog).getByRole('form', { name: 'Board instructions' }));
    fireEvent.click(await section.findByRole('button', { name: 'Refresh' }));
    expect(await section.findByText('3b18e512dba7')).toBeInTheDocument();
    release({ ...stale, sources: [], text: 'STALE' });
    await Promise.resolve();
    await Promise.resolve();
    expect(section.getByText('3b18e512dba7')).toBeInTheDocument();
  });
});
