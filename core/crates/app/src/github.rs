//! GitHub through the user's `gh` program (`commands.md` sections 4.12 and 5): the
//! [`GitHubOps`] seam, the production runner [`GhRunner`], and the pure pieces (environment
//! allowlist, error classification, output parsing, template expansion, issue context line).
//!
//! Switchyard never reads, stores or passes a GitHub token: `gh` uses its own login. Nothing
//! here logs; `gh`'s stderr reaches the UI as its first line only.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use switchyard_model::{
    CardIssue, CoreError, EpochMs, ErrorCode, ErrorDetails, GitHubMilestone, GitHubProblem,
};
use switchyard_platform::PlatformError;

/// A `gh` call is killed after this long (`githubFailed`).
pub const GH_TIMEOUT: Duration = Duration::from_secs(30);

/// The prompt template before any import (`commands.md` section 4.12).
pub const DEFAULT_ISSUE_TEMPLATE: &str = "Work on issue #{{number}}: {{title}}";

/// The longest first line of stderr kept in an error.
const STDERR_LINE_MAX: usize = 500;

/// The `gh` calls of `commands.md` section 4.12; blocking, the core runs them on the blocking
/// pool.
pub trait GitHubOps: Send + Sync + 'static {
    /// `nameWithOwner` of the repository at `repo_path`.
    fn resolve_repository(&self, repo_path: &Path) -> Result<String, GitHubError>;
    fn list_labels(&self, repo: &str) -> Result<Vec<String>, GitHubError>;
    /// The open milestones, in GitHub's order.
    fn list_milestones(&self, repo: &str) -> Result<Vec<GitHubMilestone>, GitHubError>;
    /// At most `limit` issues as gh returns them (the core asks for limit + 1).
    fn list_issues(
        &self,
        repo: &str,
        filter: &IssueFilter,
        limit: u32,
    ) -> Result<Vec<GitHubIssueData>, GitHubError>;
}

/// What `github_issues_list` narrows the open issues to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueFilter {
    /// Every one of them (gh requires all).
    pub labels: Vec<String>,
    pub milestone: MilestoneFilter,
    /// Searched in titles; never blank.
    pub search: Option<String>,
}

/// The milestone an issue must have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MilestoneFilter {
    #[default]
    Any,
    /// The milestone with this number.
    Number(u64),
    /// No milestone at all.
    None,
}

/// One open issue as `gh issue list` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubIssueData {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub labels: Vec<String>,
    /// The milestone title.
    pub milestone: Option<String>,
    pub created_at: EpochMs,
}

/// Why a `gh` call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubError {
    pub problem: GitHubProblem,
    pub stderr_first_line: Option<String>,
}

impl GitHubError {
    pub fn new(problem: GitHubProblem, stderr_first_line: Option<String>) -> GitHubError {
        GitHubError {
            problem,
            stderr_first_line,
        }
    }
}

impl From<GitHubError> for CoreError {
    /// `ghNotFound`, `notAuthenticated` and `notGitHub` are `githubUnavailable`; `failed` is
    /// `githubFailed`. Both carry `details.kind = 'github'`.
    fn from(e: GitHubError) -> CoreError {
        let (code, message) = match e.problem {
            GitHubProblem::GhNotFound => (
                ErrorCode::GithubUnavailable,
                "the GitHub CLI (gh) was not found on the PATH".to_string(),
            ),
            GitHubProblem::NotAuthenticated => (
                ErrorCode::GithubUnavailable,
                "the GitHub CLI (gh) is not logged in; run `gh auth login`".to_string(),
            ),
            GitHubProblem::NotGitHub => (
                ErrorCode::GithubUnavailable,
                "the repository is not on GitHub".to_string(),
            ),
            GitHubProblem::Failed => (
                ErrorCode::GithubFailed,
                match &e.stderr_first_line {
                    Some(line) => format!("gh failed: {line}"),
                    None => "gh failed".to_string(),
                },
            ),
        };
        CoreError {
            code,
            message,
            details: Some(Box::new(ErrorDetails::Github {
                problem: e.problem,
                stderr_first_line: e.stderr_first_line,
            })),
        }
    }
}

/// Under `AgentPolicy::TestOnly` with no injected `GitHubOps`: every call is `ghNotFound`, so
/// a test never runs the real `gh`.
pub(crate) struct NoGitHub;

impl GitHubOps for NoGitHub {
    fn resolve_repository(&self, _repo_path: &Path) -> Result<String, GitHubError> {
        Err(GitHubError::new(GitHubProblem::GhNotFound, None))
    }
    fn list_labels(&self, _repo: &str) -> Result<Vec<String>, GitHubError> {
        Err(GitHubError::new(GitHubProblem::GhNotFound, None))
    }
    fn list_milestones(&self, _repo: &str) -> Result<Vec<GitHubMilestone>, GitHubError> {
        Err(GitHubError::new(GitHubProblem::GhNotFound, None))
    }
    fn list_issues(
        &self,
        _repo: &str,
        _filter: &IssueFilter,
        _limit: u32,
    ) -> Result<Vec<GitHubIssueData>, GitHubError> {
        Err(GitHubError::new(GitHubProblem::GhNotFound, None))
    }
}

// ---- pure pieces -------------------------------------------------------------------------

/// Variables passed to `gh` when set (`commands.md` section 4.12). Nothing else: no token
/// variable (`GH_TOKEN`, `GITHUB_TOKEN`) ever reaches it from Switchyard.
const GH_ALLOW: &[&str] = &[
    "HOME",
    "USER",
    "LANG",
    "XDG_CONFIG_HOME",
    "GH_CONFIG_DIR",
    "GH_HOST",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "all_proxy",
];

/// The environment of a `gh` call: the allowlisted variables of `parent_env` (the first of two
/// equal names wins), `PATH`, and the three switches that keep `gh` non-interactive and quiet.
pub(crate) fn gh_env(
    parent_env: &[(OsString, OsString)],
    path: &OsStr,
) -> Vec<(OsString, OsString)> {
    let mut out: Vec<(OsString, OsString)> = Vec::new();
    for (key, value) in parent_env {
        let Some(name) = key.to_str() else { continue };
        if GH_ALLOW.contains(&name) && !out.iter().any(|(k, _)| k == key) {
            out.push((key.clone(), value.clone()));
        }
    }
    out.push(("PATH".into(), path.to_owned()));
    out.push(("GH_PROMPT_DISABLED".into(), "1".into()));
    out.push(("NO_COLOR".into(), "1".into()));
    out.push(("GH_NO_UPDATE_NOTIFIER".into(), "1".into()));
    out
}

/// The first non-empty line of stderr, trimmed and cut to 500 characters.
pub(crate) fn first_line(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(STDERR_LINE_MAX).collect())
}

/// What `gh repo view` says when the folder has no GitHub repository (gh 2.102.0): no git
/// remote, no remote on a GitHub host, or a repository GitHub cannot find.
const NO_REMOTE: &str = "no git remotes found";
const NO_GITHUB_HOST: &str = "point to a known GitHub host";
const NO_REPOSITORY: &str = "Could not resolve to a Repository";

/// Classifies a `gh` run that exited with a failure. The known-host message is checked first:
/// it ends by suggesting `gh auth login` but is not an authentication failure. Then stderr
/// asking to run `gh auth login` is `notAuthenticated`. While resolving, the three messages of
/// a folder without a GitHub repository are `notGitHub`. Anything else is `failed`.
pub(crate) fn classify_failure(stderr: &str, resolving: bool) -> GitHubError {
    let line = first_line(stderr);
    let no_github_host = stderr.contains(NO_GITHUB_HOST);
    if !no_github_host && stderr.contains("gh auth login") {
        return GitHubError::new(GitHubProblem::NotAuthenticated, line);
    }
    let not_github = no_github_host || stderr.contains(NO_REMOTE) || stderr.contains(NO_REPOSITORY);
    let problem = if resolving && not_github {
        GitHubProblem::NotGitHub
    } else {
        GitHubProblem::Failed
    };
    GitHubError::new(problem, line)
}

/// A platform error of the run itself (not of `gh`).
pub(crate) fn classify_run_error(error: &PlatformError) -> GitHubError {
    match error {
        PlatformError::ProgramNotFound => GitHubError::new(GitHubProblem::GhNotFound, None),
        PlatformError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
            GitHubError::new(GitHubProblem::GhNotFound, None)
        }
        PlatformError::Timeout(_) => GitHubError::new(
            GitHubProblem::Failed,
            Some("gh did not answer within 30 seconds".to_string()),
        ),
        PlatformError::DirectoryNotFound => GitHubError::new(
            GitHubProblem::Failed,
            Some("the repository folder does not exist".to_string()),
        ),
        _ => GitHubError::new(
            GitHubProblem::Failed,
            Some("gh could not be run".to_string()),
        ),
    }
}

fn unexpected_output() -> GitHubError {
    GitHubError::new(
        GitHubProblem::Failed,
        Some("gh returned unexpected output".to_string()),
    )
}

/// `gh repo view --json nameWithOwner`.
pub(crate) fn parse_name_with_owner(stdout: &[u8]) -> Result<String, GitHubError> {
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|_| unexpected_output())?;
    value
        .get("nameWithOwner")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(unexpected_output)
}

/// `gh label list --json name`.
pub(crate) fn parse_labels(stdout: &[u8]) -> Result<Vec<String>, GitHubError> {
    let value: Vec<serde_json::Value> =
        serde_json::from_slice(stdout).map_err(|_| unexpected_output())?;
    value
        .iter()
        .map(|l| {
            l.get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .ok_or_else(unexpected_output)
        })
        .collect()
}

/// `gh api --paginate --slurp repos/<repo>/milestones?…`: an array of pages, each an array of
/// milestones.
pub(crate) fn parse_milestones(stdout: &[u8]) -> Result<Vec<GitHubMilestone>, GitHubError> {
    #[derive(serde::Deserialize)]
    struct Milestone {
        number: u64,
        title: String,
    }
    let pages: Vec<Vec<Milestone>> =
        serde_json::from_slice(stdout).map_err(|_| unexpected_output())?;
    Ok(pages
        .into_iter()
        .flatten()
        .map(|m| GitHubMilestone {
            number: m.number,
            title: m.title,
        })
        .collect())
}

/// `gh issue list --json number,title,url,labels,milestone,createdAt`.
pub(crate) fn parse_issues(stdout: &[u8]) -> Result<Vec<GitHubIssueData>, GitHubError> {
    #[derive(serde::Deserialize)]
    struct Label {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct Milestone {
        title: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Issue {
        number: u64,
        title: String,
        url: String,
        #[serde(default)]
        labels: Vec<Label>,
        #[serde(default)]
        milestone: Option<Milestone>,
        created_at: String,
    }
    let issues: Vec<Issue> = serde_json::from_slice(stdout).map_err(|_| unexpected_output())?;
    issues
        .into_iter()
        .map(|i| {
            Ok(GitHubIssueData {
                number: i.number,
                title: i.title,
                url: i.url,
                labels: i.labels.into_iter().map(|l| l.name).collect(),
                milestone: i.milestone.map(|m| m.title),
                created_at: parse_rfc3339_ms(&i.created_at).ok_or_else(unexpected_output)?,
            })
        })
        .collect()
}

/// Days from 1970-01-01 to the given civil date (proleptic Gregorian; H. Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DDTHH:MM:SS[.fff](Z|±HH:MM)` to epoch milliseconds, the form GitHub returns.
pub(crate) fn parse_rfc3339_ms(text: &str) -> Option<EpochMs> {
    let b = text.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = text.get(range)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    if second > 60 {
        return None;
    }
    let mut rest = &text[19..];
    let mut millis = 0;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let padded: String = frac[..digits]
            .chars()
            .chain("000".chars())
            .take(3)
            .collect();
        millis = padded.parse::<i64>().ok()?;
        rest = &frac[digits..];
    }
    let offset_minutes = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let tz = &rest[1..];
            if tz.len() != 5 || tz.as_bytes()[2] != b':' {
                return None;
            }
            let h: i64 = tz[0..2].parse().ok()?;
            let m: i64 = tz[3..5].parse().ok()?;
            sign * (h * 60 + m)
        }
    };
    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    Some(seconds * 1_000 + millis)
}

/// Expands the prompt template for one issue: `{{number}}`, `{{title}}`, `{{url}}` and
/// `{{repo}}` are replaced everywhere, in one pass, so a value that contains `{{…}}` is not
/// expanded again. Any other `{{…}}` is left as it is.
pub(crate) fn expand_template(
    template: &str,
    number: u64,
    title: &str,
    url: &str,
    repo: &str,
) -> String {
    let number = number.to_string();
    let mut out = String::with_capacity(template.len() + title.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let value = [
            ("{{number}}", number.as_str()),
            ("{{title}}", title),
            ("{{url}}", url),
            ("{{repo}}", repo),
        ]
        .into_iter()
        .find(|(p, _)| after.starts_with(p));
        match value {
            Some((placeholder, value)) => {
                out.push_str(value);
                rest = &after[placeholder.len()..];
            }
            None => {
                out.push_str("{{");
                rest = &after[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The prompt a fresh launch passes for a card (`commands.md` section 4.12): with an issue,
/// `Issue: <repo>#<number> — <url>`, a blank line, then the draft prompt; with an empty draft
/// prompt, the issue line only. Without an issue, the draft prompt unchanged.
pub(crate) fn fresh_launch_prompt(issue: Option<&CardIssue>, draft_prompt: &str) -> String {
    match issue {
        None => draft_prompt.to_string(),
        Some(issue) => {
            let line = format!(
                "Issue: {}#{} \u{2014} {}",
                issue.repo, issue.number, issue.url
            );
            if draft_prompt.trim().is_empty() {
                line
            } else {
                format!("{line}\n\n{draft_prompt}")
            }
        }
    }
}

// ---- the production runner ---------------------------------------------------------------

/// Runs the user's `gh`, found on the core's PATH at each call (so installing it needs no
/// restart), with the allowlisted environment and a 30 s limit.
pub struct GhRunner {
    path: OsString,
    env: Vec<(OsString, OsString)>,
}

impl GhRunner {
    /// `path` is the PATH the agents get (`AppCoreConfig.path_override`, else the login PATH).
    pub fn new(parent_env: &[(OsString, OsString)], path: &OsStr) -> GhRunner {
        GhRunner {
            path: path.to_owned(),
            env: gh_env(parent_env, path),
        }
    }

    fn program(&self) -> Result<PathBuf, GitHubError> {
        switchyard_platform::env::resolve_program("gh", &self.path)
            .ok_or_else(|| GitHubError::new(GitHubProblem::GhNotFound, None))
    }

    fn run(
        &self,
        args: &[&str],
        cwd: Option<&Path>,
        resolving: bool,
    ) -> Result<Vec<u8>, GitHubError> {
        let program = self.program()?;
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out =
            switchyard_platform::process::run_capture(&program, &args, &self.env, cwd, GH_TIMEOUT)
                .map_err(|e| classify_run_error(&e))?;
        if out.exit.success() {
            Ok(out.stdout)
        } else {
            Err(classify_failure(
                &String::from_utf8_lossy(&out.stderr),
                resolving,
            ))
        }
    }
}

/// A label written as one CSV field, since gh splits a `--label` value as CSV: a name with a
/// comma or a double quote is quoted, its quotes doubled.
pub(crate) fn csv_field(label: &str) -> String {
    if label.contains([',', '"']) {
        format!("\"{}\"", label.replace('"', "\"\""))
    } else {
        label.to_string()
    }
}

/// The `gh issue list` arguments (gh 2.102.0): one `--label` per label, as a CSV field (gh
/// requires all of them), `--milestone <number>` for one milestone, and a `--search` query of
/// `<search> in:title` for a non-blank `search` and `no:milestone` for no milestone, then
/// `sort:created-desc`.
pub(crate) fn issue_list_args(repo: &str, filter: &IssueFilter, limit: u32) -> Vec<String> {
    let mut args: Vec<String> = [
        "issue",
        "list",
        "--repo",
        repo,
        "--state",
        "open",
        "--json",
        "number,title,url,labels,milestone,createdAt",
        "--limit",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    args.push(limit.to_string());
    for label in &filter.labels {
        args.push("--label".into());
        args.push(csv_field(label));
    }
    if let MilestoneFilter::Number(number) = filter.milestone {
        args.push("--milestone".into());
        args.push(number.to_string());
    }
    let mut query: Vec<String> = Vec::new();
    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        query.push(format!("{search} in:title"));
    }
    if filter.milestone == MilestoneFilter::None {
        query.push("no:milestone".into());
    }
    if !query.is_empty() {
        query.push("sort:created-desc".into());
        args.push("--search".into());
        args.push(query.join(" "));
    }
    args
}

impl GitHubOps for GhRunner {
    fn resolve_repository(&self, repo_path: &Path) -> Result<String, GitHubError> {
        let out = self.run(
            &["repo", "view", "--json", "nameWithOwner"],
            Some(repo_path),
            true,
        )?;
        parse_name_with_owner(&out)
    }

    fn list_labels(&self, repo: &str) -> Result<Vec<String>, GitHubError> {
        let out = self.run(
            &[
                "label", "list", "--repo", repo, "--json", "name", "--limit", "1000",
            ],
            None,
            false,
        )?;
        parse_labels(&out)
    }

    fn list_milestones(&self, repo: &str) -> Result<Vec<GitHubMilestone>, GitHubError> {
        let path = format!("repos/{repo}/milestones?state=open&per_page=100");
        let out = self.run(&["api", "--paginate", "--slurp", &path], None, false)?;
        parse_milestones(&out)
    }

    fn list_issues(
        &self,
        repo: &str,
        filter: &IssueFilter,
        limit: u32,
    ) -> Result<Vec<GitHubIssueData>, GitHubError> {
        let args = issue_list_args(repo, filter, limit);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self.run(&args, None, false)?;
        parse_issues(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        items
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    #[test]
    fn every_placeholder_is_expanded() {
        let out = expand_template(
            "#{{number}} {{title}} at {{url}} in {{repo}}; again {{number}}",
            14,
            "Importing issues",
            "https://github.com/o/r/issues/14",
            "o/r",
        );
        assert_eq!(
            out,
            "#14 Importing issues at https://github.com/o/r/issues/14 in o/r; again 14"
        );
    }

    #[test]
    fn unknown_placeholders_and_stray_braces_are_left_as_they_are() {
        assert_eq!(
            expand_template(
                "{{body}} {{ title }} {{TITLE}} {{ {{title}}}} }} {{",
                1,
                "T",
                "u",
                "r"
            ),
            "{{body}} {{ title }} {{TITLE}} {{ T}} }} {{"
        );
        assert_eq!(expand_template("", 1, "T", "u", "r"), "");
        assert_eq!(
            expand_template("no placeholder", 1, "T", "u", "r"),
            "no placeholder"
        );
    }

    #[test]
    fn a_value_with_braces_is_not_expanded_again() {
        assert_eq!(
            expand_template(
                "{{title}} / {{repo}}",
                3,
                "Fix {{url}} and {{title}}",
                "U",
                "o/r"
            ),
            "Fix {{url}} and {{title}} / o/r"
        );
        assert_eq!(
            expand_template("{{title}}", 3, "日本語 {{", "U", "o/r"),
            "日本語 {{"
        );
    }

    #[test]
    fn the_default_template() {
        assert_eq!(
            expand_template(
                DEFAULT_ISSUE_TEMPLATE,
                14,
                "Importing issues as card",
                "u",
                "r"
            ),
            "Work on issue #14: Importing issues as card"
        );
    }

    #[test]
    fn the_issue_line_comes_before_the_draft_prompt() {
        let issue = CardIssue {
            repo: "yontrack/switchyard".into(),
            number: 14,
            url: "https://github.com/yontrack/switchyard/issues/14".into(),
        };
        assert_eq!(
            fresh_launch_prompt(Some(&issue), "Do it"),
            "Issue: yontrack/switchyard#14 \u{2014} https://github.com/yontrack/switchyard/issues/14\n\nDo it"
        );
        assert_eq!(
            fresh_launch_prompt(Some(&issue), "  \n"),
            "Issue: yontrack/switchyard#14 \u{2014} https://github.com/yontrack/switchyard/issues/14"
        );
        assert_eq!(fresh_launch_prompt(None, "Do it"), "Do it");
        assert_eq!(fresh_launch_prompt(None, ""), "");
    }

    #[test]
    fn the_environment_is_an_allowlist_with_the_quiet_switches() {
        let parent = pairs(&[
            ("HOME", "/h"),
            ("USER", "u"),
            ("LANG", "en_US.UTF-8"),
            ("GH_TOKEN", "secret"),
            ("GITHUB_TOKEN", "secret"),
            ("GH_ENTERPRISE_TOKEN", "secret"),
            ("GH_CONFIG_DIR", "/c"),
            ("GH_HOST", "github.example"),
            ("XDG_CONFIG_HOME", "/x"),
            ("https_proxy", "http://p"),
            ("HTTPS_PROXY", "http://P"),
            ("PATH", "/parent"),
            ("HOME", "/second"),
            ("EDITOR", "vi"),
        ]);
        let env = gh_env(&parent, OsStr::new("/login/path"));
        let get = |k: &str| {
            env.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.to_string_lossy().into_owned())
        };
        let keys: Vec<String> = env
            .iter()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            keys,
            [
                "HOME",
                "USER",
                "LANG",
                "GH_CONFIG_DIR",
                "GH_HOST",
                "XDG_CONFIG_HOME",
                "https_proxy",
                "HTTPS_PROXY",
                "PATH",
                "GH_PROMPT_DISABLED",
                "NO_COLOR",
                "GH_NO_UPDATE_NOTIFIER"
            ]
        );
        assert_eq!(get("HOME").as_deref(), Some("/h"));
        assert_eq!(get("PATH").as_deref(), Some("/login/path"));
        assert_eq!(get("GH_PROMPT_DISABLED").as_deref(), Some("1"));
        assert!(get("GH_TOKEN").is_none() && get("GITHUB_TOKEN").is_none());
    }

    /// Verified with gh 2.102.0.
    const NO_REMOTE: &str = "no git remotes found";
    const NOT_GITHUB_HOST: &str = "none of the git remotes configured for this repository point to a known GitHub host. To tell gh about a new GitHub host, please use `gh auth login`";
    const NO_REPOSITORY: &str =
        "GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)";
    const NOT_LOGGED_IN: &str = "To get started with GitHub CLI, please run:  gh auth login\n\
                                 Alternatively, populate the GH_TOKEN environment variable.";
    const NETWORK: &str = "error connecting to api.github.com\n\
                           check your internet connection or https://githubstatus.com";

    #[test]
    fn a_folder_without_a_github_repository_is_not_github_while_resolving() {
        for stderr in [NO_REMOTE, NOT_GITHUB_HOST, NO_REPOSITORY] {
            let e = classify_failure(&format!("{stderr}\n"), true);
            assert_eq!(e.problem, GitHubProblem::NotGitHub, "{stderr}");
            assert_eq!(e.stderr_first_line.as_deref(), Some(stderr));
        }
    }

    #[test]
    fn the_known_host_message_is_not_an_authentication_failure() {
        assert_eq!(
            classify_failure(NOT_GITHUB_HOST, false).problem,
            GitHubProblem::Failed
        );
    }

    #[test]
    fn a_network_error_is_failed_even_while_resolving() {
        for resolving in [true, false] {
            let e = classify_failure(NETWORK, resolving);
            assert_eq!(e.problem, GitHubProblem::Failed);
            assert_eq!(
                e.stderr_first_line.as_deref(),
                Some("error connecting to api.github.com")
            );
        }
        assert_eq!(
            classify_failure("HTTP 502: Bad Gateway", true).problem,
            GitHubProblem::Failed
        );
    }

    #[test]
    fn failures_are_classified_from_stderr() {
        for resolving in [true, false] {
            let e = classify_failure(NOT_LOGGED_IN, resolving);
            assert_eq!(e.problem, GitHubProblem::NotAuthenticated);
            assert_eq!(
                e.stderr_first_line.as_deref(),
                Some("To get started with GitHub CLI, please run:  gh auth login")
            );
        }
        let e = classify_failure("\n  no git remotes found\nmore", true);
        assert_eq!(e.problem, GitHubProblem::NotGitHub);
        assert_eq!(e.stderr_first_line.as_deref(), Some("no git remotes found"));
        let e = classify_failure("HTTP 502: Bad Gateway", false);
        assert_eq!(e.problem, GitHubProblem::Failed);
        assert_eq!(
            e.stderr_first_line.as_deref(),
            Some("HTTP 502: Bad Gateway")
        );
        let e = classify_failure("", false);
        assert_eq!(e, GitHubError::new(GitHubProblem::Failed, None));
        assert_eq!(classify_failure("", true).problem, GitHubProblem::Failed);
        let long = "x".repeat(2000);
        assert_eq!(
            classify_failure(&long, false)
                .stderr_first_line
                .unwrap()
                .chars()
                .count(),
            500
        );
    }

    #[test]
    fn run_errors_are_classified() {
        assert_eq!(
            classify_run_error(&PlatformError::ProgramNotFound).problem,
            GitHubProblem::GhNotFound
        );
        assert_eq!(
            classify_run_error(&PlatformError::Io(std::io::ErrorKind::NotFound.into())).problem,
            GitHubProblem::GhNotFound
        );
        let timeout = classify_run_error(&PlatformError::Timeout(GH_TIMEOUT));
        assert_eq!(timeout.problem, GitHubProblem::Failed);
        assert!(timeout.stderr_first_line.unwrap().contains("30 seconds"));
    }

    #[test]
    fn github_errors_map_to_codes_and_details() {
        let cases = [
            (GitHubProblem::GhNotFound, ErrorCode::GithubUnavailable),
            (
                GitHubProblem::NotAuthenticated,
                ErrorCode::GithubUnavailable,
            ),
            (GitHubProblem::NotGitHub, ErrorCode::GithubUnavailable),
            (GitHubProblem::Failed, ErrorCode::GithubFailed),
        ];
        for (problem, code) in cases {
            let core: CoreError = GitHubError::new(problem, Some("line".into())).into();
            assert_eq!(core.code, code);
            assert_eq!(
                core.details.as_deref(),
                Some(&ErrorDetails::Github {
                    problem,
                    stderr_first_line: Some("line".into())
                })
            );
        }
        let core: CoreError = GitHubError::new(GitHubProblem::NotAuthenticated, None).into();
        assert!(core.message.contains("gh auth login"));
    }

    #[test]
    fn gh_output_is_parsed() {
        assert_eq!(
            parse_name_with_owner(br#"{"nameWithOwner":"yontrack/switchyard"}"#).unwrap(),
            "yontrack/switchyard"
        );
        assert!(parse_name_with_owner(b"{}").is_err());
        assert!(parse_name_with_owner(b"not json").is_err());
        assert_eq!(
            parse_labels(br#"[{"name":"bug"},{"name":"good first issue"}]"#).unwrap(),
            ["bug", "good first issue"]
        );
        let issues = parse_issues(
            br#"[{"number":14,"title":"Importing issues as card","url":"https://github.com/o/r/issues/14",
                 "labels":[{"id":"x","name":"ready-for-agent","description":"","color":"aaaaaa"}],
                 "createdAt":"2026-11-30T12:00:00Z"},
                {"number":3,"title":"T","url":"u","labels":[],"createdAt":"1970-01-01T00:00:01.5+01:00"}]"#,
        )
        .unwrap();
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].labels, ["ready-for-agent"]);
        assert_eq!(issues[0].milestone, None);
        assert_eq!(issues[0].created_at, 1_796_040_000_000);
        assert_eq!(issues[1].created_at, 1_500 - 3_600_000);
        assert!(parse_issues(br#"[{"number":1}]"#).is_err());
        let with_milestone = parse_issues(
            br#"[{"number":5,"title":"T","url":"u","labels":[],"createdAt":"1970-01-01T00:00:00Z",
                 "milestone":{"number":3,"title":"0.3","description":"","dueOn":null}},
                {"number":4,"title":"T","url":"u","labels":[],"createdAt":"1970-01-01T00:00:00Z",
                 "milestone":null}]"#,
        )
        .unwrap();
        assert_eq!(with_milestone[0].milestone.as_deref(), Some("0.3"));
        assert_eq!(with_milestone[1].milestone, None);
        assert_eq!(
            parse_milestones(
                br#"[[{"number":2,"title":"0.2","state":"open"}],[{"number":3,"title":"0.3"}]]"#
            )
            .unwrap(),
            [
                GitHubMilestone {
                    number: 2,
                    title: "0.2".into()
                },
                GitHubMilestone {
                    number: 3,
                    title: "0.3".into()
                },
            ]
        );
        assert_eq!(parse_milestones(b"[[]]").unwrap(), []);
        assert!(parse_milestones(br#"[{"number":1,"title":"x"}]"#).is_err());
    }

    #[test]
    fn rfc3339_timestamps() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_ms("2000-03-01T00:00:00Z"),
            Some(951_868_800_000)
        );
        assert_eq!(
            parse_rfc3339_ms("2024-02-29T23:59:59.123Z"),
            Some(1_709_251_199_123)
        );
        assert_eq!(
            parse_rfc3339_ms("2024-02-29T23:59:59.1239Z"),
            Some(1_709_251_199_123)
        );
        assert_eq!(
            parse_rfc3339_ms("2024-01-01T02:00:00+02:00"),
            Some(1_704_067_200_000)
        );
        assert_eq!(parse_rfc3339_ms("2024-01-01"), None);
        assert_eq!(parse_rfc3339_ms("2024-13-01T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_ms("2024-01-01T00:00:00"), None);
        assert_eq!(parse_rfc3339_ms("2024-01-01T00:00:00.Z"), None);
    }

    #[test]
    fn issue_list_arguments() {
        assert_eq!(
            issue_list_args("o/r", &IssueFilter::default(), 101),
            [
                "issue",
                "list",
                "--repo",
                "o/r",
                "--state",
                "open",
                "--json",
                "number,title,url,labels,milestone,createdAt",
                "--limit",
                "101"
            ]
        );
        let args = issue_list_args(
            "o/r",
            &IssueFilter {
                labels: vec!["bug".into(), "help wanted".into()],
                milestone: MilestoneFilter::Any,
                search: Some("  login ".into()),
            },
            11,
        );
        assert_eq!(
            &args[10..],
            [
                "--label",
                "bug",
                "--label",
                "help wanted",
                "--search",
                "login in:title sort:created-desc"
            ]
        );
        let blank = IssueFilter {
            search: Some("   ".into()),
            ..IssueFilter::default()
        };
        assert!(!issue_list_args("o/r", &blank, 1).contains(&"--search".to_string()));
        let one = IssueFilter {
            milestone: MilestoneFilter::Number(3),
            ..IssueFilter::default()
        };
        assert_eq!(&issue_list_args("o/r", &one, 1)[10..], ["--milestone", "3"]);
        let none = IssueFilter {
            milestone: MilestoneFilter::None,
            ..IssueFilter::default()
        };
        assert_eq!(
            &issue_list_args("o/r", &none, 1)[10..],
            ["--search", "no:milestone sort:created-desc"]
        );
        let none_and_search = IssueFilter {
            milestone: MilestoneFilter::None,
            search: Some("login".into()),
            ..IssueFilter::default()
        };
        assert_eq!(
            &issue_list_args("o/r", &none_and_search, 1)[10..],
            ["--search", "login in:title no:milestone sort:created-desc"]
        );
    }

    #[test]
    fn each_label_is_one_csv_field() {
        let labels: Vec<String> = [
            "bug",
            "a,b",
            "say \"hi\"",
            "\"",
            "x, \"y\"",
            "good first issue",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
        let filter = IssueFilter {
            labels,
            ..IssueFilter::default()
        };
        let args = issue_list_args("o/r", &filter, 11);
        assert_eq!(
            &args[10..],
            [
                "--label",
                "bug",
                "--label",
                "\"a,b\"",
                "--label",
                "\"say \"\"hi\"\"\"",
                "--label",
                "\"\"\"\"",
                "--label",
                "\"x, \"\"y\"\"\"",
                "--label",
                "good first issue",
            ]
        );
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field(""), "");
    }

    #[test]
    fn a_runner_without_gh_on_its_path_reports_gh_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let runner = GhRunner::new(&[], dir.path().as_os_str());
        let e = runner.list_labels("o/r").unwrap_err();
        assert_eq!(e.problem, GitHubProblem::GhNotFound);
    }
}
