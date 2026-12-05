/** "N imported", plus "M already on this space" when the core skipped some (issue #14). */
export function importSummary(imported: number, skipped: number): string {
  return skipped > 0
    ? `${imported} imported, ${skipped} already on this space`
    : `${imported} imported`;
}

/** Why the space cannot import issues yet, or null when it can. */
export function importBlocker(repositories: number): string | null {
  if (repositories === 0) return 'Add a repository in Space settings to import issues.';
  return null;
}
