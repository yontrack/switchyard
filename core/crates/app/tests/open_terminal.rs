//! Opening a card's primary directory in a terminal (`commands.md` section 4.9,
//! `card_open_terminal`, issue #15) and the `terminalApp` setting (section 4.11). The scripted
//! dialogs record what would be opened; nothing is ever launched.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use switchyard_model::*;

fn code<T: std::fmt::Debug>(result: Result<T, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn open_req(card_id: &str) -> CardOpenTerminalRequest {
    CardOpenTerminalRequest {
        card_id: card_id.into(),
    }
}

async fn card_with(h: &Harness, path: &Path, mode: DirectoryMode) -> CardDetail {
    let (board, column) = h.board().await;
    h.core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id,
            column_id: column.id,
            title: "t".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: path.to_string_lossy().into_owned(),
                mode,
                branch_name: (mode == DirectoryMode::NewWorktree).then(|| "term".into()),
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap()
}

async fn card(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

fn opened(h: &Harness) -> Vec<(String, PathBuf)> {
    h.dialogs.3.lock().unwrap().clone()
}

async fn set_terminal(h: &Harness, app: Option<&str>) -> Result<Settings, CoreError> {
    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                terminal_app: Some(app.map(str::to_string)),
                ..Default::default()
            },
        })
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_opens_in_terminal_once_created_and_not_after_its_folder_is_gone() {
    let h = Harness::new().await;
    let repo = h.tmp.path().join("repo");
    init_repo(&repo);
    let c = card_with(&h, &repo, DirectoryMode::NewWorktree).await;
    let core = h.core();

    assert_eq!(
        code(core.card_open_terminal(open_req("nope")).await),
        ErrorCode::NotFound
    );
    // Not created yet: the repository is not opened in its place.
    assert_eq!(
        code(core.card_open_terminal(open_req(&c.id)).await),
        ErrorCode::PathMissing
    );
    assert!(opened(&h).is_empty());

    h.start(&c.id).await;
    let wt = card(&h, &c.id).await.directories[0]
        .worktree
        .clone()
        .unwrap();
    core.card_open_terminal(open_req(&c.id)).await.unwrap();
    // Terminal.app by default.
    assert_eq!(
        opened(&h),
        vec![("Terminal".to_string(), PathBuf::from(&wt.path))]
    );

    // The folder deleted behind the app's back.
    std::fs::remove_dir_all(&wt.path).unwrap();
    assert_eq!(
        code(core.card_open_terminal(open_req(&c.id)).await),
        ErrorCode::PathMissing
    );
    assert_eq!(opened(&h).len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_in_place_directory_opens_in_the_configured_terminal() {
    let h = Harness::new().await;
    let dir = h.tmp.path().join("plain");
    std::fs::create_dir_all(&dir).unwrap();
    let c = card_with(&h, &dir, DirectoryMode::InPlace).await;
    h.dialogs.4.lock().unwrap().push("iTerm".into());
    set_terminal(&h, Some("iTerm")).await.unwrap();

    h.core().card_open_terminal(open_req(&c.id)).await.unwrap();
    assert_eq!(opened(&h), vec![("iTerm".to_string(), dir.clone())]);

    // The opener refuses.
    *h.dialogs.2.lock().unwrap() = true;
    assert_eq!(
        code(h.core().card_open_terminal(open_req(&c.id)).await),
        ErrorCode::OpenFailed
    );
    *h.dialogs.2.lock().unwrap() = false;

    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        code(h.core().card_open_terminal(open_req(&c.id)).await),
        ErrorCode::PathMissing
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_terminal_app_setting_is_checked_kept_and_reset() {
    let mut h = Harness::new().await;
    assert_eq!(h.core().settings_get().await.unwrap().terminal_app, None);

    // Unknown to the system: refused, nothing written.
    let e = set_terminal(&h, Some("Nope")).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, .. }) => assert_eq!(field, "terminalApp"),
        other => panic!("{other:?}"),
    }
    // Blank is not a name.
    assert_eq!(
        code(set_terminal(&h, Some("  ")).await),
        ErrorCode::InvalidArgument
    );
    assert_eq!(h.core().settings_get().await.unwrap().terminal_app, None);

    h.dialogs.4.lock().unwrap().push("Ghostty".into());
    let s = set_terminal(&h, Some("Ghostty")).await.unwrap();
    assert_eq!(s.terminal_app.as_deref(), Some("Ghostty"));
    h.crash_and_reopen().await;
    assert_eq!(
        h.core()
            .settings_get()
            .await
            .unwrap()
            .terminal_app
            .as_deref(),
        Some("Ghostty")
    );

    // null: back to Terminal.app.
    let s = set_terminal(&h, None).await.unwrap();
    assert_eq!(s.terminal_app, None);
    h.finish().await;
}
