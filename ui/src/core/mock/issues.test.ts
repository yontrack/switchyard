import { describe, expect, it } from 'vitest';
import { MockCore, seedDemo } from '.';
import type { CoreError, CoreEventMap, IssueToImport } from '../types';
import { expandIssueTemplate, pushTemplate } from './github';

// GitHub issues imported as cards (commands.md section 4.12, issue #14).

const WEB = '/Users/demo/projects/shop-web';
const API = '/Users/demo/projects/shop-api';
const NOTES = '/Users/demo/projects/notes';
const DEFAULT_TEMPLATE = 'Work on issue #{{number}}: {{title}}';

async function rejection(promise: Promise<unknown>): Promise<CoreError> {
  try {
    await promise;
  } catch (error) {
    return error as CoreError;
  }
  throw new Error('expected a rejection');
}

function first<T>(list: readonly T[]): T {
  const item = list[0];
  if (item === undefined) throw new Error('empty list');
  return item;
}

/** A board "Work" (Todo, Doing) with shop-web (GitHub, primary), shop-api (GitHub) and notes (not GitHub). */
async function setup() {
  const core = new MockCore();
  core.seedGitHub(WEB, {
    repo: 'Demo/shop-web',
    labels: ['bug', 'UI', 'backend'],
    milestones: [
      { number: 7, title: '0.3' },
      { number: 9, title: '0.4' },
    ],
    issues: [
      { number: 1, title: 'Oldest', labels: ['bug'], milestone: 7, createdAt: 1_000 },
      { number: 2, title: 'Checkout crash', labels: ['bug', 'UI'], createdAt: 2_000 },
      { number: 3, title: 'Dark mode', labels: ['UI'], createdAt: 3_000 },
      { number: 4, title: 'A closed one', createdAt: 4_000, closed: true },
      { number: 5, title: 'A pull request', createdAt: 5_000, pullRequest: true },
      { number: 6, title: 'Checkout totals', labels: ['backend'], milestone: 9, createdAt: 6_000 },
    ],
  });
  core.seedGitHub(API, { repo: 'demo/shop-api', labels: [], issues: [] });
  const board = await core.boardCreate({
    name: 'Work',
    repositories: [{ path: WEB, primary: true }, { path: API }, { path: NOTES }],
  });
  const todo = await core.columnCreate({ boardId: board.id, name: 'Todo' });
  const doing = await core.columnCreate({ boardId: board.id, name: 'Doing' });
  const [web, api, notes] = board.repositories;
  if (!web || !api || !notes) throw new Error('repositories');
  return { core, board, todo, doing, web, api, notes };
}

const issue = (number: number, title = `Issue ${number}`): IssueToImport => ({
  number,
  title,
  url: `https://github.com/Demo/shop-web/issues/${number}`,
});

describe('github_repositories_list', () => {
  it('resolves every board repository, in board order, and reports one not on GitHub in its row', async () => {
    const { core, board, web, api, notes } = await setup();
    expect(await core.githubRepositoriesList({ boardId: board.id })).toEqual([
      { repositoryId: web.id, repo: 'Demo/shop-web', problem: null },
      { repositoryId: api.id, repo: 'demo/shop-api', problem: null },
      { repositoryId: notes.id, repo: null, problem: 'notGitHub' },
    ]);
    expect((await rejection(core.githubRepositoriesList({ boardId: 'nope' }))).code).toBe(
      'notFound',
    );
  });

  it.each(['ghNotFound', 'notAuthenticated'] as const)(
    'fails as a whole with githubUnavailable when gh is %s',
    async (problem) => {
      const { core, board, web } = await setup();
      core.setGitHubUnavailable(problem);
      for (const call of [
        core.githubRepositoriesList({ boardId: board.id }),
        core.githubLabelsList({ repositoryId: web.id }),
        core.githubIssuesList({ repositoryId: web.id }),
      ]) {
        const error = await rejection(call);
        expect(error.code).toBe('githubUnavailable');
        expect(error.details).toEqual({ kind: 'github', problem, stderrFirstLine: null });
      }
      core.setGitHubUnavailable(null);
      expect(await core.githubRepositoriesList({ boardId: board.id })).toHaveLength(3);
    },
  );
});

describe('github_milestones_list', () => {
  it("lists the repository's open milestones in GitHub's order", async () => {
    const { core, web, api } = await setup();
    expect(await core.githubMilestonesList({ repositoryId: web.id })).toEqual([
      { number: 7, title: '0.3' },
      { number: 9, title: '0.4' },
    ]);
    expect(await core.githubMilestonesList({ repositoryId: api.id })).toEqual([]);
    expect((await rejection(core.githubMilestonesList({ repositoryId: 'nope' }))).code).toBe(
      'notFound',
    );
  });
});

describe('github_labels_list', () => {
  it('lists the labels sorted case-insensitively', async () => {
    const { core, web } = await setup();
    expect(await core.githubLabelsList({ repositoryId: web.id })).toEqual(['backend', 'bug', 'UI']);
  });

  it('answers notFound for an unknown repository and githubUnavailable/notGitHub off GitHub', async () => {
    const { core, notes } = await setup();
    expect((await rejection(core.githubLabelsList({ repositoryId: 'nope' }))).code).toBe(
      'notFound',
    );
    const error = await rejection(core.githubLabelsList({ repositoryId: notes.id }));
    expect(error.code).toBe('githubUnavailable');
    expect(error.details).toMatchObject({ kind: 'github', problem: 'notGitHub' });
  });

  it('reports any other gh error as githubFailed with the first line of stderr', async () => {
    const { core, web } = await setup();
    core.setGitHubFailure('HTTP 502: Bad Gateway');
    for (const call of [
      core.githubLabelsList({ repositoryId: web.id }),
      core.githubIssuesList({ repositoryId: web.id }),
    ]) {
      const error = await rejection(call);
      expect(error.code).toBe('githubFailed');
      expect(error.details).toEqual({
        kind: 'github',
        problem: 'failed',
        stderrFirstLine: 'HTTP 502: Bad Gateway',
      });
    }
  });
});

describe('github_issues_list', () => {
  it('lists open issues only, never pull requests, newest first', async () => {
    const { core, web } = await setup();
    const page = await core.githubIssuesList({ repositoryId: web.id });
    expect(page.repo).toBe('Demo/shop-web');
    expect(page.issues.map((i) => i.number)).toEqual([6, 3, 2, 1]);
    expect(page.hasMore).toBe(false);
    expect(first(page.issues)).toEqual({
      number: 6,
      title: 'Checkout totals',
      url: 'https://github.com/Demo/shop-web/issues/6',
      labels: ['backend'],
      milestone: '0.4',
      createdAt: 6_000,
      onBoard: false,
    });
  });

  it('keeps the issues of one milestone, or those without one', async () => {
    const { core, web } = await setup();
    const listed = async (filter: { milestone?: number; noMilestone?: boolean }) =>
      (await core.githubIssuesList({ repositoryId: web.id, ...filter })).issues.map(
        (i) => i.number,
      );
    expect(await listed({ milestone: 7 })).toEqual([1]);
    expect(await listed({ milestone: 9 })).toEqual([6]);
    expect(await listed({ noMilestone: true })).toEqual([3, 2]);
    expect(await listed({ noMilestone: false })).toEqual([6, 3, 2, 1]);
    expect(
      (
        await rejection(
          core.githubIssuesList({ repositoryId: web.id, milestone: 7, noMilestone: true }),
        )
      ).code,
    ).toBe('invalidArgument');
    expect(
      (await rejection(core.githubIssuesList({ repositoryId: web.id, milestone: 0 }))).code,
    ).toBe('invalidArgument');
  });

  it('keeps the issues that carry all the selected labels', async () => {
    const { core, web } = await setup();
    const numbers = async (labels: string[]) =>
      (await core.githubIssuesList({ repositoryId: web.id, labels })).issues.map((i) => i.number);
    expect(await numbers(['bug'])).toEqual([2, 1]);
    expect(await numbers(['bug', 'UI'])).toEqual([2]);
    expect(await numbers(['bug', 'backend'])).toEqual([]);
  });

  it('searches titles, ignoring case, and ignores a blank search', async () => {
    const { core, web } = await setup();
    const numbers = async (search: string) =>
      (await core.githubIssuesList({ repositoryId: web.id, search })).issues.map((i) => i.number);
    expect(await numbers('checkout')).toEqual([6, 2]);
    expect(await numbers('   ')).toEqual([6, 3, 2, 1]);
  });

  it('returns at most `limit` issues and says when more match', async () => {
    const { core, web } = await setup();
    const page = await core.githubIssuesList({ repositoryId: web.id, limit: 3 });
    expect(page.issues.map((i) => i.number)).toEqual([6, 3, 2]);
    expect(page.hasMore).toBe(true);
    expect((await core.githubIssuesList({ repositoryId: web.id, limit: 4 })).hasMore).toBe(false);
    for (const limit of [0, 1001, 2.5]) {
      const error = await rejection(core.githubIssuesList({ repositoryId: web.id, limit }));
      expect(error.code, String(limit)).toBe('invalidArgument');
      expect(error.details).toMatchObject({ kind: 'validation', field: 'limit' });
    }
  });

  it('defaults to pages of 100', async () => {
    const core = new MockCore();
    core.seedGitHub(WEB, {
      repo: 'demo/big',
      labels: [],
      issues: Array.from({ length: 130 }, (_, i) => ({
        number: i + 1,
        title: `Issue ${i + 1}`,
        createdAt: i,
      })),
    });
    const board = await core.boardCreate({ name: 'Big', repositories: [{ path: WEB }] });
    const repositoryId = first(board.repositories).id;
    const page = await core.githubIssuesList({ repositoryId });
    expect(page.issues).toHaveLength(100);
    expect(page.hasMore).toBe(true);
    const more = await core.githubIssuesList({ repositoryId, limit: 200 });
    expect(more.issues).toHaveLength(130);
    expect(more.hasMore).toBe(false);
  });

  it('marks an issue on the board: case-insensitive repo, archived cards count, deleted cards free it', async () => {
    const { core, board, todo, web } = await setup();
    const onBoard = async () =>
      (await core.githubIssuesList({ repositoryId: web.id })).issues
        .filter((i) => i.onBoard)
        .map((i) => i.number);
    // Cards with an issue whose repo differs only in case.
    const [two, three] = (
      await core.issuesImport({
        boardId: board.id,
        columnId: todo.id,
        repositoryId: web.id,
        repo: 'demo/SHOP-WEB',
        issues: [issue(2), issue(3)],
        template: DEFAULT_TEMPLATE,
      })
    ).cards;
    if (!two || !three) throw new Error('cards');
    expect(await onBoard()).toEqual([3, 2]);
    await core.cardArchive({ cardId: two.id });
    expect(await onBoard()).toEqual([3, 2]);
    await core.cardDelete({ cardId: three.id, confirmed: false });
    expect(await onBoard()).toEqual([2]);
    // A card created by hand, even titled like an imported one, has no issue.
    await core.cardCreate({
      boardId: board.id,
      columnId: todo.id,
      title: '#6 Checkout totals',
      model: null,
      permissionMode: null,
    });
    expect(await onBoard()).toEqual([2]);
  });

  it('does not count a card of another board', async () => {
    const { core, web } = await setup();
    const other = await core.boardCreate({ name: 'Other', repositories: [{ path: WEB }] });
    const column = await core.columnCreate({ boardId: other.id, name: 'Todo' });
    await core.issuesImport({
      boardId: other.id,
      columnId: column.id,
      repositoryId: first(other.repositories).id,
      repo: 'Demo/shop-web',
      issues: [issue(6)],
      template: DEFAULT_TEMPLATE,
    });
    const page = await core.githubIssuesList({ repositoryId: web.id });
    expect(page.issues.some((i) => i.onBoard)).toBe(false);
  });
});

describe('issues_import_options', () => {
  it('starts with the default template and the first active column', async () => {
    const { core, board, todo } = await setup();
    expect(await core.issuesImportOptions({ boardId: board.id })).toEqual({
      templates: [DEFAULT_TEMPLATE],
      columnId: todo.id,
    });
    expect((await rejection(core.issuesImportOptions({ boardId: 'nope' }))).code).toBe('notFound');
  });

  it('remembers the last import column per board while it is active', async () => {
    const { core, board, todo, doing, web } = await setup();
    await core.issuesImport({
      boardId: board.id,
      columnId: doing.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(1)],
      template: DEFAULT_TEMPLATE,
    });
    expect((await core.issuesImportOptions({ boardId: board.id })).columnId).toBe(doing.id);
    const card = first((await core.boardGet({ boardId: board.id })).cards);
    await core.cardMove({ cardId: card.id, toBoardId: board.id, toColumnId: todo.id, toIndex: 0 });
    await core.columnArchive({ columnId: doing.id });
    expect((await core.issuesImportOptions({ boardId: board.id })).columnId).toBe(todo.id);
  });

  it('has no column for a board without active columns', async () => {
    const core = new MockCore();
    const board = await core.boardCreate({ name: 'Empty' });
    expect((await core.issuesImportOptions({ boardId: board.id })).columnId).toBeNull();
  });
});

describe('issues_import', () => {
  it('creates one draft card per issue at the bottom of the column, in request order', async () => {
    const { core, board, todo, web } = await setup();
    const existing = await core.cardCreate({
      boardId: board.id,
      columnId: todo.id,
      title: 'Already here',
      model: null,
      permissionMode: null,
    });
    const result = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(6, '  Checkout totals  '), issue(2, 'Checkout crash')],
      template: DEFAULT_TEMPLATE,
    });
    expect(result.skipped).toEqual([]);
    expect(result.cards.map((c) => [c.title, c.position, c.columnId])).toEqual([
      ['#6 Checkout totals', 1, todo.id],
      ['#2 Checkout crash', 2, todo.id],
    ]);
    const card = first(result.cards);
    expect(card.issue).toEqual({
      repo: 'Demo/shop-web',
      number: 6,
      url: 'https://github.com/Demo/shop-web/issues/6',
    });
    expect(card.status.state).toBe('draft');
    expect(card.branchName).toBe('sy/6-checkout-totals');
    const detail = await core.cardGet({ cardId: card.id });
    // The card title and {{title}} both use the trimmed issue title, as the core does.
    expect(detail.draftPrompt).toBe('Work on issue #6: Checkout totals');
    expect((await core.cardGet({ cardId: result.cards[1]?.id ?? '' })).draftPrompt).toBe(
      'Work on issue #2: Checkout crash',
    );
    expect(detail.usesBoardRepositories).toBe(true);
    expect(detail.directories.map((d) => d.boardRepositoryId)).toEqual([web.id]);
    expect(detail.color).toBeNull();
    expect(detail.tagIds).toEqual([]);
    expect((await core.cardGet({ cardId: existing.id })).issue).toBeNull();
  });

  it('checks only the repository the issues come from, not the board primary', async () => {
    const { core, board, todo, api } = await setup();
    const result = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: api.id,
      repo: 'demo/shop-api',
      issues: [{ number: 9, title: 'API issue', url: 'https://github.com/demo/shop-api/issues/9' }],
      template: DEFAULT_TEMPLATE,
    });
    const detail = await core.cardGet({ cardId: first(result.cards).id });
    expect(detail.directories.map((d) => d.path)).toEqual([API]);
  });

  it('expands every placeholder once, everywhere, and leaves the unknown ones', async () => {
    const { core, board, todo, web } = await setup();
    const result = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(7, 'Fix {{url}} in {{body}}')],
      template: '{{repo}}#{{number}} {{title}} {{url}} {{body}} {{number}}',
    });
    const detail = await core.cardGet({ cardId: first(result.cards).id });
    expect(detail.draftPrompt).toBe(
      'Demo/shop-web#7 Fix {{url}} in {{body}} https://github.com/Demo/shop-web/issues/7 {{body}} 7',
    );
    expect(detail.title).toBe('#7 Fix {{url}} in {{body}}');
  });

  it('skips the issues already on the board, archived included, and still creates the others', async () => {
    const { core, board, todo, web } = await setup();
    const req = (numbers: number[]) => ({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: numbers.map((n) => issue(n)),
      template: DEFAULT_TEMPLATE,
    });
    const firstRun = await core.issuesImport(req([1, 2]));
    await core.cardArchive({ cardId: first(firstRun.cards).id });
    const again = await core.issuesImport(req([3, 1, 2, 3]));
    expect(again.cards.map((c) => c.title)).toEqual(['#3 Issue 3']);
    expect(again.skipped).toEqual([1, 2, 3]);
    const none = await core.issuesImport(req([1]));
    expect(none).toEqual({ cards: [], skipped: [1] });
  });

  it('uses the default agent, model and permission mode, with Claude Code for a Generic default', async () => {
    const { core, board, todo, web } = await setup();
    await core.settingsUpdate({
      patch: { defaultAgent: 'generic', defaultModel: 'opus', defaultPermissionMode: 'plan' },
    });
    const result = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(1)],
      template: DEFAULT_TEMPLATE,
    });
    const detail = await core.cardGet({ cardId: first(result.cards).id });
    expect(detail.agent).toBe('claudeCode');
    expect(detail.model).toBe('opus');
    expect(detail.permissionMode).toBe('plan');
    expect(detail.genericCommand).toBeNull();
  });

  it('keeps the default template once it is used', async () => {
    const { core, board, todo, web } = await setup();
    const run = (template: string, n: number) =>
      core.issuesImport({
        boardId: board.id,
        columnId: todo.id,
        repositoryId: web.id,
        repo: 'Demo/shop-web',
        issues: [issue(n)],
        template,
      });
    await run(DEFAULT_TEMPLATE, 1);
    await run('Other', 2);
    expect((await core.issuesImportOptions({ boardId: board.id })).templates).toEqual([
      'Other',
      DEFAULT_TEMPLATE,
    ]);
  });

  it('records the template in a global history: distinct, most recent first, at most 20', async () => {
    const { core, board, todo, web } = await setup();
    const other = await core.boardCreate({ name: 'Other' });
    await core.columnCreate({ boardId: other.id, name: 'Todo' });
    const run = (template: string, n: number) =>
      core.issuesImport({
        boardId: board.id,
        columnId: todo.id,
        repositoryId: web.id,
        repo: 'Demo/shop-web',
        issues: [issue(n)],
        template,
      });
    expect((await core.issuesImportOptions({ boardId: board.id })).templates).toEqual([
      DEFAULT_TEMPLATE,
    ]);
    await run('A {{number}}', 1);
    expect((await core.issuesImportOptions({ boardId: board.id })).templates).toEqual([
      'A {{number}}',
    ]);
    await run('B {{number}}', 2);
    await run('A {{number}}', 3);
    // The default is offered only while the history is empty, never kept in it.
    expect((await core.issuesImportOptions({ boardId: other.id })).templates).toEqual([
      'A {{number}}',
      'B {{number}}',
    ]);
    // Recorded even when every issue was skipped.
    await run('C', 3);
    expect((await core.issuesImportOptions({ boardId: board.id })).templates[0]).toBe('C');
    for (let i = 0; i < 25; i += 1) await run(`T${i}`, 100 + i);
    const templates = (await core.issuesImportOptions({ boardId: board.id })).templates;
    expect(templates).toHaveLength(20);
    expect(templates[0]).toBe('T24');
  });

  it('announces the created cards and the board in one sy:data-changed', async () => {
    const { core, board, todo, web } = await setup();
    const events: CoreEventMap['sy:data-changed'][] = [];
    await core.on('sy:data-changed', (e) => events.push(e));
    const result = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(1), issue(2)],
      template: DEFAULT_TEMPLATE,
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(events).toHaveLength(1);
    expect(first(events).changes).toEqual([
      { entity: 'card', ids: result.cards.map((c) => c.id), op: 'upsert' },
      { entity: 'board', ids: [board.id], op: 'upsert' },
    ]);
    events.length = 0;
    await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(1)],
      template: DEFAULT_TEMPLATE,
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(events.map((e) => e.changes)).toEqual([
      [{ entity: 'board', ids: [board.id], op: 'upsert' }],
    ]);
  });

  it('validates the request before creating anything', async () => {
    const { core, board, todo, web } = await setup();
    const other = await core.boardCreate({ name: 'Other', repositories: [{ path: API }] });
    const otherColumn = await core.columnCreate({ boardId: other.id, name: 'X' });
    const archived = await core.columnCreate({ boardId: board.id, name: 'Old' });
    await core.columnArchive({ columnId: archived.id });
    const base = {
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(1)],
      template: DEFAULT_TEMPLATE,
    };
    const cases: [Partial<typeof base>, string, string | null][] = [
      [{ boardId: 'nope' }, 'notFound', null],
      [{ columnId: 'nope' }, 'notFound', null],
      [{ repositoryId: first(other.repositories).id }, 'notFound', null],
      [{ columnId: otherColumn.id }, 'invalidArgument', 'columnId'],
      [{ columnId: archived.id }, 'invalidArgument', 'columnId'],
      [{ issues: [] }, 'invalidArgument', 'issues'],
      [
        { issues: Array.from({ length: 101 }, (_, i) => issue(i + 1)) },
        'invalidArgument',
        'issues',
      ],
      [{ repo: 'not a repo' }, 'invalidArgument', 'repo'],
      [{ issues: [issue(0)] }, 'invalidArgument', 'issues'],
      [{ issues: [{ ...issue(1), url: 'http://x' }] }, 'invalidArgument', 'issues'],
      [{ issues: [issue(1, '   ')] }, 'invalidArgument', 'issues'],
      [{ template: '  ' }, 'invalidArgument', 'template'],
      [{ template: 'x'.repeat(10_001) }, 'invalidArgument', 'template'],
    ];
    for (const [patch, code, field] of cases) {
      const error = await rejection(core.issuesImport({ ...base, ...patch }));
      expect(error.code, JSON.stringify(patch).slice(0, 80)).toBe(code);
      if (field) expect(error.details).toMatchObject({ kind: 'validation', field });
    }
    expect((await core.boardGet({ boardId: board.id })).cards).toEqual([]);
    expect((await core.issuesImportOptions({ boardId: board.id })).templates).toEqual([
      DEFAULT_TEMPLATE,
    ]);
    // 100 issues is the limit, not over it.
    const hundred = await core.issuesImport({
      ...base,
      issues: Array.from({ length: 100 }, (_, i) => issue(i + 1)),
    });
    expect(hundred.cards).toHaveLength(100);
  });
});

describe('card_issue_open and card_move (commands.md 4.12, 4.4)', () => {
  it('opens the issue URL of an imported card, and refuses a card without an issue', async () => {
    const { core, board, todo, web } = await setup();
    const { cards } = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(2)],
      template: DEFAULT_TEMPLATE,
    });
    await core.cardIssueOpen({ cardId: first(cards).id });
    expect(core.openedUrls).toEqual(['https://github.com/Demo/shop-web/issues/2']);
    const plain = await core.cardCreate({
      boardId: board.id,
      columnId: todo.id,
      title: 'By hand',
      model: null,
      permissionMode: null,
    });
    expect((await rejection(core.cardIssueOpen({ cardId: plain.id }))).code).toBe('invalidState');
    expect((await rejection(core.cardIssueOpen({ cardId: 'nope' }))).code).toBe('notFound');
    expect(core.openedUrls).toHaveLength(1);
  });

  it('keeps the issue when the title changes', async () => {
    const { core, board, todo, web } = await setup();
    const { cards } = await core.issuesImport({
      boardId: board.id,
      columnId: todo.id,
      repositoryId: web.id,
      repo: 'Demo/shop-web',
      issues: [issue(2)],
      template: DEFAULT_TEMPLATE,
    });
    const updated = await core.cardUpdate({
      cardId: first(cards).id,
      patch: { title: 'Renamed' },
    });
    expect(updated.issue?.number).toBe(2);
  });

  it('refuses to move a card to a board that already has its issue, archived included', async () => {
    const { core, board, todo, web } = await setup();
    const other = await core.boardCreate({ name: 'Other', repositories: [{ path: WEB }] });
    const column = await core.columnCreate({ boardId: other.id, name: 'Todo' });
    const req = (boardId: string, columnId: string, repositoryId: string) => ({
      boardId,
      columnId,
      repositoryId,
      repo: 'Demo/shop-web',
      issues: [issue(2), issue(3)],
      template: DEFAULT_TEMPLATE,
    });
    const here = await core.issuesImport(req(board.id, todo.id, web.id));
    const there = await core.issuesImport(req(other.id, column.id, first(other.repositories).id));
    await core.cardArchive({ cardId: first(there.cards).id });
    const error = await rejection(
      core.cardMove({
        cardId: first(here.cards).id,
        toBoardId: other.id,
        toColumnId: column.id,
        toIndex: 0,
      }),
    );
    expect(error.code).toBe('invalidArgument');
    expect(error.details).toEqual({
      kind: 'validation',
      field: 'toBoardId',
      reason: 'issueAlreadyOnBoard',
    });
    expect((await core.cardGet({ cardId: first(here.cards).id })).boardId).toBe(board.id);
    // Within its own board the card moves freely; once the other copy is deleted it may go there.
    await core.cardMove({
      cardId: first(here.cards).id,
      toBoardId: board.id,
      toColumnId: todo.id,
      toIndex: 1,
    });
    await core.cardDelete({ cardId: first(there.cards).id, confirmed: false });
    const moved = await core.cardMove({
      cardId: first(here.cards).id,
      toBoardId: other.id,
      toColumnId: column.id,
      toIndex: 0,
    });
    expect(moved.boardId).toBe(other.id);
  });
});

describe('the pure template rules', () => {
  it('expands in one pass', () => {
    expect(
      expandIssueTemplate('{{title}}/{{title}}', { number: 1, title: '{{number}}', url: 'u' }, 'r'),
    ).toBe('{{number}}/{{number}}');
  });

  it('dedupes and caps the history', () => {
    expect(pushTemplate(['a', 'b', 'c'], 'b')).toEqual(['b', 'a', 'c']);
    expect(
      pushTemplate(
        Array.from({ length: 20 }, (_, i) => `t${i}`),
        'new',
      ),
    ).toHaveLength(20);
  });
});

describe('the demo seed', () => {
  it('has GitHub data, a repository off GitHub and an imported card', async () => {
    const core = new MockCore({ seed: seedDemo });
    const platform = first(await core.boardsList({}));
    const repos = await core.githubRepositoriesList({ boardId: platform.id });
    expect(repos.some((r) => r.repo === null && r.problem === 'notGitHub')).toBe(true);
    const github = repos.filter((r) => r.repo !== null);
    expect(github.length).toBeGreaterThan(0);
    const cards = (await core.boardGet({ boardId: platform.id })).cards;
    const imported = cards.find((c) => c.issue !== null);
    expect(imported?.title).toMatch(/^#\d+ /);
    const pages = await Promise.all(
      github.map((r) => core.githubIssuesList({ repositoryId: r.repositoryId })),
    );
    expect(pages.some((p) => p.issues.some((i) => i.onBoard))).toBe(true);
    expect(pages.some((p) => p.hasMore)).toBe(true);
  });
});
