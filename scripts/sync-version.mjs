#!/usr/bin/env node
// Copies the workspace version from the root Cargo.toml into ui/package.json
// (and the root package.json when present). With --check, writes nothing and
// exits 1 when a copy differs. No dependencies; portable.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const check = process.argv.includes('--check');

const cargo = readFileSync(join(root, 'Cargo.toml'), 'utf8');
const section = cargo.match(/^\[workspace\.package\]([\s\S]*?)(?=^\[|(?![\s\S]))/m);
const version = section?.[1].match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) {
  console.error('sync-version: no version in [workspace.package] of Cargo.toml');
  process.exit(2);
}

let drift = false;
for (const rel of ['ui/package.json', 'package.json']) {
  const file = join(root, rel);
  if (!existsSync(file)) continue;
  const pkg = JSON.parse(readFileSync(file, 'utf8'));
  if (pkg.version === version) continue;
  if (check) {
    console.error(`sync-version: ${rel} has ${pkg.version}, Cargo.toml has ${version}`);
    drift = true;
  } else {
    pkg.version = version;
    writeFileSync(file, JSON.stringify(pkg, null, 2) + '\n');
    console.log(`sync-version: ${rel} -> ${version}`);
  }
}
if (check && drift) process.exit(1);
if (check) console.log(`sync-version: all copies at ${version}`);
