import { useEffect, useRef, useState } from 'react';
import type { CardDetail, CardDirectoryInput, DirectoryInfo } from '../core/types';
import { useCore } from '../state/AppProvider';

/** One editable line of the directories list: the primary one, or an additional one. */
export interface DirRow {
  key: number;
  role: 'primary' | 'additional';
  path: string;
  mode: 'inPlace' | 'newWorktree';
  branchName: string;
}

export function emptyPrimary(path = ''): DirRow {
  return { key: 0, role: 'primary', path, mode: 'inPlace', branchName: '' };
}

export function rowsFromCard(card: CardDetail): DirRow[] {
  const rows: DirRow[] = card.directories.map((d, i) => ({
    key: i,
    role: d.role,
    path: d.path,
    mode: d.mode,
    branchName: d.branchName ?? '',
  }));
  return rows.length > 0 ? rows : [emptyPrimary()];
}

/** The rows that have a path, as the contract's `CardDirectoryInput`. */
export function rowsToInputs(rows: DirRow[]): CardDirectoryInput[] {
  return rows
    .filter((r) => r.path.trim() !== '')
    .map((r) => ({
      role: r.role,
      path: r.path.trim(),
      mode: r.mode,
      ...(r.mode === 'newWorktree' ? { branchName: r.branchName.trim() } : {}),
    }));
}

export type Inspections = Record<string, DirectoryInfo | undefined>;

/** `directory_inspect` for every path in the rows; the answers are kept by path. */
export function useInspections(rows: DirRow[]): Inspections {
  const core = useCore();
  const [infos, setInfos] = useState<Inspections>({});
  const asked = useRef(new Set<string>());
  const wanted = rows
    .map((r) => r.path.trim())
    .filter((p) => p !== '')
    .join('\u0000');
  useEffect(() => {
    for (const path of wanted.split('\u0000').filter((p) => p !== '')) {
      if (asked.current.has(path)) continue;
      asked.current.add(path);
      core.directoryInspect({ path }).then(
        (info) => setInfos((m) => ({ ...m, [path]: info })),
        () => asked.current.delete(path),
      );
    }
  }, [core, wanted]);
  return infos;
}

export function isMissing(info: DirectoryInfo | undefined): boolean {
  return info !== undefined && (!info.exists || !info.isDirectory);
}

export function notGit(info: DirectoryInfo | undefined): boolean {
  return info !== undefined && info.exists && info.gitRoot === null;
}

/** True while the rows cannot be saved: a missing folder, or a worktree with no branch name. */
export function rowsBlocked(rows: DirRow[], infos: Inspections): boolean {
  return rows.some((r) => {
    const path = r.path.trim();
    if (path === '') return false;
    return (
      isMissing(infos[path]) ||
      (r.mode === 'newWorktree' && (notGit(infos[path]) || r.branchName.trim() === ''))
    );
  });
}

const label = (row: DirRow, index: number) =>
  row.role === 'primary' ? 'Primary' : `Additional ${index}`;

interface Props {
  rows: DirRow[];
  onChange: (rows: DirRow[]) => void;
  infos: Inspections;
}

/** The directories of a card: Browse, mode, branch name and "Add directory". Controlled. */
export function DirectoryRows({ rows, onChange, infos }: Props) {
  const core = useCore();
  const nextKey = useRef(100);

  function update(key: number, patch: Partial<DirRow>) {
    onChange(rows.map((r) => (r.key === key ? { ...r, ...patch } : r)));
  }

  async function browse(key: number) {
    const picked = await core.dialogPickDirectory({ title: 'Choose a directory' });
    if (picked) update(key, { path: picked });
  }

  // A worktree needs a git repository: a path found not to be one falls back to "in place".
  const fallback = rows.find((r) => r.mode === 'newWorktree' && notGit(infos[r.path.trim()]));
  useEffect(() => {
    if (fallback) {
      onChange(rows.map((r) => (r.key === fallback.key ? { ...r, mode: 'inPlace' } : r)));
    }
  });

  return (
    <>
      {rows.map((row, index) => {
        const name = label(row, index);
        const path = row.path.trim();
        const info = infos[path];
        const missing = path !== '' && isMissing(info);
        const plain = path !== '' && notGit(info);
        const noteId = `dir-note-${row.key}`;
        return (
          <div key={row.key} className="dirs__row">
            <span className="dirs__role">{name}</span>
            <input
              className="input"
              aria-label={`${name} directory path`}
              aria-invalid={missing || undefined}
              aria-describedby={missing || plain ? noteId : undefined}
              value={row.path}
              onChange={(e) => update(row.key, { path: e.target.value })}
              placeholder="/path/to/repository"
            />
            <button type="button" className="btn" onClick={() => void browse(row.key)}>
              Browse
            </button>
            <select
              className="input"
              aria-label={`${name} mode`}
              value={row.mode}
              onChange={(e) =>
                update(row.key, {
                  mode: e.target.value === 'newWorktree' ? 'newWorktree' : 'inPlace',
                })
              }
            >
              <option value="inPlace">Work in place</option>
              <option value="newWorktree" disabled={plain}>
                New worktree
              </option>
            </select>
            {row.mode === 'newWorktree' && (
              <input
                className="input"
                aria-label={`${name} branch name`}
                value={row.branchName}
                onChange={(e) => update(row.key, { branchName: e.target.value })}
                placeholder="new branch name"
              />
            )}
            {row.role === 'additional' && (
              <button
                type="button"
                className="btn btn--ghost"
                onClick={() => onChange(rows.filter((r) => r.key !== row.key))}
                aria-label={`Remove additional directory ${index}`}
              >
                Remove
              </button>
            )}
            {missing && (
              <p id={noteId} role="alert" className="form__error dirs__note">
                This folder does not exist.
              </p>
            )}
            {plain && (
              <p id={noteId} className="muted dirs__note">
                Not a git repository, so a new worktree is not available. The agent works in place.
              </p>
            )}
          </div>
        );
      })}
      <div className="dirs__actions">
        <button
          type="button"
          className="btn"
          onClick={() => {
            nextKey.current += 1;
            onChange([
              ...rows,
              {
                key: nextKey.current,
                role: 'additional',
                path: '',
                mode: 'inPlace',
                branchName: '',
              },
            ]);
          }}
        >
          Add directory
        </button>
      </div>
    </>
  );
}
