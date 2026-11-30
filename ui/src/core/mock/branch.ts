/**
 * TypeScript port of the branch rule of commands.md section 4.4: `branchPrefix + slug(title)`.
 *
 * The core transliterates with the `deunicode` crate. The mock uses NFKD plus the removal of
 * combining marks, which is the same for Latin scripts with diacritics and differs for the rest:
 * a Cyrillic, Greek or CJK character is dropped here (the core would transliterate it).
 */
const MAX_SLUG = 50;

export function slugify(title: string, cardId: string): string {
  const ascii = title.normalize('NFKD').replace(/[̀-ͯ]/g, '').toLowerCase();
  let slug = ascii.replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '');
  if (slug.length > MAX_SLUG) {
    const head = slug.slice(0, MAX_SLUG + 1);
    const cut = head.lastIndexOf('-');
    slug = cut > 0 ? head.slice(0, cut) : slug.slice(0, MAX_SLUG);
    slug = slug.replace(/-+$/g, '');
  }
  return slug === '' ? `card-${cardId.slice(0, 8)}` : slug;
}

export function branchFor(prefix: string, title: string, cardId: string): string {
  return prefix + slugify(title, cardId);
}
