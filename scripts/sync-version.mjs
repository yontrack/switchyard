#!/usr/bin/env node
// Keeps every copy of the version in the manifests identical.
//
// The committed manifests always hold the placeholder 0.0.0-dev: the real version is computed
// at build time from VERSION and the git tags (scripts/version.mjs) and injected with --set,
// never committed. See docs/decisions.md.
//
//   node scripts/sync-version.mjs              copy the Cargo.toml version to every other copy
//   node scripts/sync-version.mjs --set 0.2.0  write 0.2.0 into Cargo.toml, then copy it
//   node scripts/sync-version.mjs --check      write nothing; exit 1 when a copy differs
//
// The copies: [workspace.package] in Cargo.toml (the source), the workspace crates in
// Cargo.lock, package.json and ui/package.json, and the root entries of both package-lock.json.
// No dependencies.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const check = args.includes('--check');
const setIndex = args.indexOf('--set');
const target = setIndex >= 0 ? args[setIndex + 1] : undefined;
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$/;

if (setIndex >= 0 && (!target || !SEMVER.test(target))) {
  console.error(`sync-version: --set needs a semantic version, not "${target ?? ''}"`);
  process.exit(2);
}

const WORKSPACE = /^(\[workspace\.package\][\s\S]*?^\s*version\s*=\s*")([^"]+)(")/m;
const cargoPath = join(root, 'Cargo.toml');
let cargo = readFileSync(cargoPath, 'utf8');
if (!WORKSPACE.test(cargo)) {
  console.error('sync-version: no version in [workspace.package] of Cargo.toml');
  process.exit(2);
}
if (target) {
  cargo = cargo.replace(WORKSPACE, `$1${target}$3`);
  writeFileSync(cargoPath, cargo);
  console.log(`sync-version: Cargo.toml -> ${target}`);
}
const version = cargo.match(WORKSPACE)[2];

let drift = false;
function settle(rel, current, write) {
  if (current === version) return;
  if (check) {
    console.error(`sync-version: ${rel} has ${current}, Cargo.toml has ${version}`);
    drift = true;
  } else {
    write();
    console.log(`sync-version: ${rel} -> ${version}`);
  }
}

// The workspace crates in Cargo.lock: every package named switchyard or switchyard-*. They
// carry no source line, which tells them apart from any crates.io package of a similar name.
const lockPath = join(root, 'Cargo.lock');
if (existsSync(lockPath)) {
  const lock = readFileSync(lockPath, 'utf8');
  const entry = /(\[\[package\]\]\nname = "switchyard(?:-[a-z0-9-]+)?"\nversion = ")([^"]+)("\n)(?!source)/g;
  const found = [...lock.matchAll(entry)].map((m) => m[2]);
  const stale = found.find((v) => v !== version);
  if (found.length === 0) {
    console.error('sync-version: no workspace crate in Cargo.lock');
    process.exit(2);
  }
  if (stale !== undefined) {
    settle('Cargo.lock', stale, () => writeFileSync(lockPath, lock.replace(entry, `$1${version}$3`)));
  }
}

for (const rel of ['package.json', 'ui/package.json']) {
  const file = join(root, rel);
  if (!existsSync(file)) continue;
  const pkg = JSON.parse(readFileSync(file, 'utf8'));
  settle(rel, pkg.version, () => {
    pkg.version = version;
    writeFileSync(file, JSON.stringify(pkg, null, 2) + '\n');
  });
}

for (const rel of ['package-lock.json', 'ui/package-lock.json']) {
  const file = join(root, rel);
  if (!existsSync(file)) continue;
  const lock = JSON.parse(readFileSync(file, 'utf8'));
  const rootEntry = lock.packages?.[''];
  const current = lock.version !== version ? lock.version : (rootEntry?.version ?? version);
  settle(rel, current, () => {
    lock.version = version;
    if (rootEntry) rootEntry.version = version;
    writeFileSync(file, JSON.stringify(lock, null, 2) + '\n');
  });
}

if (check && drift) process.exit(1);
if (check) console.log(`sync-version: all copies at ${version}`);
