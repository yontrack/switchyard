#!/usr/bin/env node
// `node scripts/screenshots.mjs [--no-build] [--settle <seconds>] [shot...]`
//
// Takes the README screenshots (docs/images/) from an isolated debug build of Switchyard:
// test mode, the fake CLI, and a fresh temporary data directory per shot, seeded by
// `seed-screenshots`. It never touches the real data directory nor runs the real `claude`.
//
// For each shot: seed a temporary directory, launch the app's binary with SWITCHYARD_TEST_MODE,
// SWITCHYARD_DATA_DIR, SWITCHYARD_FAKE_CLI and SWITCHYARD_SCENE, wait for its window, capture
// that window only (`screencapture -l`), quit the app with SIGTERM (a clean quit), and delete
// the temporary directory. No click or keystroke is sent to the desktop.
//
// Shots: board, terminal, permission, attachments (default: all four).
import './rust-path.mjs';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SHOTS = {
  board: 'board.png',
  terminal: 'card-terminal.png',
  permission: 'needs-permission.png',
  attachments: 'draft-attachments.png',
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

// The window number, once the window is on screen.
async function waitForWindow(pid, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const r = spawnSync('swift', [join(root, 'scripts', 'window-id.swift'), String(pid)], {
      encoding: 'utf8',
    });
    if (r.status === 0 && r.stdout.trim() !== '') return r.stdout.trim();
    await sleep(500);
  }
  throw new Error('the app window did not appear');
}

async function waitForExit(child, timeoutMs) {
  if (child.exitCode !== null || child.signalCode !== null) return true;
  return Promise.race([
    new Promise((resolve) => child.once('exit', () => resolve(true))),
    sleep(timeoutMs).then(() => false),
  ]);
}

async function takeShot(shot) {
  const out = mkdtempSync(join(tmpdir(), 'switchyard-shot-'));
  let child = null;
  try {
    const env = {};
    const printed = run(seeder, [
      '--out',
      out,
      '--shot',
      shot,
      '--fake-cli',
      fake,
      '--relay',
      relay,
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
    const windowId = await waitForWindow(child.pid, 60_000);
    await sleep(settleSeconds * 1000);
    const target = join(root, 'docs', 'images', SHOTS[shot]);
    mkdirSync(dirname(target), { recursive: true });
    run('screencapture', ['-x', '-o', '-l', windowId, target]);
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
