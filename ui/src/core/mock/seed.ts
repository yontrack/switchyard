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
