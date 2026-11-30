import { useId } from 'react';
import type { BoardRepository, RepositoryId } from '../core/types';
import { primaryOfSelection, repositoryLabel } from '../domain/repositories';
import { Icon } from './icons';

/**
 * The card's directory section (issue #4, decisions 6 to 9): a checkbox per repository of the
 * board. A card only selects; it never adds a path or changes a repository's settings.
 */
export function RepositoryChecklist({
  repositories,
  checked,
  onToggle,
  disabled = false,
  onOpenSettings,
  branchName,
}: {
  repositories: readonly BoardRepository[];
  checked: ReadonlySet<RepositoryId>;
  onToggle: (id: RepositoryId) => void;
  disabled?: boolean;
  onOpenSettings: () => void;
  /** The branch the card's worktrees are named after, when the card is read from the core. */
  branchName?: string | null;
}) {
  const legend = useId();
  if (repositories.length === 0) {
    return (
      <div className="repo-select" aria-labelledby={legend}>
        <h3 id={legend} className="repo-select__legend">
          Repositories
        </h3>
        <p className="muted">
          This board has no repositories.{' '}
          <button
            type="button"
            className="link"
            title="Open the board settings to add a repository"
            onClick={onOpenSettings}
          >
            <Icon name="settings" />
            Open board settings
          </button>{' '}
          to add one.
        </p>
      </div>
    );
  }
  const primary = primaryOfSelection(repositories, checked);
  return (
    <fieldset className="repo-select" disabled={disabled}>
      <legend className="repo-select__legend">Repositories</legend>
      <ul className="repo-select__list">
        {repositories.map((repo) => {
          const label = repositoryLabel(repo);
          return (
            <li key={repo.id} className="repo-select__item">
              <label>
                <input
                  type="checkbox"
                  checked={checked.has(repo.id)}
                  onChange={() => onToggle(repo.id)}
                />{' '}
                <span>{label}</span>
              </label>
              {repo.primary && (
                <span
                  className="muted"
                  title="The board's default repository, preselected on new cards"
                >
                  {' '}
                  ★ board default
                </span>
              )}
              {primary?.id === repo.id && (
                <span className="repo-select__badge">Session directory</span>
              )}
              <span className="muted repo-select__path" title={repo.path}>
                {repo.path}
              </span>
            </li>
          );
        })}
      </ul>
      {primary === null ? (
        <p className="muted">Select a repository to start the card.</p>
      ) : (
        <p className="muted">
          The session starts in a new worktree of <strong>{repositoryLabel(primary)}</strong>
          {branchName ? (
            <>
              , on branch <code>{branchName}</code>
            </>
          ) : (
            ', on a branch named after the title'
          )}
          . The branch follows the title until the first start.
        </p>
      )}
    </fieldset>
  );
}
