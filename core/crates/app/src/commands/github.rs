//! GitHub issues imported as cards (`commands.md` section 4.12, issue #14).

use std::path::PathBuf;
use std::sync::Arc;

use switchyard_model::{
    AgentKind, BoardRepository, CardIssue, CardIssueOpenRequest, CoreError, DataChangeOp,
    DataEntity, ErrorCode, GitHubIssue, GitHubIssuePage, GitHubMilestone, GitHubProblem,
    GitHubRepository, GithubIssuesListRequest, GithubLabelsListRequest,
    GithubMilestonesListRequest, GithubRepositoriesListRequest, IssueToImport, IssuesImportOptions,
    IssuesImportOptionsRequest, IssuesImportRequest, IssuesImportResult,
};
use switchyard_state::SessionMachine;
use switchyard_store::{ImportedIssue, IssueImport, NewCard};

use crate::core::AppCore;
use crate::error::{err, internal, invalid, not_found};
use crate::github::{
    DEFAULT_ISSUE_TEMPLATE, GitHubError, IssueFilter, MilestoneFilter, expand_template,
};
use crate::hub::Live;
use crate::inner::{Inner, change, lock, machine_config, new_id};

/// `issues_import` accepts at most this many issues.
const IMPORT_MAX: usize = 100;
const TEMPLATE_MAX: usize = 10_000;
const TITLE_MAX: usize = 500;
const LIMIT_DEFAULT: u32 = 100;
const LIMIT_MAX: u32 = 1000;
const REPO_MAX: usize = 200;
const URL_MAX: usize = 2000;

/// `owner/name`: two non-empty parts of ASCII letters, digits, `-`, `_` and `.`.
pub(crate) fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |p: Option<&str>| {
        p.is_some_and(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
    };
    repo.len() <= REPO_MAX && ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// A URL the platform opens (`https://`, no whitespace or control character), at most
/// 2000 bytes long.
pub(crate) fn valid_issue_url(url: &str) -> bool {
    url.len() <= URL_MAX
        && url.starts_with("https://")
        && switchyard_platform::process::is_openable_url(url)
}

/// `#<number> <title trimmed>`, cut to 500 characters.
pub(crate) fn imported_title(number: u64, title: &str) -> String {
    format!("#{number} {}", title.trim())
        .chars()
        .take(TITLE_MAX)
        .collect()
}

fn check_issue(issue: &IssueToImport) -> Result<(), CoreError> {
    if issue.number == 0 || i64::try_from(issue.number).is_err() {
        return Err(invalid("issues", "an issue number is invalid"));
    }
    if !valid_issue_url(&issue.url) {
        return Err(invalid("issues", "an issue URL is invalid"));
    }
    if issue.title.trim().is_empty() {
        return Err(invalid("issues", "an issue title is empty"));
    }
    Ok(())
}

fn join_error() -> CoreError {
    internal("the GitHub task failed")
}

impl Inner {
    /// A board repository, or `notFound`.
    fn board_repository(&self, repository_id: &str) -> Result<BoardRepository, CoreError> {
        self.db(|s| s.board_repository_get(repository_id))?
            .ok_or_else(|| not_found("repository"))
    }

    /// Runs `f` with the GitHub seam on the blocking pool.
    async fn with_github<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&dyn crate::github::GitHubOps) -> Result<T, GitHubError> + Send + 'static,
    ) -> Result<T, CoreError> {
        let github = Arc::clone(&self.github);
        tokio::task::spawn_blocking(move || f(github.as_ref()))
            .await
            .map_err(|_| join_error())?
            .map_err(CoreError::from)
    }

    /// `owner/name` of the repository folder: from the cache, or resolved by `gh` and cached.
    async fn resolved_repo(self: &Arc<Self>, path: PathBuf) -> Result<String, CoreError> {
        if let Some(repo) = lock(&self.github_repos).get(&path) {
            return Ok(repo.clone());
        }
        let key = path.clone();
        let repo = self
            .with_github(move |gh| gh.resolve_repository(&path))
            .await?;
        lock(&self.github_repos).insert(key, repo.clone());
        Ok(repo)
    }
}

impl AppCore {
    /// `github_repositories_list`: one row per board repository, in board order, every one
    /// resolved again, concurrently, refreshing the cache. `gh` missing or not logged in fails
    /// the command; any other problem is reported in its row.
    pub async fn github_repositories_list(
        &self,
        req: GithubRepositoriesListRequest,
    ) -> Result<Vec<GitHubRepository>, CoreError> {
        let inner = &self.inner;
        let board = inner
            .db(|s| s.board_get(&req.board_id))?
            .ok_or_else(|| not_found("board"))?;
        let repositories: Vec<(String, PathBuf)> = board
            .repositories
            .iter()
            .map(|r| (r.id.clone(), PathBuf::from(&r.path)))
            .collect();
        // One blocking task per repository, all at once, joined in board order.
        let tasks: Vec<_> = repositories
            .into_iter()
            .map(|(repository_id, path)| {
                let github = Arc::clone(&inner.github);
                tokio::task::spawn_blocking(move || {
                    let result = github.resolve_repository(&path);
                    (repository_id, path, result)
                })
            })
            .collect();
        let mut resolved = Vec::with_capacity(tasks.len());
        for task in tasks {
            resolved.push(task.await.map_err(|_| join_error())?);
        }
        // Refresh the cache with every answer before any error is returned.
        {
            let mut cache = lock(&inner.github_repos);
            for (_, path, result) in &resolved {
                match result {
                    Ok(repo) => {
                        cache.insert(path.clone(), repo.clone());
                    }
                    Err(_) => {
                        cache.remove(path);
                    }
                }
            }
        }
        resolved
            .into_iter()
            .map(|(repository_id, _, result)| match result {
                Ok(repo) => Ok(GitHubRepository {
                    repository_id,
                    repo: Some(repo),
                    problem: None,
                }),
                Err(e) => match e.problem {
                    GitHubProblem::GhNotFound | GitHubProblem::NotAuthenticated => {
                        Err(CoreError::from(e))
                    }
                    problem => Ok(GitHubRepository {
                        repository_id,
                        repo: None,
                        problem: Some(problem),
                    }),
                },
            })
            .collect()
    }

    /// `github_labels_list`: the label names of the repository, sorted case-insensitively.
    pub async fn github_labels_list(
        &self,
        req: GithubLabelsListRequest,
    ) -> Result<Vec<String>, CoreError> {
        let inner = &self.inner;
        let repository = inner.board_repository(&req.repository_id)?;
        let repo = inner.resolved_repo(PathBuf::from(&repository.path)).await?;
        let mut labels = inner.with_github(move |gh| gh.list_labels(&repo)).await?;
        labels.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
        labels.dedup();
        Ok(labels)
    }

    /// `github_milestones_list`: the open milestones, in GitHub's order (by due date).
    pub async fn github_milestones_list(
        &self,
        req: GithubMilestonesListRequest,
    ) -> Result<Vec<GitHubMilestone>, CoreError> {
        let inner = &self.inner;
        let repository = inner.board_repository(&req.repository_id)?;
        let repo = inner.resolved_repo(PathBuf::from(&repository.path)).await?;
        inner.with_github(move |gh| gh.list_milestones(&repo)).await
    }

    /// `github_issues_list`: open issues, newest first, `limit` of them, each marked when a
    /// card of the repository's board already has it.
    pub async fn github_issues_list(
        &self,
        req: GithubIssuesListRequest,
    ) -> Result<GitHubIssuePage, CoreError> {
        let inner = &self.inner;
        let limit = req.limit.unwrap_or(LIMIT_DEFAULT);
        if !(1..=LIMIT_MAX).contains(&limit) {
            return Err(invalid("limit", "must be between 1 and 1000"));
        }
        let milestone = match (req.milestone, req.no_milestone.unwrap_or(false)) {
            (Some(_), true) => {
                return Err(invalid(
                    "milestone",
                    "a milestone and no milestone exclude each other",
                ));
            }
            (Some(0), false) => return Err(invalid("milestone", "must be a milestone number")),
            (Some(number), false) => MilestoneFilter::Number(number),
            (None, true) => MilestoneFilter::None,
            (None, false) => MilestoneFilter::Any,
        };
        let repository = inner.board_repository(&req.repository_id)?;
        let labels: Vec<String> = req
            .labels
            .unwrap_or_default()
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect();
        let search = req
            .search
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let repo = inner.resolved_repo(PathBuf::from(&repository.path)).await?;
        let listed = repo.clone();
        let filter = IssueFilter {
            labels,
            milestone,
            search,
        };
        let mut found = inner
            .with_github(move |gh| gh.list_issues(&listed, &filter, limit + 1))
            .await?;
        found.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then(b.number.cmp(&a.number))
        });
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        let has_more = found.len() > limit;
        found.truncate(limit);
        let on_board = inner.db(|s| s.board_issue_numbers(&repository.board_id, &repo))?;
        let issues = found
            .into_iter()
            .map(|i| GitHubIssue {
                on_board: on_board.contains(&i.number),
                number: i.number,
                title: i.title,
                url: i.url,
                labels: i.labels,
                milestone: i.milestone,
                created_at: i.created_at,
            })
            .collect();
        Ok(GitHubIssuePage {
            repo,
            issues,
            has_more,
        })
    }

    /// `issues_import_options`: the template history (never empty) and the column to offer.
    pub async fn issues_import_options(
        &self,
        req: IssuesImportOptionsRequest,
    ) -> Result<IssuesImportOptions, CoreError> {
        let inner = &self.inner;
        if inner.db(|s| s.board_get(&req.board_id))?.is_none() {
            return Err(not_found("board"));
        }
        let (mut templates, column_id) =
            inner.db(|s| Ok((s.issue_templates()?, s.import_column(&req.board_id)?)))?;
        if templates.is_empty() {
            templates.push(DEFAULT_ISSUE_TEMPLATE.to_string());
        }
        Ok(IssuesImportOptions {
            templates,
            column_id,
        })
    }

    /// `issues_import`: one draft card per issue not already on the board, in one transaction.
    pub async fn issues_import(
        &self,
        req: IssuesImportRequest,
    ) -> Result<IssuesImportResult, CoreError> {
        let inner = &self.inner;
        let (board, column, repository) = inner.db(|s| {
            Ok((
                s.board_get(&req.board_id)?,
                s.column_get(&req.column_id)?,
                s.board_repository_get(&req.repository_id)?,
            ))
        })?;
        let board = board
            .filter(|b| b.archived_at.is_none())
            .ok_or_else(|| not_found("board"))?;
        let column = column.ok_or_else(|| not_found("column"))?;
        if column.board_id != board.id {
            return Err(invalid("columnId", "the column is not on the board"));
        }
        if column.archived_at.is_some() {
            return Err(invalid("columnId", "the column is archived"));
        }
        if repository.is_none_or(|r| r.board_id != board.id) {
            return Err(not_found("repository"));
        }
        if req.issues.is_empty() {
            return Err(invalid("issues", "must not be empty"));
        }
        if req.issues.len() > IMPORT_MAX {
            return Err(invalid("issues", "at most 100 issues at once"));
        }
        if !valid_repo(&req.repo) {
            return Err(invalid("repo", "must be owner/name"));
        }
        req.issues.iter().try_for_each(check_issue)?;
        if req.template.trim().is_empty() {
            return Err(invalid("template", "must not be empty"));
        }
        if req.template.chars().count() > TEMPLATE_MAX {
            return Err(invalid("template", "must be at most 10000 characters"));
        }

        let settings = inner.settings_now();
        // An imported card has no command, so it cannot be a generic card.
        let agent = match settings.default_agent {
            AgentKind::Generic => AgentKind::ClaudeCode,
            other => other,
        };
        let now = inner.now();
        let mut machines = Vec::with_capacity(req.issues.len());
        let cards = req
            .issues
            .iter()
            .map(|issue| {
                let machine = SessionMachine::new_draft(now, machine_config(&settings));
                let id = new_id();
                let card = NewCard {
                    id: id.clone(),
                    board_id: board.id.clone(),
                    column_id: column.id.clone(),
                    to_index: None,
                    title: imported_title(issue.number, &issue.title),
                    draft_prompt: expand_template(
                        &req.template,
                        issue.number,
                        issue.title.trim(),
                        &issue.url,
                        &req.repo,
                    ),
                    color: None,
                    agent,
                    model: settings.default_model.clone(),
                    permission_mode: settings.default_permission_mode,
                    generic_command: None,
                    status: machine.status(),
                    remote_control: settings.default_remote_control,
                    now,
                };
                machines.push((id, machine));
                ImportedIssue {
                    card,
                    issue: CardIssue {
                        repo: req.repo.clone(),
                        number: issue.number,
                        url: issue.url.clone(),
                    },
                }
            })
            .collect();
        let import = IssueImport {
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            repository_id: req.repository_id.clone(),
            cards,
            template: req.template.clone(),
            now,
        };
        let outcome = inner.db(|s| s.issues_import(&import))?;

        let created: Vec<&str> = outcome.created.iter().map(|c| c.id.as_str()).collect();
        for (id, machine) in machines {
            if created.contains(&id.as_str()) {
                inner.hub.insert(
                    &id,
                    Live::new(machine.status(), settings.default_remote_control),
                );
                lock(&inner.machines).insert(id, machine);
            }
        }
        let mut changes = Vec::new();
        if !created.is_empty() {
            changes.push(change(DataEntity::Card, &created, DataChangeOp::Upsert));
        }
        changes.push(change(
            DataEntity::Board,
            &[&board.id],
            DataChangeOp::Upsert,
        ));
        inner.data_changed(changes);

        let ctx = inner.read_ctx_warm().await;
        let cards = inner.summaries(&ctx, outcome.created)?;
        Ok(IssuesImportResult {
            cards,
            skipped: outcome.skipped,
        })
    }

    /// `card_issue_open`: the card's issue in the default browser.
    pub async fn card_issue_open(&self, req: CardIssueOpenRequest) -> Result<(), CoreError> {
        let inner = &self.inner;
        let card = inner
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        let issue = card
            .issue
            .ok_or_else(|| err(ErrorCode::InvalidState, "the card has no GitHub issue"))?;
        if !valid_issue_url(&issue.url) {
            return Err(internal("the issue URL is not an https URL"));
        }
        let dialogs = Arc::clone(&inner.dialogs);
        let opened = tokio::task::spawn_blocking(move || dialogs.open_url(&issue.url))
            .await
            .map_err(|_| internal("opening the issue failed"))?;
        if opened {
            Ok(())
        } else {
            Err(internal("the issue could not be opened in the browser"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositories() {
        for good in ["o/r", "yontrack/switchyard", "A-b_c.d/e.f-g_h", "0/1"] {
            assert!(valid_repo(good), "{good}");
        }
        for bad in ["", "o", "o/", "/r", "o/r/x", "o r/x", "o/r ", "ö/r", "o\\r"] {
            assert!(!valid_repo(bad), "{bad}");
        }
        assert!(!valid_repo(&format!("o/{}", "r".repeat(200))));
    }

    #[test]
    fn urls() {
        assert!(valid_issue_url("https://github.com/o/r/issues/1"));
        for bad in [
            "",
            "https://",
            "http://github.com/o/r/issues/1",
            "javascript:alert(1)",
            "-https://x",
            "https://x y",
            "https://x\n",
            "file:///etc/passwd",
        ] {
            assert!(!valid_issue_url(bad), "{bad}");
        }
        let long = format!("https://github.com/{}", "a".repeat(2000));
        assert!(!valid_issue_url(&long));
        assert!(valid_issue_url(&long[..2000]));
    }

    #[test]
    fn titles_are_prefixed_trimmed_and_cut_to_500_characters() {
        assert_eq!(
            imported_title(14, "  Importing issues  "),
            "#14 Importing issues"
        );
        let long = imported_title(7, &"日".repeat(600));
        assert_eq!(long.chars().count(), 500);
        assert!(long.starts_with("#7 日"));
    }
}
