//! How the app binary configures the `AppCore` (`commands.md` section 5, "The app binary").

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use serde::Deserialize;
use switchyard_app::AgentPolicy;
use switchyard_model::{CardId, StartupDialog};

/// What the environment chooses.
#[derive(Debug, PartialEq, Eq)]
pub struct Startup {
    /// `SWITCHYARD_DATA_DIR`, if set; otherwise the per-user directory.
    pub data_dir: Option<PathBuf>,
    pub policy: AgentPolicy,
    /// The test-mode start-up scene (`SWITCHYARD_SCENE`); empty otherwise.
    pub scene: Scene,
}

/// The start-up scene (`commands.md` section 5): which cards to start once the core is open, and
/// which card the UI opens. Test mode only.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub start: Vec<CardId>,
    #[serde(default)]
    pub open_card: Option<CardId>,
    /// The dialog the UI opens after `openCard` (issue #10). Its `boardId`, if any, must name a
    /// board: checked once the core is open ([`Scene::check_boards`]).
    #[serde(default)]
    pub open_dialog: Option<StartupDialog>,
    /// Render the main web view to a PNG, then quit (issue #23).
    #[serde(default)]
    pub snapshot: Option<SnapshotSpec>,
    /// Entries written into the web view's `localStorage` before the page's scripts run.
    #[serde(default)]
    pub web_storage: BTreeMap<String, String>,
    /// Shells to open once the `start` cards are started (issue #37), in order.
    #[serde(default)]
    pub shells: Vec<SceneShell>,
}

/// One entry of the scene's `shells` (`commands.md` section 5): a card's shell to open, and the
/// text to type into it (the seeder uses it to type a command for the screenshot).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneShell {
    pub card_id: CardId,
    #[serde(default)]
    pub input: Option<String>,
}

/// Limits of the scene's `shells` (`commands.md` section 5).
pub const MAX_SCENE_SHELLS: usize = 8;
pub const MAX_SCENE_SHELL_INPUT_CHARS: usize = 1024;

impl Scene {
    /// Refuses a scene whose `openDialog` names a board that is not among `boards`
    /// (`commands.md` section 5: the scene is then invalid, exit code 2).
    ///
    /// # Errors
    ///
    /// The refusal, when the board is unknown.
    pub fn check_boards<'a>(
        &self,
        mut boards: impl Iterator<Item = &'a switchyard_model::BoardId>,
    ) -> Result<(), StartupRefused> {
        match self.open_dialog.as_ref().and_then(StartupDialog::board_id) {
            Some(id) if !boards.any(|b| b == id) => Err(StartupRefused(
                "SWITCHYARD_SCENE openDialog names a board that does not exist",
            )),
            _ => Ok(()),
        }
    }
}

/// Limits of the scene's `webStorage` (`commands.md` section 5).
pub const MAX_WEB_STORAGE_ENTRIES: usize = 32;
pub const MAX_WEB_STORAGE_CHARS: usize = 1024;

/// The initialisation script that writes `entries` into `localStorage`, or `None` if there are
/// none. Keys and values travel as one JSON array, which is a valid JavaScript expression, so no
/// character of them can end the string or the statement.
pub fn web_storage_script(entries: &BTreeMap<String, String>) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let pairs: Vec<[&str; 2]> = entries
        .iter()
        .map(|(k, v)| [k.as_str(), v.as_str()])
        .collect();
    let json = serde_json::to_string(&pairs).ok()?;
    Some(format!(
        "(function(){{try{{var e={json};for(var i=0;i<e.length;i++){{window.localStorage.setItem(e[i][0],e[i][1]);}}}}catch(_){{}}}})();"
    ))
}

/// Default and upper bound of the snapshot's `settleMs`.
pub const DEFAULT_SETTLE_MS: u64 = 8000;
pub const MAX_SETTLE_MS: u64 = 120_000;

/// The scene's `snapshot` (`commands.md` section 5): where to write the PNG, and how long to wait
/// after the page has loaded.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotSpec {
    pub path: PathBuf,
    #[serde(default = "default_settle_ms")]
    pub settle_ms: u64,
}

fn default_settle_ms() -> u64 {
    DEFAULT_SETTLE_MS
}

fn read_scene(path: &std::ffi::OsStr) -> Result<Scene, StartupRefused> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| StartupRefused("SWITCHYARD_SCENE cannot be read"))?;
    parse_scene(&text)
}

fn parse_scene(text: &str) -> Result<Scene, StartupRefused> {
    let scene: Scene = serde_json::from_str(text)
        .map_err(|_| StartupRefused("SWITCHYARD_SCENE is not a valid scene"))?;
    if let Some(snapshot) = &scene.snapshot
        && (!snapshot.path.is_absolute()
            || snapshot.path.extension().is_none_or(|e| e != "png")
            || snapshot.settle_ms > MAX_SETTLE_MS)
    {
        return Err(StartupRefused(
            "SWITCHYARD_SCENE snapshot needs an absolute .png path and settleMs of 0 to 120000",
        ));
    }
    if scene.web_storage.len() > MAX_WEB_STORAGE_ENTRIES
        || scene.web_storage.iter().any(|(k, v)| {
            k.chars().count() > MAX_WEB_STORAGE_CHARS || v.chars().count() > MAX_WEB_STORAGE_CHARS
        })
    {
        return Err(StartupRefused(
            "SWITCHYARD_SCENE webStorage allows 32 entries, keys and values up to 1024 characters",
        ));
    }
    if scene.shells.len() > MAX_SCENE_SHELLS
        || scene.shells.iter().any(|shell| {
            shell
                .input
                .as_ref()
                .is_some_and(|i| i.chars().count() > MAX_SCENE_SHELL_INPUT_CHARS)
        })
    {
        return Err(StartupRefused(
            "SWITCHYARD_SCENE shells allows 8 entries, with input up to 1024 characters",
        ));
    }
    Ok(scene)
}

/// Why the app refuses to start. Exit code 2 with one line on stderr.
#[derive(Debug, PartialEq, Eq)]
pub struct StartupRefused(pub &'static str);

/// Reads `SWITCHYARD_DATA_DIR`, `SWITCHYARD_TEST_MODE`, `SWITCHYARD_FAKE_CLI` and, in test mode
/// only, `SWITCHYARD_SCENE`. In test mode
/// (`SWITCHYARD_TEST_MODE=1`) both `SWITCHYARD_FAKE_CLI` (an existing file) and
/// `SWITCHYARD_DATA_DIR` are required, so a test run can neither launch the real CLI nor touch
/// the real data directory. Otherwise the policy is `Production`.
pub fn startup_from_env(get: impl Fn(&str) -> Option<OsString>) -> Result<Startup, StartupRefused> {
    let data_dir = get("SWITCHYARD_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if let Some(dir) = &data_dir
        && !dir.is_absolute()
    {
        return Err(StartupRefused(
            "SWITCHYARD_DATA_DIR must be an absolute path",
        ));
    }
    let test_mode = get("SWITCHYARD_TEST_MODE").is_some_and(|v| v == "1");
    if !test_mode {
        return Ok(Startup {
            data_dir,
            policy: AgentPolicy::Production,
            scene: Scene::default(),
        });
    }
    let fake = get("SWITCHYARD_FAKE_CLI")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or(StartupRefused(
            "test mode needs SWITCHYARD_FAKE_CLI set to an existing file",
        ))?;
    if data_dir.is_none() {
        return Err(StartupRefused("test mode needs SWITCHYARD_DATA_DIR"));
    }
    let scene = match get("SWITCHYARD_SCENE").filter(|v| !v.is_empty()) {
        Some(path) => read_scene(&path)?,
        None => Scene::default(),
    };
    Ok(Startup {
        data_dir,
        policy: AgentPolicy::TestOnly { fake_cli: fake },
        scene,
    })
}

/// The relay program sits next to the app executable (`adapter.md` section 4).
pub fn relay_program_next_to(exe: &std::path::Path) -> PathBuf {
    let name = if cfg!(windows) {
        "switchyard-relay.exe"
    } else {
        "switchyard-relay"
    };
    exe.parent()
        .map_or_else(|| PathBuf::from(name), |dir| dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(*v)))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn the_snapshot_is_parsed_and_validated() {
        let abs = if cfg!(windows) {
            "C:\\\\x.png"
        } else {
            "/x/y.png"
        };
        let scene = parse_scene(&format!(r#"{{"snapshot":{{"path":"{abs}"}}}}"#)).unwrap();
        let spec = scene.snapshot.unwrap();
        assert_eq!(spec.path, PathBuf::from(abs));
        assert_eq!(spec.settle_ms, DEFAULT_SETTLE_MS);
        let scene = parse_scene(&format!(
            r#"{{"snapshot":{{"path":"{abs}","settleMs":0}}}}"#
        ))
        .unwrap();
        assert_eq!(scene.snapshot.unwrap().settle_ms, 0);
        let scene = parse_scene(&format!(
            r#"{{"start":["a"],"snapshot":{{"path":"{abs}","settleMs":120000}}}}"#
        ))
        .unwrap();
        assert_eq!(scene.snapshot.unwrap().settle_ms, 120_000);
        assert_eq!(parse_scene("{}").unwrap().snapshot, None);
        for bad in [
            r#"{"snapshot":{"path":"rel/y.png"}}"#.to_string(),
            r#"{"snapshot":{}}"#.to_string(),
            r#"{"snapshot":{"path":"/x/y.txt"}}"#.to_string(),
            format!(r#"{{"snapshot":{{"path":"{abs}","settleMs":120001}}}}"#),
            format!(r#"{{"snapshot":{{"path":"{abs}","settleMs":-1}}}}"#),
            format!(r#"{{"snapshot":{{"path":"{abs}","extra":1}}}}"#),
        ] {
            assert!(parse_scene(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn web_storage_is_parsed_validated_and_encoded_safely() {
        let scene = parse_scene(r#"{"webStorage":{"switchyard.drawerWidth":"900"}}"#).unwrap();
        assert_eq!(scene.web_storage["switchyard.drawerWidth"], "900");
        assert_eq!(parse_scene("{}").unwrap().web_storage.len(), 0);
        let max = "x".repeat(MAX_WEB_STORAGE_CHARS);
        assert!(parse_scene(&format!(r#"{{"webStorage":{{"k":"{max}"}}}}"#)).is_ok());
        let too_long = "x".repeat(MAX_WEB_STORAGE_CHARS + 1);
        assert!(parse_scene(&format!(r#"{{"webStorage":{{"k":"{too_long}"}}}}"#)).is_err());
        assert!(parse_scene(&format!(r#"{{"webStorage":{{"{too_long}":"v"}}}}"#)).is_err());
        let many: String = (0..=MAX_WEB_STORAGE_ENTRIES)
            .map(|i| format!(r#""k{i}":"v""#))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_scene(&format!(r#"{{"webStorage":{{{many}}}}}"#)).is_err());
        let many: String = (0..MAX_WEB_STORAGE_ENTRIES)
            .map(|i| format!(r#""k{i}":"v""#))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_scene(&format!(r#"{{"webStorage":{{{many}}}}}"#)).is_ok());
        assert!(parse_scene(r#"{"webStorage":{"k":1}}"#).is_err());
        assert!(parse_scene(r#"{"webStorage":["a"]}"#).is_err());

        assert_eq!(web_storage_script(&BTreeMap::new()), None);
        let nasty = "\"');alert(1);//\u{2028}\n</script>";
        let entries = BTreeMap::from([("a\"b".to_string(), nasty.to_string())]);
        let script = web_storage_script(&entries).unwrap();
        // The only code is the fixed wrapper: the data is one JSON array literal.
        let json = serde_json::to_string(&[["a\"b", nasty]]).unwrap();
        assert!(script.contains(&format!("var e={json};")));
        assert!(!script.contains('\n'));
    }

    #[test]
    fn shells_are_parsed_and_validated() {
        let scene =
            parse_scene(r#"{"shells":[{"cardId":"c1","input":"ls\n"},{"cardId":"c2"}]}"#).unwrap();
        assert_eq!(scene.shells.len(), 2);
        assert_eq!(scene.shells[0].input.as_deref(), Some("ls\n"));
        assert_eq!(scene.shells[1].input, None);
        assert!(parse_scene("{}").unwrap().shells.is_empty());
        let max = "x".repeat(MAX_SCENE_SHELL_INPUT_CHARS);
        assert!(
            parse_scene(&format!(
                r#"{{"shells":[{{"cardId":"c","input":"{max}"}}]}}"#
            ))
            .is_ok()
        );
        let long = "x".repeat(MAX_SCENE_SHELL_INPUT_CHARS + 1);
        let nine = [r#"{"cardId":"c"}"#; MAX_SCENE_SHELLS + 1].join(",");
        let eight = [r#"{"cardId":"c"}"#; MAX_SCENE_SHELLS].join(",");
        assert!(parse_scene(&format!(r#"{{"shells":[{eight}]}}"#)).is_ok());
        for bad in [
            format!(r#"{{"shells":[{{"cardId":"c","input":"{long}"}}]}}"#),
            format!(r#"{{"shells":[{nine}]}}"#),
            r#"{"shells":[{"input":"x"}]}"#.to_string(),
            r#"{"shells":[{"cardId":"c","extra":1}]}"#.to_string(),
            r#"{"shells":"c"}"#.to_string(),
        ] {
            assert!(parse_scene(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_open_dialog_is_parsed_and_its_board_checked() {
        let scene =
            parse_scene(r#"{"openDialog":{"kind":"settings","tab":"instructions"}}"#).unwrap();
        assert_eq!(
            scene.open_dialog,
            Some(StartupDialog::Settings {
                tab: switchyard_model::SettingsTab::Instructions
            })
        );
        assert!(scene.check_boards(std::iter::empty()).is_ok());
        let scene =
            parse_scene(r#"{"openDialog":{"kind":"instructionsPreview","boardId":"b1"}}"#).unwrap();
        let b1: switchyard_model::BoardId = "b1".into();
        let b2: switchyard_model::BoardId = "b2".into();
        assert!(scene.check_boards([&b2, &b1].into_iter()).is_ok());
        assert!(scene.check_boards([&b2].into_iter()).is_err());
        let scene =
            parse_scene(r#"{"openDialog":{"kind":"boardSettings","boardId":"b1"}}"#).unwrap();
        assert!(scene.check_boards(std::iter::empty()).is_err());
        assert!(Scene::default().check_boards(std::iter::empty()).is_ok());
        for bad in [
            r#"{"openDialog":{"kind":"settings","tab":"nope"}}"#,
            r#"{"openDialog":{"kind":"settings"}}"#,
            r#"{"openDialog":{"kind":"boardSettings","boardId":"b1","extra":1}}"#,
            r#"{"openDialog":{"kind":"other"}}"#,
            r#"{"openDialog":"settings"}"#,
        ] {
            assert!(parse_scene(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn production_is_the_default() {
        let s = startup_from_env(env(&[])).unwrap();
        assert_eq!(
            s,
            Startup {
                data_dir: None,
                policy: AgentPolicy::Production,
                scene: Scene::default(),
            }
        );
        let abs = if cfg!(windows) { "C:\\data" } else { "/data" };
        let s = startup_from_env(env(&[("SWITCHYARD_DATA_DIR", abs)])).unwrap();
        assert_eq!(s.data_dir, Some(PathBuf::from(abs)));
        // The fake is ignored outside test mode.
        let s = startup_from_env(env(&[("SWITCHYARD_FAKE_CLI", "/x")])).unwrap();
        assert_eq!(s.policy, AgentPolicy::Production);
    }

    #[test]
    fn a_relative_data_dir_is_refused() {
        assert!(startup_from_env(env(&[("SWITCHYARD_DATA_DIR", "relative/dir")])).is_err());
    }

    #[test]
    fn test_mode_needs_the_fake_and_a_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake");
        std::fs::write(&fake, "x").unwrap();
        let fake = fake.to_str().unwrap();
        let data = dir.path().to_str().unwrap();
        assert!(startup_from_env(env(&[("SWITCHYARD_TEST_MODE", "1")])).is_err());
        assert!(
            startup_from_env(env(&[
                ("SWITCHYARD_TEST_MODE", "1"),
                ("SWITCHYARD_FAKE_CLI", fake)
            ]))
            .is_err()
        );
        assert!(
            startup_from_env(env(&[
                ("SWITCHYARD_TEST_MODE", "1"),
                ("SWITCHYARD_DATA_DIR", data)
            ]))
            .is_err()
        );
        assert!(
            startup_from_env(env(&[
                ("SWITCHYARD_TEST_MODE", "1"),
                ("SWITCHYARD_DATA_DIR", data),
                ("SWITCHYARD_FAKE_CLI", "/nonexistent/fake")
            ]))
            .is_err()
        );
        let ok = startup_from_env(env(&[
            ("SWITCHYARD_TEST_MODE", "1"),
            ("SWITCHYARD_DATA_DIR", data),
            ("SWITCHYARD_FAKE_CLI", fake),
        ]))
        .unwrap();
        assert!(matches!(ok.policy, AgentPolicy::TestOnly { .. }));
        // Anything but "1" is not test mode.
        let off = startup_from_env(env(&[("SWITCHYARD_TEST_MODE", "0")])).unwrap();
        assert_eq!(off.policy, AgentPolicy::Production);
    }

    #[test]
    fn the_scene_is_read_in_test_mode_only() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake");
        std::fs::write(&fake, "x").unwrap();
        let fake = fake.to_str().unwrap();
        let data = dir.path().to_str().unwrap();
        let write = |name: &str, text: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, text).unwrap();
            p.to_str().unwrap().to_string()
        };
        let test = |scene: Option<&str>| {
            let mut pairs = vec![
                ("SWITCHYARD_TEST_MODE", "1"),
                ("SWITCHYARD_DATA_DIR", data),
                ("SWITCHYARD_FAKE_CLI", fake),
            ];
            if let Some(s) = scene {
                pairs.push(("SWITCHYARD_SCENE", s));
            }
            startup_from_env(env(&pairs))
        };
        // Absent: empty scene.
        assert_eq!(test(None).unwrap().scene, Scene::default());
        // Valid, whole and partial.
        let full = write("full.json", r#"{"start":["c1","c2"],"openCard":"c2"}"#);
        assert_eq!(
            test(Some(&full)).unwrap().scene,
            Scene {
                start: vec!["c1".into(), "c2".into()],
                open_card: Some("c2".into()),
                open_dialog: None,
                snapshot: None,
                web_storage: BTreeMap::new(),
                shells: Vec::new(),
            }
        );
        let empty = write("empty.json", "{}");
        assert_eq!(test(Some(&empty)).unwrap().scene, Scene::default());
        // Refused: invalid JSON, unknown field, wrong type, unreadable file.
        for (name, text) in [
            ("bad.json", "{not json"),
            ("unknown.json", r#"{"start":[],"open":"c1"}"#),
            ("type.json", r#"{"start":"c1"}"#),
        ] {
            let path = write(name, text);
            assert!(test(Some(&path)).is_err(), "{name}");
        }
        assert!(test(Some("/nonexistent/scene.json")).is_err());
        // Ignored outside test mode, even a broken one.
        let bad = write("bad2.json", "{not json");
        let s = startup_from_env(env(&[("SWITCHYARD_SCENE", &bad)])).unwrap();
        assert_eq!(s.scene, Scene::default());
    }

    #[test]
    fn the_relay_is_next_to_the_executable() {
        let p = relay_program_next_to(std::path::Path::new(
            "/Applications/Switchyard.app/Contents/MacOS/switchyard",
        ));
        assert_eq!(
            p.file_name().unwrap(),
            if cfg!(windows) {
                "switchyard-relay.exe"
            } else {
                "switchyard-relay"
            }
        );
        assert_eq!(
            p.parent().unwrap(),
            std::path::Path::new("/Applications/Switchyard.app/Contents/MacOS")
        );
    }
}
