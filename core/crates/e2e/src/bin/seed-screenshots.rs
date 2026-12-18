//! Seeds one isolated data directory for the README screenshots (issue #13), headless: sample
//! git repositories, a copy of the fake CLI whose sidecar maps realistic prompts to the
//! `readme-*` scenarios, two spaces (boards) with cards in every column, one of them stopped, one flagged and one a favourite, and the start-up scene the
//! app reads (`commands.md` section 5). Only the fake CLI runs; the real `claude` never does and
//! nothing is written outside `--out`.
//!
//! ```text
//! seed-screenshots --out <empty dir> \
//!     --shot <space|rail|card|terminal|permission|attachments|remote-control|settings-instructions|instructions-preview|space-icon|card-notes|space-notes|card-shell> \
//!     --fake-cli <switchyard-fake-cli> --relay <switchyard-relay> \
//!     [--snapshot <absolute .png path> [--settle-ms <0..120000>]]
//! ```
//!
//! With `--snapshot` the scene carries `"snapshot"` (issue #23): the app renders its own web view
//! to that PNG, off screen, then quits.
//!
//! The two instructions shots (issue #10) also give the global level and the Storefront board
//! instructions from a local `file://` repository and fetch it, so the dialog the scene opens
//! (`openDialog`) shows a commit.
//!
//! It prints `SWITCHYARD_DATA_DIR=`, `SWITCHYARD_FAKE_CLI=` and `SWITCHYARD_SCENE=` lines, plus
//! `HOME=` and `TMPDIR=` lines the launched app needs so that its children stay inside `--out`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use switchyard_app::{AgentPolicy, AppCore, AppCoreConfig, ClockSource, EventSink, SystemNotifier};
use switchyard_e2e::events::{Collector, Recorder, ScriptedDialogs};
use switchyard_e2e::rig::TEST_PATH;
use switchyard_model::*;

/// A realistic prompt and the scenario the fake runs for it.
struct Job {
    title: &'static str,
    prompt: &'static str,
    scenario: Option<&'static str>,
    tag: Option<&'static str>,
}

const RUNNING: Job = Job {
    title: "Fix the cart total rounding",
    prompt: "Fix the rounding error in the cart total",
    scenario: Some("readme-running"),
    tag: Some("bug"),
};
const PERMISSION: Job = Job {
    title: "Upgrade the date library",
    prompt: "Upgrade the date library to the latest version",
    scenario: Some("readme-permission"),
    tag: Some("chore"),
};
const WAITING: Job = Job {
    title: "Test the coupon rules",
    prompt: "Write unit tests for the coupon rules",
    scenario: Some("readme-waiting"),
    tag: Some("tests"),
};
/// Started headless, then stopped by the seeder's own `app_quit`: Switchyard caused the end, so
/// the card is `stopped` (state machine T28e), resumable. No database write of state.
const STOPPED: Job = Job {
    title: "Migrate the checkout form",
    prompt: "Migrate the checkout form to the new payment API",
    scenario: Some("readme-running"),
    tag: Some("feature"),
};
const ENDED_1: Job = Job {
    title: "Speed up the product search",
    prompt: "Speed up the product search",
    scenario: Some("readme-ended-1"),
    tag: Some("performance"),
};
const ENDED_2: Job = Job {
    title: "Fix the footer links",
    prompt: "Fix the broken links in the footer",
    scenario: Some("readme-ended-2"),
    tag: Some("bug"),
};
const DRAFTS: [Job; 3] = [
    Job {
        title: "Add a wishlist page",
        prompt: "Add a wishlist page. Reuse the product card and keep the items in local storage.",
        scenario: None,
        tag: Some("feature"),
    },
    Job {
        title: "Dark mode toggle",
        prompt: "Add a dark mode toggle to the header and remember the choice.",
        scenario: None,
        tag: Some("feature"),
    },
    Job {
        title: "Order confirmation email",
        prompt: "Send an order confirmation email once the payment succeeds.",
        scenario: None,
        tag: None,
    },
];

/// The shots, in the order `--shot` lists them.
const SHOTS: [&str; 13] = [
    "space",
    "rail",
    "card",
    "terminal",
    "permission",
    "attachments",
    "remote-control",
    "settings-instructions",
    "instructions-preview",
    "space-icon",
    "card-notes",
    "space-notes",
    "card-shell",
];

/// The team handbook repository the instructions shots point at (issue #10).
const HANDBOOK: [(&str, &str); 4] = [
    (
        "README.md",
        "# Team handbook\n\nThe rules our coding sessions follow.\n",
    ),
    (
        "team-rules/style.md",
        "- TypeScript in strict mode, no `any`.\n\
         - Name things after the domain: `cartTotal`, not `calc`.\n",
    ),
    (
        "team-rules/testing.md",
        "- Every bug fix starts with a failing test.\n\
         - No network in tests: use the fakes in `test/fakes`.\n",
    ),
    (
        "backend.md",
        "# Backend\n\n\
         - Money is a whole number of pence. Never use floating point for prices.\n\
         - Every API change updates `openapi.yaml` in the same commit.\n\
         - Schema changes go through a migration in `db/migrations`.\n",
    ),
];
const GLOBAL_INSTRUCTIONS: &str =
    "Answer in British English. Keep commits small, one logical change each.\n";
const BOARD_INSTRUCTIONS: &str = "The shop runs on Node 22. Ask before adding a dependency.\n";

/// The notes of the `card-notes` shot (issue #32): body, then how long ago it was created and
/// how long ago it was last edited (the same value when never edited), in minutes. The seeder
/// writes the times straight into the database after the core is closed, since the core always
/// stamps "now".
const NOTES: [(&str, i64, i64); 3] = [
    (
        "Customer says the total is a penny off on orders with a 20% coupon.\n\
         Repro and discussion: https://github.com/acme/storefront/issues/412",
        2 * 24 * 60 + 90,
        2 * 24 * 60 + 90,
    ),
    (
        "Rounding happens per line today. Round once, on the order total, in pence.\n\
         Ask Sam whether refunds need the same change.",
        5 * 60,
        40,
    ),
    (
        "See https://github.com/acme/storefront/issues/412 for the refund case.",
        12,
        12,
    ),
];

/// The notes of the `space-notes` shot (`commands.md` section 4.19), top to bottom: body, then how
/// long ago it was created, in minutes. Written like the card notes: the core stamps "now", the
/// seeder rewrites the times once the core is closed.
const SPACE_NOTES: [(&str, i64); 4] = [
    (
        "Ask design about the empty states of the cart and the wishlist",
        9,
    ),
    (
        "Try the new checkout in Safari\nThe address form looks off and the postcode lookup never answers.",
        3 * 60,
    ),
    (
        "Rounding on discounted totals: round once, on the order total, in pence.\nCheck refunds too.",
        26 * 60,
    ),
    (
        "Remove the old `legacy-pricing` flag once 2.4 has shipped",
        4 * 24 * 60,
    ),
];

/// A one-page PDF with no content, for the spec attachment.
const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>endobj\n\
trailer<</Root 1 0 R>>\n%%EOF\n";

fn usage() -> ExitCode {
    eprintln!(
        "usage: seed-screenshots --out <empty dir> --shot <{}> \
         --fake-cli <path> --relay <path> \
         [--snapshot <absolute .png path> [--settle-ms <n>]]",
        SHOTS.join("|")
    );
    ExitCode::from(2)
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> ExitCode {
    let mut out = None;
    let mut shot = None;
    let mut fake = None;
    let mut relay = None;
    let mut snapshot = None;
    let mut settle_ms = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let Some(value) = args.next() else {
            return usage();
        };
        match flag.as_str() {
            "--out" => out = Some(PathBuf::from(value)),
            "--shot" => shot = Some(value),
            "--fake-cli" => fake = Some(PathBuf::from(value)),
            "--relay" => relay = Some(PathBuf::from(value)),
            "--snapshot" => snapshot = Some(PathBuf::from(value)),
            "--settle-ms" => match value.parse::<u64>() {
                Ok(ms) => settle_ms = Some(ms),
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    let (Some(out), Some(shot), Some(fake), Some(relay)) = (out, shot, fake, relay) else {
        return usage();
    };
    if settle_ms.is_some() && snapshot.is_none() {
        return usage();
    }
    let snapshot = snapshot.map(|path| (path, settle_ms));
    if !SHOTS.contains(&shot.as_str()) {
        return usage();
    }
    match seed(&out, &shot, &fake, &relay, snapshot.as_ref()).await {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("seed-screenshots: {e}");
            ExitCode::FAILURE
        }
    }
}

fn git(dir: &Path, home: &Path, args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=Sample",
            "-c",
            "user.email=sample@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", TEST_PATH)
        .env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|e| format!("run git: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

/// A sample repository with a few files and one commit.
fn sample_repo(
    root: &Path,
    home: &Path,
    name: &str,
    files: &[(&str, &str)],
) -> Result<PathBuf, String> {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    git(&dir, home, &["init", "-q", "-b", "main"])?;
    for (path, text) in files {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(file, text).map_err(|e| e.to_string())?;
    }
    git(&dir, home, &["add", "."])?;
    git(&dir, home, &["commit", "-q", "-m", "Initial commit"])?;
    Ok(dir)
}

fn repo_input(path: &Path, name: &str) -> BoardRepositoryInput {
    BoardRepositoryInput {
        path: path.to_string_lossy().into_owned(),
        display_name: Some(name.to_owned()),
        base_ref: None,
        branch_prefix: None,
        primary: Some(true),
    }
}

async fn wait_ended(core: &AppCore, card_id: &str) -> Result<CardDetail, String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let card = core
            .card_get(CardGetRequest {
                card_id: card_id.to_owned(),
            })
            .await
            .map_err(|e| format!("card_get: {e:?}"))?;
        let state = serde_json::to_value(card.status.state).unwrap_or_default();
        if state == "ended" && card.cost_usd.is_some() {
            return Ok(card);
        }
        if Instant::now() > deadline {
            return Err(format!(
                "card {card_id} did not end with a cost (state {state})"
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_state(core: &AppCore, card_id: &str, want: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let card = core
            .card_get(CardGetRequest {
                card_id: card_id.to_owned(),
            })
            .await
            .map_err(|e| format!("card_get: {e:?}"))?;
        let state = serde_json::to_value(card.status.state).unwrap_or_default();
        if state == want {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!("card {card_id} is {state}, expected {want}"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_running(core: &AppCore, card_id: &str) -> Result<(), String> {
    wait_state(core, card_id, "running").await
}

async fn seed(
    out: &Path,
    shot: &str,
    fake_src: &Path,
    relay: &Path,
    snapshot: Option<&(PathBuf, Option<u64>)>,
) -> Result<Vec<String>, String> {
    if out.exists()
        && std::fs::read_dir(out)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err(format!("{} is not empty", out.display()));
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let out = out.canonicalize().map_err(|e| e.to_string())?;
    let (data, home, tmp, bin, repos) = (
        out.join("data"),
        out.join("home"),
        out.join("tmp"),
        out.join("bin"),
        out.join("repos"),
    );
    for d in [&home, &tmp, &bin, &repos] {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }

    // The fake and its sidecar (fake-cli.md section 2).
    let scenario_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/scenarios")
        .canonicalize()
        .map_err(|e| format!("fixtures/scenarios: {e}"))?;
    let fake = bin.join(format!(
        "switchyard-fake-cli{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::copy(fake_src, &fake).map_err(|e| format!("copy the fake: {e}"))?;
    let jobs = [
        &RUNNING,
        &PERMISSION,
        &WAITING,
        &STOPPED,
        &ENDED_1,
        &ENDED_2,
    ];
    let prompt_scenarios: serde_json::Map<String, serde_json::Value> = jobs
        .iter()
        .filter_map(|j| Some((j.prompt.to_owned(), json!(j.scenario?))))
        .collect();
    let mut sidecar = fake.clone().into_os_string();
    sidecar.push(".config.json");
    std::fs::write(
        sidecar,
        json!({ "scenarioDir": scenario_dir, "promptScenarios": prompt_scenarios }).to_string(),
    )
    .map_err(|e| e.to_string())?;

    // Sample repositories.
    let storefront = sample_repo(
        &repos,
        &home,
        "storefront",
        &[
            ("README.md", "# Storefront\n\nA small sample shop.\n"),
            (
                "package.json",
                "{ \"name\": \"storefront\", \"version\": \"1.0.0\" }\n",
            ),
            (
                "src/cart/total.ts",
                "export const total = (prices: number[]) => prices.reduce((a, b) => a + b, 0);\n",
            ),
            (
                "src/search/index.ts",
                "export const search = (q: string) => [q];\n",
            ),
        ],
    )?;
    let docs = sample_repo(
        &repos,
        &home,
        "docs-site",
        &[
            ("README.md", "# Docs site\n\nSample documentation.\n"),
            ("docs/index.md", "# Welcome\n"),
        ],
    )?;

    let events: Arc<dyn EventSink> = Arc::new(Collector::default());
    let notifier: Arc<dyn SystemNotifier> = Arc::new(Recorder::default());
    let core = AppCore::open(AppCoreConfig {
        data_dir: data.clone(),
        relay_program: relay.to_path_buf(),
        parent_env: vec![
            (OsString::from("HOME"), home.clone().into_os_string()),
            (OsString::from("TMPDIR"), tmp.clone().into_os_string()),
        ],
        path_override: Some(OsString::from(TEST_PATH)),
        home_dir: home.clone(),
        managed_settings_dir: None,
        agent_policy: AgentPolicy::TestOnly {
            fake_cli: fake.clone(),
        },
        clock: ClockSource::System,
        events,
        notifier,
        dialogs: Arc::new(ScriptedDialogs(None)),
        github: None,
        power: None,
        shell_program: None,
    })
    .await
    .map_err(|e| format!("AppCore::open: {e:?}"))?;

    let api = |what: &'static str| move |e: CoreError| format!("{what}: {e:?}");
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            claude_path: Some(Some(fake.to_string_lossy().into_owned())),
            ..Default::default()
        },
    })
    .await
    .map_err(api("settings_update"))?;

    // The main board first, so the app selects it.
    let board = core
        .board_create(BoardCreateRequest {
            name: "Storefront".into(),
            repositories: Some(vec![repo_input(&storefront, "storefront")]),
        })
        .await
        .map_err(api("board_create"))?;
    let docs_board = core
        .board_create(BoardCreateRequest {
            name: "Docs site".into(),
            repositories: Some(vec![repo_input(&docs, "docs-site")]),
        })
        .await
        .map_err(api("board_create"))?;
    let mut tags = std::collections::HashMap::new();
    for (name, color) in [
        ("bug", "#d1495b"),
        ("feature", "#2e86ab"),
        ("chore", "#8d99ae"),
        ("tests", "#6a994e"),
        ("performance", "#e09f3e"),
    ] {
        let tag = core
            .tag_create(TagCreateRequest {
                name: name.into(),
                color: color.into(),
            })
            .await
            .map_err(api("tag_create"))?;
        tags.insert(name, tag.id);
    }
    // A space's columns are the fixed state groups (issue #26): every card lands in the
    // column of its state.
    // Only the running card of the remote-control shot asks for Remote Control (issue #12).
    let make = |board: &Board, job: &Job| {
        let remote_control =
            (shot == "remote-control" && job.title == RUNNING.title).then_some(true);
        let repo = board.repositories.iter().map(|r| r.id.clone()).collect();
        CardCreateRequest {
            board_id: board.id.clone(),
            title: job.title.into(),
            model: None,
            permission_mode: None,
            draft_prompt: Some(job.prompt.into()),
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: job.tag.map(|t| vec![tags[t].clone()]),
            repository_ids: Some(repo),
            directories: None,
            remote_control,
        }
    };
    let create = |job: &Job| core.card_create(make(&board, job));
    let mut ids = Vec::new();
    let mut drafts = Vec::new();
    for job in &DRAFTS {
        drafts.push(create(job).await.map_err(api("card_create"))?);
    }
    // The attachments shot (issue #6): the wishlist draft holds a sketch, a spec and an archive
    // the agent cannot read, so the strip shows a thumbnail, a PDF and a warning.
    if shot == "attachments" {
        use base64::Engine as _;
        let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let files = vec![
            AttachmentSource::Bytes {
                name: "wishlist-sketch.png".into(),
                data: b64(include_bytes!(
                    "../../../../../fixtures/screenshots/wishlist-sketch.png"
                )),
            },
            AttachmentSource::Bytes {
                name: "wishlist-spec.pdf".into(),
                data: b64(MINIMAL_PDF),
            },
            AttachmentSource::Bytes {
                name: "design-assets.zip".into(),
                data: b64(b"PK\x03\x04\x14\x00\x00\x00\x00\x00"),
            },
        ];
        core.card_attachments_add(CardAttachmentsAddRequest {
            card_id: drafts[0].id.clone(),
            files,
        })
        .await
        .map_err(api("card_attachments_add"))?;
    }
    let running = create(&RUNNING).await.map_err(api("card_create"))?;
    let permission = create(&PERMISSION).await.map_err(api("card_create"))?;
    let waiting = create(&WAITING).await.map_err(api("card_create"))?;
    let stopped = create(&STOPPED).await.map_err(api("card_create"))?;
    let ended = [
        create(&ENDED_1).await.map_err(api("card_create"))?,
        create(&ENDED_2).await.map_err(api("card_create"))?,
    ];
    core.card_create(make(
        &docs_board,
        &Job {
            title: "Document the release process",
            prompt: "Document the release process in docs/release.md.",
            scenario: None,
            tag: None,
        },
    ))
    .await
    .map_err(api("card_create"))?;
    for (label, card) in [
        ("running", &running),
        ("permission", &permission),
        ("waiting", &waiting),
        ("stopped", &stopped),
        ("ended-1", &ended[0]),
        ("ended-2", &ended[1]),
    ] {
        ids.push(format!("# card {label}: {} {}", card.id, card.title));
    }

    // The ending cards run to completion, headless.
    for card in &ended {
        core.session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .map_err(api("session_start"))?;
    }
    for card in &ended {
        wait_ended(&core, &card.id).await?;
    }
    // The stopped card: run it until it is running, then the quit below stops it.
    core.session_start(SessionStartRequest {
        card_id: stopped.id.clone(),
        cols: 100,
        rows: 30,
    })
    .await
    .map_err(api("session_start"))?;
    wait_running(&core, &stopped.id).await?;
    // The flagged card: a message, shown on its face (issue #26 decision 8).
    core.card_set_flag(CardSetFlagRequest {
        card_id: waiting.id.clone(),
        flagged: true,
        message: Some("Check the edge cases before merging".into()),
    })
    .await
    .map_err(api("card_set_flag"))?;
    // A favourite: the star on its face, and a count on the Favourites view.
    core.card_set_favourite(CardSetFavouriteRequest {
        card_id: ended[0].id.clone(),
        favourite: true,
    })
    .await
    .map_err(api("card_set_favourite"))?;
    // The terminal-like shots need the card panel at its widest: with the rail collapsed the
    // panel may take 884 px at 1280 px (692 px expanded), about 109 columns.
    if matches!(
        shot,
        "rail"
            | "terminal"
            | "permission"
            | "attachments"
            | "remote-control"
            | "card-notes"
            | "card-shell"
    ) {
        core.settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                panel_collapsed: Some(true),
                ..Default::default()
            },
        })
        .await
        .map_err(api("settings_update"))?;
    }
    if shot == "space-icon" {
        // A custom icon: letters of its own and a light colour, so the letters turn dark.
        core.board_set_icon(BoardSetIconRequest {
            board_id: board.id.clone(),
            text: Some("SF".into()),
            color: Some("#f2b84b".into()),
        })
        .await
        .map_err(api("board_set_icon"))?;
    }
    let mut seeded_notes: Vec<(String, i64, i64)> = Vec::new();
    if shot == "card-notes" {
        // Three notes on the running card, the middle one edited later.
        for (body, created_ago, edited_ago) in &NOTES {
            let text = if created_ago == edited_ago {
                (*body).to_string()
            } else {
                format!("{} (draft)", body.lines().next().unwrap_or_default())
            };
            let mut note = core
                .card_note_create(CardNoteCreateRequest {
                    card_id: running.id.clone(),
                    body: text,
                })
                .await
                .map_err(api("card_note_create"))?;
            if created_ago != edited_ago {
                note = core
                    .card_note_update(CardNoteUpdateRequest {
                        note_id: note.id.clone(),
                        body: (*body).to_string(),
                    })
                    .await
                    .map_err(api("card_note_update"))?;
            }
            // The times are rewritten once the core is closed.
            seeded_notes.push((note.id, *created_ago, *edited_ago));
        }
    }
    let mut seeded_space_notes: Vec<(String, i64, i64)> = Vec::new();
    if shot == "space-notes" {
        // A few notes on the space, appended so the list reads top to bottom as above.
        for (body, created_ago) in &SPACE_NOTES {
            let note = core
                .board_note_create(BoardNoteCreateRequest {
                    board_id: board.id.clone(),
                    body: (*body).to_string(),
                    to_index: Some(u32::MAX),
                })
                .await
                .map_err(api("board_note_create"))?;
            seeded_space_notes.push((note.id, *created_ago, *created_ago));
        }
    }
    let instructions_shot = shot == "settings-instructions" || shot == "instructions-preview";
    if instructions_shot {
        // At the root of `--out`, so the `file://` URL on screen stays short.
        seed_instructions(&core, &out, &home, &board.id).await?;
    }
    core.app_quit(AppQuitRequest { confirmed: true })
        .await
        .map_err(api("app_quit"))?;
    wait_state(&core, &stopped.id, "stopped").await?;
    drop(core);
    if !seeded_notes.is_empty() {
        backdate_notes(&data, "card_notes", &seeded_notes)?;
    }
    if !seeded_space_notes.is_empty() {
        backdate_notes(&data, "board_notes", &seeded_space_notes)?;
    }

    let open_card = match shot {
        "terminal" | "remote-control" | "card-notes" | "card-shell" => Some(running.id.clone()),
        "permission" => Some(permission.id.clone()),
        // The flagged Waiting-for-me card: the single-column switch and the flag message.
        "card" => Some(waiting.id.clone()),
        "attachments" => Some(drafts[0].id.clone()),
        _ => None,
    };
    // The attachments and instructions shots start only the running card: the notifications of
    // the others would cover the strip or the dialog.
    let start = if shot == "attachments" || instructions_shot || shot == "space-icon" {
        json!([running.id])
    } else {
        json!([running.id, permission.id, waiting.id])
    };
    let mut scene = json!({ "start": start });
    if let Some(id) = open_card {
        scene["openCard"] = json!(id);
    }
    match shot {
        "settings-instructions" => {
            scene["openDialog"] = json!({ "kind": "settings", "tab": "instructions" });
        }
        "instructions-preview" => {
            scene["openDialog"] = json!({ "kind": "instructionsPreview", "boardId": board.id });
        }
        "space-icon" => {
            scene["openDialog"] = json!({ "kind": "boardSettings", "boardId": board.id });
        }
        _ => {}
    }
    // The fake CLI's longest line is about 111 columns. The card panel opens at 560 px by default,
    // about 70 columns, so the terminal shots set the panel's width (`STORAGE_KEY` in
    // `ui/src/components/Drawer.tsx`) to 920 px, about 114 columns. The UI clamps the displayed
    // width so the strip keeps 300 px: at 1280 px that is 692 px with the expanded left panel and
    // 884 px with the rail, which the seeder collapses for these shots (`panelCollapsed`, above).
    // 884 px holds about 109 columns, so the longest line may wrap by a few characters. The
    // attachments shot needs the same width, or the attachments under the draft prompt fall below
    // the bottom of the panel.
    if shot == "terminal"
        || shot == "permission"
        || shot == "attachments"
        || shot == "remote-control"
        || shot == "card-notes"
        || shot == "card-shell"
    {
        scene["webStorage"] = json!({ "switchyard.drawerWidth": "920" });
    }
    if shot == "card-notes" {
        // The Notes pane is open for the running card (`ui/src/domain/notes.ts`): the open cards
        // are a JSON array of card IDs, the pane height is one value for every card.
        scene["webStorage"]["switchyard.notesOpen"] = json!(json!([running.id]).to_string());
        scene["webStorage"]["switchyard.notesHeight"] = json!("340");
    }
    if shot == "card-shell" {
        // A shell in the running card's worktree (`commands.md` section 4.20), with a command typed
        // into it. In test mode the shell is `/bin/sh` with a `$ ` prompt, never the user's own.
        scene["shells"] =
            json!([{ "cardId": running.id, "input": "git status --short --branch && ls\n" }]);
        scene["webStorage"]["switchyard.shellHeight"] = json!("300");
    }
    if let Some((path, settle_ms)) = snapshot {
        scene["snapshot"] = json!({ "path": path });
        if let Some(ms) = settle_ms {
            scene["snapshot"]["settleMs"] = json!(ms);
        }
    }
    let scene_path = out.join("scene.json");
    std::fs::write(&scene_path, scene.to_string()).map_err(|e| e.to_string())?;

    let mut lines = vec![
        format!("SWITCHYARD_DATA_DIR={}", data.display()),
        format!("SWITCHYARD_FAKE_CLI={}", fake.display()),
        format!("SWITCHYARD_SCENE={}", scene_path.display()),
        format!("HOME={}", home.display()),
        format!("TMPDIR={}", tmp.display()),
    ];
    lines.extend(ids);
    Ok(lines)
}

/// Rewrites the times of the seeded notes to "minutes ago" from now, in the closed database.
/// The core stamps notes with the clock, so a README shot with a note from two days ago has to
/// edit the file; the schema's `updated_at >= created_at` still holds.
fn backdate_notes(data: &Path, table: &str, notes: &[(String, i64, i64)]) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    let now = i64::try_from(now).map_err(|e| e.to_string())?;
    let conn = rusqlite::Connection::open(data.join("switchyard.sqlite3"))
        .map_err(|e| format!("open the database: {e}"))?;
    for (id, created_ago, edited_ago) in notes {
        // `table` is one of two constants of this file, never user input.
        conn.execute(
            &format!("UPDATE {table} SET created_at = ?2, updated_at = ?3 WHERE id = ?1"),
            rusqlite::params![id, now - created_ago * 60_000, now - edited_ago * 60_000],
        )
        .map_err(|e| format!("backdate a note: {e}"))?;
    }
    Ok(())
}

/// The instructions shots (issue #10): the global level takes the handbook's `team-rules` folder
/// and inline text, the board its `backend.md` and a line of its own. The preview with
/// `refresh` fetches the `file://` source, as test mode allows, so the cache holds a commit and
/// a fetch time before the app starts.
async fn seed_instructions(
    core: &AppCore,
    root: &Path,
    home: &Path,
    board_id: &str,
) -> Result<(), String> {
    let api = |what: &'static str| move |e: CoreError| format!("{what}: {e:?}");
    let handbook = sample_repo(root, home, "handbook", &HANDBOOK)?;
    let url = format!("file://{}", handbook.display());
    let source = |path: &str| InstructionSource {
        url: url.clone(),
        r#ref: None,
        path: path.to_owned(),
    };
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            instructions: Some(Instructions {
                text: GLOBAL_INSTRUCTIONS.to_owned(),
                source: Some(source("team-rules")),
            }),
            ..Default::default()
        },
    })
    .await
    .map_err(api("settings_update"))?;
    core.board_set_instructions(BoardSetInstructionsRequest {
        board_id: board_id.to_owned(),
        instructions: Instructions {
            text: BOARD_INSTRUCTIONS.to_owned(),
            source: Some(source("backend.md")),
        },
        ignore_global_instructions: false,
    })
    .await
    .map_err(api("board_set_instructions"))?;
    let preview = core
        .instructions_preview(InstructionsPreviewRequest {
            board_id: Some(board_id.to_owned()),
            refresh: Some(true),
        })
        .await
        .map_err(api("instructions_preview"))?;
    match preview
        .sources
        .iter()
        .find(|s| s.commit.is_none() || s.error.is_some())
    {
        Some(bad) => Err(format!(
            "the instructions source {} was not fetched: {:?}",
            bad.path, bad.error
        )),
        None => Ok(()),
    }
}
