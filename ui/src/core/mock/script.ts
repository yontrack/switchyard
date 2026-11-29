/** Terminal text of the scripted fake session (ANSI, as a real CLI would print it). */

const ESC = '\x1b[';
const dim = (s: string) => `${ESC}2m${s}${ESC}0m`;
const bold = (s: string) => `${ESC}1m${s}${ESC}0m`;
const red = (s: string) => `${ESC}31m${s}${ESC}0m`;
const green = (s: string) => `${ESC}32m${s}${ESC}0m`;
const yellow = (s: string) => `${ESC}33m${s}${ESC}0m`;

export const SCRIPT_TEXT = {
  banner: (): string =>
    `${bold('Fake agent')} ${dim('(mock core, not a real Claude Code session)')}\r\n\r\n`,
  trustPrompt: (): string =>
    `${yellow('Do you trust the files in this folder?')}\r\n` +
    `${dim('  1. Yes, proceed   2. No, exit')}\r\n`,
  started: (): string =>
    `${dim('>')} Find out why the checkout test fails intermittently\r\n\r\n` +
    `${green('●')} Read tests/checkout.spec.ts\r\n` +
    `${green('●')} Read src/cart/totals.ts\r\n` +
    `${green('●')} The test races the price refresh.\r\n`,
  permission: (): string =>
    `\r\nEdit tests/checkout.spec.ts\r\n` +
    `${red('- expect(total()).toBe(42)')}\r\n` +
    `${green('+ await refreshed(); expect(total()).toBe(42)')}\r\n` +
    `${yellow('Do you want to make this edit?')}\r\n` +
    `❯ 1. Yes\r\n  2. Yes, and don't ask again this session\r\n  3. No, and tell the agent what to change\r\n`,
  granted: (): string => `\r\n${green('●')} Edited tests/checkout.spec.ts\r\n`,
  stopped: (): string => `${green('●')} Done. The test now waits for the refresh.\r\n\r\n> `,
  ended: (): string => `\r\n${dim('Session ended.')}\r\n`,
  stopRequested: (): string => `\r\n${dim('Stopped.')}\r\n`,
};
