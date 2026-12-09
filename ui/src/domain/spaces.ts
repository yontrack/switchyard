import type { Board, BoardId } from '../core/types';

/** Saturation and starting lightness of the monogram colours, in percent. */
const SATURATION = 52;
const LIGHTNESS = 34;
/** WCAG AA for small text, with a margin: the monogram is 12 px bold white text. */
const MIN_CONTRAST = 4.6;

/** The hue of a space, taken from its ID: the same ID always gives the same hue. */
export function spaceHue(id: BoardId): number {
  let hash = 0;
  for (const ch of id) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  return hash % 360;
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const sat = s / 100;
  const light = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sat * Math.min(light, 1 - light);
  const f = (n: number) => light - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0), f(8), f(4)].map((v) => Math.round(v * 255)) as [number, number, number];
}

/** WCAG relative luminance of an sRGB colour given as 0-255 channels. */
export function relativeLuminance([r, g, b]: readonly [number, number, number]): number {
  const lin = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** Contrast ratio of white text on the colour. */
function contrastWithWhite(rgb: readonly [number, number, number]): number {
  return 1.05 / (relativeLuminance(rgb) + 0.05);
}

const hex = (rgb: readonly number[]) =>
  `#${rgb.map((c) => c.toString(16).padStart(2, '0')).join('')}`;

/**
 * The monogram colour of a hue, as `#rrggbb`: the hue at 52% saturation, darkened from 34%
 * lightness until white text on it reaches 4.5:1 (yellows and greens are light at the same
 * lightness, so they come out darker).
 */
export function hueColor(hue: number): string {
  let lightness = LIGHTNESS;
  let rgb = hslToRgb(hue, SATURATION, lightness);
  while (contrastWithWhite(rgb) < MIN_CONTRAST && lightness > 0) {
    lightness -= 1;
    rgb = hslToRgb(hue, SATURATION, lightness);
  }
  return hex(rgb);
}

/** A stable colour for a space, taken from its ID: the same ID always gives the same colour. */
export function spaceColor(id: BoardId): string {
  return hueColor(spaceHue(id));
}

const isAlphanumeric = (ch: string) => /^[\p{L}\p{N}]$/u.test(ch);

/** The words of a name: split on whitespace, `-`, `_`, `.` and `/`. */
function words(name: string): string[] {
  const parts = name.split(/[\s\-_./]+/u).filter((w) => w.length > 0);
  if (parts.length !== 1) return parts;
  // One word: split camel case ("YontrackSwitchyard"), but only from a capital start, so that
  // "iOS" stays one word.
  const only = parts[0] ?? '';
  if (!/^\p{Lu}/u.test(only)) return parts;
  return only.split(/(?<=[\p{Ll}\p{N}])(?=\p{Lu})/u);
}

/**
 * The derived icon text of a space (commands.md 4.2, "Space icon"): the initials of its first
 * two words ("Mobile app" gives "MA"), or the first two letters of a one-word name ("Sw"). A
 * name that starts with a symbol, such as an emoji, gives that symbol alone; a blank name, "?".
 */
export function monogram(name: string): string {
  const trimmed = name.trim();
  const first = [...trimmed][0];
  if (first === undefined) return '?';
  if (!isAlphanumeric(first)) return first;
  const [one, two] = words(trimmed);
  const second = two !== undefined ? [...two][0] : undefined;
  if (second !== undefined && isAlphanumeric(second)) {
    return first.toUpperCase() + second.toUpperCase();
  }
  const next = [...(one ?? '')][1];
  if (next !== undefined && isAlphanumeric(next)) return first.toUpperCase() + next.toLowerCase();
  return first.toUpperCase();
}

/** What draws a space's icon; the custom fields are absent where only the name is known. */
export type SpaceIconSource = Pick<Board, 'id' | 'name'> &
  Partial<Pick<Board, 'iconText' | 'iconColor'>>;

/** Near-black text, for a custom colour too light for white. */
const DARK_TEXT = '#1a1a1a';

function parseHex(color: string): [number, number, number] | null {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(color);
  if (!m) return null;
  return [parseInt(m[1] ?? '0', 16), parseInt(m[2] ?? '0', 16), parseInt(m[3] ?? '0', 16)];
}

/** The text colour on a background: white, or near-black when white is below 4.5:1. */
export function iconTextColor(background: string): string {
  const rgb = parseHex(background);
  if (rgb === null) return '#ffffff';
  return contrastWithWhite(rgb) >= 4.5 ? '#ffffff' : DARK_TEXT;
}

/** The icon of a space as drawn: the custom text and colour, else the derived ones. */
export function spaceIcon(space: SpaceIconSource): {
  text: string;
  background: string;
  color: string;
} {
  const text = space.iconText ?? monogram(space.name);
  const background = space.iconColor ?? spaceColor(space.id);
  return { text, background, color: iconTextColor(background) };
}

/** Checks a custom icon text as the core does: trimmed, at most 2 characters, no space. */
export function iconTextProblem(raw: string): string | null {
  const text = raw.trim();
  if ([...text].length > 2) return 'At most 2 characters.';
  if (/[\s\p{Cc}]/u.test(text)) return 'No spaces.';
  return null;
}
