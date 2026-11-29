#!/usr/bin/env node
// Checks that the commit being released may be released. Used by the `check` job of
// .github/workflows/release.yml. Read-only: it reads git history and, through `gh`, the
// Actions API. Nothing is created or changed.
//
// Checks (each one prints a line):
//   1. the tag name equals "v" + the version in the root Cargo.toml;
//   2. every copy of the version agrees (scripts/sync-version.mjs --check);
//   3. CHANGELOG.md has a "## [X.Y.Z]" section;
//   4. the commit is in the history of origin/main;
//   5. ci.yml and security.yml each have a completed, successful push run for this commit.
//
// Environment: RELEASE_REF_NAME (tag name, or a branch for a dry run), GITHUB_SHA,
// GITHUB_REPOSITORY, GH_TOKEN (for `gh`), RELEASE_DRY_RUN ("true" turns every failure into a
// warning, so the dry run can be tried before the changelog section or the tag exist).
// `--no-ci` skips check 5 (local runs without a token).
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const env = process.env;
const dryRun = env.RELEASE_DRY_RUN === 'true';
const skipCi = process.argv.includes('--no-ci');
const failures = [];

function report(ok, message) {
  if (ok) {
    console.log(`ok    ${message}`);
  } else if (dryRun) {
    console.log(`warn  ${message} (dry run: not fatal)`);
  } else {
    console.log(`FAIL  ${message}`);
    failures.push(message);
  }
}

function run(cmd, args) {
  const r = spawnSync(cmd, args, { cwd: root, encoding: 'utf8' });
  return { status: r.status ?? 1, out: (r.stdout ?? '').trim(), err: (r.stderr ?? '').trim() };
}

const cargo = readFileSync(join(root, 'Cargo.toml'), 'utf8');
const section = cargo.match(/^\[workspace\.package\]([\s\S]*?)(?=^\[|(?![\s\S]))/m);
const version = section?.[1].match(/^\s*version\s*=\s*"(\d+\.\d+\.\d+)"/m)?.[1];
if (!version) {
  console.error('release-check: no semantic version in [workspace.package] of Cargo.toml');
  process.exit(2);
}
console.log(`version in Cargo.toml: ${version}`);

const ref = env.RELEASE_REF_NAME ?? '';
report(ref === `v${version}`, `tag "${ref}" equals v${version}`);

const sync = run(process.execPath, [join(root, 'scripts', 'sync-version.mjs'), '--check']);
report(sync.status === 0, `every copy of the version agrees${sync.status === 0 ? '' : `: ${sync.err}`}`);

const changelog = readFileSync(join(root, 'CHANGELOG.md'), 'utf8');
const escaped = version.replaceAll('.', '\\.');
report(
  new RegExp(`^## \\[${escaped}\\]`, 'm').test(changelog),
  `CHANGELOG.md has a section for ${version}`,
);

const sha = env.GITHUB_SHA ?? run('git', ['rev-parse', 'HEAD']).out;
const onMain = run('git', ['merge-base', '--is-ancestor', sha, 'origin/main']);
report(onMain.status === 0, `commit ${sha.slice(0, 12)} is in the history of main`);

if (!skipCi) {
  for (const workflow of ['ci.yml', 'security.yml']) {
    const r = run('gh', [
      'api',
      '--method',
      'GET',
      `repos/${env.GITHUB_REPOSITORY}/actions/workflows/${workflow}/runs`,
      '-f',
      `head_sha=${sha}`,
      '-f',
      'event=push',
      '-f',
      'per_page=20',
      '--jq',
      '[.workflow_runs[] | select(.status == "completed")] | sort_by(.created_at) | last | .conclusion // "none"',
    ]);
    const conclusion = r.status === 0 ? r.out : `error: ${r.err}`;
    report(conclusion === 'success', `${workflow} on ${sha.slice(0, 12)}: ${conclusion}`);
  }
}

if (failures.length > 0) {
  console.error(`release-check: ${failures.length} check(s) failed. Nothing was built.`);
  process.exit(1);
}
console.log(dryRun ? 'release-check: done (dry run)' : 'release-check: all checks passed');
