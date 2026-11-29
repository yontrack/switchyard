#!/usr/bin/env node
// `npm run tauri -- <args>`: runs the Tauri CLI. For `dev` it first builds the relay.
//
// Why: `tauri dev` starts `cargo run` at the same time as beforeDevCommand, and the
// app's build script needs core/binaries/switchyard-relay-<triple> to exist already.
// A beforeDevCommand would race with it. `tauri build` runs beforeBuildCommand to
// completion before compiling, so the relay is built there (see core/tauri.conf.json).
import './rust-path.mjs';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const npm = process.platform === 'win32';

if (args[0] === 'dev') {
  const r = spawnSync(process.execPath, [join(root, 'scripts', 'build-relay.mjs'), '--debug'], {
    cwd: root,
    stdio: 'inherit',
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
}

const bin = join(root, 'node_modules', '.bin', npm ? 'tauri.cmd' : 'tauri');
const r = spawnSync(bin, args, { cwd: root, stdio: 'inherit', shell: npm });
if (r.error) {
  console.error(`tauri: ${r.error.message}`);
  process.exit(1);
}
process.exit(r.status ?? 1);
