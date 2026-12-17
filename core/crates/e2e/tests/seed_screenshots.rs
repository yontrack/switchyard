//! The README screenshot seeder (issue #13) prepares a data directory for one shot: the
//! sample repositories, the fake CLI copy with its sidecar, a database the core can reopen, and
//! the start-up scene. Skips (with a message) when the fake CLI or the relay is not built.

use std::process::Command;

use switchyard_e2e::rig::try_find_bin;

fn run_seeder(shot: &str) -> Option<(tempfile::TempDir, String)> {
    let (Some(fake), Some(relay)) = (
        try_find_bin("switchyard-fake-cli"),
        try_find_bin("switchyard-relay"),
    ) else {
        println!("skipped: switchyard-fake-cli and switchyard-relay are not built");
        return None;
    };
    let tmp = tempfile::tempdir().expect("temp dir");
    let out = tmp.path().join("shot");
    let result = Command::new(env!("CARGO_BIN_EXE_seed-screenshots"))
        .arg("--out")
        .arg(&out)
        .args(["--shot", shot])
        .arg("--fake-cli")
        .arg(&fake)
        .arg("--relay")
        .arg(&relay)
        .output()
        .expect("run the seeder");
    assert!(
        result.status.success(),
        "seeder failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Some((tmp, String::from_utf8_lossy(&result.stdout).into_owned()))
}

fn value<'a>(stdout: &'a str, key: &str) -> &'a str {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("no {key} line in {stdout}"))
}

#[test]
fn the_seeder_prepares_the_terminal_shot() {
    let Some((tmp, stdout)) = run_seeder("terminal") else {
        return;
    };
    let out = tmp.path().join("shot").canonicalize().unwrap();
    assert!(value(&stdout, "SWITCHYARD_DATA_DIR").starts_with(out.to_str().unwrap()));
    assert!(std::path::Path::new(value(&stdout, "SWITCHYARD_FAKE_CLI")).is_file());
    assert!(out.join("data/switchyard.sqlite3").is_file());
    for repo in ["storefront", "docs-site"] {
        assert!(out.join("repos").join(repo).join(".git").exists(), "{repo}");
    }
    let sidecar: serde_json::Value = serde_json::from_slice(
        &std::fs::read(out.join("bin/switchyard-fake-cli.config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(sidecar["promptScenarios"].as_object().unwrap().len(), 6);
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(value(&stdout, "SWITCHYARD_SCENE")).unwrap())
            .unwrap();
    let start = scene["start"].as_array().unwrap();
    assert_eq!(start.len(), 3);
    assert_eq!(
        scene["openCard"], start[0],
        "the terminal shot opens the running card"
    );
}

#[test]
fn the_seeder_opens_the_permission_card_or_none() {
    let Some((tmp, stdout)) = run_seeder("permission") else {
        return;
    };
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(tmp.path().join("shot/scene.json")).unwrap())
            .unwrap();
    assert_eq!(scene["openCard"], scene["start"][1]);
    drop(stdout);
    let Some((tmp, _)) = run_seeder("space") else {
        return;
    };
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(tmp.path().join("shot/scene.json")).unwrap())
            .unwrap();
    assert!(scene.get("openCard").is_none());
}

#[test]
fn the_seeder_prepares_the_instructions_shots_with_a_fetched_source() {
    let Some((tmp, _)) = run_seeder("instructions-preview") else {
        return;
    };
    let out = tmp.path().join("shot").canonicalize().unwrap();
    assert!(out.join("handbook/.git").exists());
    // The seeder fetched the source: one cache repository for the handbook URL.
    let caches: Vec<_> = std::fs::read_dir(out.join("data/instruction-sources"))
        .unwrap()
        .collect();
    assert_eq!(caches.len(), 1);
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("scene.json")).unwrap()).unwrap();
    assert_eq!(scene["openDialog"]["kind"], "instructionsPreview");
    assert!(scene["openDialog"]["boardId"].is_string());
    assert_eq!(scene["start"].as_array().unwrap().len(), 1);
    let Some((tmp, _)) = run_seeder("settings-instructions") else {
        return;
    };
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(tmp.path().join("shot/scene.json")).unwrap())
            .unwrap();
    assert_eq!(
        scene["openDialog"],
        serde_json::json!({ "kind": "settings", "tab": "instructions" })
    );
}

#[test]
fn the_seeder_prepares_the_card_notes_shot_with_three_notes_and_the_pane_open() {
    let Some((tmp, stdout)) = run_seeder("card-notes") else {
        return;
    };
    let out = tmp.path().join("shot").canonicalize().unwrap();
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(value(&stdout, "SWITCHYARD_SCENE")).unwrap())
            .unwrap();
    let card = scene["openCard"].as_str().unwrap();
    // The open-state key holds a JSON array of card IDs, as a string.
    let open: Vec<String> = serde_json::from_str(
        scene["webStorage"]["switchyard.notesOpen"]
            .as_str()
            .expect("a string"),
    )
    .unwrap();
    assert_eq!(open, [card]);
    assert_eq!(scene["webStorage"]["switchyard.notesHeight"], "340");
    // Three notes on that card, newest first, one edited later.
    let store = switchyard_store::Store::open(&out.join("data/switchyard.sqlite3")).unwrap();
    let notes = store.card_notes_list(card).unwrap();
    assert_eq!(notes.len(), 3);
    assert!(notes.windows(2).all(|w| w[0].created_at > w[1].created_at));
    assert_eq!(
        notes.iter().filter(|n| n.updated_at > n.created_at).count(),
        1
    );
    // The other shots have no notes.
    let Some((tmp, stdout)) = run_seeder("terminal") else {
        return;
    };
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(value(&stdout, "SWITCHYARD_SCENE")).unwrap())
            .unwrap();
    assert!(scene["webStorage"].get("switchyard.notesOpen").is_none());
    drop(tmp);
}

#[test]
fn the_seeder_prepares_the_space_notes_shot_with_four_ordered_notes_on_the_space() {
    let Some((tmp, stdout)) = run_seeder("space-notes") else {
        return;
    };
    let out = tmp.path().join("shot").canonicalize().unwrap();
    let scene: serde_json::Value =
        serde_json::from_slice(&std::fs::read(value(&stdout, "SWITCHYARD_SCENE")).unwrap())
            .unwrap();
    // The space's board is shown, with no card open.
    assert!(scene.get("openCard").is_none());
    let store = switchyard_store::Store::open(&out.join("data/switchyard.sqlite3")).unwrap();
    let boards = store.boards_list(false).unwrap();
    let with_notes: Vec<_> = boards
        .iter()
        .map(|b| (b.name.clone(), store.board_notes_list(&b.id).unwrap()))
        .filter(|(_, notes)| !notes.is_empty())
        .collect();
    assert_eq!(with_notes.len(), 1, "notes on one space only");
    let notes = &with_notes[0].1;
    assert_eq!(notes.len(), 4);
    assert_eq!(
        notes.iter().map(|n| n.position).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    // Top to bottom, the newest first, as backdated.
    assert!(notes.windows(2).all(|w| w[0].created_at > w[1].created_at));
    assert!(notes.iter().all(|n| n.created_at == n.updated_at));
    // The other shots have no space notes.
    let Some((tmp2, _)) = run_seeder("space") else {
        return;
    };
    let store =
        switchyard_store::Store::open(&tmp2.path().join("shot/data/switchyard.sqlite3")).unwrap();
    for b in store.boards_list(false).unwrap() {
        assert!(store.board_notes_list(&b.id).unwrap().is_empty());
    }
    drop(tmp);
}
