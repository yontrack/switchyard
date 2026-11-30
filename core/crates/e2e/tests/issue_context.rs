//! The issue context line end to end (`commands.md` section 4.12, issue #14): an imported
//! card's fresh launches (first start and restart) pass `Issue: <repo>#<number> — <url>`, a
//! blank line and the draft prompt to the CLI; a resume does not. The fake CLI runs through
//! the rig's argv-recording wrapper. Needs the built `switchyard-fake-cli` and
//! `switchyard-relay`.

use switchyard_e2e::rig::Rig;
use switchyard_e2e::run::permit;
use switchyard_model::*;

const LINE: &str =
    "Issue: yontrack/switchyard#14 \u{2014} https://github.com/yontrack/switchyard/issues/14";

/// The positional prompt of a launch: the last argument after `-n <name>`, if any.
fn prompt_of(argv: &[String]) -> Option<&str> {
    let n = argv.iter().position(|a| a == "-n")?;
    argv.get(n + 2).map(String::as_str)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fresh_launches_carry_the_issue_line_and_a_resume_does_not() {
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
    // The first start's scenario does not exist: the fake exits at once, before any session
    // evidence, so the card can be restarted.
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
            template: "@scenario no-such-scenario".into(),
        })
        .await
        .unwrap();
    let card = imported.cards[0].clone();
    assert_eq!(card.title, "#14 Importing issues as card");

    // First start.
    rig.start(&card.id).await;
    rig.wait_exits(&card.id, 1).await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 1);
    assert!(argvs[0].contains(&"--session-id".to_string()));
    assert_eq!(
        prompt_of(&argvs[0]),
        Some(format!("{LINE}\n\n@scenario no-such-scenario").as_str())
    );
    // The stored draft prompt is unchanged.
    assert_eq!(
        rig.card(&card.id).await.draft_prompt,
        "@scenario no-such-scenario"
    );
    let failed = rig.card(&card.id).await;
    assert!(failed.restartable && !failed.resumable, "{failed:?}");

    // A restart is a fresh launch: the line again.
    rig.core()
        .card_update(CardUpdateRequest {
            card_id: card.id.clone(),
            patch: CardPatch {
                draft_prompt: Some("@scenario app-quit".into()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(argvs.len(), 2);
    assert!(argvs[1].contains(&"--session-id".to_string()));
    assert_eq!(
        prompt_of(&argvs[1]),
        Some(format!("{LINE}\n\n@scenario app-quit").as_str())
    );
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    rig.wait_exits(&card.id, 2).await;
    assert!(rig.card(&card.id).await.resumable);

    // A resume: the conversation already has the issue.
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
    assert_eq!(argvs.len(), 3);
    assert!(argvs[2].contains(&"--resume".to_string()));
    assert_eq!(prompt_of(&argvs[2]), Some("@scenario app-quit"));
    assert!(argvs[2].iter().all(|a| !a.contains("Issue:")));
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    rig.wait_exits(&card.id, 3).await;
}

/// A card created by hand, even titled `#14 …`, launches with its draft prompt only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_created_by_hand_gets_no_issue_line() {
    let _permit = permit().await;
    let mut rig = Rig::with_argv_recorder().await;
    rig.prepare_board().await;
    let dir = rig.work_dir("plain");
    let card = rig
        .scenario_card("#14 Importing issues as card", "app-quit", &dir)
        .await;
    assert_eq!(card.issue, None);
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let argvs = rig.launch_argvs();
    assert_eq!(prompt_of(&argvs[0]), Some("@scenario app-quit"));
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    rig.wait_exits(&card.id, 1).await;
}
