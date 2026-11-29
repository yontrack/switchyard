#!/usr/bin/env node
// Builds switchyard-relay and copies it to core/binaries/switchyard-relay-<host triple>,
// where Tauri's bundle.externalBin expects it. Portable: Node only.
//
// Profile: release unless the caller is a debug build. Tauri sets TAURI_ENV_DEBUG
// ("true" or "false") for beforeBuildCommand and beforeDevCommand; --debug or
// --release on this script's command line override it.
// Only `-p switchyard-relay` is built, never --workspace (contracts README errata 5).
import './rust-path.mjs';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, chmodSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const debug = args.includes('--debug')
  ? true
  : args.includes('--release')
    ? false
    : process.env.TAURI_ENV_DEBUG === 'true';

const vv = spawnSync('rustc', ['-vV'], { cwd: root, encoding: 'utf8' });
const triple = vv.stdout?.match(/^host:\s*(\S+)/m)?.[1];
if (vv.status !== 0 || !triple) {
  console.error('build-relay: cannot read the host triple from `rustc -vV`');
  process.exit(1);
}

const cargoArgs = ['build', '-p', 'switchyard-relay', ...(debug ? [] : ['--release'])];
console.error(`build-relay: cargo ${cargoArgs.join(' ')} (${triple})`);
if (spawnSync('cargo', cargoArgs, { cwd: root, stdio: 'inherit' }).status !== 0) {
  console.error('build-relay: cargo build failed');
  process.exit(1);
}

const exe = process.platform === 'win32' ? '.exe' : '';
const src = join(root, 'target', debug ? 'debug' : 'release', `switchyard-relay${exe}`);
const destDir = join(root, 'core', 'binaries');
const dest = join(destDir, `switchyard-relay-${triple}${exe}`);
mkdirSync(destDir, { recursive: true });
copyFileSync(src, dest);
chmodSync(dest, 0o755);
console.error(`build-relay: ${dest}`);
