// Tests for scripts/version.mjs. Run with: node --test scripts/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseLine, nextBase, computeVersion, baseOf, isRelease } from './version.mjs';

test('parseLine reads a major.minor line', () => {
  assert.deepEqual(parseLine('0.2\n'), { major: 0, minor: 2, stage: '' });
  assert.deepEqual(parseLine('  1.10  '), { major: 1, minor: 10, stage: '' });
});

test('parseLine accepts a later stage suffix but keeps it apart', () => {
  assert.deepEqual(parseLine('0.3-beta'), { major: 0, minor: 3, stage: 'beta' });
});

test('parseLine refuses anything else', () => {
  for (const bad of ['', '0', '0.2.1', 'v0.2', '0.x', '0.2-', '0.2-Beta 1']) {
    assert.throws(() => parseLine(bad), /VERSION/, bad);
  }
});

test('nextBase starts the line at patch 0', () => {
  assert.equal(nextBase(parseLine('0.2'), ['v0.1.0', 'v0.1.1', 'v0.1.2', 'v0.1.3']), '0.2.0');
});

test('nextBase follows the highest released patch of the line', () => {
  const tags = ['v0.1.3', '0.2.0', '0.2.1', '0.2.10', '0.2.9', '0.3.0'];
  assert.equal(nextBase(parseLine('0.2'), tags), '0.2.11');
});

test('nextBase reads legacy v-prefixed tags of the line too', () => {
  assert.equal(nextBase(parseLine('0.1'), ['v0.1.0', 'v0.1.3', 'v0.1.2']), '0.1.4');
});

test('nextBase ignores tags that are not plain releases', () => {
  const tags = ['0.2.0-rc.3', 'v0.2.5-beta.1', 'release-0.2.7', '0.2.x', 'junk'];
  assert.equal(nextBase(parseLine('0.2'), tags), '0.2.0');
});

test('computeVersion on main is the candidate X.Y.Z-rc.<run>', () => {
  const v = computeVersion({ line: '0.2', tags: ['v0.1.3'], branch: 'main', run: '412', sha: 'abc' });
  assert.deepEqual(v, { base: '0.2.0', full: '0.2.0-rc.412', bundle: '412' });
});

test('computeVersion on another branch names the branch and the commit', () => {
  const v = computeVersion({
    line: '0.2',
    tags: [],
    branch: 'sy/1-yontrack_integration',
    run: '7',
    sha: '0123456789abcdef',
  });
  assert.deepEqual(v, { base: '0.2.0', full: '0.2.0-sy-1-yontrack-integration-0123456', bundle: '7' });
});

test('computeVersion outside CI is a dev version', () => {
  const v = computeVersion({ line: '0.2', tags: ['0.2.0'], branch: '', run: '', sha: '' });
  assert.deepEqual(v, { base: '0.2.1', full: '0.2.1-dev', bundle: '0' });
});

test('computeVersion refuses a run number that is not a number', () => {
  assert.throws(() => computeVersion({ line: '0.2', tags: [], branch: 'main', run: '1a', sha: 'x' }), /run/);
});

test('every computed version is valid semver', () => {
  const semver =
    /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?$/;
  for (const branch of ['main', 'feature/x', '--weird__branch--', '']) {
    const { full } = computeVersion({ line: '0.2', tags: [], branch, run: '3', sha: '0000000aaaa' });
    assert.match(full, semver, full);
  }
});

test('baseOf strips the candidate suffix only', () => {
  assert.equal(baseOf('0.2.0-rc.412'), '0.2.0');
  assert.equal(baseOf('0.2.0'), '0.2.0');
  assert.equal(baseOf('0.2.0-feature-abc1234'), '0.2.0-feature-abc1234');
});

test('isRelease accepts only X.Y.Z', () => {
  assert.equal(isRelease('0.2.0'), true);
  assert.equal(isRelease('10.20.30'), true);
  for (const bad of ['v0.2.0', '0.2', '0.2.0-rc.1', '01.2.3', '0.2.0 ']) {
    assert.equal(isRelease(bad), false, bad);
  }
});
