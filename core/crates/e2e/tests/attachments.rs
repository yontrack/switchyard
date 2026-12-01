//! Attachments on the draft prompt end to end (`commands.md` section 4.13, issue #6): a fresh
//! launch passes the card's attachments folder to `--add-dir` after the additional directories
//! and appends `Attached files:` to the prompt; a resume passes the folder but no block; a card
//! without attachments gets neither. The fake CLI runs through the rig's argv-recording
//! wrapper, which cuts the block off before the fake sees the prompt. Needs the built
//! `switchyard-fake-cli` and `switchyard-relay`.

use std::path::Path;

use base64::Engine as _;
use switchyard_e2e::rig::{CardSpec, Rig, in_place};
use switchyard_e2e::run::permit;
use switchyard_model::*;

const LINE: &str =
    "Issue: yontrack/switchyard#14 \u{2014} https://github.com/yontrack/switchyard/issues/14";

/// The positional prompt of a launch: the last argument after `-n <name>`, if any.
fn prompt_of(argv: &[String]) -> Option<&str> {
    let n = argv.iter().position(|a| a == "-n")?;
    argv.get(n + 2).map(String::as_str)
}

/// The values of `--add-dir`, which runs up to the next flag.
fn add_dirs(argv: &[String]) -> Vec<&str> {
    match argv.iter().position(|a| a == "--add-dir") {
        Some(i) => argv[i + 1..]
            .iter()
            .take_while(|a| !a.starts_with('-'))
            .map(String::as_str)
            .collect(),
        None => vec![],
    }
}

fn bytes_source(name: &str, content: &[u8]) -> AttachmentSource {
    AttachmentSource::Bytes {
        name: name.into(),
        data: base64::engine::general_purpose::STANDARD.encode(content),
    }
}

async fn add(rig: &Rig, card_id: &str, files: Vec<AttachmentSource>) -> Vec<CardAttachment> {
    rig.core()
        .card_attachments_add(CardAttachmentsAddRequest {
            card_id: card_id.into(),
            files,
        })
        .await
        .unwrap()
}

async fn stop(rig: &Rig, card_id: &str, exits: usize) {
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    rig.wait_exits(card_id, exits).await;
}

fn additional(path: &Path) -> CardDirectoryInput {
    CardDirectoryInput {
        role: DirectoryRole::Additional,
        path: path.to_string_lossy().into_owned(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fresh_launch_passes_the_folder_and_the_block_and_a_resume_only_the_folder() {
    let _permit = permit().await;
    let mut rig = Rig::with_argv_recorder().await;
    rig.prepare_board().await;
    let primary = rig.work_dir("primary");
    let extra = rig.work_dir("extra");
    let card = rig
        .create_card(CardSpec {
            title: "With files".into(),
            draft: Some("@scenario app-quit".into()),
            generic_command: None,
            directories: vec![in_place(&primary), additional(&extra)],
        })
        .await;
    let added = add(
        &rig,
        &card.id,
        vec![
            bytes_source("notes.txt", b"hello"),
            bytes_source("shot.png", b"\x89PNG"),
        ],
    )
    .await;
    assert_eq!(added.len(), 2);
    let folder = Path::new(&added[0].path).parent().unwrap().to_path_buf();
    assert_eq!(folder, rig.data.join("attachments").join(&card.id));
    assert_eq!(rig.card(&card.id).await.attachments.len(), 2);

    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 1);
    let dirs = add_dirs(&argvs[0]);
    assert_eq!(dirs.len(), 2, "{dirs:?}");
    assert!(dirs[0].ends_with("extra"), "{dirs:?}");
    assert_eq!(Path::new(dirs[1]), folder);
    let expected = format!(
        "@scenario app-quit\n\nAttached files:\n- {}\n- {}",
        added[0].path, added[1].path
    );
    assert_eq!(prompt_of(&argvs[0]), Some(expected.as_str()));
    // The stored draft prompt is unchanged.
    assert_eq!(rig.card(&card.id).await.draft_prompt, "@scenario app-quit");
    stop(&rig, &card.id, 1).await;
    assert!(rig.card(&card.id).await.resumable);

    // A resume: the folder is passed again, the block is not.
    rig.core()
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
            prompt: Some("@scenario app-quit".into()),
        })
        .await
        .unwrap();
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 2);
    assert!(argvs[1].contains(&"--resume".to_string()));
    let dirs = add_dirs(&argvs[1]);
    assert_eq!(dirs.len(), 2, "{dirs:?}");
    assert_eq!(Path::new(dirs[1]), folder);
    assert_eq!(prompt_of(&argvs[1]), Some("@scenario app-quit"));
    assert!(argvs[1].iter().all(|a| !a.contains("Attached files")));
    stop(&rig, &card.id, 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_block_follows_the_issue_context_of_an_imported_card() {
    let _permit = permit().await;
    let mut rig = Rig::with_argv_recorder().await;
    rig.prepare_board().await;
    let repo = rig.repo("switchyard");
    let board = rig.board.clone().unwrap();
    let column = rig.column.clone().unwrap();
    let board = rig
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: board.id.clone(),
            repository: BoardRepositoryInput {
                path: repo.to_string_lossy().into_owned(),
                display_name: None,
                base_ref: None,
                branch_prefix: None,
                primary: Some(true),
            },
        })
        .await
        .unwrap();
    let imported = rig
        .core()
        .issues_import(IssuesImportRequest {
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            repository_id: board.repositories[0].id.clone(),
            repo: "yontrack/switchyard".into(),
            issues: vec![IssueToImport {
                number: 14,
                title: "Importing issues as card".into(),
                url: "https://github.com/yontrack/switchyard/issues/14".into(),
            }],
            template: "@scenario app-quit".into(),
        })
        .await
        .unwrap();
    let card = imported.cards[0].clone();
    let added = add(&rig, &card.id, vec![bytes_source("spec.pdf", b"%PDF")]).await;

    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 1);
    let expected = format!(
        "{LINE}\n\n@scenario app-quit\n\nAttached files:\n- {}",
        added[0].path
    );
    assert_eq!(prompt_of(&argvs[0]), Some(expected.as_str()));
    let folder = rig.data.join("attachments").join(&card.id);
    assert_eq!(
        add_dirs(&argvs[0]).last().copied().map(Path::new),
        Some(folder.as_path())
    );
    stop(&rig, &card.id, 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_without_attachments_gets_neither_the_folder_nor_the_block() {
    let _permit = permit().await;
    let mut rig = Rig::with_argv_recorder().await;
    rig.prepare_board().await;
    let dir = rig.work_dir("plain");
    let card = rig.scenario_card("Plain", "app-quit", &dir).await;
    // Added, then removed: nothing is left to pass.
    let added = add(&rig, &card.id, vec![bytes_source("a.txt", b"x")]).await;
    let left = rig
        .core()
        .card_attachment_remove(CardAttachmentRemoveRequest {
            card_id: card.id.clone(),
            attachment_id: added[0].id.clone(),
        })
        .await
        .unwrap();
    assert!(left.is_empty());
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 1);
    assert!(!argvs[0].contains(&"--add-dir".to_string()), "{argvs:?}");
    assert_eq!(prompt_of(&argvs[0]), Some("@scenario app-quit"));
    stop(&rig, &card.id, 1).await;
}
