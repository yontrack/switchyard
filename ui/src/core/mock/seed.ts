import type { MockCore } from './core';

/** The boards of the approved mockup (docs/design/layout-a.png), plus two small boards. */
export function seedDemo(core: MockCore): void {
  const backend = core.seedTag('backend', '#6366f1');
  const frontend = core.seedTag('frontend', '#14b8a6');
  const bug = core.seedTag('bug', '#ef4444');

  const platform = core.seedBoard('Platform', ['Backlog', 'In progress', 'Review', 'Done']);
  const [backlog, progress, review, done] = platform.columns;
  if (!backlog || !progress || !review || !done) return;
  const b = platform.board.id;
  const shopWeb = '/Users/demo/projects/shop-web';
  // Board repositories (issue #4): shop-web is the primary. The cards below that carry explicit
  // `directories` stand for cards created before board repositories existed.
  const webRepo = core.seedRepository(b, { path: shopWeb, displayName: 'Shop web', primary: true });
  core.seedRepository(b, { path: '/Users/demo/projects/shop-api' });
  // GitHub issues (issue #14): shop-web and shop-api are on GitHub, design-notes is not. shop-api
  // has more than one page of issues, for Load more.
  core.seedRepository(b, { path: '/Users/demo/projects/design-notes' });
  const day = 86_400_000;
  const base = core.now() - 200 * day;
  core.seedGitHub(shopWeb, {
    repo: 'demo-org/shop-web',
    labels: ['bug', 'enhancement', 'good first issue', 'ui', 'accessibility'],
    milestones: [
      { number: 1, title: 'Spring release' },
      { number: 2, title: 'Accessibility audit' },
    ],
    issues: [
      {
        number: 12,
        milestone: 1,
        title: 'Checkout button overlaps the footer on small screens',
        labels: ['bug', 'ui'],
      },
      {
        number: 15,
        milestone: 1,
        title: 'Add a dark mode toggle to the settings page',
        labels: ['enhancement', 'ui'],
      },
      {
        number: 18,
        milestone: 2,
        title: 'Cart badge is not announced by screen readers',
        labels: ['bug', 'accessibility', 'ui'],
      },
      { number: 21, title: 'Typo in the order confirmation email', labels: ['good first issue'] },
      {
        number: 23,
        milestone: 1,
        title: 'Remember the last payment method',
        labels: ['enhancement'],
      },
      { number: 27, title: 'Product images load slowly on the home page', labels: ['bug'] },
      {
        number: 30,
        milestone: 2,
        title: 'Keyboard focus is lost after closing the cart',
        labels: ['bug', 'accessibility'],
      },
      { number: 31, title: 'Old checkout flow', labels: ['bug'], closed: true },
      { number: 33, title: 'Bump the UI library', pullRequest: true },
      {
        number: 34,
        milestone: 1,
        title: 'Show the delivery estimate on the product page',
        labels: ['enhancement', 'ui'],
      },
    ].map((issue, i) => ({ ...issue, createdAt: base + i * 7 * day })),
  });
  core.seedGitHub('/Users/demo/projects/shop-api', {
    repo: 'demo-org/shop-api',
    labels: ['bug', 'performance', 'security'],
    issues: Array.from({ length: 130 }, (_, i) => ({
      number: 100 + i,
      title: `API issue ${100 + i}: ${['rate limits', 'pagination', 'timeouts', 'auth tokens', 'caching'][i % 5] ?? ''}`,
      labels: [['bug'], ['performance'], [], ['security', 'bug'], ['performance']][i % 5] ?? [],
      createdAt: base + i * day,
    })),
  });
  const inPlace = [{ role: 'primary' as const, path: shopWeb, mode: 'inPlace' as const }];

  core.seedCard({
    boardId: b,
    columnId: backlog.id,
    title: 'Rate limiter design',
    draftPrompt: 'Sketch a token-bucket rate limiter for the public API.',
    tagIds: [backend.id],
    directories: inPlace,
  });
  core.seedCard({
    boardId: b,
    columnId: backlog.id,
    title: 'Dark mode for settings',
    tagIds: [frontend.id],
    repositoryIds: [webRepo.id],
  });
  // A card imported from issue #12 of shop-web (issue #14).
  core.seedCard({
    boardId: b,
    columnId: backlog.id,
    title: '#12 Checkout button overlaps the footer on small screens',
    draftPrompt: 'Work on issue #12: Checkout button overlaps the footer on small screens',
    tagIds: [],
    repositoryIds: [webRepo.id],
    issue: {
      repo: 'demo-org/shop-web',
      number: 12,
      url: 'https://github.com/demo-org/shop-web/issues/12',
    },
  });
  core.seedCard({
    boardId: b,
    columnId: progress.id,
    title: 'Migrate auth to OAuth2',
    state: 'running',
    model: 'opus',
    minutesAgo: 14,
    costUsd: 1.82,
    tagIds: [backend.id],
    directories: [{ role: 'primary', path: '/Users/demo/projects/shop-api', mode: 'inPlace' }],
  });
  core.seedCard({
    boardId: b,
    columnId: progress.id,
    title: 'Fix flaky checkout test',
    state: 'needsPermission',
    model: 'sonnet',
    minutesAgo: 6,
    costUsd: 0.42,
    tagIds: [bug.id],
    directories: [
      {
        role: 'primary',
        path: shopWeb,
        mode: 'newWorktree',
        branchName: 'fix/flaky-checkout',
      },
    ],
  });
  core.seedCard({
    boardId: b,
    columnId: progress.id,
    title: 'Upgrade build pipeline',
    state: 'stuck',
    model: 'sonnet',
    minutesAgo: 41,
    costUsd: 0.9,
    directories: inPlace,
  });
  core.seedCard({
    boardId: b,
    columnId: review.id,
    title: 'Refactor billing module',
    state: 'waitingForMe',
    model: 'opus',
    minutesAgo: 52,
    costUsd: 3.1,
    tagIds: [backend.id],
  });
  core.seedCard({
    boardId: b,
    columnId: done.id,
    title: 'Add CSV export',
    state: 'ended',
    model: 'sonnet',
    minutesAgo: 23,
    costUsd: 0.61,
  });

  const mobile = core.seedBoard('Mobile app', ['Backlog', 'Doing', 'Done']);
  const [mBacklog, , mDone] = mobile.columns;
  if (mBacklog && mDone) {
    for (const title of ['Push notification setup', 'Offline cache', 'Login screen polish']) {
      core.seedCard({ boardId: mobile.board.id, columnId: mBacklog.id, title });
    }
    core.seedCard({
      boardId: mobile.board.id,
      columnId: mDone.id,
      title: 'Crash on rotate',
      state: 'failed',
      model: 'sonnet',
      minutesAgo: 90,
      costUsd: 0.2,
    });
  }
  const experiments = core.seedBoard('Experiments', ['Ideas', 'Trying']);
  const [ideas] = experiments.columns;
  if (ideas) {
    core.seedCard({
      boardId: experiments.board.id,
      columnId: ideas.id,
      title: 'Try the plan mode',
    });
    core.seedCard({ boardId: experiments.board.id, columnId: ideas.id, title: 'Compare models' });
  }
}
