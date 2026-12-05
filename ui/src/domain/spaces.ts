import type { BoardId } from '../core/types';

/** A stable colour for a space, taken from its ID: the same ID always gives the same colour. */
export function spaceColor(id: BoardId): string {
  let hash = 0;
  for (const ch of id) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  const hue = hash % 360;
  return `hsl(${hue} 52% 34%)`;
}

/** The first letter of a space's name, in upper case. */
export function monogram(name: string): string {
  const first = [...name.trim()][0];
  return first ? first.toUpperCase() : '?';
}
