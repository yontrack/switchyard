//! Rust half of the contract fixtures (`docs/contracts/README.md` section 5, section 10 item 9).
//!
//! Every file of `fixtures/contract/` is an array of `{name, value}`; the type is the file
//! stem before the first `.`. Each `value` is deserialised into the matching
//! `switchyard-model` type, serialised back and compared as `serde_json::Value`. Every case of
//! `fixtures/contract/invalid/` must be rejected by deserialisation.
//!
//! The stem-to-type table below is explicit and exhaustive in both directions: a fixture file
//! with no entry fails, an entry with no fixture file fails. A case that disagrees with the
//! contract is listed in `KNOWN_FAILURES` with the finding that names it, so the run stays
//! green and the list stays visible; a listed case that starts to pass fails the run, so a
//! fixed finding cannot stay listed.
//!
//! Not mapped: `CoreEvent` (serialise-only, errata 4; it has no fixture file).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use switchyard_model::*;

type RoundTrip = fn(&Value) -> Result<Value, String>;

fn round_trip<T>(v: &Value) -> Result<Value, String>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let t: T = serde_json::from_value(v.clone()).map_err(|e| format!("deserialise: {e}"))?;
    serde_json::to_value(&t).map_err(|e| format!("serialise: {e}"))
}

macro_rules! entry {
    ($t:ident) => {
        (stringify!($t), round_trip::<$t> as RoundTrip)
    };
}

/// File stem -> Rust type. One line per fixture family.
fn mapping() -> Vec<(&'static str, RoundTrip)> {
    vec![
        entry!(AdapterCapabilities),
        entry!(AgentInfo),
        entry!(AgentKind),
        entry!(AppQuitRequest),
        entry!(AppSnapshot),
        entry!(Board),
        entry!(BoardArchiveRequest),
        entry!(BoardCreateRequest),
        entry!(BoardGetRequest),
        entry!(BoardNote),
        entry!(BoardNoteCreateRequest),
        entry!(BoardNoteDeleteRequest),
        entry!(BoardNoteMoveRequest),
        entry!(BoardNoteStartRequest),
        entry!(BoardNoteStartResult),
        entry!(BoardNoteUpdateRequest),
        entry!(BoardNotesListRequest),
        entry!(BoardRenameRequest),
        entry!(BoardReorderRequest),
        entry!(BoardRepository),
        entry!(BoardRepositoryAddRequest),
        entry!(BoardRepositoryInput),
        entry!(BoardRepositoryPatch),
        entry!(BoardRepositoryRemoveRequest),
        entry!(BoardRepositoryReorderRequest),
        entry!(BoardRepositorySetPrimaryRequest),
        entry!(BoardSetClaudeProfileRequest),
        entry!(BoardSetIconRequest),
        entry!(BoardSetInstructionsRequest),
        entry!(InstructionSource),
        entry!(Instructions),
        entry!(InstructionsPreview),
        entry!(InstructionsPreviewRequest),
        entry!(ClaudeProfile),
        entry!(ClaudeProfileCreateRequest),
        entry!(ClaudeProfileDeleteRequest),
        entry!(ClaudeProfilePatch),
        entry!(ClaudeProfileUpdateRequest),
        entry!(AttachmentKind),
        entry!(AttachmentPreview),
        entry!(AttachmentSource),
        entry!(AttachmentWarning),
        entry!(BoardRepositoryUpdateRequest),
        entry!(BoardUnarchiveRequest),
        entry!(BoardView),
        entry!(BoardsListRequest),
        entry!(CardArchiveRequest),
        entry!(CardAttachment),
        entry!(CardAttachmentPreviewRequest),
        entry!(CardAttachmentRemoveRequest),
        entry!(CardAttachmentsAddRequest),
        entry!(CardCreateRequest),
        entry!(CardDeleteRequest),
        entry!(CardDetail),
        entry!(CardDetailMode),
        entry!(CardDirectory),
        entry!(CardDirectoryInput),
        entry!(CardFilter),
        entry!(CardGetRequest),
        entry!(CardIssue),
        entry!(CardIssueOpenRequest),
        entry!(CardOpenTerminalRequest),
        entry!(CardMoveRequest),
        entry!(CardNote),
        entry!(CardNoteCreateRequest),
        entry!(CardNoteDeleteRequest),
        entry!(CardNoteMoveToBoardRequest),
        entry!(CardNoteUpdateRequest),
        entry!(CardNotesListRequest),
        entry!(CardNotice),
        entry!(CardNoticesEvent),
        entry!(CardRemoteControlEvent),
        entry!(RemoteControlStatus),
        entry!(CardPatch),
        entry!(CardSetColorRequest),
        entry!(CardSetFlagRequest),
        entry!(CardSetFavouriteRequest),
        entry!(CardSetDirectoriesRequest),
        entry!(CardSetRepositoriesRequest),
        entry!(CardSetTagsRequest),
        entry!(CardStatusEvent),
        entry!(CardSummary),
        entry!(CardUnarchiveRequest),
        entry!(CardUpdateRequest),
        entry!(CardsSearchRequest),
        entry!(CardsArchiveRequest),
        entry!(CauseSource),
        entry!(ConfirmationKind),
        entry!(ContextUsage),
        entry!(CoreError),
        entry!(CostEstimate),
        entry!(CostScope),
        entry!(CostSource),
        entry!(CostTotal),
        entry!(CostsTotalsRequest),
        entry!(DataChange),
        entry!(DataChangeOp),
        entry!(DataChangedEvent),
        entry!(DataEntity),
        entry!(DetachReason),
        entry!(DialogPickDirectoryRequest),
        entry!(DialogPickFilesRequest),
        entry!(UrlOpenRequest),
        entry!(DirectoryInfo),
        entry!(DirectoryInspectRequest),
        entry!(DirectoryMode),
        entry!(DirectoryRole),
        entry!(ErrorCode),
        entry!(ErrorDetails),
        entry!(EvidenceKind),
        entry!(ExitOutcome),
        entry!(ExitSummary),
        entry!(FlagMessageRemoveRequest),
        entry!(FocusCardEvent),
        entry!(FocusReason),
        entry!(GitHubIssue),
        entry!(GitHubIssuePage),
        entry!(GitHubMilestone),
        entry!(GitHubProblem),
        entry!(GitHubRepository),
        entry!(GithubIssuesListRequest),
        entry!(GithubLabelsListRequest),
        entry!(GithubMilestonesListRequest),
        entry!(GithubRepositoriesListRequest),
        entry!(IssueToImport),
        entry!(IssuesImportOptions),
        entry!(IssuesImportOptionsRequest),
        entry!(IssuesImportRequest),
        entry!(IssuesImportResult),
        entry!(KeepAwakeEvent),
        entry!(LaunchRecord),
        entry!(LaunchRecordKind),
        entry!(MachineEventType),
        entry!(ModelInfo),
        entry!(NotificationEvent),
        entry!(NotificationKind),
        entry!(NotificationSwitches),
        entry!(NotificationSwitchesPatch),
        entry!(PermissionMode),
        entry!(QuitRequestedEvent),
        entry!(RateLimitUsage),
        entry!(SessionExitedEvent),
        entry!(SessionHistoryRequest),
        entry!(SessionMetadata),
        entry!(SessionMetadataEvent),
        entry!(SessionMetadataRequest),
        entry!(SessionRecord),
        entry!(SessionResizeRequest),
        entry!(SessionResumeRequest),
        entry!(SessionStartRequest),
        entry!(SessionStartResult),
        entry!(ShellAckRequest),
        entry!(ShellAttachRequest),
        entry!(ShellAttachResult),
        entry!(ShellCloseRequest),
        entry!(ShellDetachRequest),
        entry!(ShellEvent),
        entry!(ShellInfo),
        entry!(ShellOpenRequest),
        entry!(ShellResizeRequest),
        entry!(ShellWriteRequest),
        entry!(SessionState),
        entry!(SessionStatus),
        entry!(SessionStopRequest),
        entry!(SessionWriteRequest),
        entry!(Settings),
        entry!(SettingsPatch),
        entry!(SettingsUpdateRequest),
        entry!(SignalMode),
        entry!(StartupDialog),
        entry!(StatusCause),
        entry!(StopRequester),
        entry!(StuckReason),
        entry!(Tag),
        entry!(TagCreateRequest),
        entry!(TagDeleteRequest),
        entry!(TagMode),
        entry!(TagUpdateRequest),
        entry!(TitleSource),
        entry!(TerminalAckRequest),
        entry!(TerminalAttachRequest),
        entry!(TerminalAttachResult),
        entry!(TerminalDetachRequest),
        entry!(TerminalFrame),
        entry!(TokenCounts),
        entry!(TokenSource),
        entry!(ToolInFlight),
        entry!(View),
        entry!(ViewCardsRequest),
        entry!(WorktreeConfirmationKind),
        entry!(WorktreeCreateRequest),
        entry!(WorktreeInfo),
        entry!(WorktreeListRequest),
        entry!(WorktreeRemoveConfirmation),
        entry!(WorktreeRemoveRequest),
        entry!(WorktreeStatus),
        entry!(WorktreeStatusRequest),
        entry!(WorktreeRemovalFailure),
        entry!(WorktreeRemovalItem),
        entry!(WorktreesConfirmationKind),
        entry!(WorktreesRemoveConfirmation),
        entry!(WorktreesRemoveRequest),
        entry!(WorktreesRemoveResult),
        entry!(WorktreesScope),
    ]
}

/// Documented expected failures: (file name, case name, finding). Filled in from the first
/// run; each finding is described in the test engineer's report with contract file:line.
const KNOWN_FAILURES: &[(&str, &str, &str)] = &[];

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/contract")
}

fn stem_of(file_name: &str) -> &str {
    let base = file_name.strip_suffix(".json").unwrap_or(file_name);
    base.split('.').next().unwrap_or(base)
}

fn json_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    v.sort();
    v
}

fn load(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    match serde_json::from_str::<Value>(&text).unwrap() {
        Value::Array(a) => a,
        other => panic!("{} is not an array: {other}", path.display()),
    }
}

fn known(file: &str, case: &str) -> Option<&'static str> {
    KNOWN_FAILURES
        .iter()
        .find(|(f, c, _)| *f == file && (*c == case || *c == "*"))
        .map(|(_, _, finding)| *finding)
}

/// First difference between two JSON values, as a path and both sides.
fn diff(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, xv) in x {
                match y.get(k) {
                    None => {
                        return Some(format!(
                            "{path}.{k}: present in fixture ({xv}), absent after round trip"
                        ));
                    }
                    Some(yv) => {
                        if let Some(d) = diff(&format!("{path}.{k}"), xv, yv) {
                            return Some(d);
                        }
                    }
                }
            }
            for (k, yv) in y {
                if !x.contains_key(k) {
                    return Some(format!(
                        "{path}.{k}: absent in fixture, present after round trip ({yv})"
                    ));
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: array length {} vs {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (xv, yv))| diff(&format!("{path}[{i}]"), xv, yv))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: fixture {a} vs round trip {b}")),
    }
}

#[test]
fn mapping_and_fixture_files_agree() {
    let mapped: BTreeSet<&str> = mapping().iter().map(|(s, _)| *s).collect();
    assert_eq!(
        mapped.len(),
        mapping().len(),
        "duplicate stem in the mapping"
    );
    let files = json_files(&fixtures_dir());
    let stems: BTreeSet<&str> = files.iter().map(|f| stem_of(f)).collect();
    let unmapped: Vec<_> = stems.difference(&mapped).collect();
    let orphan: Vec<_> = mapped.difference(&stems).collect();
    assert!(
        unmapped.is_empty(),
        "fixture files with no Rust type: {unmapped:?}"
    );
    assert!(
        orphan.is_empty(),
        "mapped types with no fixture file: {orphan:?}"
    );
    // The directory-per-variant rule: `<Type>.json` and `<Type>.<kind>.json` never both exist.
    for s in &stems {
        let plain = files.iter().any(|f| f == &format!("{s}.json"));
        let variants = files
            .iter()
            .any(|f| f.starts_with(&format!("{s}.")) && f != &format!("{s}.json"));
        assert!(
            !(plain && variants),
            "{s} has both a plain file and variant files"
        );
    }
}

#[test]
fn valid_fixtures_round_trip() {
    let map: BTreeMap<&str, RoundTrip> = mapping().into_iter().collect();
    let mut failures = Vec::new();
    let mut seen_known = BTreeSet::new();
    let mut cases = 0usize;
    for file in json_files(&fixtures_dir()) {
        let rt = map[stem_of(&file)];
        let items = load(&fixtures_dir().join(&file));
        let mut names = BTreeSet::new();
        for item in &items {
            let name = item["name"]
                .as_str()
                .unwrap_or_else(|| panic!("{file}: case without name"));
            assert!(
                names.insert(name.to_string()),
                "{file}: duplicate case name {name:?}"
            );
            let value = item
                .get("value")
                .unwrap_or_else(|| panic!("{file}/{name}: no value"));
            cases += 1;
            let outcome = rt(value).and_then(|back| match diff("$", value, &back) {
                None => Ok(()),
                Some(d) => Err(d),
            });
            match (outcome, known(&file, name)) {
                (Ok(()), None) => {}
                (Ok(()), Some(finding)) => {
                    failures.push(format!("{file} / {name}: listed as known failure {finding} but passes: remove the marker"));
                }
                (Err(e), Some(finding)) => {
                    seen_known.insert((file.clone(), name.to_string()));
                    eprintln!("KNOWN FAILURE {finding}: {file} / {name}: {e}");
                }
                (Err(e), None) => failures.push(format!("{file} / {name}: {e}")),
            }
        }
    }
    for (f, c, finding) in KNOWN_FAILURES {
        if *c != "*" && !seen_known.contains(&(f.to_string(), c.to_string())) {
            // Either it passed (reported above) or the case does not exist.
            let exists = load(&fixtures_dir().join(f))
                .iter()
                .any(|i| i["name"] == *c);
            assert!(
                exists,
                "known failure {finding} names a missing case {f} / {c}"
            );
        }
    }
    assert!(cases > 250, "suspiciously few cases: {cases}");
    assert!(
        failures.is_empty(),
        "{} round-trip failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn invalid_fixtures_are_rejected() {
    let map: BTreeMap<&str, RoundTrip> = mapping().into_iter().collect();
    let dir = fixtures_dir().join("invalid");
    let mut failures = Vec::new();
    let mut cases = 0usize;
    for file in json_files(&dir) {
        let stem = stem_of(&file);
        let rt = map
            .get(stem)
            .unwrap_or_else(|| panic!("invalid/{file}: no mapping for {stem}"));
        for item in load(&dir.join(&file)) {
            let name = item["name"].as_str().expect("case name");
            let reason = item["reason"]
                .as_str()
                .unwrap_or_else(|| panic!("invalid/{file}/{name}: no reason"));
            let value = item.get("value").expect("value");
            cases += 1;
            let key = format!("invalid/{file}");
            match (rt(value), known(&key, name)) {
                (Err(e), None) => assert!(e.starts_with("deserialise"), "{key}/{name}: {e}"),
                (Err(_), Some(finding)) => failures.push(format!(
                    "{key} / {name}: listed as known failure {finding} but is rejected: remove the marker"
                )),
                (Ok(_), None) => failures.push(format!("{key} / {name}: accepted, must be rejected ({reason})")),
                (Ok(_), Some(finding)) => {
                    eprintln!("KNOWN FAILURE {finding}: {key} / {name}: accepted ({reason})");
                }
            }
        }
    }
    assert!(cases >= 8, "suspiciously few invalid cases: {cases}");
    assert!(
        failures.is_empty(),
        "{} invalid cases accepted:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Every path (as a list of object keys / array indices) to an object inside `v`.
fn object_paths(v: &Value, here: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match v {
        Value::Object(m) => {
            out.push(here.clone());
            for (k, c) in m {
                here.push(k.clone());
                object_paths(c, here, out);
                here.pop();
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                here.push(i.to_string());
                object_paths(c, here, out);
                here.pop();
            }
        }
        _ => {}
    }
}

fn inject(v: &Value, path: &[String]) -> Value {
    let mut copy = v.clone();
    let mut cur = &mut copy;
    for p in path {
        cur = match cur {
            Value::Object(m) => m.get_mut(p).unwrap(),
            Value::Array(a) => a.get_mut(p.parse::<usize>().unwrap()).unwrap(),
            _ => unreachable!(),
        };
    }
    cur.as_object_mut()
        .unwrap()
        .insert("unknownFieldForTest".into(), Value::Bool(true));
    copy
}

/// Nested objects of requests that accept an unknown field: (case path fragment, finding).
const UNKNOWN_FIELD_KNOWN: &[(&str, &str)] = &[];

/// `commands.md` section 1 ("Unknown fields in requests are rejected") and errata 13
/// (README section 10: "also in the patch objects nested in them"). Derived from the valid
/// fixtures: for every request fixture case, an unknown field added at every object level
/// (top level and every nested object) must make deserialisation fail.
#[test]
fn requests_reject_unknown_fields_at_every_level() {
    let map: BTreeMap<&str, RoundTrip> = mapping().into_iter().collect();
    let mut accepted = Vec::new();
    let mut checked = 0usize;
    for file in json_files(&fixtures_dir()) {
        let stem = stem_of(&file);
        if !stem.ends_with("Request") {
            continue;
        }
        for item in load(&fixtures_dir().join(&file)) {
            let value = &item["value"];
            let mut paths = Vec::new();
            object_paths(value, &mut Vec::new(), &mut paths);
            for path in paths {
                checked += 1;
                if map[stem](&inject(value, &path)).is_ok() {
                    accepted.push(format!(
                        "{file} / {} at /{}",
                        item["name"].as_str().unwrap_or("?"),
                        path.join("/")
                    ));
                }
            }
        }
    }
    assert!(checked > 60, "suspiciously few checks: {checked}");
    let (expected, unexpected): (Vec<_>, Vec<_>) = accepted
        .iter()
        .partition(|a| UNKNOWN_FIELD_KNOWN.iter().any(|(k, _)| a.contains(k)));
    for e in &expected {
        eprintln!("KNOWN FAILURE: unknown field accepted: {e}");
    }
    assert!(
        unexpected.is_empty(),
        "unknown fields accepted:\n{}",
        unexpected
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// `commands.md` section 1: in a request, `field: T | null` is required with `null`
/// meaningful, so leaving it out must be rejected. Tri-state fields live only in `*Patch`
/// types (skipped). Derived from the valid fixtures: every `null` in a request case that is
/// not inside a patch is removed and the result must fail to deserialise.
#[test]
fn requests_require_their_nullable_fields() {
    let map: BTreeMap<&str, RoundTrip> = mapping().into_iter().collect();
    let mut accepted = Vec::new();
    let mut checked = 0usize;
    for file in json_files(&fixtures_dir()) {
        let stem = stem_of(&file);
        if !stem.ends_with("Request") {
            continue;
        }
        for item in load(&fixtures_dir().join(&file)) {
            let value = &item["value"];
            let mut nulls = Vec::new();
            null_paths(value, &mut Vec::new(), &mut nulls);
            for path in nulls {
                if path.iter().any(|p| p == "patch") {
                    continue;
                }
                checked += 1;
                let mut copy = value.clone();
                let mut cur = &mut copy;
                for p in &path[..path.len() - 1] {
                    cur = match cur {
                        Value::Object(m) => m.get_mut(p).unwrap(),
                        Value::Array(a) => a.get_mut(p.parse::<usize>().unwrap()).unwrap(),
                        _ => unreachable!(),
                    };
                }
                cur.as_object_mut().unwrap().remove(path.last().unwrap());
                if map[stem](&copy).is_ok() {
                    accepted.push(format!(
                        "{file} / {} without /{}",
                        item["name"].as_str().unwrap_or("?"),
                        path.join("/")
                    ));
                }
            }
        }
    }
    assert!(checked >= 3, "suspiciously few checks: {checked}");
    assert!(
        accepted.is_empty(),
        "required nullable request fields accepted when absent:\n{}",
        accepted.join("\n")
    );
}

fn null_paths(v: &Value, here: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match v {
        Value::Object(m) => {
            for (k, c) in m {
                here.push(k.clone());
                if c.is_null() {
                    out.push(here.clone());
                }
                null_paths(c, here, out);
                here.pop();
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                here.push(i.to_string());
                null_paths(c, here, out);
                here.pop();
            }
        }
        _ => {}
    }
}

#[test]
fn the_comparison_itself_detects_drift() {
    let a = serde_json::json!({"a": 1, "b": [1, 2], "c": {"d": null}});
    assert!(diff("$", &a, &a.clone()).is_none());
    assert!(diff("$", &a, &serde_json::json!({"a": 1, "b": [1, 2], "c": {}})).is_some());
    assert!(
        diff(
            "$",
            &a,
            &serde_json::json!({"a": 1, "b": [1, 3], "c": {"d": null}})
        )
        .is_some()
    );
    assert!(
        diff(
            "$",
            &a,
            &serde_json::json!({"a": 1, "b": [1, 2], "c": {"d": null}, "e": 1})
        )
        .is_some()
    );
    // 1 and 1.0 differ as JSON numbers: the fixtures keep every f64 non-integral for this reason.
    assert!(diff("$", &serde_json::json!(1), &serde_json::json!(1.0)).is_some());
}
