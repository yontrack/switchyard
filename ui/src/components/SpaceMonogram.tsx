import { type SpaceIconSource, spaceIcon } from '../domain/spaces';

/** A space's icon: one or two characters on the space's colour. Decorative. */
export function SpaceMonogram({
  space,
  small = false,
}: {
  space: SpaceIconSource;
  /** The inline size, for the space line of a card. */
  small?: boolean;
}) {
  const icon = spaceIcon(space);
  const classes = ['monogram'];
  if (small) classes.push('monogram--small');
  if ([...icon.text].length > 1) classes.push('monogram--two');
  return (
    <span
      className={classes.join(' ')}
      style={{ background: icon.background, color: icon.color }}
      aria-hidden="true"
    >
      {icon.text}
    </span>
  );
}
