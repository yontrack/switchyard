import { describe, expect, it } from 'vitest';
import cssModule from '../styles.css?raw';
import { hueColor } from './spaces';

const css: string = cssModule;

function variable(name: string): string {
  const match = new RegExp(`${name}:\\s*(#[0-9a-fA-F]{6})`).exec(css);
  if (!match?.[1]) throw new Error(`${name} is not a hex colour in styles.css`);
  return match[1];
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * (r ?? 0) + 0.7152 * (g ?? 0) + 0.0722 * (b ?? 0);
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}

const STATE_VARS = {
  draft: '--st-draft',
  starting: '--st-starting',
  running: '--st-running',
  needsPermission: '--st-permission',
  waitingForMe: '--st-waiting',
  stuck: '--st-stuck',
  failed: '--st-failed',
  ended: '--st-ended',
  stopped: '--st-stopped',
} as const;

const SURFACES = {
  card: '--bg-card',
  'card hover': '--bg-card-hover',
  column: '--bg-column',
  drawer: '--bg-drawer',
  app: '--bg',
} as const;

describe('N10: state badge colours meet WCAG AA (4.5:1 for small text)', () => {
  for (const [state, name] of Object.entries(STATE_VARS)) {
    for (const [surface, bg] of Object.entries(SURFACES)) {
      it(`${state} on ${surface}`, () => {
        expect(contrast(variable(name), variable(bg))).toBeGreaterThanOrEqual(4.5);
      });
    }
  }

  it('the secondary text colour passes on the same surfaces', () => {
    for (const bg of Object.values(SURFACES)) {
      expect(contrast(variable('--text-dim'), variable(bg))).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe('the shell accent (issue #37) meets WCAG AA (4.5:1)', () => {
  for (const [surface, bg] of Object.entries(SURFACES)) {
    it(`on the ${surface}`, () => {
      expect(contrast(variable('--shell'), variable(bg))).toBeGreaterThanOrEqual(4.5);
    });
  }
  it('on the terminal and the shell pane', () => {
    expect(contrast(variable('--shell'), variable('--bg-terminal'))).toBeGreaterThanOrEqual(4.5);
  });
});

describe('the Notes column of a space (commands.md 4.19) meets WCAG AA (4.5:1)', () => {
  const NOTE_SURFACES = {
    column: '--bg-notes',
    note: '--note-bg',
    'note hover': '--note-bg-hover',
  } as const;
  for (const [surface, bg] of Object.entries(NOTE_SURFACES)) {
    it(`the accent, the text and the secondary text on the ${surface}`, () => {
      expect(contrast(variable('--note'), variable(bg))).toBeGreaterThanOrEqual(4.5);
      expect(contrast(variable('--text'), variable(bg))).toBeGreaterThanOrEqual(4.5);
      expect(contrast(variable('--text-dim'), variable(bg))).toBeGreaterThanOrEqual(4.5);
    });
  }

  it('the accent on the Start task button', () => {
    const start = /\.note__start \{[^}]*background:\s*(#[0-9a-fA-F]{6})/.exec(css);
    expect(start?.[1]).toBeDefined();
    expect(contrast(variable('--note'), start?.[1] ?? '')).toBeGreaterThanOrEqual(4.5);
  });
});

describe('space monograms: white 12 px bold text meets WCAG AA (4.5:1) on every hue', () => {
  it('passes for each hue from 0 to 359', () => {
    const failing: string[] = [];
    for (let hue = 0; hue < 360; hue++) {
      const colour = hueColor(hue);
      const ratio = contrast('#ffffff', colour);
      if (ratio < 4.5) failing.push(`${hue}: ${colour} ${ratio.toFixed(2)}`);
    }
    expect(failing).toEqual([]);
  });

  it('keeps the colour of a hue that already passes at 34% lightness', () => {
    // Blue is dark at 34% lightness already: it is not darkened further.
    expect(contrast('#ffffff', hueColor(220))).toBeGreaterThan(7);
  });
});
