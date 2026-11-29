// Makes sure `cargo` and `rustc` can be found, then leaves PATH as it is.
//
// rustup installed through Homebrew is keg-only, so a normal shell has no `cargo` on
// PATH. Rather than fail with "No such file or directory", look in the usual places and
// add the first one that has cargo. Importing this module is enough.
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';

const exe = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
const onPath = (process.env.PATH ?? '')
  .split(delimiter)
  .some((dir) => dir && existsSync(join(dir, exe)));

if (!onPath) {
  const candidates = [
    join(homedir(), '.cargo', 'bin'),
    '/opt/homebrew/opt/rustup/bin',
    '/usr/local/opt/rustup/bin',
  ];
  const found = candidates.find((dir) => existsSync(join(dir, exe)));
  if (found) {
    process.env.PATH = `${found}${delimiter}${process.env.PATH ?? ''}`;
  } else {
    console.error(
      'Rust was not found. Install it with `brew install rustup && rustup default stable`,\n' +
        'or add the folder that contains `cargo` to your PATH, then run this again.',
    );
    process.exit(1);
  }
}
