//! JSON round-trips against literal JSON written from the text of `commands.md` and
//! `events.md` (not from code output). Each test deserialises the literal, serialises it
//! back and compares the two JSON values.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fmt::Debug;
use switchyard_model::*;

/// Literal in, value out; the value serialises back to the same literal.
fn rt<T: Serialize + DeserializeOwned + Debug>(literal: Value) -> T {
    let value: T =
        serde_json::from_value(literal.clone()).unwrap_or_else(|e| panic!("{e}: {literal}"));
    assert_eq!(serde_json::to_value(&value).unwrap(), literal, "{value:?}");
    value
}

fn status_json() -> Value {
    json!({
        "state": "running", "since": 1700000000000i64, "toolInFlight": null,
        "stuckReason": null, "mode": "hooks", "lastSignalAt": 1700000001000i64,
        "stopRequestedBy": null, "exit": null, "backgroundTasks": 0
    })
}

fn summary_json() -> Value {
    json!({
        "id": "c1", "boardId": "b1",
        "title": "Fix the build", "color": "#aabbcc", "tagIds": ["t1", "t2"],
        "flagged": true, "flagMessage": "Check the logs", "favourite": true,
        "agent": "claudeCode", "model": "opus",
        "resolvedModel": {"id": "claude-opus-4", "displayName": "Opus 4"},
        "status": status_json(),
        "notices": [{"kind": "degradedMode"}],
        "remoteControl": {"requested": true, "active": false, "pending": "connect"},
        "sessionStartedAt": 1700000000500i64,
        "primaryPath": "/work/repo", "branchName": "sy/fix-the-build", "issue": null, "attachmentCount": 0, "noteCount": 2, "repositoryPaths": ["/work/repo", "/work/other"],
        "costUsd": 0.0105, "hasSession": true, "resumable": false, "restartable": false,
        "liveSeq": 12, "archivedAt": null, "createdAt": 1699999999000i64,
        "updatedAt": 1700000002000i64
    })
}

fn worktree_json() -> Value {
    json!({
        "id": "w1", "repoPath": "/work/repo", "path": "/data/worktrees/repo-abcd1234/fix",
        "branch": "switchyard/fix-abc123", "baseRef": "0123abcd", "createdByCardId": "c1",
        "createdAt": 1700000000000i64, "removedAt": null, "exists": true
    })
}

// ---- Error envelope ----------------------------------------------------------------------

#[test]
fn error_codes_are_the_contract_strings() {
    let all = [
        (ErrorCode::NotFound, "notFound"),
        (ErrorCode::InvalidArgument, "invalidArgument"),
        (ErrorCode::InvalidState, "invalidState"),
        (ErrorCode::ConfirmationRequired, "confirmationRequired"),
        (ErrorCode::SessionActive, "sessionActive"),
        (ErrorCode::SessionNotLive, "sessionNotLive"),
        (ErrorCode::NotResumable, "notResumable"),
        (ErrorCode::AgentUnavailable, "agentUnavailable"),
        (ErrorCode::SpawnFailed, "spawnFailed"),
        (ErrorCode::DirectoryNotFound, "directoryNotFound"),
        (ErrorCode::NotAGitRepository, "notAGitRepository"),
        (ErrorCode::GitFailed, "gitFailed"),
        (ErrorCode::BranchExists, "branchExists"),
        (ErrorCode::BranchNotFound, "branchNotFound"),
        (ErrorCode::WorktreePathOccupied, "worktreePathOccupied"),
        (ErrorCode::WorktreeInUse, "worktreeInUse"),
        (ErrorCode::PromptTooLong, "promptTooLong"),
        (ErrorCode::GithubUnavailable, "githubUnavailable"),
        (ErrorCode::GithubFailed, "githubFailed"),
        (ErrorCode::Storage, "storage"),
        (ErrorCode::Internal, "internal"),
    ];
    for (code, text) in all {
        let v: ErrorCode = rt(json!(text));
        assert_eq!(v, code);
    }
}

#[test]
fn error_details_variants() {
    rt::<ErrorDetails>(json!({"kind": "validation", "field": "title", "reason": "empty"}));
    rt::<ErrorDetails>(json!({
        "kind": "confirmation", "confirmation": "removeWorktree", "liveSessionCount": null,
        "cardIds": null, "changedFiles": 3, "worktreePath": "/w", "token": "ab12",
        "worktrees": null
    }));
    rt::<ErrorDetails>(json!({
        "kind": "confirmation", "confirmation": "quitWithLiveSessions", "liveSessionCount": 2,
        "cardIds": ["a", "b"], "changedFiles": null, "worktreePath": null, "token": null,
        "worktrees": null
    }));
    rt::<ErrorDetails>(json!({"kind": "git", "exitCode": 128, "stderrFirstLine": "fatal: x"}));
    rt::<ErrorDetails>(json!({"kind": "git", "exitCode": null, "stderrFirstLine": ""}));
    rt::<ErrorDetails>(json!({"kind": "limit", "limit": 30000, "actual": 31000}));
    rt::<ErrorDetails>(json!({
        "kind": "github", "problem": "notAuthenticated", "stderrFirstLine": "run gh auth login"
    }));
    rt::<ErrorDetails>(json!({"kind": "github", "problem": "ghNotFound", "stderrFirstLine": null}));
    for p in ["ghNotFound", "notAuthenticated", "notGitHub", "failed"] {
        rt::<GitHubProblem>(json!(p));
    }
    rt::<ErrorDetails>(json!({
        "kind": "confirmation", "confirmation": "removeDirtyWorktrees", "liveSessionCount": null,
        "cardIds": ["c2"], "changedFiles": 3, "worktreePath": null, "token": "ab12",
        "worktrees": [{
            "worktreeId": "w1", "cardId": "c1", "path": "/w", "branch": "b", "dirty": true,
            "changedFiles": 3
        }]
    }));
    let kinds = [
        "deleteCardWithSession",
        "removeWorktree",
        "removeDirtyWorktree",
        "removeWorktrees",
        "removeDirtyWorktrees",
        "quitWithLiveSessions",
    ];
    for k in kinds {
        rt::<ConfirmationKind>(json!(k));
    }
    let e: CoreError = rt(json!({"code": "branchNotFound", "message": "m", "details": null}));
    assert_eq!(e.code, ErrorCode::BranchNotFound);
}

// ---- Shared types ------------------------------------------------------------------------

#[test]
fn board_column_tag() {
    rt::<Board>(json!({
        "id": "b1", "name": "Main", "position": 2, "archivedAt": null,
        "createdAt": 1, "updatedAt": 2, "cardCount": 5, "claudeProfileId": null, "instructions": {"text": "", "source": null}, "ignoreGlobalInstructions": false, "iconText": null, "iconColor": null,
        "repositories": [{"id": "r1", "boardId": "b1", "position": 0, "path": "/work/repo",
            "displayName": null, "baseRef": "develop", "branchPrefix": "sy/", "primary": true}]
    }));
    rt::<Board>(json!({
        "id": "b1", "name": "Old", "position": 0, "archivedAt": 99,
        "createdAt": 1, "updatedAt": 2, "cardCount": 0, "repositories": [], "claudeProfileId": "builtin:default", "instructions": {"text": "", "source": null}, "ignoreGlobalInstructions": false, "iconText": "Sy", "iconColor": "#1f6feb"
    }));
    rt::<Tag>(json!({"id": "t1", "name": "bug", "color": "#ff0000"}));
}

#[test]
fn card_summary_and_board_view() {
    let card: CardSummary = rt(summary_json());
    assert_eq!(card.status.state, SessionState::Running);
    rt::<BoardView>(json!({
        "seq": 41,
        "board": {"id": "b1", "name": "Main", "position": 0, "archivedAt": null,
                  "createdAt": 1, "updatedAt": 2, "cardCount": 1, "repositories": [], "claudeProfileId": null, "instructions": {"text": "", "source": null}, "ignoreGlobalInstructions": false, "iconText": null, "iconColor": null},
        "cards": [summary_json()]
    }));
}

#[test]
fn card_detail_is_the_summary_plus_its_own_fields_at_one_level() {
    let mut literal = summary_json();
    let extra = json!({
        "draftPrompt": "Make the tests pass", "permissionMode": "acceptEdits",
        "genericCommand": null,
        "directories": [{
            "id": "d1", "role": "primary", "position": 0, "path": "/work/repo",
            "mode": "newWorktree", "branchName": "switchyard/x", "baseRef": null,
            "worktree": worktree_json(), "effectivePath": "/data/worktrees/repo-abcd1234/fix",
            "boardRepositoryId": "r1"
        }, {
            "id": "d2", "role": "additional", "position": 0, "path": "/work/other",
            "mode": "inPlace", "branchName": null, "baseRef": null,
            "worktree": null, "effectivePath": "/work/other", "boardRepositoryId": null
        }],
        "usesBoardRepositories": true,
        "attachments": [{"id": "a1", "name": "shot.png", "path": "/data/attachments/c1/shot.png",
            "sizeBytes": 10, "kind": "image", "warning": null, "createdAt": 1_700_000_000_100_i64}],
        "claudeConfigDir": null
    });
    literal
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let detail: CardDetail = rt(literal);
    // Deref reaches the summary's fields.
    assert_eq!(detail.title, "Fix the build");
    assert_eq!(detail.directories.len(), 2);
    assert_eq!(detail.directories[0].mode, DirectoryMode::NewWorktree);
}

#[test]
fn card_directory_input_omits_absent_optionals_and_rejects_unknown_fields() {
    let d: CardDirectoryInput = rt(json!({"role": "primary", "path": "/p", "mode": "inPlace"}));
    assert_eq!(d.branch_name, None);
    rt::<CardDirectoryInput>(json!({
        "role": "additional", "path": "/p", "mode": "newWorktree", "branchName": "b", "baseRef": "main"
    }));
    assert!(
        serde_json::from_value::<CardDirectoryInput>(
            json!({"role": "primary", "path": "/p", "mode": "inPlace", "x": 1})
        )
        .is_err()
    );
}

#[test]
fn worktree_info_and_status() {
    rt::<WorktreeInfo>(worktree_json());
    rt::<WorktreeStatus>(json!({
        "worktreeId": "w1", "exists": true, "dirty": false, "changedFiles": 0, "branch": null
    }));
}

#[test]
fn tokens_cost_and_metadata() {
    rt::<TokenCounts>(json!({
        "input": 1, "output": 2, "cacheRead": 3, "cacheCreation": 4, "thinking": null,
        "source": "costStatePlusTranscript"
    }));
    for source in ["costState", "transcript", "costStatePlusTranscript"] {
        let v = json!({"input": 0, "output": 0, "cacheRead": 0, "cacheCreation": 0,
                       "thinking": 7, "source": source});
        rt::<TokenCounts>(v);
    }
    // The field is named `final` on the wire.
    let cost: CostEstimate = rt(json!({
        "usd": 0.5, "source": "statusLine", "final": false, "incomplete": true
    }));
    assert!(!cost.is_final && cost.incomplete);
    rt::<CostEstimate>(
        json!({"usd": 1.25, "source": "costState", "final": true, "incomplete": false}),
    );
    rt::<SessionMetadata>(json!({
        "cardId": "c1", "sessionId": "s1",
        "model": {"id": "m", "displayName": null},
        "startedAt": 5, "activeDurationMs": 1000,
        "cost": {"usd": 0.5, "source": "statusLine", "final": false, "incomplete": false},
        "tokens": null,
        "context": {"windowSize": 200000, "usedPercentage": 12.5},
        "rateLimits": {"fiveHourUsedPercentage": 1.5, "sevenDayUsedPercentage": null},
        "cliVersion": "2.1.326", "observedPermissionMode": "default", "updatedAt": 9
    }));
}

#[test]
fn session_and_launch_records() {
    rt::<SessionRecord>(json!({
        "id": "s1", "cardId": "c1", "agent": "claudeCode", "cliSessionId": "u-u-i-d",
        "cliSessionConfirmedBy": "statusLine", "createdAt": 1, "endedAt": 9,
        "claudeConfigDir": "/p/work",
        "launches": [{
            "id": "l1", "kind": "fresh", "spawnedAt": 1, "sessionStartAt": 2, "exitedAt": 9,
            "exit": {"code": 0, "signal": null, "stopRequestedBy": null,
                     "sessionEndReason": "prompt_input_exit", "reachedSessionStart": true, "at": 9},
            "degraded": false, "cliVersion": "2.1.326", "instructions": null
        }, {
            "id": "l2", "kind": "resume", "spawnedAt": 10, "sessionStartAt": null, "exitedAt": null,
            "exit": null, "degraded": true, "cliVersion": null, "instructions": null
        }]
    }));
    for kind in ["sessionStart", "hook", "statusLine", "transcript"] {
        rt::<EvidenceKind>(json!(kind));
    }
    rt::<SessionRecord>(json!({
        "id": "s2", "cardId": "c1", "agent": "generic", "cliSessionId": null,
        "cliSessionConfirmedBy": null, "createdAt": 1, "endedAt": null, "claudeConfigDir": null, "launches": []
    }));
}

#[test]
fn card_filter_and_views() {
    let empty: CardFilter = rt(json!({}));
    assert_eq!(empty, CardFilter::default());
    rt::<CardFilter>(json!({
        "text": "fix", "tagIds": ["t1"], "tagMode": "all",
        "states": ["running", "needsPermission"], "models": ["opus"],
        "repositories": ["/r"], "boardIds": ["b1"], "endedWithinMs": 86400000,
        "flagged": true, "includeArchived": true
    }));
    assert!(serde_json::from_value::<CardFilter>(json!({"nope": 1})).is_err());
    rt::<View>(json!({
        "id": "builtin:needsMe", "name": "Needs me",
        "filter": {"states": ["needsPermission", "waitingForMe", "stuck", "failed"]},
        "position": 0, "count": 2, "highlight": true
    }));
    rt::<View>(json!({
        "id": "builtin:flagged", "name": "Flagged", "filter": {"flagged": true},
        "position": 5, "count": 0, "highlight": false
    }));
    // The removed fields are not part of a view any more.
    assert!(
        serde_json::from_value::<View>(json!({
            "id": "v1", "name": "Mine", "builtIn": false, "filter": {},
            "display": "boardByState", "position": 3, "count": 0, "highlight": false
        }))
        .is_ok_and(|v| serde_json::to_value(v).unwrap().get("display").is_none())
    );
}

#[test]
fn agents_and_capabilities() {
    rt::<AgentInfo>(json!({
        "kind": "claudeCode", "displayName": "Claude Code", "available": true,
        "programPath": "/usr/local/bin/claude", "version": "2.1.326", "versionTested": true,
        "testedRange": "2.1.273 \u{2013} 2.1.326",
        "capabilities": {"hooks": true, "resume": true, "modelSelection": true,
                         "permissionModes": true, "additionalDirs": true,
                         "initialPrompt": true, "cost": true, "transcript": true,
                         "attachments": true, "remoteControl": true}
    }));
}

#[test]
fn settings_and_patch_wire_forms() {
    rt::<Settings>(json!({
        "stuckSilenceMinutes": 5, "toolTimeoutMinutes": 15, "toolFailureThreshold": 5,
        "startupNoticeSeconds": 10, "degradedAfterSeconds": 60,
        "notifications": {"needsPermission": true, "waitingForMe": true, "stuck": false,
                          "failed": true, "answerPrompt": true},
        "defaultAgent": "claudeCode", "defaultModel": null, "defaultPermissionMode": "plan",
        "claudePath": null, "defaultClaudeProfileId": "builtin:default", "terminalApp": "iTerm", "keepAwake": true, "defaultRemoteControl": false, "instructions": {"text": "Be kind.", "source": {"url": "file:///r", "ref": null, "path": ""}},
        "cardDetail": "reduced", "panelCollapsed": true, "viewSpaceFilter": ["b1", "b2"]
    }));
    // Empty patch: every field unchanged.
    let empty: SettingsPatch = rt(json!({}));
    assert_eq!(empty, SettingsPatch::default());
    // `null` clears, a value sets, absence leaves alone.
    let p: SettingsPatch = rt(json!({
        "defaultModel": null, "defaultPermissionMode": "dontAsk", "stuckSilenceMinutes": 9,
        "notifications": {"stuck": false}
    }));
    assert_eq!(p.default_model, Some(None));
    assert_eq!(
        p.default_permission_mode,
        Some(Some(PermissionMode::DontAsk))
    );
    assert_eq!(p.claude_path, None);
    assert_eq!(p.notifications.unwrap().stuck, Some(false));
    rt::<SettingsPatch>(json!({"claudePath": "/x/claude"}));
    rt::<SettingsPatch>(json!({"terminalApp": null}));
    rt::<SettingsPatch>(json!({"keepAwake": true}));
    rt::<SettingsPatch>(json!({
        "cardDetail": "reduced", "panelCollapsed": true, "viewSpaceFilter": []
    }));
    assert!(serde_json::from_value::<SettingsPatch>(json!({"cardDetail": "tiny"})).is_err());
    // A null switch in the notifications patch is treated as absent.
    let n: NotificationSwitchesPatch = serde_json::from_value(json!({"stuck": null})).unwrap();
    assert_eq!(n, NotificationSwitchesPatch::default());
    // The notification switches have every kind present and nothing else.
    assert!(serde_json::from_value::<NotificationSwitches>(json!({"stuck": true})).is_err());
    assert!(serde_json::from_value::<SettingsPatch>(json!({"unknown": 1})).is_err());
}

#[test]
fn totals_scopes_snapshot_and_small_results() {
    rt::<CostTotal>(json!({"usd": 3.5, "cardCount": 4, "cardsWithCost": 2, "incomplete": true}));
    let s: CostScope = rt(json!({"kind": "board", "boardId": "b1"}));
    assert_eq!(
        s,
        CostScope::Board {
            board_id: "b1".into()
        }
    );
    rt::<CostScope>(json!({"kind": "view", "viewId": "builtin:working"}));
    rt::<CostScope>(json!({"kind": "view", "viewId": "builtin:working", "boardIds": ["b1"]}));
    rt::<AppSnapshot>(json!({
        "seq": 7, "boards": [], "views": [], "tags": [],
        "settings": {
            "stuckSilenceMinutes": 5, "toolTimeoutMinutes": 15, "toolFailureThreshold": 5,
            "startupNoticeSeconds": 10, "degradedAfterSeconds": 60,
            "notifications": {"needsPermission": true, "waitingForMe": true, "stuck": true,
                              "failed": true, "answerPrompt": true},
            "defaultAgent": "generic", "defaultModel": "haiku", "defaultPermissionMode": null,
            "claudePath": "/c", "defaultClaudeProfileId": "p1", "terminalApp": null, "keepAwake": false, "defaultRemoteControl": false, "instructions": {"text": "", "source": null},
            "cardDetail": "full", "panelCollapsed": false, "viewSpaceFilter": []
        },
        "claudeProfiles": [{"id": "p1", "name": "Work", "configDir": "/p/work", "createdAt": 1, "updatedAt": 2}],
        "agents": [], "startupCard": null, "startupDialog": null, "keepAwakeSessions": 0
    }));
    rt::<AppSnapshot>(json!({
        "seq": 7, "boards": [], "views": [], "tags": [],
        "settings": {
            "stuckSilenceMinutes": 5, "toolTimeoutMinutes": 15, "toolFailureThreshold": 5,
            "startupNoticeSeconds": 10, "degradedAfterSeconds": 60,
            "notifications": {"needsPermission": true, "waitingForMe": true, "stuck": true,
                              "failed": true, "answerPrompt": true},
            "defaultAgent": "generic", "defaultModel": "haiku", "defaultPermissionMode": null,
            "claudePath": "/c", "defaultClaudeProfileId": "builtin:default", "terminalApp": null, "keepAwake": false, "defaultRemoteControl": false, "instructions": {"text": "", "source": null},
            "cardDetail": "full", "panelCollapsed": false, "viewSpaceFilter": []
        },
        "claudeProfiles": [],
        "agents": [], "startupCard": "c1",
        "startupDialog": {"kind": "instructionsPreview", "boardId": "b1"}, "keepAwakeSessions": 2
    }));
    rt::<SessionStartResult>(json!({
        "sessionId": "s1", "launchId": "l1",
        "status": {"state": "starting", "since": 1, "toolInFlight": null, "stuckReason": null,
                   "mode": "hooks", "lastSignalAt": null, "stopRequestedBy": null, "exit": null,
                   "backgroundTasks": 0},
        "warnings": [{"kind": "sharedWorkingDirectory", "path": "/p", "otherCardIds": ["c2"]},
                     {"kind": "cliVersionUntested", "found": "2.2.0", "testedRange": "a - b"}]
    }));
    rt::<TerminalAttachResult>(json!({"attachmentId": "a1", "launchId": "l1"}));
    rt::<DirectoryInfo>(json!({
        "path": "/p", "exists": true, "isDirectory": true, "gitRoot": "/p",
        "currentBranch": "main", "isWorktree": false
    }));
    rt::<WorktreeRemoveConfirmation>(json!({"kind": "removeDirtyWorktree", "token": "ff00"}));
    assert!(
        serde_json::from_value::<WorktreeRemoveConfirmation>(
            json!({"kind": "removeWorktree", "token": "t", "x": 1})
        )
        .is_err()
    );
    // A confirmation token never shows in Debug output.
    let c = WorktreeRemoveConfirmation {
        kind: WorktreeConfirmationKind::RemoveWorktree,
        token: "SECRET-TOKEN".into(),
    };
    assert!(!format!("{c:?}").contains("SECRET"));
}

// ---- Events ------------------------------------------------------------------------------

#[test]
fn event_payloads() {
    rt::<CardStatusEvent>(json!({
        "seq": 3, "cardId": "c1", "sessionId": "s1", "launchId": "l1",
        "previousState": "starting", "status": status_json(),
        "cause": {"event": "sessionStarted", "source": "hook"}, "at": 1700000000000i64
    }));
    rt::<CardNoticesEvent>(json!({
        "seq": 4, "cardId": "c1",
        "notices": [{"kind": "answerPromptInTerminal"},
                    {"kind": "permissionDenied", "toolName": "Bash", "reason": null, "at": 5},
                    {"kind": "turnError", "error": "rate_limit", "at": 6},
                    {"kind": "transcriptUnavailable"},
                    {"kind": "remoteControlInactive"}],
        "at": 7
    }));
    rt::<SessionMetadataEvent>(json!({
        "seq": 5,
        "metadata": {"cardId": "c1", "sessionId": "s1", "model": null, "startedAt": null,
                     "activeDurationMs": 0, "cost": null, "tokens": null, "context": null,
                     "rateLimits": null, "cliVersion": null, "observedPermissionMode": null,
                     "updatedAt": 1}
    }));
    rt::<SessionExitedEvent>(json!({
        "seq": 6, "cardId": "c1", "sessionId": "s1", "launchId": "l1", "outcome": "failed",
        "exit": {"code": null, "signal": 9, "stopRequestedBy": "user", "sessionEndReason": null, "reachedSessionStart": true, "at": 8},
        "resumable": true, "restartable": false
    }));
    rt::<NotificationEvent>(json!({
        "seq": 7, "cardId": "c1", "kind": "needsPermission", "title": "T",
        "body": "Needs permission", "shownBySystem": false, "at": 9
    }));
    rt::<KeepAwakeEvent>(json!({"seq": 51, "sessions": 2}));
    rt::<FocusCardEvent>(json!({
        "seq": 8, "cardId": "c1", "reason": "notificationActivated", "at": 10
    }));
    rt::<DataChangedEvent>(json!({
        "seq": 9,
        "changes": [{"entity": "card", "ids": ["c1"], "op": "upsert"},
                    {"entity": "worktree", "ids": [], "op": "delete"},
                    {"entity": "claudeProfile", "ids": ["p1"], "op": "upsert"},
                    {"entity": "flagMessages", "ids": [], "op": "upsert"}]
    }));
    rt::<QuitRequestedEvent>(json!({
        "seq": 10, "liveSessionCount": 2, "cardIds": ["a", "b"], "busyShellCardIds": ["b"]
    }));
    let info = json!({"cardId": "a", "cwd": "/w", "program": "zsh", "startedAt": 5});
    rt::<ShellEvent>(json!({"seq": 11, "cardId": "a", "shell": info}));
    rt::<ShellEvent>(json!({"seq": 12, "cardId": "a", "shell": null}));
}

#[test]
fn shell_requests_and_results() {
    let info = json!({"cardId": "a", "cwd": "/w", "program": "zsh", "startedAt": 5});
    rt::<ShellInfo>(info);
    rt::<ShellAttachResult>(json!({"attachmentId": "x"}));
    rt::<ShellOpenRequest>(json!({"cardId": "a", "cols": 100, "rows": 12}));
    rt::<ShellAttachRequest>(json!({"cardId": "a", "cols": 100, "rows": 12}));
    rt::<ShellDetachRequest>(json!({"attachmentId": "x"}));
    rt::<ShellAckRequest>(json!({"attachmentId": "x", "seq": 3}));
    rt::<ShellWriteRequest>(json!({"cardId": "a", "data": "bHMK"}));
    rt::<ShellResizeRequest>(json!({"cardId": "a", "cols": 80, "rows": 24}));
    rt::<ShellCloseRequest>(json!({"cardId": "a", "confirmed": true}));
    // Sizes are `u16`: a negative or oversized one does not deserialise.
    for bad in [-1, 65_536] {
        assert!(
            serde_json::from_value::<ShellOpenRequest>(
                json!({"cardId": "a", "cols": bad, "rows": 1})
            )
            .is_err()
        );
    }
    assert!(
        serde_json::from_value::<ShellCloseRequest>(
            json!({"cardId": "a", "confirmed": true, "x": 1})
        )
        .is_err()
    );
    // The input never shows in `Debug`.
    let write = ShellWriteRequest {
        card_id: "a".into(),
        data: "c2VjcmV0".into(),
    };
    assert!(!format!("{write:?}").contains("c2Vj"));
    assert_eq!(
        serde_json::to_value(ConfirmationKind::CloseBusyShell).unwrap(),
        json!("closeBusyShell")
    );
}

#[test]
fn terminal_frames() {
    rt::<TerminalFrame>(
        json!({"kind": "snapshot", "seq": 1, "cols": 80, "rows": 24, "data": "AAEC"}),
    );
    rt::<TerminalFrame>(json!({"kind": "output", "seq": 2, "data": "aGk="}));
    rt::<TerminalFrame>(json!({"kind": "resized", "seq": 3, "cols": 100, "rows": 30}));
    rt::<TerminalFrame>(json!({
        "kind": "exited", "seq": 4,
        "exit": {"code": 0, "signal": null, "stopRequestedBy": null, "sessionEndReason": null, "reachedSessionStart": true, "at": 1}
    }));
    for reason in ["replaced", "requested", "sessionGone"] {
        rt::<TerminalFrame>(json!({"kind": "detached", "seq": 5, "reason": reason}));
    }
}

// ---- Requests ----------------------------------------------------------------------------

/// Round-trips the literal, then proves an unknown field is refused.
fn request<T: Serialize + DeserializeOwned + Debug>(literal: Value) -> T {
    let value = rt::<T>(literal.clone());
    let mut with_extra = literal;
    with_extra
        .as_object_mut()
        .expect("request literals are objects")
        .insert("unexpected".into(), json!(1));
    assert!(
        serde_json::from_value::<T>(with_extra).is_err(),
        "{} accepted an unknown field",
        std::any::type_name::<T>()
    );
    value
}

#[test]
fn every_request_round_trips_and_rejects_unknown_fields() {
    request::<AppQuitRequest>(json!({"confirmed": true}));
    request::<DialogPickDirectoryRequest>(json!({}));
    request::<DialogPickDirectoryRequest>(json!({"title": "Pick"}));
    request::<BoardsListRequest>(json!({}));
    request::<BoardsListRequest>(json!({"includeArchived": true}));
    request::<BoardGetRequest>(json!({"boardId": "b"}));
    request::<BoardCreateRequest>(json!({"name": "n"}));
    request::<BoardRenameRequest>(json!({"boardId": "b", "name": "n"}));
    request::<BoardReorderRequest>(json!({"boardId": "b", "toIndex": 2}));
    request::<BoardArchiveRequest>(json!({"boardId": "b"}));
    request::<BoardUnarchiveRequest>(json!({"boardId": "b"}));

    request::<CardGetRequest>(json!({"cardId": "c"}));
    request::<CardCreateRequest>(json!({
        "boardId": "b", "title": "t", "model": null, "permissionMode": null
    }));
    request::<CardCreateRequest>(json!({
        "boardId": "b", "title": "t", "model": "opus", "permissionMode": "plan",
        "draftPrompt": "p", "agent": "generic", "genericCommand": ["sh", "-c", "x"],
        "color": "#112233", "tagIds": ["t"],
        "directories": [{"role": "primary", "path": "/p", "mode": "inPlace"}]
    }));
    request::<CardUpdateRequest>(json!({"cardId": "c", "patch": {"title": "t"}}));
    request::<CardSetDirectoriesRequest>(json!({
        "cardId": "c", "directories": [{"role": "primary", "path": "/p", "mode": "inPlace"}]
    }));
    request::<CardMoveRequest>(json!({"cardId": "c", "toBoardId": "b"}));
    request::<CardArchiveRequest>(json!({"cardId": "c"}));
    request::<CardsArchiveRequest>(json!({"cardIds": ["c", "d"]}));
    request::<CardSetFlagRequest>(json!({"cardId": "c", "flagged": true}));
    request::<CardSetFlagRequest>(json!({"cardId": "c", "flagged": true, "message": "m"}));
    request::<FlagMessageRemoveRequest>(json!({"message": "m"}));
    // `message: null` is accepted and means no message.
    let flag: CardSetFlagRequest =
        serde_json::from_value(json!({"cardId": "c", "flagged": false, "message": null})).unwrap();
    assert_eq!(flag.message, None);
    request::<GithubRepositoriesListRequest>(json!({"boardId": "b"}));
    request::<GithubLabelsListRequest>(json!({"repositoryId": "r"}));
    request::<GithubMilestonesListRequest>(json!({"repositoryId": "r"}));
    request::<GithubIssuesListRequest>(json!({"repositoryId": "r"}));
    request::<GithubIssuesListRequest>(json!({"repositoryId": "r", "milestone": 3}));
    request::<GithubIssuesListRequest>(json!({"repositoryId": "r", "noMilestone": true}));
    request::<GithubIssuesListRequest>(json!({
        "repositoryId": "r", "labels": ["bug"], "search": "login", "limit": 200
    }));
    request::<IssuesImportOptionsRequest>(json!({"boardId": "b"}));
    request::<CardIssueOpenRequest>(json!({"cardId": "c"}));
    request::<DialogPickFilesRequest>(json!({}));
    request::<UrlOpenRequest>(json!({"url": "https://example.com"}));
    request::<CardAttachmentsAddRequest>(json!({"cardId": "c", "files": [
        {"kind": "path", "path": "/a/b.png"}, {"kind": "bytes", "name": "p.png", "data": "AA=="}]}));
    request::<CardAttachmentRemoveRequest>(json!({"cardId": "c", "attachmentId": "a"}));
    request::<CardAttachmentPreviewRequest>(json!({"cardId": "c", "attachmentId": "a"}));
    request::<IssuesImportRequest>(json!({
        "boardId": "b", "repositoryId": "r", "repo": "o/r",
        "issues": [{"number": 14, "title": "T", "url": "https://github.com/o/r/issues/14"}],
        "template": "Work on issue #{{number}}: {{title}}"
    }));
    request::<CardUnarchiveRequest>(json!({"cardId": "c"}));
    request::<CardDeleteRequest>(json!({"cardId": "c", "confirmed": false}));
    request::<CardSetTagsRequest>(json!({"cardId": "c", "tagIds": []}));
    request::<CardSetColorRequest>(json!({"cardId": "c", "color": null}));
    request::<CardSetColorRequest>(json!({"cardId": "c", "color": "#ffffff"}));
    request::<CardsSearchRequest>(json!({"filter": {"text": "x"}}));

    request::<TagCreateRequest>(json!({"name": "n", "color": "#000000"}));
    request::<TagUpdateRequest>(json!({"tagId": "t"}));
    request::<TagUpdateRequest>(json!({"tagId": "t", "name": "n", "color": "#000001"}));
    request::<TagDeleteRequest>(json!({"tagId": "t"}));

    request::<ViewCardsRequest>(json!({"viewId": "builtin:needsMe"}));
    request::<ViewCardsRequest>(json!({"viewId": "builtin:needsMe", "boardIds": ["b1"]}));

    request::<SessionStartRequest>(json!({"cardId": "c", "cols": 120, "rows": 40}));
    request::<SessionResumeRequest>(json!({"cardId": "c", "cols": 120, "rows": 40}));
    request::<SessionResumeRequest>(
        json!({"cardId": "c", "cols": 1, "rows": 1, "prompt": "go on"}),
    );
    request::<SessionStopRequest>(json!({"cardId": "c"}));
    request::<SessionWriteRequest>(json!({"cardId": "c", "data": "aGk="}));
    request::<SessionResizeRequest>(json!({"cardId": "c", "cols": 100, "rows": 30}));
    request::<SessionMetadataRequest>(json!({"cardId": "c"}));
    request::<SessionHistoryRequest>(json!({"cardId": "c"}));

    request::<TerminalAttachRequest>(json!({"cardId": "c", "cols": 80, "rows": 24}));
    request::<TerminalDetachRequest>(json!({"attachmentId": "a"}));
    request::<TerminalAckRequest>(json!({"attachmentId": "a", "seq": 4}));

    request::<DirectoryInspectRequest>(json!({"path": "/p"}));
    request::<WorktreeListRequest>(json!({}));
    request::<WorktreeListRequest>(json!({
        "repoPath": "/r", "cardId": "c", "includeRemoved": true
    }));
    request::<WorktreeStatusRequest>(json!({"worktreeId": "w"}));
    request::<WorktreeCreateRequest>(json!({"cardId": "c", "directoryId": "d"}));
    request::<WorktreeCreateRequest>(json!({
        "cardId": "c", "directoryId": "d", "recreateBranch": true
    }));
    request::<WorktreeRemoveRequest>(json!({"worktreeId": "w"}));
    request::<WorktreeRemoveRequest>(json!({
        "worktreeId": "w", "confirmation": {"kind": "removeWorktree", "token": "t"}
    }));

    request::<CostsTotalsRequest>(json!({"scope": {"kind": "board", "boardId": "b"}}));
    request::<SettingsUpdateRequest>(json!({"patch": {"toolTimeoutMinutes": 30}}));
}

#[test]
fn card_patch_is_tri_state() {
    let empty: CardPatch = rt(json!({}));
    assert_eq!(empty, CardPatch::default());

    let p: CardPatch = rt(json!({
        "title": "t", "model": null, "permissionMode": "auto", "genericCommand": null
    }));
    assert_eq!(p.model, Some(None));
    assert_eq!(p.permission_mode, Some(Some(PermissionMode::Auto)));
    assert_eq!(p.generic_command, Some(None));
    assert_eq!(p.title.as_deref(), Some("t"));
    assert_eq!(p.draft_prompt, None);
    assert_eq!(p.agent, None);

    let set: CardPatch = rt(json!({"genericCommand": ["a", "b"], "model": "opus"}));
    assert_eq!(
        set.generic_command,
        Some(Some(vec!["a".into(), "b".into()]))
    );
    assert_eq!(set.model, Some(Some("opus".into())));
    rt::<CardPatch>(json!({"draftPrompt": "", "agent": "generic"}));
    assert!(serde_json::from_value::<CardPatch>(json!({"colour": "x"})).is_err());
}

#[test]
fn required_nullable_request_fields_must_be_present() {
    // `model` and `permissionMode` are `T | null` (required) in CardCreateRequest.
    assert!(
        serde_json::from_value::<CardCreateRequest>(json!({
            "boardId": "b", "title": "t", "permissionMode": null
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CardCreateRequest>(json!({
            "boardId": "b", "title": "t", "model": null
        }))
        .is_err()
    );
    // And `color` in CardSetColorRequest.
    assert!(serde_json::from_value::<CardSetColorRequest>(json!({"cardId": "c"})).is_err());
}

#[test]
fn requests_with_prompt_or_terminal_text_never_print_it() {
    let create = CardCreateRequest {
        board_id: "b".into(),
        title: "TITLE-TEXT".into(),
        model: None,
        permission_mode: None,
        draft_prompt: Some("PROMPT-TEXT".into()),
        agent: None,
        generic_command: None,
        color: None,
        tag_ids: None,
        directories: None,
        repository_ids: None,
        remote_control: None,
    };
    let patch = CardPatch {
        title: Some("TITLE-TEXT".into()),
        draft_prompt: Some("PROMPT-TEXT".into()),
        ..Default::default()
    };
    let resume = SessionResumeRequest {
        card_id: "c".into(),
        cols: 80,
        rows: 24,
        prompt: Some("PROMPT-TEXT".into()),
    };
    let write = SessionWriteRequest {
        card_id: "c".into(),
        data: "KEYSTROKES".into(),
    };
    for text in [
        format!("{create:?}"),
        format!("{patch:?}"),
        format!("{resume:?}"),
        format!("{write:?}"),
    ] {
        assert!(
            !text.contains("PROMPT-TEXT")
                && !text.contains("KEYSTROKES")
                && !text.contains("TITLE-TEXT"),
            "{text}"
        );
    }
}

#[test]
fn indices_and_sizes_must_be_non_negative_integers() {
    assert!(
        serde_json::from_value::<BoardReorderRequest>(json!({"boardId": "b", "toIndex": -1}))
            .is_err()
    );
    assert!(
        serde_json::from_value::<SessionResizeRequest>(
            json!({"cardId": "c", "cols": 1.5, "rows": 2})
        )
        .is_err()
    );
}

#[test]
fn debug_output_never_shows_prompts_or_terminal_content() {
    let marker = format!("MARK-{}", std::process::id());
    let mut literal = summary_json();
    literal.as_object_mut().unwrap().extend(
        json!({
            "draftPrompt": marker, "permissionMode": null,
            "genericCommand": [marker], "directories": [], "usesBoardRepositories": false, "attachments": [], "claudeConfigDir": null
        })
        .as_object()
        .unwrap()
        .clone(),
    );
    let detail: CardDetail = serde_json::from_value(literal).unwrap();
    let text = format!("{detail:?}");
    assert!(!text.contains(&marker), "{text}");
    assert!(text.contains("c1"), "ids stay: {text}");

    let add: CardAttachmentsAddRequest = serde_json::from_value(json!({"cardId": "c1", "files": [
        {"kind": "bytes", "name": marker, "data": marker}, {"kind": "path", "path": marker}]}))
    .unwrap();
    let text = format!("{add:?}");
    assert!(!text.contains(&marker), "{text}");

    let frames: Vec<TerminalFrame> = vec![
        serde_json::from_value(
            json!({"kind": "snapshot", "seq": 1, "cols": 80, "rows": 24, "data": marker}),
        )
        .unwrap(),
        serde_json::from_value(json!({"kind": "output", "seq": 2, "data": marker})).unwrap(),
    ];
    for frame in frames {
        let text = format!("{frame:?}");
        assert!(!text.contains(&marker), "{text}");
    }
}

#[test]
fn board_repository_types() {
    let patch: BoardRepositoryPatch = rt(json!({"displayName": null, "baseRef": "x"}));
    assert_eq!(patch.display_name, Some(None));
    assert_eq!(patch.base_ref, Some(Some("x".into())));
    assert_eq!(patch.branch_prefix, None);
    // The prefix is never null.
    assert!(serde_json::from_value::<BoardRepositoryPatch>(json!({"branchPrefix": null})).is_err());
    rt::<BoardRepositoryInput>(json!({"path": "/p", "primary": true, "branchPrefix": ""}));
    rt::<BoardRepositorySetPrimaryRequest>(json!({"boardId": "b", "repositoryId": null}));
    assert!(
        serde_json::from_value::<BoardRepositorySetPrimaryRequest>(json!({"boardId": "b"}))
            .is_err()
    );
    rt::<BoardCreateRequest>(json!({"name": "n", "repositories": [{"path": "/p"}]}));
    rt::<CardSetRepositoriesRequest>(json!({"cardId": "c", "repositoryIds": ["r1"]}));
    assert!(
        serde_json::from_value::<CardSetRepositoriesRequest>(
            json!({"cardId": "c", "repositoryIds": [], "x": 1})
        )
        .is_err()
    );
}

// ---- 4.12 GitHub issues imported as cards ------------------------------------------------

#[test]
fn github_issue_types() {
    let mut summary = summary_json();
    summary["issue"] =
        json!({"repo": "o/r", "number": 14, "url": "https://github.com/o/r/issues/14"});
    let card: CardSummary = rt(summary.clone());
    assert_eq!(card.issue.as_ref().map(|i| i.number), Some(14));
    rt::<GitHubRepository>(json!({"repositoryId": "r", "repo": "o/r", "problem": null}));
    rt::<GitHubRepository>(json!({"repositoryId": "r", "repo": null, "problem": "notGitHub"}));
    rt::<GitHubIssuePage>(json!({
        "repo": "o/r", "hasMore": true, "issues": [{
            "number": 1, "title": "T", "url": "https://github.com/o/r/issues/1",
            "labels": ["bug"], "milestone": "0.3", "createdAt": 1700000000000i64,
            "onBoard": false
        }]
    }));
    rt::<GitHubMilestone>(json!({"number": 3, "title": "0.3"}));
    rt::<IssuesImportOptions>(json!({"templates": ["A"]}));
    rt::<IssuesImportResult>(json!({"cards": [summary], "skipped": [2, 3]}));
    // The issue body is not part of an import.
    assert!(
        serde_json::from_value::<IssueToImport>(json!({
            "number": 1, "title": "T", "url": "u", "body": "b"
        }))
        .is_err()
    );
    // The template and the titles stay out of `Debug`.
    let req: IssuesImportRequest = serde_json::from_value(json!({
        "boardId": "b", "repositoryId": "r", "repo": "o/r",
        "issues": [{"number": 1, "title": "secret title", "url": "u"}],
        "template": "secret template"
    }))
    .unwrap();
    let debug = format!("{req:?}");
    assert!(!debug.contains("secret"), "{debug}");
}

#[test]
fn claude_profiles_wire_forms() {
    rt::<ClaudeProfile>(json!({
        "id": "p1", "name": "Work", "configDir": "/p/work", "createdAt": 1, "updatedAt": 2
    }));
    let empty: ClaudeProfilePatch = rt(json!({}));
    assert_eq!(empty, ClaudeProfilePatch::default());
    rt::<ClaudeProfilePatch>(json!({"name": "x", "configDir": "/y"}));
    assert!(serde_json::from_value::<ClaudeProfilePatch>(json!({"bogus": 1})).is_err());
    rt::<ClaudeProfileCreateRequest>(json!({"name": "x", "configDir": "~/y"}));
    rt::<ClaudeProfileUpdateRequest>(json!({"profileId": "p1", "patch": {"name": "x"}}));
    rt::<ClaudeProfileDeleteRequest>(json!({"profileId": "p1"}));
    rt::<BoardSetClaudeProfileRequest>(json!({"boardId": "b1", "profileId": null}));
    rt::<BoardSetIconRequest>(json!({"boardId": "b1", "text": "Sy", "color": "#1f6feb"}));
    rt::<BoardSetIconRequest>(json!({"boardId": "b1", "text": null, "color": null}));
    assert!(
        serde_json::from_value::<BoardSetIconRequest>(json!({"boardId": "b1", "text": null}))
            .is_err()
    );
    rt::<BoardSetClaudeProfileRequest>(json!({"boardId": "b1", "profileId": "builtin:default"}));
    // `profileId` is required, null meaningful.
    assert!(
        serde_json::from_value::<BoardSetClaudeProfileRequest>(json!({"boardId": "b1"})).is_err()
    );
    rt::<SettingsPatch>(json!({"defaultClaudeProfileId": "p1"}));
}

#[test]
fn instructions_wire_forms() {
    let value =
        json!({"text": "x", "source": {"url": "git@h:a/b.git", "ref": "main", "path": "a/b.md"}});
    let typed: Instructions = rt(value);
    assert_eq!(
        typed.source.as_ref().unwrap().r#ref.as_deref(),
        Some("main")
    );
    rt::<Instructions>(json!({"text": "", "source": null}));
    rt::<InstructionSource>(json!({"url": "u", "ref": null, "path": ""}));
    // `source`, `ref` and `path` are required; `null` is a value, absence is not.
    assert!(serde_json::from_value::<Instructions>(json!({"text": ""})).is_err());
    assert!(serde_json::from_value::<InstructionSource>(json!({"url": "u", "path": ""})).is_err());
    assert!(serde_json::from_value::<InstructionSource>(json!({"url": "u", "ref": null})).is_err());
    assert!(
        serde_json::from_value::<Instructions>(json!({"text": "", "source": null, "x": 1}))
            .is_err()
    );
    rt::<BoardSetInstructionsRequest>(json!({
        "boardId": "b1", "instructions": {"text": "", "source": null},
        "ignoreGlobalInstructions": true
    }));
    assert!(
        serde_json::from_value::<BoardSetInstructionsRequest>(
            json!({"boardId": "b1", "instructions": {"text": "", "source": null}})
        )
        .is_err()
    );
    rt::<InstructionsPreviewRequest>(json!({"boardId": null}));
    rt::<InstructionsPreviewRequest>(json!({"boardId": "b1", "refresh": true}));
    assert!(serde_json::from_value::<InstructionsPreviewRequest>(json!({})).is_err());
    rt::<InstructionsPreview>(json!({
        "text": "t", "bytes": 1, "overWarning": false, "overLimit": false,
        "sources": [{"level": "global", "url": "u", "ref": null, "path": "", "commit": null,
                     "fetchedAt": null, "error": "e"}]
    }));
    rt::<LaunchInstructions>(json!({
        "sha256": "ab", "bytes": 3,
        "sources": [{"level": "board", "url": "u", "ref": "v1", "path": "p", "commit": "c"}]
    }));
    rt::<SettingsPatch>(json!({"instructions": {"text": "x", "source": null}}));
    rt::<CardNotice>(
        json!({"kind": "instructionsStale", "level": "board", "url": "u",
                            "fetchedAt": null, "error": "e"}),
    );
}

#[test]
fn card_notes_and_their_requests_use_camel_case_and_never_debug_print_the_body() {
    let note: CardNote = serde_json::from_value(json!({
        "id": "n1", "cardId": "c1", "body": "  private words\n", "createdAt": 1, "updatedAt": 2
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(&note).unwrap(),
        json!({ "id": "n1", "cardId": "c1", "body": "  private words\n", "createdAt": 1, "updatedAt": 2 })
    );
    assert!(!format!("{note:?}").contains("private"));
    let create: CardNoteCreateRequest =
        serde_json::from_value(json!({ "cardId": "c1", "body": "private words" })).unwrap();
    let update: CardNoteUpdateRequest =
        serde_json::from_value(json!({ "noteId": "n1", "body": "private words" })).unwrap();
    assert!(!format!("{create:?} {update:?}").contains("private"));
    assert!(
        serde_json::from_value::<CardNoteCreateRequest>(json!({ "cardId": "c1" })).is_err(),
        "the body is required"
    );
    assert!(
        serde_json::from_value::<CardNoteUpdateRequest>(
            json!({ "noteId": "n1", "body": "x", "extra": 1 })
        )
        .is_err()
    );
    assert_eq!(
        serde_json::to_value(DataEntity::CardNotes).unwrap(),
        json!("cardNotes")
    );
}

#[test]
fn board_notes_and_their_requests_use_camel_case_and_never_debug_print_the_body() {
    let note: BoardNote = serde_json::from_value(json!({
        "id": "n1", "boardId": "b1", "body": "  private words\n", "position": 2,
        "createdAt": 1, "updatedAt": 2
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(&note).unwrap(),
        json!({ "id": "n1", "boardId": "b1", "body": "  private words\n", "position": 2,
                "createdAt": 1, "updatedAt": 2 })
    );
    assert!(!format!("{note:?}").contains("private"));

    // toIndex is optional on create and omitted when absent.
    let top: BoardNoteCreateRequest =
        serde_json::from_value(json!({ "boardId": "b1", "body": "private words" })).unwrap();
    assert_eq!(top.to_index, None);
    assert_eq!(
        serde_json::to_value(&top).unwrap(),
        json!({ "boardId": "b1", "body": "private words" })
    );
    let at: BoardNoteCreateRequest = serde_json::from_value(
        json!({ "boardId": "b1", "body": "private words", "toIndex": 4_294_967_295u32 }),
    )
    .unwrap();
    assert_eq!(at.to_index, Some(u32::MAX));
    let update: BoardNoteUpdateRequest =
        serde_json::from_value(json!({ "noteId": "n1", "body": "private words" })).unwrap();
    assert!(!format!("{top:?} {at:?} {update:?}").contains("private"));
    for bad in [
        json!({ "boardId": "b1" }),
        json!({ "boardId": "b1", "body": null }),
        json!({ "boardId": "b1", "body": "x", "toIndex": -1 }),
        json!({ "boardId": "b1", "body": "x", "toIndex": "0" }),
        json!({ "boardId": "b1", "body": "x", "extra": 1 }),
    ] {
        assert!(serde_json::from_value::<BoardNoteCreateRequest>(bad).is_err());
    }
    assert!(
        serde_json::from_value::<BoardNoteMoveRequest>(json!({ "noteId": "n1", "toIndex": -1 }))
            .is_err()
    );
    assert!(
        serde_json::from_value::<BoardNoteMoveRequest>(json!({ "noteId": "n1" })).is_err(),
        "toIndex is required on move"
    );
    assert!(
        serde_json::from_value::<BoardNoteStartRequest>(json!({ "noteId": "n1", "x": 1 })).is_err()
    );
    assert!(serde_json::from_value::<CardNoteMoveToBoardRequest>(json!({})).is_err());
    assert_eq!(
        serde_json::to_value(DataEntity::BoardNotes).unwrap(),
        json!("boardNotes")
    );
    assert_eq!(
        serde_json::to_value(TitleSource::Agent).unwrap(),
        json!("agent")
    );
    assert_eq!(
        serde_json::to_value(TitleSource::FirstLine).unwrap(),
        json!("firstLine")
    );
}
