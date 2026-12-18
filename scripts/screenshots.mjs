#!/usr/bin/env node
// `node scripts/screenshots.mjs [--no-build] [--settle <seconds>] [shot...]`
//
// Takes the README screenshots (docs/images/) from an isolated debug build of Switchyard:
// test mode, the fake CLI, and a fresh temporary data directory per shot, seeded by
// `seed-screenshots`. It never touches the real data directory nor runs the real `claude`.
//
// For each shot: seed a temporary directory (the seeder writes the scene, with a `snapshot` for the
// output PNG and `settleMs`), launch the app's binary with SWITCHYARD_TEST_MODE,
// SWITCHYARD_DATA_DIR, SWITCHYARD_FAKE_CLI and SWITCHYARD_SCENE, and wait for it to exit. The app
// renders its own web view to the PNG (WKWebView takeSnapshot, 2x, off screen, so no Screen
// Recording permission is needed), then quits cleanly: exit 0 once the file is written, 3 if the
// snapshot failed. On a timeout the script sends SIGTERM and fails. The temporary directory is
// deleted. No click or keystroke is sent to the desktop.
//
// Shots: space, rail, card, terminal, permission, attachments, remote-control, settings-instructions, instructions-preview, space-icon, card-notes, space-notes, card-shell
// (default: all of them).
import './rust-path.mjs';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SHOTS = {
  space: 'space.png',
  rail: 'rail.png',
  card: 'card-open.png',
  terminal: 'card-terminal.png',
  permission: 'needs-permission.png',
  attachments: 'draft-attachments.png',
  'remote-control': 'remote-control.png',
  'settings-instructions': 'settings-instructions.png',
  'instructions-preview': 'instructions-preview.png',
  'space-icon': 'space-icon.png',
  'card-notes': 'card-notes.png',
  'space-notes': 'space-notes.png',
  'card-shell': 'card-shell.png',
};

const args = process.argv.slice(2);
let build = true;
let settleSeconds = 8;
const wanted = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--no-build') build = false;
  else if (args[i] === '--settle') settleSeconds = Number(args[++i]);
  else if (args[i] in SHOTS) wanted.push(args[i]);
  else {
    console.error(`screenshots: unknown argument ${args[i]}`);
    process.exit(2);
  }
}
const shots = wanted.length > 0 ? wanted : Object.keys(SHOTS);

function run(cmd, cmdArgs, options = {}) {
  const r = spawnSync(cmd, cmdArgs, { cwd: root, encoding: 'utf8', ...options });
  if (r.status !== 0) {
    throw new Error(`${cmd} ${cmdArgs.join(' ')} failed (${r.status}): ${r.stderr ?? ''}`);
  }
  return r.stdout ?? '';
}

// `/tmp` keeps the paths on screen short; the per-user temporary directory is the fallback.
const shortTmp = existsSync('/tmp') ? '/tmp' : tmpdir();

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const debug = join(root, 'target', 'debug');
const app = join(debug, 'bundle', 'macos', 'Switchyard.app', 'Contents', 'MacOS', 'switchyard');
const seeder = join(debug, 'seed-screenshots');
const fake = join(debug, 'switchyard-fake-cli');
const relay = join(debug, 'switchyard-relay');

if (build) {
  run(
    'cargo',
    [
      'build',
      '-p',
      'switchyard-fake-cli',
      '-p',
      'switchyard-relay',
      '-p',
      'switchyard-e2e',
      '--bin',
      'seed-screenshots',
    ],
    { stdio: 'inherit' },
  );
  run('npm', ['run', 'build:debug'], { stdio: 'inherit' });
}
for (const path of [app, seeder, fake, relay]) {
  if (!existsSync(path)) {
    console.error(`screenshots: ${path} is missing; run without --no-build`);
    process.exit(1);
  }
}

async function waitForExit(child, timeoutMs) {
  if (child.exitCode !== null || child.signalCode !== null) return true;
  return Promise.race([
    new Promise((resolve) => child.once('exit', () => resolve(true))),
    sleep(timeoutMs).then(() => false),
  ]);
}

async function takeShot(shot) {
  // A short directory: the instructions shots show `file://` URLs under it.
  const out = mkdtempSync(join(shortTmp, 'sy-'));
  let child = null;
  try {
    const env = {};
    const target = join(root, 'docs', 'images', SHOTS[shot]);
    mkdirSync(dirname(target), { recursive: true });
    const printed = run(seeder, [
      '--out',
      out,
      '--shot',
      shot,
      '--fake-cli',
      fake,
      '--relay',
      relay,
      '--snapshot',
      target,
      '--settle-ms',
      String(Math.round(settleSeconds * 1000)),
    ]);
    for (const line of printed.split('\n')) {
      const m = /^(SWITCHYARD_[A-Z_]+|TMPDIR|HOME)=(.*)$/.exec(line.trim());
      if (m) env[m[1]] = m[2];
    }
    for (const name of ['SWITCHYARD_DATA_DIR', 'SWITCHYARD_FAKE_CLI', 'SWITCHYARD_SCENE']) {
      if (!env[name]) throw new Error(`the seeder did not print ${name}`);
    }
    child = spawn(app, [], {
      cwd: out,
      env: { ...process.env, ...env, SWITCHYARD_TEST_MODE: '1' },
      stdio: ['ignore', 'ignore', 'inherit'],
    });
    child.once('error', () => {});
    // The app renders its own web view and quits: exit 0 once the file is written.
    const exited = await waitForExit(child, 60_000 + settleSeconds * 1000);
    if (!exited) throw new Error('the app did not write its snapshot and quit in time');
    if (child.exitCode !== 0) {
      throw new Error(`the app exited with ${child.exitCode ?? child.signalCode} (3: snapshot failed)`);
    }
    if (!existsSync(target)) throw new Error(`the snapshot ${target} was not written`);
    const kb = Math.round(statSync(target).size / 1024);
    console.log(`${shot}: ${target} (${kb} KB)`);
    if (kb > 600) console.warn(`${shot}: larger than the 500 KB guideline`);
  } finally {
    if (child && child.exitCode === null) {
      child.kill('SIGTERM');
      if (!(await waitForExit(child, 15_000))) {
        console.error(
          `screenshots: the app (pid ${child.pid}) did not quit within 15 s; quit it by hand`,
        );
        process.exitCode = 1;
      }
    }
    rmSync(out, { recursive: true, force: true });
  }
}

for (const shot of shots) {
  await takeShot(shot);
}
