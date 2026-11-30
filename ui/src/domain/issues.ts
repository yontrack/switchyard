/** "N imported", plus "M already on this board" when the core skipped some (issue #14). */
export function importSummary(imported: number, skipped: number): string {
  return skipped > 0
    ? `${imported} imported, ${skipped} already on this board`
    : `${imported} imported`;
}

/** Why the board cannot import issues yet, or null when it can. */
export function importBlocker(activeColumns: number, repositories: number): string | null {
  if (activeColumns === 0) return 'Add a column to import issues.';
  if (repositories === 0) return 'Add a repository in Board settings to import issues.';
  return null;
}
