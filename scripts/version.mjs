#!/usr/bin/env node
// Computes the version of a build. The version is never committed: the VERSION file names the
// line (`0.2`), and the git tags say which patches of that line are already released. Same model
// as yontrack/yontrack (its ADR 0020), see docs/decisions.md.
//
//   main, in CI          X.Y.Z-rc.<run number>      the candidate a GOLD promotion can release
//   other branch, in CI  X.Y.Z-<branch>-<sha7>      never released
//   outside CI           X.Y.Z-dev
//
// X.Y.Z, the base, is the next patch of the line: one above the highest tag `X.Y.N` (or legacy
// `vX.Y.N`), or X.Y.0 when the line has no release yet. Publishing X.Y.Z as a tag makes the next
// build compute X.Y.(Z+1).
//
// The app carries the base version as CFBundleShortVersionString and `bundle`, the run number, as
// CFBundleVersion: Apple defines that key as period-separated integers, so a prerelease string
// does not belong there. The About panel shows "Version 0.2.0 (412)".
//
// CLI: `node scripts/version.mjs` prints `base=`, `full=` and `bundle=`, and appends them to
// $GITHUB_OUTPUT when it is set. It reads VERSION, `git tag -l` (so CI needs `fetch-depth: 0`),
// GITHUB_REF_NAME, GITHUB_RUN_NUMBER and GITHUB_SHA. No dependencies.
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const RELEASE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

/** True for a plain release version, `X.Y.Z`, the only shape that is ever tagged. */
export function isRelease(version) {
  return RELEASE.test(version);
}

/**
 * The line named by the VERSION file: `major.minor`, optionally followed by a stage such as
 * `-beta`. Stages are not used yet; they are parsed so that the file format can carry them later.
 */
export function parseLine(text) {
  const m = String(text)
    .trim()
    .match(/^(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([a-z]+))?$/);
  if (!m) throw new Error(`VERSION must hold a line such as "0.2", not "${String(text).trim()}"`);
  return { major: Number(m[1]), minor: Number(m[2]), stage: m[3] ?? '' };
}

/** The next patch of the line, given every tag of the repository. */
export function nextBase(line, tags) {
  let highest = -1;
  for (const tag of tags) {
    const name = tag.startsWith('v') ? tag.slice(1) : tag;
    const m = name.match(RELEASE);
    if (!m) continue;
    if (Number(m[1]) === line.major && Number(m[2]) === line.minor) {
      highest = Math.max(highest, Number(m[3]));
    }
  }
  return `${line.major}.${line.minor}.${highest + 1}`;
}

function slug(branch) {
  return branch
    .replace(/[^0-9A-Za-z-]+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '');
}

/** `{ base, full, bundle }` for a build. `branch` and `run` are empty outside CI. */
export function computeVersion({ line, tags, branch, run, sha }) {
  const base = nextBase(parseLine(line), tags);
  if (!branch || !run) return { base, full: `${base}-dev`, bundle: '0' };
  if (!/^[1-9]\d*$/.test(run)) throw new Error(`the run number must be a number, not "${run}"`);
  if (branch === 'main') return { base, full: `${base}-rc.${run}`, bundle: run };
  const name = slug(branch) || 'branch';
  return { base, full: `${base}-${name}-${String(sha).slice(0, 7)}`, bundle: run };
}

/** The base version of a candidate: `0.2.0-rc.412` gives `0.2.0`. Anything else is unchanged. */
export function baseOf(version) {
  return version.replace(/-rc\.\d+$/, '');
}

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), '..');
  const line = readFileSync(join(root, 'VERSION'), 'utf8');
  const tags = execFileSync('git', ['tag', '-l'], { cwd: root, encoding: 'utf8' })
    .split('\n')
    .filter(Boolean);
  const ci = process.env.CI === 'true';
  const { base, full, bundle } = computeVersion({
    line,
    tags,
    branch: ci ? (process.env.GITHUB_REF_NAME ?? '') : '',
    run: ci ? (process.env.GITHUB_RUN_NUMBER ?? '') : '',
    sha: process.env.GITHUB_SHA ?? '',
  });
  const out = `base=${base}\nfull=${full}\nbundle=${bundle}\n`;
  process.stdout.write(out);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, out);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    main();
  } catch (e) {
    console.error(`version: ${e.message}`);
    process.exit(2);
  }
}
