// Tests for packaging/homebrew/render-cask.sh. Run with: node --test scripts/*.test.mjs
// The cask's behaviour under brew is proved by release.yml (install, quarantine, launch); these
// check the shape and the refusals.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('../packaging/homebrew/render-cask.sh', import.meta.url));
const SHA = 'a'.repeat(64);
const URL_ = 'https://github.com/yontrack/switchyard/releases/download/0.2.3/switchyard-0.2.3.tar.gz';

// macOS runs the script with /bin/bash, which is bash 3.2; Linux CI with bash 5.
const SHELLS = [...new Set(['/bin/bash', 'bash'])];

function render(...args) {
  const [first, ...others] = SHELLS.map((sh) => spawnSync(sh, [SCRIPT, ...args], { encoding: 'utf8' }));
  for (const other of others) {
    assert.equal(other.stdout, first.stdout, 'the shells disagree');
    assert.equal(other.status, first.status, 'the shells disagree');
  }
  return first;
}

function ok(...args) {
  const r = render(...args);
  assert.equal(r.status, 0, r.stderr);
  return r.stdout;
}

test('renders the published cask, with every version in the url interpolated', () => {
  const cask = ok('0.2.3', URL_, SHA, 'developer-id');
  assert.match(cask, /^cask "switchyard" do$/m);
  assert.match(cask, /^  version "0\.2\.3"$/m);
  assert.match(cask, new RegExp(`^  sha256 "${SHA}"$`, 'm'));
  assert.match(
    cask,
    /^  url "https:\/\/github\.com\/yontrack\/switchyard\/releases\/download\/#\{version\}\/switchyard-#\{version\}\.tar\.gz"$/m,
  );
  assert.match(cask, /^  app "Switchyard\.app"$/m);
  assert.match(cask, /^  depends_on arch: :arm64$/m);
  assert.match(cask, /^  depends_on macos: :sequoia$/m);
  assert.match(cask, /^  uninstall quit: "io\.github\.yontrack\.switchyard"$/m);
  assert.match(cask, /^end$/m);
});

test('an ad hoc build removes the quarantine attribute after installing', () => {
  const cask = ok('0.2.3', URL_, SHA, 'adhoc');
  assert.match(cask, /postflight_steps do\n {4}run "\/usr\/bin\/xattr", args: \["-dr", "com\.apple\.quarantine", "\{\{appdir\}\}\/Switchyard\.app"\]\n {2}end/);
  assert.match(cask, /signed ad hoc, not notarized/);
});

test('a Developer ID build leaves the quarantine attribute to Gatekeeper', () => {
  const cask = ok('0.2.3', URL_, SHA, 'developer-id');
  assert.doesNotMatch(cask, /postflight|xattr|quarantine/);
});

test('only a symbolic link left by the formula is removed before installing', () => {
  const cask = ok('0.2.3', URL_, SHA, 'adhoc');
  assert.match(cask, /remove "Switchyard\.app", base: :appdir, symlink_target_contains: "\/switchyard\/"/);
});

test('zap never trashes the data directory, which holds the worktrees', () => {
  const cask = ok('0.2.3', URL_, SHA, 'adhoc');
  const zap = cask.slice(cask.indexOf('zap trash:'), cask.indexOf(']', cask.indexOf('zap trash:')));
  assert.match(zap, /Caches\/io\.github\.yontrack\.switchyard/);
  assert.doesNotMatch(zap, /Application Support/);
});

test('a file url, for the copy installed on the runner', () => {
  const cask = ok('0.2.3', 'file:///Users/runner/work/dist/switchyard-0.2.3.tar.gz', SHA, 'adhoc');
  assert.match(cask, /^  url "file:\/\/\/Users\/runner\/work\/dist\/switchyard-#\{version\}\.tar\.gz"$/m);
});

test('refuses bad input', () => {
  const cases = [
    ['0.2', URL_, SHA, 'adhoc'],
    ['0.2.3', URL_, 'abc', 'adhoc'],
    ['0.2.3', 'http://example.com/switchyard-0.2.3.tar.gz', SHA, 'adhoc'],
    ['0.2.3', 'https://example.com/switchyard-0.2.4.tar.gz', SHA, 'adhoc'],
    ['0.2.3', 'https://example.com/a"b/switchyard-0.2.3.tar.gz', SHA, 'adhoc'],
    ['0.2.3', URL_, SHA, 'notarized'],
    ['0.2.3', URL_, SHA],
  ];
  for (const args of cases) {
    const r = render(...args);
    assert.notEqual(r.status, 0, `accepted ${args.join(' ')}`);
    assert.match(r.stderr, /^render-cask: /);
    assert.equal(r.stdout, '');
  }
});
