import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { toCoreError } from '../core/api';
import type {
  BoardId,
  BoardRepository,
  Column,
  CoreError,
  GitHubIssuePage,
  GitHubMilestone,
  GitHubProblem,
  GitHubRepository,
  RepositoryId,
} from '../core/types';
import { GITHUB_PROBLEM_TEXT, userMessage } from '../domain/errors';
import { importSummary } from '../domain/issues';
import { repositoryLabel } from '../domain/repositories';
import { useApp, useCore } from '../state/AppProvider';
import { Dialog } from './Dialog';
import { CheckMenu } from './Menu';

/** Issues are listed 100 at a time; Load more raises the limit by as many (commands.md 4.12). */
export const ISSUE_PAGE = 100;
/** Wait for typing to pause before searching again. */
export const SEARCH_DEBOUNCE_MS = 300;

const NOT_RESOLVED: Record<'notGitHub' | 'failed', string> = {
  notGitHub: 'not on GitHub',
  failed: 'GitHub could not resolve it',
};

/** What to do next when gh itself is unusable: the hint shown instead of the issue list. */
function GhProblem({ problem, onRetry }: { problem: GitHubProblem; onRetry: () => void }) {
  return (
    <div className="gh-problem" role="alert">
      <p>{GITHUB_PROBLEM_TEXT[problem]}</p>
      {problem === 'ghNotFound' && (
        <p>
          Once it is installed, run <code>gh auth login</code> in a terminal to log in.
        </p>
      )}
      {problem === 'notAuthenticated' && (
        <p className="muted">
          Switchyard reaches GitHub only through your <code>gh</code> and never stores a token.
        </p>
      )}
      <button type="button" className="btn" onClick={onRetry}>
        Try again
      </button>
    </div>
  );
}

/** Any other failure: what went wrong, and a way to ask again. */
function Failure({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div className="gh-problem" role="alert">
      <p className="form__error">{message}</p>
      <button type="button" className="btn" onClick={onRetry}>
        Try again
      </button>
    </div>
  );
}

/** A GitHub error that makes the whole list unusable, as opposed to an ordinary failure. */
function ghProblemOf(error: CoreError): GitHubProblem | null {
  if (error.code !== 'githubUnavailable' || error.details?.kind !== 'github') return null;
  const { problem } = error.details;
  // notGitHub concerns one repository only: the list reports it, the dialog stays usable.
  return problem === 'ghNotFound' || problem === 'notAuthenticated' ? problem : null;
}

function defaultRepository(
  boardRepos: readonly BoardRepository[],
  github: readonly GitHubRepository[],
): RepositoryId | null {
  const resolved = (id: RepositoryId) => github.some((g) => g.repositoryId === id && g.repo);
  const primary = boardRepos.find((r) => r.primary);
  if (primary && resolved(primary.id)) return primary.id;
  return boardRepos.find((r) => resolved(r.id))?.id ?? null;
}

interface Props {
  boardId: BoardId;
  columns: Column[];
  onClose: () => void;
}

/** The milestone filter: any milestone, none, or one milestone by number. */
type MilestoneChoice = '' | 'none' | `${number}`;

function milestoneFilter(choice: MilestoneChoice): { milestone?: number; noMilestone?: true } {
  if (choice === '') return {};
  if (choice === 'none') return { noMilestone: true };
  return { milestone: Number(choice) };
}

/** `42 open issues`, then what is not shown: those already on the board, and more on GitHub. */
export function issueCountText(shown: number, onBoard: number, hasMore: boolean): string {
  const parts = [`${shown} open ${shown === 1 ? 'issue' : 'issues'}`];
  if (onBoard > 0) parts.push(`${onBoard} already on this board, not listed`);
  if (hasMore) parts.push('more on GitHub');
  return parts.join(' · ');
}

/**
 * Import GitHub issues as draft cards (issue #14). Issues already on the board are not
 * listed. After an import the dialog stays open with the result in a status line, the imported
 * issues gone from the list, so that the user can read it and import more; Close leaves.
 */
export function ImportIssuesDialog({ boardId, columns, onClose }: Props) {
  const core = useCore();
  const { state, actions } = useApp();
  const boardRepos = state.boards.find((b) => b.id === boardId)?.repositories ?? [];
  const ids = {
    repo: useId(),
    search: useId(),
    milestone: useId(),
    selectAll: useId(),
    column: useId(),
    template: useId(),
    history: useId(),
    placeholders: useId(),
  };

  const [attempt, setAttempt] = useState(0);
  const [github, setGitHub] = useState<GitHubRepository[] | null>(null);
  const [ghProblem, setGhProblem] = useState<GitHubProblem | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [repositoryId, setRepositoryId] = useState<RepositoryId | null>(null);
  const [templates, setTemplates] = useState<string[]>([]);
  const [template, setTemplate] = useState('');
  const [columnId, setColumnId] = useState<string>('');
  const [labelsOf, setLabelsOf] = useState<{ repositoryId: RepositoryId; list: string[] } | null>(
    null,
  );
  const [selectedLabels, setSelectedLabels] = useState<string[]>([]);
  const [milestonesOf, setMilestonesOf] = useState<{
    repositoryId: RepositoryId;
    list: GitHubMilestone[];
  } | null>(null);
  const [milestone, setMilestone] = useState<MilestoneChoice>('');
  const [search, setSearch] = useState('');
  const [debounced, setDebounced] = useState('');
  const [limit, setLimit] = useState(ISSUE_PAGE);
  /** The last answer of github_issues_list, for the query `key`. */
  const [answer, setAnswer] = useState<{
    key: string;
    repositoryId: RepositoryId;
    page: GitHubIssuePage | null;
    error: string | null;
  } | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const listRequest = useRef(0);
  const queryKey = JSON.stringify([
    repositoryId,
    selectedLabels,
    milestone,
    debounced.trim(),
    limit,
    reload,
    attempt,
  ]);

  // The repositories and the options, once per attempt.
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const [repos, options] = await Promise.all([
          core.githubRepositoriesList({ boardId }),
          core.issuesImportOptions({ boardId }),
        ]);
        if (cancelled) return;
        setGitHub(repos);
        setTemplates(options.templates);
        setTemplate((current) => (current === '' ? (options.templates[0] ?? '') : current));
        setColumnId((current) => (current === '' ? (options.columnId ?? '') : current));
        setRepositoryId((current) => current ?? defaultRepository(boardRepos, repos));
      } catch (e) {
        if (cancelled) return;
        const err = toCoreError(e);
        const problem = ghProblemOf(err);
        if (problem) setGhProblem(problem);
        else setLoadError(userMessage(err));
      }
    })();
    return () => {
      cancelled = true;
    };
    // boardRepos is read once, at load: the dialog lists the repositories it was opened with.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [core, boardId, attempt]);

  // The labels and the milestones of the selected repository.
  useEffect(() => {
    if (repositoryId === null) return;
    let cancelled = false;
    // The issue list reports the same failures.
    core.githubLabelsList({ repositoryId }).then(
      (list) => {
        if (!cancelled) setLabelsOf({ repositoryId, list });
      },
      () => undefined,
    );
    core.githubMilestonesList({ repositoryId }).then(
      (list) => {
        if (!cancelled) setMilestonesOf({ repositoryId, list });
      },
      () => undefined,
    );
    return () => {
      cancelled = true;
    };
  }, [core, repositoryId, attempt]);

  useEffect(() => {
    const timer = setTimeout(() => setDebounced(search), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [search]);

  // The issues; a newer request makes an older answer irrelevant.
  useEffect(() => {
    if (repositoryId === null) return;
    const request = ++listRequest.current;
    const key = queryKey;
    core
      .githubIssuesList({
        repositoryId,
        limit,
        ...(selectedLabels.length > 0 ? { labels: selectedLabels } : {}),
        ...milestoneFilter(milestone),
        ...(debounced.trim() !== '' ? { search: debounced.trim() } : {}),
      })
      .then(
        (next) => {
          if (request !== listRequest.current) return;
          setAnswer({ key, repositoryId, page: next, error: null });
        },
        (e: unknown) => {
          if (request !== listRequest.current) return;
          const err = toCoreError(e);
          const problem = ghProblemOf(err);
          if (problem) setGhProblem(problem);
          // Every failure leaves a message, so that the list never looks as if it were loading.
          setAnswer({ key, repositoryId, page: null, error: userMessage(err) });
        },
      );
    // queryKey stands for every input of the request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [core, queryKey]);

  const retry = useCallback(() => {
    setGhProblem(null);
    setLoadError(null);
    setAttempt((n) => n + 1);
  }, []);

  function chooseRepository(id: RepositoryId) {
    setRepositoryId(id);
    setSelectedLabels([]);
    setMilestone('');
    setSearch('');
    setDebounced('');
    setLimit(ISSUE_PAGE);
    setSelected(new Set());
  }

  function toggleIssue(number: number) {
    setSelected((current) => {
      const next = new Set(current);
      if (!next.delete(number)) next.add(number);
      return next;
    });
  }

  const labels = labelsOf !== null && labelsOf.repositoryId === repositoryId ? labelsOf.list : [];
  const milestones =
    milestonesOf !== null && milestonesOf.repositoryId === repositoryId ? milestonesOf.list : [];
  // The previous page stays on screen while the next one loads, for the same repository only.
  const page = answer !== null && answer.repositoryId === repositoryId ? answer.page : null;
  const listing = repositoryId !== null && answer?.key !== queryKey;
  const listError = answer !== null && answer.key === queryKey ? answer.error : null;
  const resolved = github?.find((g) => g.repositoryId === repositoryId) ?? null;
  const listed = page?.issues ?? [];
  // Issues already on the board are not shown, and so never imported from here.
  const issues = listed.filter((i) => !i.onBoard);
  const onBoardCount = listed.length - issues.length;
  // Only issues still shown are imported.
  const chosen = issues.filter((i) => selected.has(i.number));
  const allChosen = issues.length > 0 && chosen.length === issues.length;
  const someChosen = chosen.length > 0 && !allChosen;
  const valid =
    chosen.length > 0 &&
    template.trim() !== '' &&
    columnId !== '' &&
    resolved?.repo != null &&
    repositoryId !== null;
  const importLabel =
    chosen.length === 0
      ? 'Import'
      : `Import ${chosen.length} ${chosen.length === 1 ? 'issue' : 'issues'}`;

  function toggleAll() {
    setSelected((current) => {
      const next = new Set(current);
      for (const i of issues) {
        if (allChosen) next.delete(i.number);
        else next.add(i.number);
      }
      return next;
    });
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!valid || busy || !resolved?.repo || repositoryId === null) return;
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const outcome = await core.issuesImport({
        boardId,
        columnId,
        repositoryId,
        repo: resolved.repo,
        issues: chosen.map((i) => ({ number: i.number, title: i.title, url: i.url })),
        template,
      });
      setResult(importSummary(outcome.cards.length, outcome.skipped.length));
      setSelected(new Set());
      setReload((n) => n + 1);
      const options = await core.issuesImportOptions({ boardId });
      setTemplates(options.templates);
      await actions.refresh();
    } catch (e) {
      setError(userMessage(e));
    } finally {
      setBusy(false);
    }
  }

  const repoOption = (r: BoardRepository) => {
    const g = github?.find((x) => x.repositoryId === r.id);
    const name = repositoryLabel(r);
    if (!g) return { label: name, disabled: true };
    if (g.repo) return { label: `${name} (${g.repo})`, disabled: false };
    return {
      label: `${name} (${NOT_RESOLVED[g.problem === 'failed' ? 'failed' : 'notGitHub']})`,
      disabled: true,
    };
  };

  return (
    <Dialog title="Import issues" onClose={onClose} size="large">
      <form onSubmit={submit}>
        <div className="dialog__body form import-issues">
          {ghProblem !== null ? (
            <GhProblem problem={ghProblem} onRetry={retry} />
          ) : loadError !== null ? (
            <Failure message={loadError} onRetry={retry} />
          ) : github === null ? (
            <p className="muted" role="status">
              Asking GitHub…
            </p>
          ) : (
            <>
              <label htmlFor={ids.repo} className="field__label">
                Repository
              </label>
              <select
                id={ids.repo}
                className="input"
                value={repositoryId ?? ''}
                onChange={(e) => chooseRepository(e.target.value)}
                data-autofocus
              >
                {repositoryId === null && <option value="">No repository on GitHub</option>}
                {boardRepos.map((r) => {
                  const o = repoOption(r);
                  return (
                    <option key={r.id} value={r.id} disabled={o.disabled}>
                      {o.label}
                    </option>
                  );
                })}
              </select>
              {repositoryId === null && (
                <p className="muted">
                  None of this board's repositories is on GitHub, so there is nothing to import.
                </p>
              )}

              {repositoryId !== null && (
                <>
                  <div className="import-issues__filters">
                    <label htmlFor={ids.search} className="field__label">
                      Search titles
                    </label>
                    <input
                      id={ids.search}
                      type="search"
                      className="input input--search"
                      value={search}
                      onChange={(e) => setSearch(e.target.value)}
                    />
                    <CheckMenu
                      label="Labels"
                      options={labels.map((l) => ({ value: l, label: l }))}
                      selected={selectedLabels}
                      onToggle={(l) =>
                        setSelectedLabels((current) =>
                          current.includes(l) ? current.filter((x) => x !== l) : [...current, l],
                        )
                      }
                    />
                    <label htmlFor={ids.milestone} className="field__label">
                      Milestone
                    </label>
                    <select
                      id={ids.milestone}
                      className="input import-issues__milestone"
                      value={milestone}
                      onChange={(e) => setMilestone(e.target.value as MilestoneChoice)}
                    >
                      <option value="">Any milestone</option>
                      <option value="none">No milestone</option>
                      {milestones.map((m) => (
                        <option key={m.number} value={String(m.number)}>
                          {m.title}
                        </option>
                      ))}
                    </select>
                  </div>
                  {selectedLabels.length > 0 && (
                    <p className="muted">
                      Issues with all of these labels: {selectedLabels.join(', ')}
                    </p>
                  )}
                  {listError !== null && <Failure message={listError} onRetry={retry} />}
                  {page !== null && (
                    <>
                      <div className="import-issues__head">
                        <input
                          id={ids.selectAll}
                          type="checkbox"
                          checked={allChosen}
                          ref={(box) => {
                            if (box) box.indeterminate = someChosen;
                          }}
                          disabled={issues.length === 0}
                          onChange={toggleAll}
                        />
                        <label htmlFor={ids.selectAll}>Select all</label>
                        <span className="muted" aria-live="polite">
                          {listing
                            ? 'Loading issues…'
                            : issueCountText(issues.length, onBoardCount, page.hasMore)}
                          {chosen.length > 0 && ` · ${chosen.length} chosen`}
                        </span>
                      </div>
                      <ul className="issue-list" aria-label="Issues" aria-busy={listing}>
                        {issues.map((issue) => {
                          const boxId = `${ids.repo}-issue-${issue.number}`;
                          return (
                            <li key={issue.number} data-number={issue.number} className="issue-row">
                              <input
                                id={boxId}
                                type="checkbox"
                                checked={selected.has(issue.number)}
                                onChange={() => toggleIssue(issue.number)}
                              />
                              <label htmlFor={boxId} className="issue-row__title">
                                <span className="issue-row__number">#{issue.number}</span>{' '}
                                {issue.title}
                              </label>
                              <span className="issue-row__labels">
                                {issue.labels.map((l) => (
                                  <span key={l} className="chip chip--label">
                                    {l}
                                  </span>
                                ))}
                              </span>
                              <span className="issue-row__milestone">
                                {issue.milestone !== null && (
                                  <>
                                    <span className="visually-hidden">Milestone </span>
                                    {issue.milestone}
                                  </>
                                )}
                              </span>
                            </li>
                          );
                        })}
                      </ul>
                      {issues.length === 0 && !listing && (
                        <p className="muted">
                          {onBoardCount > 0
                            ? 'Every matching issue is already on this board.'
                            : 'No open issue matches.'}
                        </p>
                      )}
                      {page.hasMore && (
                        <button
                          type="button"
                          className="btn"
                          disabled={listing}
                          onClick={() => setLimit((l) => l + ISSUE_PAGE)}
                        >
                          Load more
                        </button>
                      )}
                    </>
                  )}
                  {page === null && listError === null && (
                    <p className="muted" role="status">
                      Loading issues…
                    </p>
                  )}
                </>
              )}

              <label htmlFor={ids.column} className="field__label">
                Column
              </label>
              <select
                id={ids.column}
                className="input"
                value={columnId}
                onChange={(e) => setColumnId(e.target.value)}
              >
                {columnId === '' && <option value="">Choose a column</option>}
                {columns.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </select>

              <label htmlFor={ids.template} className="field__label">
                Prompt template
              </label>
              <textarea
                id={ids.template}
                className="input input--area"
                rows={4}
                maxLength={10_000}
                value={template}
                aria-describedby={ids.placeholders}
                onChange={(e) => setTemplate(e.target.value)}
              />
              <p id={ids.placeholders} className="muted">
                Placeholders: {'{{number}}, {{title}}, {{url}}, {{repo}}'}. Each card also gets the
                issue link above its prompt when its session starts.
              </p>
              {templates.length > 0 && (
                <>
                  <label htmlFor={ids.history} className="field__label">
                    Recent templates
                  </label>
                  <select
                    id={ids.history}
                    className="input"
                    value=""
                    onChange={(e) => {
                      if (e.target.value !== '') setTemplate(e.target.value);
                    }}
                  >
                    <option value="">Choose a recent template</option>
                    {templates.map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                </>
              )}
            </>
          )}
          {error !== null && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}
          <p role="status" className="import-issues__result">
            {result}
          </p>
        </div>
        <div className="dialog__actions">
          <button type="button" className="btn" onClick={onClose}>
            Close
          </button>
          <button type="submit" className="btn btn--primary" disabled={!valid || busy}>
            {importLabel}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
