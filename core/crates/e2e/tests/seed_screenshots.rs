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
    assert_eq!(sidecar["promptScenarios"].as_object().unwrap().len(), 5);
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
    let Some((tmp, _)) = run_seeder("board") else {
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
