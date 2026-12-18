// Tests for scripts/release.mjs against stubbed clients. Run with: node --test scripts/*.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resolve, notes, previousTag, exactPattern, Refusal } from './release.mjs';

const ENV = {
  RELEASE_BUILD_VERSION: '0.2.0-rc.412',
  RELEASE_PROJECT: 'switchyard',
  RELEASE_BRANCH: 'main',
  GITHUB_REPOSITORY: 'yontrack/switchyard',
};

/** A world where everything is releasable. Each test breaks one thing. */
function world(overrides = {}) {
  const calls = [];
  const state = {
    build: [{ Id: 1234, Name: '20261130120000-412', DisplayName: '0.2.0-rc.412' }],
    silver: true,
    commit: 'f00dfeed',
    workflows: [{ name: 'ci', runId: 99, runNumber: 412 }],
    tags: {},
    ghcr: false,
    release: false,
    artifacts: [{ name: 'app-adhoc', expired: false }],
    ...overrides,
  };
  const deps = {
    yontrack(args) {
      calls.push(['yontrack', ...args]);
      if (args[0] === 'build' && args[1] === 'search') {
        if (args.includes('--with-promotion')) return state.silver ? JSON.stringify(state.build) : '';
        return state.build ? JSON.stringify(state.build) : '';
      }
      if (args[0] === 'graphql') {
        return JSON.stringify({
          build: {
            name: '20261130120000-412',
            gitCommitProperty: state.commit ? { value: { commit: state.commit } } : null,
            buildGitHubWorkflowRunProperty: { value: { workflows: state.workflows } },
          },
        });
      }
      throw new Error(`unexpected yontrack ${args.join(' ')}`);
    },
    git(args) {
      calls.push(['git', ...args]);
      if (args[0] === 'tag') return state.tags[args[2]] ? `${args[2]}\n` : '';
      if (args[0] === 'rev-list') return `${state.tags[args[3]]}\n`;
      throw new Error(`unexpected git ${args.join(' ')}`);
    },
    gh(args) {
      calls.push(['gh', ...args]);
      return JSON.stringify({ artifacts: state.artifacts });
    },
    releaseExists(repo, tag) {
      calls.push(['release', repo, tag]);
      return state.release;
    },
    async ghcrHasTag(repo, tag) {
      calls.push(['ghcr', repo, tag]);
      return state.ghcr;
    },
  };
  return { deps, calls };
}

async function refused(env, overrides, pattern) {
  const { deps } = world(overrides);
  await assert.rejects(resolve(env, deps), (e) => e instanceof Refusal && pattern.test(e.message));
}

test('resolves a SILVER candidate on main to its base version', async () => {
  const { deps, calls } = world();
  const out = await resolve(ENV, deps);
  assert.deepEqual(out, {
    version: '0.2.0',
    rc_version: '0.2.0-rc.412',
    bundle_version: '412',
    build: '20261130120000-412',
    build_id: '1234',
    run_id: '99',
    sha: 'f00dfeed',
    tagged: 'false',
  });
  const search = calls.find((c) => c.includes('--with-display-name'));
  assert.equal(search[search.indexOf('--with-display-name') + 1], '^0\\.2\\.0-rc\\.412$');
  assert.ok(calls.some((c) => c[0] === 'ghcr' && c[2] === '0.2.0'));
  assert.ok(calls.some((c) => c[0] === 'release' && c[1] === 'yontrack/switchyard' && c[2] === '0.2.0'));
  assert.ok(calls.some((c) => c[0] === 'git' && c.includes('v0.2.0')));
  assert.ok(calls.some((c) => c[0] === 'git' && c.at(-1) === '0.2.0'));
});

test('refuses a branch other than main', () => refused({ ...ENV, RELEASE_BRANCH: 'feature' }, {}, /only main/));

test('refuses an empty version', () => refused({ ...ENV, RELEASE_BUILD_VERSION: ' ' }, {}, /No version/));

test('refuses when no build has that display name', () => refused(ENV, { build: null }, /No build named 0\.2\.0-rc\.412/));

test('refuses a release version other than the base version', () =>
  refused({ ...ENV, RELEASE_VERSION: '0.2.1' }, {}, /Only 0\.2\.0 can be published/));

test('refuses a build whose display name is not a candidate', () =>
  refused({ ...ENV, RELEASE_BUILD_VERSION: '0.2.0-feature-abc1234' }, {}, /not a release version/));

test('refuses a build with no commit', () => refused(ENV, { commit: null }, /no git commit/));

test('refuses a build with no ci run', () =>
  refused(ENV, { workflows: [{ name: 'security', runId: 5 }] }, /no ci workflow run/));

test('refuses a build that is not SILVER', () => refused(ENV, { silver: false }, /is not SILVER/));

test('refuses a version tagged with v, or tagged on another commit', async () => {
  await refused(ENV, { tags: { 'v0.2.0': 'f00dfeed' } }, /Tag v0\.2\.0 already exists/);
  await refused(ENV, { tags: { '0.2.0': 'deadbeef' } }, /already exists on deadbeef/);
});

test('resumes a release whose tag is on this commit but that is not published', async () => {
  const { deps } = world({ tags: { '0.2.0': 'f00dfeed' } });
  const out = await resolve(ENV, deps);
  assert.equal(out.tagged, 'true');
});

test('refuses a tagged version whose bottle is published', () =>
  refused(ENV, { tags: { '0.2.0': 'f00dfeed' }, ghcr: true }, /already exists/));

test('refuses a version already on GHCR', () => refused(ENV, { ghcr: true }, /already exists/));

test('refuses a version that has a GitHub release', async () => {
  await refused(ENV, { release: true }, /GitHub release 0\.2\.0 already exists/);
  await refused(ENV, { tags: { '0.2.0': 'f00dfeed' }, release: true }, /GitHub release 0\.2\.0 already exists/);
});

test('refuses an expired or missing app artefact', async () => {
  await refused(ENV, { artifacts: [{ name: 'app-adhoc', expired: true }] }, /missing or expired/);
  await refused(ENV, { artifacts: [] }, /missing or expired/);
});

test('exactPattern escapes regex characters', () => {
  assert.equal(exactPattern('1.2.3-rc.4'), '^1\\.2\\.3-rc\\.4$');
});

test('previousTag finds the release just below, legacy tags included', () => {
  const tags = ['v0.1.3', 'v0.1.4', '0.2.0', '0.2.1', '0.10.0', 'junk', '0.2.0-rc.1'];
  assert.equal(previousTag('0.2.0', tags), 'v0.1.4');
  assert.equal(previousTag('0.2.2', tags), '0.2.1');
  assert.equal(previousTag('0.11.0', tags), '0.10.0');
  assert.equal(previousTag('0.0.1', tags), undefined);
});

test('notes take the Yontrack change log when there is one', () => {
  const deps = {
    yontrack: () => '* feat: something (abc)\n',
    git: () => {
      throw new Error('git must not be asked');
    },
  };
  const body = notes({ REL_VERSION: '0.2.0', REL_BUILD_ID: '1', REL_SHA: 's' }, deps);
  assert.match(body, /## Changes\n\n\* feat: something \(abc\)/);
  assert.match(body, /brew install --cask yontrack\/switchyard\/switchyard/);
  assert.match(body, /brew upgrade --cask switchyard/);
  assert.match(body, /brew uninstall --formula switchyard\nbrew install --cask yontrack\/switchyard\/switchyard/);
});

test('notes fall back to the git log since the previous tag', () => {
  const asked = [];
  const deps = {
    yontrack: () => {
      throw new Error('no RELEASE build yet');
    },
    git: (args) => {
      asked.push(args);
      return args[0] === 'tag' ? 'v0.1.3\nv0.1.4\n' : '* fix: a thing (123)';
    },
  };
  const body = notes({ REL_VERSION: '0.2.0', REL_BUILD_ID: '1', REL_SHA: 'cafe' }, deps);
  assert.deepEqual(asked[1].at(-1), 'v0.1.4..cafe');
  assert.match(body, /\* fix: a thing \(123\)/);
});
