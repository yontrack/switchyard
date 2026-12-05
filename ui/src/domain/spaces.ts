import type { BoardId } from '../core/types';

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

/** The first letter of a space's name, in upper case. */
export function monogram(name: string): string {
  const first = [...name.trim()][0];
  return first ? first.toUpperCase() : '?';
}
