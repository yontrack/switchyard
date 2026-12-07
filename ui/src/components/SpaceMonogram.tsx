import type { Board } from '../core/types';
import { monogram, spaceColor } from '../domain/spaces';

/** A space's icon: the first letter of its name on the space's colour. Decorative. */
export function SpaceMonogram({
  space,
  small = false,
}: {
  space: Pick<Board, 'id' | 'name'>;
  /** The inline size, for the space line of a card. */
  small?: boolean;
}) {
  return (
    <span
      className={small ? 'monogram monogram--small' : 'monogram'}
      style={{ background: spaceColor(space.id) }}
      aria-hidden="true"
    >
      {monogram(space.name)}
    </span>
  );
}
