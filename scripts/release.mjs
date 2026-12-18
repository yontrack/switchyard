#!/usr/bin/env node
// The logic of .github/workflows/release.yml, kept here so that scripts/release.test.mjs can run
// it against stubbed clients. Most of it is about refusing to run: publishing is the one step of
// the pipeline that cannot be undone. Modelled on yontrack/yontrack's scripts/release.sh.
//
//   node scripts/release.mjs resolve   find the build, decide the version, refuse what is wrong
//   node scripts/release.mjs notes     print the release notes (Markdown) on stdout
//
// A release is dispatched by Yontrack when the owner grants GOLD to a build. The dispatch passes
// the build's display name, its `release` property: the candidate version, `0.2.0-rc.412`. The
// build is found again by that name, and released under its base version, `0.2.0`, which is the
// version the app it carries was built with (CFBundleShortVersionString). Nothing is rebuilt.
//
// Environment:
//   resolve  RELEASE_BUILD_VERSION, RELEASE_VERSION (optional), RELEASE_PROJECT, RELEASE_BRANCH,
//            GITHUB_REPOSITORY, plus YONTRACK_* for the CLI and GH_TOKEN for `gh`
//   notes    REL_VERSION, REL_BUILD_ID, REL_SHA
// Outputs of resolve go to $GITHUB_OUTPUT: version, rc_version, bundle_version, build, build_id,
// run_id, sha, and tagged ("true" when the tag exists already: a release resumed after a failure).
import { spawnSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { baseOf, isRelease } from './version.mjs';

/** The CI workflow, by its `name:`. Yontrack records its run on the build under this name. */
export const CI_WORKFLOW = 'ci';
/** The artefact the CI `build` job uploads: the ad hoc signed app, packed. */
export const APP_ARTIFACT = 'app-adhoc';
/** The level a build must hold before it is released. GOLD already depends on it. */
export const REQUIRED_PROMOTION = 'SILVER';
/** Where the bottles of the releases up to the formula's last one live (0.2.x and before). */
export const GHCR_REPOSITORY = 'yontrack/switchyard/switchyard';

export class Refusal extends Error {}

const refuse = (message) => {
  throw new Refusal(message);
};

/** A regular expression matching exactly this literal: the server matches display names partially. */
export function exactPattern(literal) {
  return `^${literal.replace(/[\][^$.*+?(){}|\\]/g, '\\$&')}$`;
}

function parseJson(text, what) {
  try {
    return JSON.parse(text);
  } catch {
    return refuse(`Could not read ${what}: ${String(text).slice(0, 200)}`);
  }
}

/**
 * Decides what to release, or refuses. `deps` are the clients:
 *   yontrack(args) -> stdout     git(args) -> stdout     gh(args) -> stdout
 *   ghcrHasTag(repository, tag) -> Promise<boolean>
 *   releaseExists(repository, tag) -> boolean
 */
export async function resolve(env, deps) {
  const project = env.RELEASE_PROJECT || 'switchyard';
  const branch = env.RELEASE_BRANCH || 'main';
  if (branch !== 'main') refuse(`Cannot release from the branch ${branch}: only main is released.`);

  const rcVersion = (env.RELEASE_BUILD_VERSION ?? '').trim();
  if (!rcVersion) refuse('No version given: nothing to release.');

  // The build, by its display name. Exact: an unanchored 0.2.0-rc.4 would match 0.2.0-rc.45.
  const found = deps.yontrack([
    'build', 'search', '--project', project, '--branch', branch,
    '--with-display-name', exactPattern(rcVersion),
    '--count', '1', '--output', 'json', '--accept-not-found',
  ]);
  if (!found.trim()) refuse(`No build named ${rcVersion} in ${project}/${branch}.`);
  const build = parseJson(found, 'the build search');
  const one = Array.isArray(build) ? build[0] : build;
  const buildId = one?.Id;
  const buildName = one?.Name;
  if (!buildId || !buildName) refuse(`Could not read a build out of: ${found}`);

  const base = baseOf(rcVersion);
  const version = (env.RELEASE_VERSION ?? '').trim() || base;
  if (version !== base) {
    refuse(`Cannot publish ${rcVersion} as ${version}: its app was built as ${base} and shows that version. Only ${base} can be published from this build.`);
  }
  if (!isRelease(version)) {
    refuse(`'${version}' is not a release version (X.Y.Z). Only a candidate built on main, X.Y.Z-rc.N, can be released.`);
  }

  const details = parseJson(
    deps.yontrack([
      'graphql', '--query',
      'query($id: Int!) { build(id: $id) { name gitCommitProperty { value } buildGitHubWorkflowRunProperty { value } } }',
      '--vars-json', JSON.stringify({ id: Number(buildId) }),
    ]),
    'the build details',
  );
  const sha = details?.build?.gitCommitProperty?.value?.commit;
  if (!sha) refuse(`Build ${buildName} records no git commit: there is nothing to tag.`);
  const runId = (details?.build?.buildGitHubWorkflowRunProperty?.value?.workflows ?? []).find(
    (w) => w.name === CI_WORKFLOW,
  )?.runId;
  if (!runId) refuse(`Build ${buildName} records no ${CI_WORKFLOW} workflow run: its app cannot be found without one.`);

  const promoted = deps.yontrack([
    'build', 'search', '--project', project, '--branch', branch,
    '--name', buildName, '--name-exact', '--with-promotion', REQUIRED_PROMOTION,
    '--count', '1', '--output', 'json', '--accept-not-found',
  ]);
  if (!promoted.trim()) refuse(`Build ${buildName} (${rcVersion}) is not ${REQUIRED_PROMOTION}: it cannot be released.`);

  // Never overwrite a release. Tags are bare now, `v`-prefixed for 0.1.x. The GitHub release,
  // which carries the archive the cask installs, is what makes a version published (a bottle on
  // GitHub Packages did, while Homebrew shipped a formula): a tag on this very commit with neither
  // is a release that failed after its `tag` job, and it is resumed, not refused.
  if (deps.git(['tag', '-l', `v${version}`]).trim()) refuse(`Tag v${version} already exists: ${version} has already been released.`);
  if (deps.releaseExists(env.GITHUB_REPOSITORY, version)) {
    refuse(`The GitHub release ${version} already exists: ${version} has already been released.`);
  }
  if (await deps.ghcrHasTag(GHCR_REPOSITORY, version)) {
    refuse(`ghcr.io/${GHCR_REPOSITORY}:${version} already exists: ${version} has already been released.`);
  }
  let tagged = false;
  if (deps.git(['tag', '-l', version]).trim()) {
    const target = deps.git(['rev-list', '-n', '1', version]).trim();
    if (target !== sha) refuse(`Tag ${version} already exists on ${target.slice(0, 12)}, not on ${sha.slice(0, 12)}: ${version} cannot be released from this build.`);
    tagged = true;
  }

  // Artefacts expire. Learn it now, before anything is published.
  const artifacts = parseJson(
    deps.gh(['api', `repos/${env.GITHUB_REPOSITORY}/actions/runs/${runId}/artifacts?per_page=100`]),
    `the artefacts of run ${runId}`,
  );
  const app = (artifacts.artifacts ?? []).find((a) => a.name === APP_ARTIFACT && a.expired === false);
  if (!app) {
    refuse(`The ${APP_ARTIFACT} artefact of CI run ${runId} is missing or expired: build ${buildName} cannot be released any more. Release a newer SILVER build instead.`);
  }

  return {
    version,
    rc_version: rcVersion,
    bundle_version: rcVersion.match(/-rc\.(\d+)$/)?.[1] ?? '',
    build: buildName,
    build_id: String(buildId),
    run_id: String(runId),
    sha,
    tagged: String(tagged),
  };
}

/** The tag of the release before `version`: the highest X.Y.Z (or vX.Y.Z) below it. */
export function previousTag(version, tags) {
  const key = (v) => v.split('.').map(Number);
  const below = (a, b) => {
    for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] < b[i];
    return false;
  };
  let best;
  for (const tag of tags) {
    const name = tag.startsWith('v') ? tag.slice(1) : tag;
    if (!isRelease(name) || !below(key(name), key(version))) continue;
    if (!best || below(key(best.name), key(name))) best = { tag, name };
  }
  return best?.tag;
}

/**
 * The release notes: Yontrack's change log since the last RELEASE build, or the git log since the
 * previous tag when Yontrack has none (the first release made this way).
 */
export function notes(env, deps) {
  const version = env.REL_VERSION;
  let changes = '';
  try {
    changes = deps
      .yontrack(['build', 'changelog', 'export', '--to', String(env.REL_BUILD_ID), '--from-promotion', 'RELEASE', '--format', 'markdown'])
      .trim();
  } catch {
    changes = '';
  }
  if (!changes) {
    const tags = deps.git(['tag', '-l']).split('\n').filter(Boolean);
    const from = previousTag(version, tags);
    const range = from ? `${from}..${env.REL_SHA}` : env.REL_SHA;
    changes = deps.git(['log', '--no-merges', '--pretty=format:* %s (%h)', range]).trim();
  }
  return `## Changes\n\n${changes || '_No change log available._'}\n\nInstall or upgrade with Homebrew:\n\n\`\`\`\nbrew install --cask yontrack/switchyard/switchyard\nbrew upgrade --cask switchyard\n\`\`\`\n\nInstalled with the formula, up to 0.2.10? \`brew upgrade\` does not move you to the cask. Move once:\n\n\`\`\`\nbrew update\nbrew uninstall --formula switchyard\nbrew install --cask yontrack/switchyard/switchyard\n\`\`\`\n`;
}

function run(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: 'utf8' });
  if (r.error) throw new Error(`${cmd}: ${r.error.message}`);
  if (r.status !== 0) throw new Error(`${cmd} ${args.slice(0, 3).join(' ')} failed: ${(r.stderr || r.stdout).trim()}`);
  return r.stdout;
}

async function ghcrHasTag(repository, tag) {
  const auth = await fetch(`https://ghcr.io/token?scope=repository:${repository}:pull`);
  if (!auth.ok) throw new Error(`ghcr.io token: HTTP ${auth.status}`);
  const { token } = await auth.json();
  const r = await fetch(`https://ghcr.io/v2/${repository}/manifests/${tag}`, {
    method: 'HEAD',
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: 'application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json',
    },
  });
  if (r.status === 404) return false;
  if (r.ok) return true;
  throw new Error(`ghcr.io answered HTTP ${r.status} for ${repository}:${tag}`);
}

/** Whether the repository has a release for this tag, draft or published. */
function releaseExists(repository, tag) {
  const r = spawnSync('gh', ['api', `repos/${repository}/releases/tags/${tag}`, '--silent'], { encoding: 'utf8' });
  if (r.error) throw new Error(`gh: ${r.error.message}`);
  if (r.status === 0) return true;
  if (/HTTP 404/.test(r.stderr)) return false;
  throw new Error(`gh api releases/tags/${tag} failed: ${r.stderr.trim()}`);
}

const realDeps = {
  yontrack: (args) => run('yontrack', args),
  git: (args) => run('git', args),
  gh: (args) => run('gh', args),
  ghcrHasTag,
  releaseExists,
};

async function main(command) {
  if (command === 'resolve') {
    const out = await resolve(process.env, realDeps);
    const lines = Object.entries(out).map(([k, v]) => `${k}=${v}`);
    console.log(lines.join('\n'));
    if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, lines.join('\n') + '\n');
    if (process.env.GITHUB_STEP_SUMMARY) {
      appendFileSync(
        process.env.GITHUB_STEP_SUMMARY,
        `### Releasing \`${out.rc_version}\` as \`${out.version}\`\n\nBuild ${out.build}, commit ${out.sha}, CI run ${out.run_id}.\n`,
      );
    }
  } else if (command === 'notes') {
    process.stdout.write(notes(process.env, realDeps));
  } else {
    throw new Error('usage: release.mjs resolve|notes');
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main(process.argv[2]).catch((e) => {
    console.error(`::error::${e.message}`);
    process.exit(1);
  });
}
