//! GitHub issues imported as cards (`commands.md` section 4.12, issue #14), with a fake
//! `GitHubOps`: no test here runs the real `gh`.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use common::*;
use serde_json::json;
use switchyard_app::{
    CoreEvent, GitHubError, GitHubIssueData, GitHubOps, IssueFilter, MilestoneFilter,
};
use switchyard_model::*;

fn code<T: std::fmt::Debug>(result: Result<T, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn invalid_field<T: std::fmt::Debug>(result: Result<T, CoreError>) -> String {
    let e = result.expect_err("expected an error");
    assert_eq!(e.code, ErrorCode::InvalidArgument, "{e:?}");
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, .. }) => field.clone(),
        other => panic!("not a validation error: {other:?}"),
    }
}

/// One recorded `list_issues` call.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IssuesCall {
    repo: String,
    labels: Vec<String>,
    milestone: MilestoneFilter,
    search: Option<String>,
    limit: u32,
}

/// The fake `gh`: repositories by path, labels, issues, and an error for each call.
#[derive(Default)]
struct FakeGitHub {
    repos: Mutex<HashMap<PathBuf, Result<String, GitHubError>>>,
    labels: Mutex<Vec<String>>,
    milestones: Mutex<Vec<GitHubMilestone>>,
    issues: Mutex<Vec<GitHubIssueData>>,
    /// Returned by every call when set.
    fail: Mutex<Option<GitHubError>>,
    /// Returned by `list_labels`, `list_milestones` and `list_issues` when set.
    fail_lists: Mutex<Option<GitHubError>>,
    calls: Mutex<Vec<IssuesCall>>,
    /// Every `resolve_repository` call, by path.
    resolves: Mutex<Vec<PathBuf>>,
    /// When set to `n`, a resolve waits (up to 5 s) until `n` resolves are in flight at once.
    rendezvous: Mutex<Option<usize>>,
    /// Resolves in flight now, and the most seen at once.
    in_flight: Mutex<(usize, usize)>,
    in_flight_changed: Condvar,
}

impl FakeGitHub {
    fn set_repo(&self, path: &str, result: Result<&str, GitHubError>) {
        self.repos
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), result.map(str::to_string));
    }

    fn resolve_count(&self) -> usize {
        self.resolves.lock().unwrap().len()
    }

    /// Waits for the rendezvous, if any, and records how many resolves ran at once.
    fn enter_resolve(&self) {
        let target = *self.rendezvous.lock().unwrap();
        let mut state = self.in_flight.lock().unwrap();
        state.0 += 1;
        state.1 = state.1.max(state.0);
        self.in_flight_changed.notify_all();
        if let Some(target) = target {
            let (guard, _) = self
                .in_flight_changed
                .wait_timeout_while(state, Duration::from_secs(5), |s| s.1 < target)
                .unwrap();
            state = guard;
        }
        state.0 -= 1;
    }
}

impl GitHubOps for FakeGitHub {
    fn resolve_repository(&self, repo_path: &Path) -> Result<String, GitHubError> {
        self.resolves.lock().unwrap().push(repo_path.to_path_buf());
        self.enter_resolve();
        if let Some(e) = self.fail.lock().unwrap().clone() {
            return Err(e);
        }
        self.repos
            .lock()
            .unwrap()
            .get(repo_path)
            .cloned()
            .unwrap_or_else(|| Err(GitHubError::new(GitHubProblem::NotGitHub, None)))
    }

    fn list_labels(&self, _repo: &str) -> Result<Vec<String>, GitHubError> {
        if let Some(e) = self.fail_lists.lock().unwrap().clone() {
            return Err(e);
        }
        Ok(self.labels.lock().unwrap().clone())
    }

    fn list_milestones(&self, _repo: &str) -> Result<Vec<GitHubMilestone>, GitHubError> {
        if let Some(e) = self.fail_lists.lock().unwrap().clone() {
            return Err(e);
        }
        Ok(self.milestones.lock().unwrap().clone())
    }

    fn list_issues(
        &self,
        repo: &str,
        filter: &IssueFilter,
        limit: u32,
    ) -> Result<Vec<GitHubIssueData>, GitHubError> {
        self.calls.lock().unwrap().push(IssuesCall {
            repo: repo.to_string(),
            labels: filter.labels.clone(),
            milestone: filter.milestone,
            search: filter.search.clone(),
            limit,
        });
        if let Some(e) = self.fail_lists.lock().unwrap().clone() {
            return Err(e);
        }
        let issues = self.issues.lock().unwrap();
        Ok(issues.iter().take(limit as usize).cloned().collect())
    }
}

fn gh_issue(number: u64, title: &str, created_at: i64) -> GitHubIssueData {
    GitHubIssueData {
        number,
        title: title.into(),
        url: format!("https://github.com/o/r/issues/{number}"),
        labels: vec!["bug".into()],
        milestone: None,
        created_at,
    }
}

fn to_import(number: u64, title: &str) -> IssueToImport {
    IssueToImport {
        number,
        title: title.into(),
        url: format!("https://github.com/o/r/issues/{number}"),
    }
}

/// A board with repositories `one` (primary) and `two`, columns `todo` and `doing`.
struct Setup {
    h: Harness,
    fake: Arc<FakeGitHub>,
    board: Board,
    todo: Column,
    doing: Column,
}

impl Setup {
    async fn new() -> Setup {
        let fake = Arc::new(FakeGitHub::default());
        let h = Harness::with_github(fake.clone()).await;
        let mut inputs = Vec::new();
        for (name, primary) in [("one", true), ("two", false)] {
            let dir = h.tmp.path().join(name);
            init_repo(&dir);
            inputs.push(BoardRepositoryInput {
                path: dir.to_string_lossy().into_owned(),
                display_name: None,
                base_ref: None,
                branch_prefix: None,
                primary: Some(primary),
            });
        }
        let board = h
            .core()
            .board_create(BoardCreateRequest {
                name: "B".into(),
                repositories: Some(inputs),
            })
            .await
            .unwrap();
        let mut columns = Vec::new();
        for name in ["Todo", "Doing"] {
            columns.push(
                h.core()
                    .column_create(ColumnCreateRequest {
                        board_id: board.id.clone(),
                        name: name.into(),
                        to_index: None,
                    })
                    .await
                    .unwrap(),
            );
        }
        fake.set_repo(&board.repositories[0].path, Ok("o/one"));
        fake.set_repo(&board.repositories[1].path, Ok("o/r"));
        let doing = columns.pop().unwrap();
        let todo = columns.pop().unwrap();
        Setup {
            h,
            fake,
            board,
            todo,
            doing,
        }
    }

    fn core(&self) -> &switchyard_app::AppCore {
        self.h.core()
    }

    fn repo_two(&self) -> String {
        self.board.repositories[1].id.clone()
    }

    fn request(&self, issues: Vec<IssueToImport>, template: &str) -> IssuesImportRequest {
        IssuesImportRequest {
            board_id: self.board.id.clone(),
            column_id: self.todo.id.clone(),
            repository_id: self.repo_two(),
            repo: "o/r".into(),
            issues,
            template: template.into(),
        }
    }

    async fn import(&self, issues: Vec<IssueToImport>, template: &str) -> IssuesImportResult {
        self.core()
            .issues_import(self.request(issues, template))
            .await
            .unwrap()
    }

    async fn options(&self) -> IssuesImportOptions {
        self.core()
            .issues_import_options(IssuesImportOptionsRequest {
                board_id: self.board.id.clone(),
            })
            .await
            .unwrap()
    }

    async fn list(&self, limit: Option<u32>) -> Result<GitHubIssuePage, CoreError> {
        self.core()
            .github_issues_list(GithubIssuesListRequest {
                repository_id: self.repo_two(),
                labels: None,
                milestone: None,
                no_milestone: None,
                search: None,
                limit,
            })
            .await
    }

    async fn repositories(&self) -> Result<Vec<GitHubRepository>, CoreError> {
        self.core()
            .github_repositories_list(GithubRepositoriesListRequest {
                board_id: self.board.id.clone(),
            })
            .await
    }

    async fn labels(&self) -> Result<Vec<String>, CoreError> {
        self.core()
            .github_labels_list(GithubLabelsListRequest {
                repository_id: self.repo_two(),
            })
            .await
    }

    async fn detail(&self, id: &str) -> CardDetail {
        self.core()
            .card_get(CardGetRequest { card_id: id.into() })
            .await
            .unwrap()
    }
}

// ---- reaching GitHub ----------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn repositories_resolve_in_board_order_with_their_problems() {
    let s = Setup::new().await;
    let rows = s
        .core()
        .github_repositories_list(GithubRepositoriesListRequest {
            board_id: s.board.id.clone(),
        })
        .await
        .unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.repository_id.as_str()).collect();
    assert_eq!(ids, [s.board.repositories[0].id.as_str(), &s.repo_two()]);
    assert_eq!(rows[1].repo.as_deref(), Some("o/r"));
    assert_eq!(rows[1].problem, None);

    // A repository that is not on GitHub, or that fails, is reported in its row.
    s.fake.set_repo(
        &s.board.repositories[0].path,
        Err(GitHubError::new(
            GitHubProblem::NotGitHub,
            Some("no remote".into()),
        )),
    );
    s.fake.set_repo(
        &s.board.repositories[1].path,
        Err(GitHubError::new(GitHubProblem::Failed, None)),
    );
    let rows = s
        .core()
        .github_repositories_list(GithubRepositoriesListRequest {
            board_id: s.board.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.repo.clone(), r.problem))
            .collect::<Vec<_>>(),
        [
            (None, Some(GitHubProblem::NotGitHub)),
            (None, Some(GitHubProblem::Failed))
        ]
    );

    // gh missing or not logged in fails the whole command.
    for problem in [GitHubProblem::GhNotFound, GitHubProblem::NotAuthenticated] {
        *s.fake.fail.lock().unwrap() = Some(GitHubError::new(problem, Some("line".into())));
        let e = s
            .core()
            .github_repositories_list(GithubRepositoriesListRequest {
                board_id: s.board.id.clone(),
            })
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::GithubUnavailable);
        assert_eq!(
            e.details.as_deref(),
            Some(&ErrorDetails::Github {
                problem,
                stderr_first_line: Some("line".into())
            })
        );
    }
    assert_eq!(
        code(
            s.core()
                .github_repositories_list(GithubRepositoriesListRequest {
                    board_id: "nope".into()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repositories_resolve_concurrently() {
    let s = Setup::new().await;
    // Each resolve waits until both are in flight: run one after the other, they would not.
    *s.fake.rendezvous.lock().unwrap() = Some(2);
    let rows = s.repositories().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(s.fake.in_flight.lock().unwrap().1, 2);
    assert_eq!(s.fake.resolve_count(), 2);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_use_the_cache_and_resolve_only_on_a_miss() {
    let s = Setup::new().await;
    *s.fake.issues.lock().unwrap() = vec![gh_issue(1, "T", 1)];

    // A miss: labels resolve once, then the issues and the labels use the cache.
    s.labels().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 1);
    assert_eq!(s.list(None).await.unwrap().repo, "o/r");
    s.labels().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 1);

    // The repositories list resolves every repository again, on every call.
    s.repositories().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 3);
    s.repositories().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 5);

    // It refreshes the cache: a repository now under another name is listed under it...
    s.fake
        .set_repo(&s.board.repositories[1].path, Ok("o/renamed"));
    assert_eq!(s.list(None).await.unwrap().repo, "o/r", "still cached");
    s.repositories().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 7);
    assert_eq!(s.list(None).await.unwrap().repo, "o/renamed");
    assert_eq!(
        s.fake.calls.lock().unwrap().last().unwrap().repo,
        "o/renamed"
    );

    // ...and one that no longer resolves leaves it, so the next list resolves it again.
    s.fake.set_repo(
        &s.board.repositories[1].path,
        Err(GitHubError::new(GitHubProblem::Failed, None)),
    );
    s.repositories().await.unwrap();
    assert_eq!(s.fake.resolve_count(), 9);
    assert_eq!(code(s.list(None).await), ErrorCode::GithubFailed);
    assert_eq!(s.fake.resolve_count(), 10);
    s.fake.set_repo(&s.board.repositories[1].path, Ok("o/r"));
    assert_eq!(s.list(None).await.unwrap().repo, "o/r");
    assert_eq!(s.fake.resolve_count(), 11);
    assert_eq!(s.list(None).await.unwrap().repo, "o/r");
    assert_eq!(s.fake.resolve_count(), 11);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn labels_are_sorted_case_insensitively_and_errors_map_to_codes() {
    let s = Setup::new().await;
    *s.fake.labels.lock().unwrap() =
        vec!["bug".into(), "Docs".into(), "area: ui".into(), "API".into()];
    let labels = s
        .core()
        .github_labels_list(GithubLabelsListRequest {
            repository_id: s.repo_two(),
        })
        .await
        .unwrap();
    assert_eq!(labels, ["API", "area: ui", "bug", "Docs"]);

    *s.fake.fail_lists.lock().unwrap() = Some(GitHubError::new(
        GitHubProblem::Failed,
        Some("HTTP 502".into()),
    ));
    let e = s
        .core()
        .github_labels_list(GithubLabelsListRequest {
            repository_id: s.repo_two(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::GithubFailed);
    assert!(e.message.contains("HTTP 502"));
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Github {
            problem: GitHubProblem::Failed,
            stderr_first_line: Some("HTTP 502".into())
        })
    );
    // A repository that is not on GitHub: the repositories list refreshes the cache.
    *s.fake.fail_lists.lock().unwrap() = None;
    s.fake.set_repo(
        &s.board.repositories[1].path,
        Err(GitHubError::new(GitHubProblem::NotGitHub, None)),
    );
    s.repositories().await.unwrap();
    let e = s
        .core()
        .github_labels_list(GithubLabelsListRequest {
            repository_id: s.repo_two(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::GithubUnavailable);
    assert_eq!(
        code(
            s.core()
                .github_labels_list(GithubLabelsListRequest {
                    repository_id: "nope".into()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_core_in_test_mode_without_a_fake_never_reaches_github() {
    // The default harness passes no `GitHubOps`: under the test-mode policy every call is
    // `githubUnavailable` / `ghNotFound`, so the real `gh` cannot run.
    let h = Harness::new().await;
    let dir = h.tmp.path().join("repo");
    init_repo(&dir);
    let board = h
        .core()
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: Some(vec![BoardRepositoryInput {
                path: dir.to_string_lossy().into_owned(),
                display_name: None,
                base_ref: None,
                branch_prefix: None,
                primary: None,
            }]),
        })
        .await
        .unwrap();
    let e = h
        .core()
        .github_repositories_list(GithubRepositoriesListRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::GithubUnavailable);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Github {
            problem: GitHubProblem::GhNotFound,
            stderr_first_line: None
        })
    );
    let e = h
        .core()
        .github_issues_list(GithubIssuesListRequest {
            repository_id: board.repositories[0].id.clone(),
            labels: None,
            milestone: None,
            no_milestone: None,
            search: None,
            limit: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::GithubUnavailable);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn issues_are_listed_newest_first_with_has_more_and_on_board() {
    let s = Setup::new().await;
    // 102 issues, oldest first as the fake stores them: the core sorts newest first.
    *s.fake.issues.lock().unwrap() = (1..=102)
        .map(|n| gh_issue(n, "T", 1_000 + n as i64))
        .collect();

    // The default limit is 100: gh is asked for 101.
    let page = s.list(None).await.unwrap();
    assert_eq!(s.fake.calls.lock().unwrap().last().unwrap().limit, 101);
    assert_eq!(page.repo, "o/r");
    assert!(page.has_more);
    assert_eq!(page.issues.len(), 100);
    assert_eq!(
        page.issues[0].number, 101,
        "newest of what gh returned first"
    );
    assert!(page.issues.iter().all(|i| !i.on_board));

    // Exactly `limit` issues: no more.
    *s.fake.issues.lock().unwrap() = (1..=3)
        .map(|n| gh_issue(n, "T", 1_000 + n as i64))
        .collect();
    let page = s.list(Some(3)).await.unwrap();
    assert!(!page.has_more);
    assert_eq!(
        page.issues.iter().map(|i| i.number).collect::<Vec<_>>(),
        [3, 2, 1]
    );
    assert_eq!(page.issues[0].labels, ["bug"]);
    assert_eq!(page.issues[0].created_at, 1_003);
    let page = s.list(Some(2)).await.unwrap();
    assert!(page.has_more);
    assert_eq!(page.issues.len(), 2);

    // Imported on this board (repo compared case-insensitively): marked.
    let mut request = s.request(vec![to_import(2, "T")], "Work");
    request.repo = "O/R".into();
    s.core().issues_import(request).await.unwrap();
    let page = s.list(Some(3)).await.unwrap();
    assert_eq!(
        page.issues
            .iter()
            .map(|i| (i.number, i.on_board))
            .collect::<Vec<_>>(),
        [(3, false), (2, true), (1, false)]
    );

    // Labels and search reach gh; a blank search is none.
    s.core()
        .github_issues_list(GithubIssuesListRequest {
            repository_id: s.repo_two(),
            labels: Some(vec!["bug".into(), " ".into(), "help wanted".into()]),
            milestone: None,
            no_milestone: None,
            search: Some("  login ".into()),
            limit: Some(10),
        })
        .await
        .unwrap();
    assert_eq!(
        s.fake.calls.lock().unwrap().last().unwrap(),
        &IssuesCall {
            repo: "o/r".into(),
            labels: vec!["bug".into(), "help wanted".into()],
            milestone: MilestoneFilter::Any,
            search: Some("login".into()),
            limit: 11
        }
    );
    s.core()
        .github_issues_list(GithubIssuesListRequest {
            repository_id: s.repo_two(),
            labels: None,
            milestone: None,
            no_milestone: None,
            search: Some("   ".into()),
            limit: None,
        })
        .await
        .unwrap();
    assert_eq!(s.fake.calls.lock().unwrap().last().unwrap().search, None);

    // The limit is checked.
    assert_eq!(invalid_field(s.list(Some(0)).await), "limit");
    assert_eq!(invalid_field(s.list(Some(1001)).await), "limit");
    assert!(s.list(Some(1000)).await.is_ok());

    // gh errors.
    *s.fake.fail_lists.lock().unwrap() =
        Some(GitHubError::new(GitHubProblem::NotAuthenticated, None));
    assert_eq!(code(s.list(None).await), ErrorCode::GithubUnavailable);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn milestones_are_listed_and_filter_the_issues() {
    let s = Setup::new().await;
    let milestones = vec![
        GitHubMilestone {
            number: 4,
            title: "0.3".into(),
        },
        GitHubMilestone {
            number: 2,
            title: "Backlog".into(),
        },
    ];
    *s.fake.milestones.lock().unwrap() = milestones.clone();
    let listed = s
        .core()
        .github_milestones_list(GithubMilestonesListRequest {
            repository_id: s.repo_two(),
        })
        .await
        .unwrap();
    assert_eq!(listed, milestones, "in GitHub's order");
    assert_eq!(
        code(
            s.core()
                .github_milestones_list(GithubMilestonesListRequest {
                    repository_id: "nope".into(),
                })
                .await
        ),
        ErrorCode::NotFound
    );

    // The milestone title reaches the page.
    let mut issue = gh_issue(7, "T", 1_000);
    issue.milestone = Some("0.3".into());
    *s.fake.issues.lock().unwrap() = vec![issue];
    let page = s.list(None).await.unwrap();
    assert_eq!(page.issues[0].milestone.as_deref(), Some("0.3"));

    let with = |milestone: Option<u64>, no_milestone: Option<bool>| GithubIssuesListRequest {
        repository_id: s.repo_two(),
        labels: None,
        milestone,
        no_milestone,
        search: None,
        limit: None,
    };
    let last = || s.fake.calls.lock().unwrap().last().unwrap().milestone;
    s.core()
        .github_issues_list(with(Some(4), None))
        .await
        .unwrap();
    assert_eq!(last(), MilestoneFilter::Number(4));
    s.core()
        .github_issues_list(with(None, Some(true)))
        .await
        .unwrap();
    assert_eq!(last(), MilestoneFilter::None);
    s.core()
        .github_issues_list(with(Some(4), Some(false)))
        .await
        .unwrap();
    assert_eq!(last(), MilestoneFilter::Number(4));
    s.core()
        .github_issues_list(with(None, Some(false)))
        .await
        .unwrap();
    assert_eq!(last(), MilestoneFilter::Any);

    // Both at once, or milestone 0, are refused before gh runs.
    let calls = s.fake.calls.lock().unwrap().len();
    assert_eq!(
        invalid_field(s.core().github_issues_list(with(Some(4), Some(true))).await),
        "milestone"
    );
    assert_eq!(
        invalid_field(s.core().github_issues_list(with(Some(0), None)).await),
        "milestone"
    );
    assert_eq!(s.fake.calls.lock().unwrap().len(), calls);

    *s.fake.fail_lists.lock().unwrap() = Some(GitHubError::new(GitHubProblem::Failed, None));
    assert_eq!(
        code(
            s.core()
                .github_milestones_list(GithubMilestonesListRequest {
                    repository_id: s.repo_two(),
                })
                .await
        ),
        ErrorCode::GithubFailed
    );
    s.h.finish().await;
}

// ---- options and import -------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn options_offer_the_default_template_and_the_first_column_before_any_import() {
    let s = Setup::new().await;
    let options = s.options().await;
    assert_eq!(options.templates, ["Work on issue #{{number}}: {{title}}"]);
    assert_eq!(options.column_id.as_deref(), Some(s.todo.id.as_str()));
    assert_eq!(
        code(
            s.core()
                .issues_import_options(IssuesImportOptionsRequest {
                    board_id: "nope".into()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn import_creates_draft_cards_at_the_bottom_in_request_order() {
    let s = Setup::new().await;
    // An existing card stays on top.
    let existing = s
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: s.board.id.clone(),
            column_id: s.todo.id.clone(),
            title: "#5 Made by hand".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: None,
        })
        .await
        .unwrap();
    assert_eq!(existing.issue, None);
    s.h.events.clear();
    let long_title = "x".repeat(600);
    let result = s
        .import(
            vec![
                to_import(14, "  Importing issues as card  "),
                to_import(5, "{{url}} in braces"),
                to_import(3, &long_title),
            ],
            "Do #{{number}}: {{title}} ({{repo}}) {{url}} {{body}}",
        )
        .await;
    assert!(result.skipped.is_empty());
    let titles: Vec<&str> = result.cards.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles[0], "#14 Importing issues as card");
    assert_eq!(
        titles[1], "#5 {{url}} in braces",
        "a hand-made #5 does not count"
    );
    assert_eq!(titles[2].chars().count(), 500);
    assert_eq!(
        result.cards.iter().map(|c| c.position).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let first = &result.cards[0];
    assert_eq!(
        first.issue,
        Some(CardIssue {
            repo: "o/r".into(),
            number: 14,
            url: "https://github.com/o/r/issues/14".into()
        })
    );
    assert_eq!(first.status.state, SessionState::Draft);
    assert_eq!(first.column_id, s.todo.id);
    assert_eq!(first.color, None);
    assert!(first.tag_ids.is_empty());
    // The branch follows the existing rule; the primary directory is the source repository.
    assert_eq!(
        first.branch_name.as_deref(),
        Some("sy/14-importing-issues-as-card")
    );
    let detail = s.detail(&first.id).await;
    assert!(detail.uses_board_repositories);
    assert_eq!(detail.directories.len(), 1);
    assert_eq!(
        detail.directories[0].board_repository_id.as_deref(),
        Some(s.repo_two().as_str())
    );
    // The issue title, trimmed; `{{body}}` is not a placeholder.
    assert_eq!(
        detail.draft_prompt,
        "Do #14: Importing issues as card (o/r) https://github.com/o/r/issues/14 {{body}}"
    );
    let second = s.detail(&result.cards[1].id).await;
    assert_eq!(
        second.draft_prompt,
        "Do #5: {{url}} in braces (o/r) https://github.com/o/r/issues/5 {{body}}"
    );
    assert_eq!(detail.issue, first.issue);

    // One data-changed event: the card upserts and the board upsert.
    let changed: Vec<DataChangedEvent> = {
        s.h.events
            .wait_for(|e| matches!(e, CoreEvent::DataChanged(_)))
            .await;
        s.h.events
            .all()
            .into_iter()
            .filter_map(|e| match e {
                CoreEvent::DataChanged(d) => Some(d),
                _ => None,
            })
            .collect()
    };
    assert_eq!(changed.len(), 1);
    let ids: Vec<String> = result.cards.iter().map(|c| c.id.clone()).collect();
    assert!(
        changed[0]
            .changes
            .iter()
            .any(|c| c.entity == DataEntity::Card && c.op == DataChangeOp::Upsert && c.ids == ids)
    );
    assert!(
        changed[0]
            .changes
            .iter()
            .any(|c| c.entity == DataEntity::Board && c.ids == [s.board.id.clone()])
    );

    // The board view shows them after the existing card.
    let view = s
        .core()
        .board_get(BoardGetRequest {
            board_id: s.board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    let order: Vec<&str> = view.cards.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(
        &order[..2],
        ["#5 Made by hand", "#14 Importing issues as card"]
    );
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn imported_cards_take_the_default_agent_model_and_mode_and_never_generic() {
    let s = Setup::new().await;
    s.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_agent: Some(AgentKind::Generic),
                default_model: Some(Some("opus".into())),
                default_permission_mode: Some(Some(PermissionMode::Plan)),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    let result = s.import(vec![to_import(1, "T")], "Go").await;
    let detail = s.detail(&result.cards[0].id).await;
    assert_eq!(detail.agent, AgentKind::ClaudeCode);
    assert_eq!(detail.model.as_deref(), Some("opus"));
    assert_eq!(detail.permission_mode, Some(PermissionMode::Plan));
    assert_eq!(detail.generic_command, None);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn issues_already_on_the_board_are_skipped_and_the_rest_imported() {
    let s = Setup::new().await;
    let first = s
        .import(vec![to_import(1, "A"), to_import(2, "B")], "T")
        .await;
    // Archived still counts; deleted frees the issue.
    s.core()
        .card_archive(CardArchiveRequest {
            card_id: first.cards[0].id.clone(),
        })
        .await
        .unwrap();
    s.core()
        .card_delete(CardDeleteRequest {
            card_id: first.cards[1].id.clone(),
            confirmed: false,
        })
        .await
        .unwrap();
    let mut request = s.request(
        vec![
            to_import(1, "A"),
            to_import(2, "B"),
            to_import(3, "C"),
            to_import(3, "C"),
        ],
        "T",
    );
    request.repo = "O/r".into();
    let result = s.core().issues_import(request).await.unwrap();
    assert_eq!(result.skipped, [1, 3]);
    assert_eq!(
        result
            .cards
            .iter()
            .map(|c| c.title.as_str())
            .collect::<Vec<_>>(),
        ["#2 B", "#3 C"]
    );
    // Everything skipped: not an error.
    let result = s.import(vec![to_import(3, "C")], "T").await;
    assert!(result.cards.is_empty());
    assert_eq!(result.skipped, [3]);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_template_history_and_the_import_column_are_remembered() {
    let s = Setup::new().await;
    let mut n = 0;
    let mut next = || {
        n += 1;
        vec![to_import(n, "T")]
    };
    s.import(next(), "A").await;
    let mut request = s.request(next(), "B");
    request.column_id = s.doing.id.clone();
    s.core().issues_import(request).await.unwrap();
    s.import(next(), "A").await;
    let options = s.options().await;
    assert_eq!(options.templates, ["A", "B"], "distinct, most recent first");
    assert_eq!(options.column_id.as_deref(), Some(s.todo.id.as_str()));
    for i in 0..25 {
        s.import(next(), &format!("T{i}")).await;
    }
    let templates = s.options().await.templates;
    assert_eq!(templates.len(), 20);
    assert_eq!(templates[0], "T24");
    assert!(!templates.contains(&"A".to_string()));

    // The last import column, until it is archived.
    let mut request = s.request(next(), "A");
    request.column_id = s.doing.id.clone();
    s.core().issues_import(request).await.unwrap();
    assert_eq!(
        s.options().await.column_id.as_deref(),
        Some(s.doing.id.as_str())
    );
    let view = s
        .core()
        .board_get(BoardGetRequest {
            board_id: s.board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    for card in view.cards.iter().filter(|c| c.column_id == s.doing.id) {
        s.core()
            .card_archive(CardArchiveRequest {
                card_id: card.id.clone(),
            })
            .await
            .unwrap();
    }
    s.core()
        .column_archive(ColumnArchiveRequest {
            column_id: s.doing.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        s.options().await.column_id.as_deref(),
        Some(s.todo.id.as_str())
    );
    // The history is global, not per board, and is not a setting.
    let other = s
        .core()
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let options = s
        .core()
        .issues_import_options(IssuesImportOptionsRequest { board_id: other.id })
        .await
        .unwrap();
    assert_eq!(options.templates[0], "A");
    assert_eq!(options.column_id, None);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_imports_are_refused_and_write_nothing() {
    let s = Setup::new().await;
    let ok = || s.request(vec![to_import(1, "T")], "T");
    let check = |mut f: Box<dyn FnMut(&mut IssuesImportRequest)>| {
        let mut r = ok();
        f(&mut r);
        r
    };
    let cases: Vec<(&str, IssuesImportRequest)> = vec![
        ("issues", check(Box::new(|r| r.issues.clear()))),
        (
            "issues",
            check(Box::new(|r| {
                r.issues = (1..=101).map(|n| to_import(n, "T")).collect()
            })),
        ),
        ("repo", check(Box::new(|r| r.repo = "not a repo".into()))),
        ("repo", check(Box::new(|r| r.repo = "o/r/x".into()))),
        ("issues", check(Box::new(|r| r.issues[0].number = 0))),
        (
            "issues",
            check(Box::new(|r| {
                r.issues[0].url = "http://github.com/o/r/issues/1".into()
            })),
        ),
        (
            "issues",
            check(Box::new(|r| r.issues[0].title = "  ".into())),
        ),
        ("template", check(Box::new(|r| r.template = " \n ".into()))),
        (
            "template",
            check(Box::new(|r| r.template = "x".repeat(10_001))),
        ),
    ];
    for (field, request) in cases {
        assert_eq!(invalid_field(s.core().issues_import(request).await), field);
    }
    // 100 issues and a 10 000-character template are fine (checked below without importing).
    let other = s
        .core()
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let foreign = s
        .core()
        .column_create(ColumnCreateRequest {
            board_id: other.id.clone(),
            name: "X".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let mut r = ok();
    r.column_id = foreign.id.clone();
    assert_eq!(invalid_field(s.core().issues_import(r).await), "columnId");
    let mut r = ok();
    r.column_id = "nope".into();
    assert_eq!(code(s.core().issues_import(r).await), ErrorCode::NotFound);
    let mut r = ok();
    r.board_id = "nope".into();
    assert_eq!(code(s.core().issues_import(r).await), ErrorCode::NotFound);
    let mut r = ok();
    r.repository_id = "nope".into();
    assert_eq!(code(s.core().issues_import(r).await), ErrorCode::NotFound);
    // An archived column.
    s.core()
        .column_archive(ColumnArchiveRequest {
            column_id: s.doing.id.clone(),
        })
        .await
        .unwrap();
    let mut r = ok();
    r.column_id = s.doing.id.clone();
    assert_eq!(invalid_field(s.core().issues_import(r).await), "columnId");
    // Nothing was written: no card, no history.
    let view = s
        .core()
        .board_get(BoardGetRequest {
            board_id: s.board.id.clone(),
            include_archived: Some(true),
        })
        .await
        .unwrap();
    assert!(view.cards.is_empty());
    assert_eq!(
        s.options().await.templates,
        ["Work on issue #{{number}}: {{title}}"]
    );
    // The limits themselves are accepted.
    let mut r = ok();
    r.issues = (1..=100).map(|n| to_import(n, "T")).collect();
    r.template = "y".repeat(10_000);
    assert_eq!(s.core().issues_import(r).await.unwrap().cards.len(), 100);
    s.h.finish().await;
}

// ---- the link ------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn card_issue_open_opens_the_url_through_the_dialogs() {
    let s = Setup::new().await;
    let card = s.import(vec![to_import(7, "T")], "T").await.cards.remove(0);
    s.core()
        .card_issue_open(CardIssueOpenRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        *s.h.dialogs.1.lock().unwrap(),
        ["https://github.com/o/r/issues/7"]
    );
    // The opener refuses: internal.
    *s.h.dialogs.2.lock().unwrap() = true;
    assert_eq!(
        code(
            s.core()
                .card_issue_open(CardIssueOpenRequest {
                    card_id: card.id.clone()
                })
                .await
        ),
        ErrorCode::Internal
    );
    // A card created by hand has no issue.
    let hand = s
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: s.board.id.clone(),
            column_id: s.todo.id.clone(),
            title: "#7 T".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: None,
        })
        .await
        .unwrap();
    assert_eq!(
        code(
            s.core()
                .card_issue_open(CardIssueOpenRequest {
                    card_id: hand.id.clone()
                })
                .await
        ),
        ErrorCode::InvalidState
    );
    assert_eq!(
        code(
            s.core()
                .card_issue_open(CardIssueOpenRequest {
                    card_id: "nope".into()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(s.h.dialogs.1.lock().unwrap().len(), 2);
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_cannot_bring_its_issue_to_a_board_that_has_it() {
    let s = Setup::new().await;
    let card = s.import(vec![to_import(1, "T")], "T").await.cards.remove(0);
    let other = s
        .core()
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let column = s
        .core()
        .column_create(ColumnCreateRequest {
            board_id: other.id.clone(),
            name: "X".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let repo = s.h.tmp.path().join("three");
    init_repo(&repo);
    let other = s
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: other.id.clone(),
            repository: BoardRepositoryInput {
                path: repo.to_string_lossy().into_owned(),
                display_name: None,
                base_ref: None,
                branch_prefix: None,
                primary: None,
            },
        })
        .await
        .unwrap();
    // The other board has the same issue, archived.
    let there = s
        .core()
        .issues_import(IssuesImportRequest {
            board_id: other.id.clone(),
            column_id: column.id.clone(),
            repository_id: other.repositories[0].id.clone(),
            repo: "O/R".into(),
            issues: vec![to_import(1, "T")],
            template: "T".into(),
        })
        .await
        .unwrap();
    s.core()
        .card_archive(CardArchiveRequest {
            card_id: there.cards[0].id.clone(),
        })
        .await
        .unwrap();
    let e = s
        .core()
        .card_move(CardMoveRequest {
            card_id: card.id.clone(),
            to_board_id: other.id.clone(),
            to_column_id: column.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Validation {
            field: "toBoardId".into(),
            reason: "issueAlreadyOnBoard".into()
        })
    );
    // Within its own board it moves; once the other card is deleted it moves there too, and
    // keeps its issue.
    s.core()
        .card_move(CardMoveRequest {
            card_id: card.id.clone(),
            to_board_id: s.board.id.clone(),
            to_column_id: s.doing.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    s.core()
        .card_delete(CardDeleteRequest {
            card_id: there.cards[0].id.clone(),
            confirmed: false,
        })
        .await
        .unwrap();
    let moved = s
        .core()
        .card_move(CardMoveRequest {
            card_id: card.id.clone(),
            to_board_id: other.id.clone(),
            to_column_id: column.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(moved.board_id, other.id);
    assert_eq!(moved.issue, card.issue);
    s.h.finish().await;
}

// ---- the issue context at launch -----------------------------------------------------------

fn last_request(h: &Harness) -> String {
    h.adapter.last_request.lock().unwrap().clone().unwrap()
}

fn fresh(prompt: &str) -> String {
    format!("Fresh {{ prompt: {:?} }}", Some(prompt))
}

async fn stop_and_wait(h: &Harness, card_id: &str, launch_id: &str) {
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    let launch_id = launch_id.to_string();
    h.events
        .wait_for(move |e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == launch_id))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fresh_launches_carry_the_issue_line_and_resumes_do_not() {
    let s = Setup::new().await;
    let card = s
        .import(
            vec![to_import(14, "Importing issues")],
            "Work on #{{number}}",
        )
        .await
        .cards
        .remove(0);
    let line = "Issue: o/r#14 \u{2014} https://github.com/o/r/issues/14";

    // First start.
    let first = s.h.start(&card.id).await;
    let request = last_request(&s.h);
    assert!(
        request.starts_with(&fresh(&format!("{line}\n\nWork on #14"))),
        "{request}"
    );
    // The stored draft prompt does not change.
    assert_eq!(s.detail(&card.id).await.draft_prompt, "Work on #14");
    stop_and_wait(&s.h, &card.id, &first.launch_id).await;

    // A restart (no session evidence) is a fresh launch: the line again. With an empty draft
    // prompt, the line alone.
    s.core()
        .card_update(CardUpdateRequest {
            card_id: card.id.clone(),
            patch: CardPatch {
                draft_prompt: Some(String::new()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    let second = s.h.start(&card.id).await;
    let request = last_request(&s.h);
    assert!(request.starts_with(&fresh(line)), "{request}");

    // Evidence, then a stop: resumable. A resume never gets the line.
    assert_eq!(s.h.hook(&card.id, json!({"evidence":"hook"})), 204);
    let deadline = tokio::time::Instant::now() + WAIT;
    while s.core().delivery_counts_for_test(&card.id).processed < 1 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the hook was not handled"
        );
        tokio::task::yield_now().await;
    }
    stop_and_wait(&s.h, &card.id, &second.launch_id).await;
    assert!(s.detail(&card.id).await.resumable);
    let resumed = s
        .core()
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap();
    let request = last_request(&s.h);
    assert!(request.starts_with("Resume { prompt: None }"), "{request}");
    stop_and_wait(&s.h, &card.id, &resumed.launch_id).await;
    s.core()
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: Some("more".into()),
        })
        .await
        .unwrap();
    let request = last_request(&s.h);
    assert!(
        request.starts_with("Resume { prompt: Some(\"more\") }"),
        "{request}"
    );
    s.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_created_by_hand_launches_with_its_draft_prompt_only() {
    let s = Setup::new().await;
    let card = s
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: s.board.id.clone(),
            column_id: s.todo.id.clone(),
            title: "#14 Importing issues".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: Some("Just this".into()),
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: None,
        })
        .await
        .unwrap();
    s.h.start(&card.id).await;
    let request = last_request(&s.h);
    assert!(request.starts_with(&fresh("Just this")), "{request}");
    s.h.finish().await;
}
