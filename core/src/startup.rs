//! How the app binary configures the `AppCore` (`commands.md` section 5, "The app binary").

use std::ffi::OsString;
use std::path::PathBuf;

use serde::Deserialize;
use switchyard_app::AgentPolicy;
use switchyard_model::CardId;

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
}

fn read_scene(path: &std::ffi::OsStr) -> Result<Scene, StartupRefused> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| StartupRefused("SWITCHYARD_SCENE cannot be read"))?;
    serde_json::from_str(&text).map_err(|_| StartupRefused("SWITCHYARD_SCENE is not a valid scene"))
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
                open_card: Some("c2".into())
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
