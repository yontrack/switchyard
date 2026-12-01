import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { makeError } from './core/api';
import { MockCore } from './core/mock';
import type { MockGitHubIssue } from './core/mock/github';

// Issue #14: GitHub issues imported as cards (commands.md section 4.12).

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

const WEB = '/Users/demo/projects/shop-web';
const API = '/Users/demo/projects/shop-api';
const NOTES = '/Users/demo/projects/notes';
const DEFAULT_TEMPLATE = 'Work on issue #{{number}}: {{title}}';

const WEB_ISSUES: MockGitHubIssue[] = [
  { number: 1, title: 'Oldest issue', labels: ['bug'], createdAt: 1_000 },
  { number: 2, title: 'Checkout crash', labels: ['bug', 'ui'], milestone: 7, createdAt: 2_000 },
  { number: 3, title: 'Dark mode', labels: ['ui'], milestone: 7, createdAt: 3_000 },
  { number: 4, title: 'Checkout totals', labels: ['backend'], milestone: 9, createdAt: 4_000 },
];
const WEB_MILESTONES = [
  { number: 7, title: '0.3' },
  { number: 9, title: '0.4' },
];

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

interface Seeded {
  boardId: string;
  columnIds: string[];
  repoIds: string[];
}

interface Options {
  columns?: string[];
  repos?: string[];
  webIssues?: MockGitHubIssue[];
  seed?: (core: MockCore, seeded: Seeded) => void;
}

/**
 * One board "Work". By default: columns Todo and Doing; repositories shop-web (primary, on GitHub
 * as demo/shop-web), shop-api (on GitHub as demo/shop-api) and notes (not on GitHub).
 */
async function renderBoard(options: Options = {}) {
  const columns = options.columns ?? ['Todo', 'Doing'];
  const repos = options.repos ?? [WEB, API, NOTES];
  const core = new MockCore({
    stepMs: 1_000_000,
    seed: (c) => {
      c.seedGitHub(WEB, {
        repo: 'demo/shop-web',
        labels: ['backend', 'bug', 'ui'],
        milestones: WEB_MILESTONES,
        issues: options.webIssues ?? WEB_ISSUES,
      });
      c.seedGitHub(API, {
        repo: 'demo/shop-api',
        labels: [],
        issues: [{ number: 50, title: 'API issue', createdAt: 9_000 }],
      });
      const { board, columns: cols } = c.seedBoard('Work', columns);
      const repoIds = repos.map(
        (path, i) => c.seedRepository(board.id, { path, primary: i === 0 }).id,
      );
      options.seed?.(c, { boardId: board.id, columnIds: cols.map((col) => col.id), repoIds });
    },
  });
  render(<App core={core} />);
  await screen.findByRole('main', { name: 'Board Work' });
  const firstColumn = columns[0];
  if (firstColumn !== undefined)
    await screen.findByRole('region', { name: `Column ${firstColumn}` });
  return core;
}

function importButton(): HTMLElement {
  return screen.getByRole('button', { name: 'Import issues' });
}

async function openImport(): Promise<HTMLElement> {
  fireEvent.click(importButton());
  const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
  await within(dialog).findByRole('list', { name: 'Issues' });
  return dialog;
}

/** The checkbox of an issue row, by its visible "#N title". */
function issueBox(dialog: HTMLElement, number: number): HTMLInputElement {
  return within(dialog).getByRole('checkbox', {
    name: new RegExp(`^#${number} `),
  }) as HTMLInputElement;
}

function issueNumbers(dialog: HTMLElement): number[] {
  const list = within(dialog).getByRole('list', { name: 'Issues' });
  return within(list)
    .queryAllByRole('listitem')
    .map((row) => Number(row.dataset.number));
}

/** Imports through the core, as another dialog or a stale list would. */
async function importBehind(core: MockCore, numbers: number[], columnIndex = 0) {
  const board = first(await core.boardsList({}));
  const view = await core.boardGet({ boardId: board.id });
  const repo = first(board.repositories);
  return core.issuesImport({
    boardId: board.id,
    columnId: view.columns[columnIndex]?.id ?? '',
    repositoryId: repo.id,
    repo: 'demo/shop-web',
    issues: numbers.map((n) => ({
      number: n,
      title: WEB_ISSUES.find((i) => i.number === n)?.title ?? `Issue ${n}`,
      url: `https://github.com/demo/shop-web/issues/${n}`,
    })),
    template: DEFAULT_TEMPLATE,
  });
}

describe('Import issues button', () => {
  it('is disabled, with the reason, on a board without repositories', async () => {
    await renderBoard({ repos: [] });
    const button = importButton();
    expect(button).toHaveAttribute('aria-disabled', 'true');
    await waitFor(() =>
      expect(button).toHaveAccessibleDescription(
        'Add a repository in Board settings to import issues.',
      ),
    );
    fireEvent.click(button);
    expect(screen.queryByRole('dialog', { name: 'Import issues' })).toBeNull();
  });

  it('is disabled, with the reason, on a board without columns', async () => {
    await renderBoard({ columns: [] });
    const button = importButton();
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(button).toHaveAccessibleDescription('Add a column to import issues.');
    fireEvent.click(button);
    expect(screen.queryByRole('dialog', { name: 'Import issues' })).toBeNull();
  });

  it('is enabled on a board with a column and a repository', async () => {
    await renderBoard();
    expect(importButton()).not.toHaveAttribute('aria-disabled', 'true');
  });
});

describe('Import issues dialog', () => {
  it('imports the checked issues into the chosen column and reports it', async () => {
    const core = await renderBoard();
    const dialog = await openImport();
    const repository = within(dialog).getByLabelText('Repository') as HTMLSelectElement;
    expect(repository.selectedOptions[0]?.textContent).toBe('shop-web (demo/shop-web)');
    expect(issueNumbers(dialog)).toEqual([4, 3, 2, 1]);
    const row = issueBox(dialog, 2).closest('li') as HTMLElement;
    expect(row).toHaveTextContent('bug');
    expect(row).toHaveTextContent('ui');
    expect((within(dialog).getByLabelText('Column') as HTMLSelectElement).value).toBe(
      (await core.boardGet({ boardId: first(await core.boardsList({})).id })).columns[0]?.id,
    );
    expect((within(dialog).getByLabelText('Prompt template') as HTMLTextAreaElement).value).toBe(
      DEFAULT_TEMPLATE,
    );
    const submit = within(dialog).getByRole('button', { name: /^Import \d+ issues?$|^Import$/ });
    expect(submit).toBeDisabled();
    fireEvent.click(issueBox(dialog, 4));
    fireEvent.click(issueBox(dialog, 2));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Import 2 issues' }));
    await waitFor(() => expect(within(dialog).getByRole('status')).toHaveTextContent('2 imported'));
    expect(within(dialog).getByRole('status')).not.toHaveTextContent('already');
    // The new cards are on the board, in the list order, with their chip.
    const todo = await screen.findByRole('region', { name: 'Column Todo' });
    await within(todo).findByText('#4 Checkout totals');
    expect(within(todo).getByText('#2 Checkout crash')).toBeInTheDocument();
    expect(
      within(todo).getByRole('button', { name: 'Issue demo/shop-web#4, open on GitHub' }),
    ).toBeInTheDocument();
    // The dialog stays open and the imported issues are no longer listed.
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([3, 1]));
    expect(dialog).toHaveTextContent('2 open issues · 2 already on this board, not listed');
    expect(within(dialog).getByRole('button', { name: 'Import' })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Import issues' })).toBeNull());
  });

  it('does not list an issue already on the board, and says how many are left out', async () => {
    const core = await renderBoard({
      seed: (c, s) => {
        c.seedCard({
          boardId: s.boardId,
          columnId: first(s.columnIds),
          title: '#3 Dark mode',
          repositoryIds: [first(s.repoIds)],
          issue: {
            repo: 'DEMO/shop-web',
            number: 3,
            url: 'https://github.com/demo/shop-web/issues/3',
          },
        });
      },
    });
    void core;
    const dialog = await openImport();
    expect(issueNumbers(dialog)).toEqual([4, 2, 1]);
    expect(dialog).toHaveTextContent('3 open issues · 1 already on this board, not listed');
    // Select all never reaches it.
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Select all' }));
    expect(within(dialog).getByRole('button', { name: 'Import 3 issues' })).toBeEnabled();
  });

  it('says so when every matching issue is already on the board', async () => {
    await renderBoard({
      seed: (c, s) => {
        for (const number of [1, 2, 3, 4])
          c.seedCard({
            boardId: s.boardId,
            columnId: first(s.columnIds),
            title: `#${number}`,
            repositoryIds: [first(s.repoIds)],
            issue: {
              repo: 'demo/shop-web',
              number,
              url: `https://github.com/demo/shop-web/issues/${number}`,
            },
          });
      },
    });
    const dialog = await openImport();
    expect(issueNumbers(dialog)).toEqual([]);
    expect(dialog).toHaveTextContent('Every matching issue is already on this board.');
    expect(within(dialog).getByRole('checkbox', { name: 'Select all' })).toBeDisabled();
  });

  it('selects and clears every listed issue with Select all', async () => {
    await renderBoard();
    const dialog = await openImport();
    const all = within(dialog).getByRole('checkbox', { name: 'Select all' }) as HTMLInputElement;
    expect(all.checked).toBe(false);
    fireEvent.click(issueBox(dialog, 3));
    expect(all.indeterminate).toBe(true);
    expect(dialog).toHaveTextContent('4 open issues · 1 chosen');
    fireEvent.click(all);
    expect(all.checked).toBe(true);
    expect(all.indeterminate).toBe(false);
    expect([1, 2, 3, 4].every((n) => issueBox(dialog, n).checked)).toBe(true);
    expect(within(dialog).getByRole('button', { name: 'Import 4 issues' })).toBeEnabled();
    fireEvent.click(all);
    expect([1, 2, 3, 4].some((n) => issueBox(dialog, n).checked)).toBe(false);
    expect(within(dialog).getByRole('button', { name: 'Import' })).toBeDisabled();
    // With a filter, only the issues shown are selected.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Labels' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'bug' }));
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([2, 1]));
    fireEvent.click(all);
    expect(within(dialog).getByRole('button', { name: 'Import 2 issues' })).toBeEnabled();
  });

  it("filters by milestone, or by no milestone, and shows each issue's milestone", async () => {
    await renderBoard();
    const dialog = await openImport();
    const milestone = within(dialog).getByLabelText('Milestone') as HTMLSelectElement;
    await waitFor(() =>
      expect([...milestone.options].map((o) => o.textContent)).toEqual([
        'Any milestone',
        'No milestone',
        '0.3',
        '0.4',
      ]),
    );
    expect(issueBox(dialog, 4).closest('li')).toHaveTextContent('Milestone 0.4');
    fireEvent.change(milestone, { target: { value: '7' } });
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([3, 2]));
    fireEvent.change(milestone, { target: { value: 'none' } });
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([1]));
    expect(issueBox(dialog, 1).closest('li')).not.toHaveTextContent('Milestone');
    // Another repository starts again from any milestone.
    fireEvent.change(within(dialog).getByLabelText('Repository'), {
      target: {
        value: [...(within(dialog).getByLabelText('Repository') as HTMLSelectElement).options].find(
          (o) => o.textContent?.includes('demo/shop-api'),
        )?.value,
      },
    });
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([50]));
    expect(milestone.value).toBe('');
  });

  it('reports the issues the core skipped because they were imported meanwhile', async () => {
    const core = await renderBoard();
    const dialog = await openImport();
    fireEvent.click(issueBox(dialog, 1));
    fireEvent.click(issueBox(dialog, 3));
    await importBehind(core, [3]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Import 2 issues' }));
    await waitFor(() =>
      expect(within(dialog).getByRole('status')).toHaveTextContent(
        '1 imported, 1 already on this board',
      ),
    );
  });

  it('shows how to fix gh instead of the list when gh is not logged in', async () => {
    const core = await renderBoard();
    core.setGitHubUnavailable('notAuthenticated');
    fireEvent.click(importButton());
    const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('gh auth login');
    expect(within(dialog).queryByRole('list', { name: 'Issues' })).toBeNull();
    // Fixed in a terminal, then tried again.
    core.setGitHubUnavailable(null);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('list', { name: 'Issues' })).toBeInTheDocument();
  });

  it('reports an issue list that fails with notGitHub after the repositories resolved, with a retry', async () => {
    const core = await renderBoard();
    const real = core.githubIssuesList.bind(core);
    const spy = vi.spyOn(core, 'githubIssuesList').mockRejectedValue(
      makeError('githubUnavailable', 'not on GitHub', {
        kind: 'github',
        problem: 'notGitHub',
        stderrFirstLine: 'no git remotes found',
      }),
    );
    fireEvent.click(importButton());
    const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'This repository is not on GitHub.',
    );
    expect(within(dialog).queryByText('Loading issues…')).toBeNull();
    // Fixed meanwhile, then tried again.
    spy.mockImplementation(real);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('list', { name: 'Issues' })).toBeInTheDocument();
    expect(within(dialog).queryByRole('alert')).toBeNull();
  });

  it('reports an issue list that gh fails to give, with a retry', async () => {
    const core = await renderBoard();
    core.setGitHubFailure('HTTP 502: Bad Gateway');
    fireEvent.click(importButton());
    const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('HTTP 502: Bad Gateway');
    expect(within(dialog).queryByText('Loading issues…')).toBeNull();
    core.setGitHubFailure(null);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('list', { name: 'Issues' })).toBeInTheDocument();
  });

  it('offers a retry when the dialog cannot load at all', async () => {
    const core = await renderBoard();
    const real = core.issuesImportOptions.bind(core);
    const spy = vi
      .spyOn(core, 'issuesImportOptions')
      .mockRejectedValue(makeError('storage', 'disk full'));
    fireEvent.click(importButton());
    const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('could not be saved');
    spy.mockImplementation(real);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('list', { name: 'Issues' })).toBeInTheDocument();
  });

  it('tells the user to install the GitHub CLI when gh is missing', async () => {
    const core = await renderBoard();
    core.setGitHubUnavailable('ghNotFound');
    fireEvent.click(importButton());
    const dialog = await screen.findByRole('dialog', { name: 'Import issues' });
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('Install the GitHub CLI');
    expect(alert).toHaveTextContent('gh auth login');
  });

  it('disables a repository that is not on GitHub, with the reason', async () => {
    await renderBoard();
    const dialog = await openImport();
    const notes = within(dialog).getByRole('option', { name: /^notes/ }) as HTMLOptionElement;
    expect(notes.disabled).toBe(true);
    expect(notes.textContent).toBe('notes (not on GitHub)');
  });

  it('switches to another repository and lists its issues', async () => {
    await renderBoard();
    const dialog = await openImport();
    const select = within(dialog).getByLabelText('Repository');
    const api = within(dialog).getByRole('option', { name: /^shop-api/ }) as HTMLOptionElement;
    fireEvent.change(select, { target: { value: api.value } });
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([50]));
  });

  it('defaults to the first repository on GitHub when the primary is not on it', async () => {
    await renderBoard({ repos: [NOTES, API] });
    const dialog = await openImport();
    const repository = within(dialog).getByLabelText('Repository') as HTMLSelectElement;
    expect(repository.selectedOptions[0]?.textContent).toBe('shop-api (demo/shop-api)');
    expect(issueNumbers(dialog)).toEqual([50]);
  });

  it('filters by labels (all of them) and by a debounced title search', async () => {
    await renderBoard();
    const dialog = await openImport();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Labels' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'bug' }));
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([2, 1]));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'ui' }));
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([2]));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'bug' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'ui' }));
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([4, 3, 2, 1]));
    fireEvent.change(within(dialog).getByLabelText('Search titles'), {
      target: { value: 'checkout' },
    });
    await waitFor(() => expect(issueNumbers(dialog)).toEqual([4, 2]));
  });

  it('loads 100 more issues with Load more', async () => {
    await renderBoard({
      webIssues: Array.from({ length: 130 }, (_, i) => ({
        number: i + 1,
        title: `Issue ${i + 1}`,
        createdAt: i,
      })),
    });
    const dialog = await openImport();
    expect(issueNumbers(dialog)).toHaveLength(100);
    fireEvent.click(issueBox(dialog, 130));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Load more' }));
    await waitFor(() => expect(issueNumbers(dialog)).toHaveLength(130));
    expect(within(dialog).queryByRole('button', { name: 'Load more' })).toBeNull();
    // The selection survives the reload.
    expect(issueBox(dialog, 130).checked).toBe(true);
  });

  it('prefills the most recent template, offers the history and imports with the chosen one', async () => {
    const core = await renderBoard({
      seed: (c, s) => {
        void c;
        void s;
      },
    });
    await importBehind(core, [1]);
    const board = first(await core.boardsList({}));
    const view = await core.boardGet({ boardId: board.id });
    await core.issuesImport({
      boardId: board.id,
      columnId: first(view.columns).id,
      repositoryId: first(board.repositories).id,
      repo: 'demo/shop-web',
      issues: [{ number: 1, title: 'x', url: 'https://github.com/demo/shop-web/issues/1' }],
      template: 'Fix {{repo}}#{{number}}, see {{url}}',
    });
    const dialog = await openImport();
    const template = within(dialog).getByLabelText('Prompt template') as HTMLTextAreaElement;
    expect(template.value).toBe('Fix {{repo}}#{{number}}, see {{url}}');
    expect(
      within(dialog).getByText(/\{\{number\}\}, \{\{title\}\}, \{\{url\}\}, \{\{repo\}\}/),
    ).toBeInTheDocument();
    const history = within(dialog).getByLabelText('Recent templates') as HTMLSelectElement;
    expect([...history.options].map((o) => o.textContent)).toEqual([
      'Choose a recent template',
      'Fix {{repo}}#{{number}}, see {{url}}',
      DEFAULT_TEMPLATE,
    ]);
    fireEvent.change(history, { target: { value: DEFAULT_TEMPLATE } });
    expect(template.value).toBe(DEFAULT_TEMPLATE);
    fireEvent.change(template, { target: { value: 'Look at {{url}}' } });
    fireEvent.click(issueBox(dialog, 2));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Import 1 issue' }));
    await waitFor(() => expect(within(dialog).getByRole('status')).toHaveTextContent('1 imported'));
    const cards = (await core.boardGet({ boardId: board.id })).cards;
    const imported = cards.find((c) => c.title === '#2 Checkout crash');
    expect((await core.cardGet({ cardId: imported?.id ?? '' })).draftPrompt).toBe(
      'Look at https://github.com/demo/shop-web/issues/2',
    );
    expect((await core.issuesImportOptions({ boardId: board.id })).templates[0]).toBe(
      'Look at {{url}}',
    );
  });

  it('defaults the column to the last one used for an import on this board', async () => {
    const core = await renderBoard();
    await importBehind(core, [1], 1);
    const dialog = await openImport();
    const column = within(dialog).getByLabelText('Column') as HTMLSelectElement;
    expect(column.selectedOptions[0]?.textContent).toBe('Doing');
  });
});

describe('the issue on an imported card', () => {
  async function renderImported() {
    return renderBoard({
      seed: (c, s) => {
        c.seedCard({
          boardId: s.boardId,
          columnId: first(s.columnIds),
          title: '#3 Dark mode',
          draftPrompt: 'Work on issue #3: Dark mode',
          repositoryIds: [first(s.repoIds)],
          issue: {
            repo: 'demo/shop-web',
            number: 3,
            url: 'https://github.com/demo/shop-web/issues/3',
          },
        });
      },
    });
  }

  it('opens the issue from the card face without opening the card', async () => {
    const core = await renderImported();
    const chip = await screen.findByRole('button', {
      name: 'Issue demo/shop-web#3, open on GitHub',
    });
    expect(chip).toHaveTextContent('demo/shop-web#3');
    fireEvent.click(chip);
    await waitFor(() =>
      expect(core.openedUrls).toEqual(['https://github.com/demo/shop-web/issues/3']),
    );
    expect(screen.queryByRole('complementary', { name: 'Card #3 Dark mode' })).toBeNull();
  });

  it('keeps the chip out of the draggable card, which still opens on click', async () => {
    await renderImported();
    const chip = await screen.findByRole('button', {
      name: 'Issue demo/shop-web#3, open on GitHub',
    });
    // No interactive ancestor: VoiceOver reaches the chip on its own.
    expect(
      chip.parentElement?.closest(
        'button, [role="button"], a[href], [tabindex]:not([tabindex="-1"])',
      ),
    ).toBeNull();
    const card = screen.getByRole('button', { name: /^#3 Dark mode, / });
    expect(card).toHaveAttribute('data-card-id');
    expect(card.contains(chip)).toBe(false);
    // The card's own copy of the chip only keeps its room, hidden from assistive technology.
    expect(within(card).queryByRole('button')).toBeNull();
    expect(card.querySelector('.card__issue')).toHaveAttribute('aria-hidden', 'true');
    // Both live in one plain wrapper, so the chip sits within the card's area.
    expect(card.parentElement).toBe(chip.closest('.card-cell'));
    expect(card.parentElement).not.toHaveAttribute('role');
    expect(card.parentElement).not.toHaveAttribute('tabindex');
    fireEvent.click(card);
    expect(
      await screen.findByRole('complementary', { name: 'Card #3 Dark mode' }),
    ).toBeInTheDocument();
  });

  it('shows the chip and the line added at start in the drawer', async () => {
    const core = await renderImported();
    fireEvent.click(await screen.findByText('#3 Dark mode'));
    const drawer = await screen.findByRole('complementary', { name: 'Card #3 Dark mode' });
    const chip = await within(drawer).findByRole('button', {
      name: 'Issue demo/shop-web#3, open on GitHub',
    });
    const line = await within(drawer).findByRole('note', { name: 'Added at start' });
    expect(line).toHaveTextContent(
      'Issue: demo/shop-web#3 — https://github.com/demo/shop-web/issues/3',
    );
    expect(line).toHaveTextContent('sent before the prompt when the session starts');
    fireEvent.click(chip);
    await waitFor(() => expect(core.openedUrls).toHaveLength(1));
  });

  it('has no chip and no added line on a card created by hand', async () => {
    await renderBoard({
      seed: (c, s) => {
        c.seedCard({
          boardId: s.boardId,
          columnId: first(s.columnIds),
          title: '#7 Looks imported',
          repositoryIds: [first(s.repoIds)],
        });
      },
    });
    fireEvent.click(await screen.findByText('#7 Looks imported'));
    await screen.findByText('Draft prompt');
    expect(screen.queryByRole('button', { name: /open on GitHub/ })).toBeNull();
    expect(screen.queryByRole('note', { name: 'Added at start' })).toBeNull();
  });
});
