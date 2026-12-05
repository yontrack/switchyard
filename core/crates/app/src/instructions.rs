//! Global and board instructions in the core (`commands.md` section 4.15): fetching the
//! repository sources through the git cache, reading them, composing the text a launch passes,
//! the preview, the launch record and the notices.
//!
//! The composed text and the sources' contents are never logged and never stored; only the
//! hash, the size and the source commits go on the launch record.

use std::collections::HashSet;

use switchyard_instructions::cache::{FetchOutcome, Target};
use switchyard_instructions::compose::{LevelInput, SourceContent, compose};
use switchyard_instructions::validate::{Invalid, validate_instructions};
use switchyard_instructions::{LIMIT_BYTES, WARN_BYTES, sha256_hex};
use switchyard_model::{
    Board, CoreError, ErrorCode, ErrorDetails, InstructionLevel, InstructionSource,
    InstructionSourceStatus, Instructions, InstructionsPreview, LaunchInstructionSource,
    LaunchInstructions,
};
use switchyard_state::CardNotice;
use switchyard_store::CardRow;

use crate::config::AgentPolicy;
use crate::error::{invalid, not_found};
use crate::inner::Inner;

/// What a fetch records in test mode for a URL that is not `file://`.
pub(crate) const NETWORK_DISABLED: &str = "network fetch disabled in test mode";

/// `invalidArgument` for a validation failure of `commands.md` section 4.15.
pub(crate) fn invalid_instructions(failure: Invalid) -> CoreError {
    invalid(failure.field, failure.reason)
}

/// `instructions` for `board_set_instructions` and `settings_update`: normalised, or the
/// contract's `invalidArgument`.
pub(crate) fn validated(value: &Instructions) -> Result<Instructions, CoreError> {
    validate_instructions(value).map_err(invalid_instructions)
}

/// The key of a ref in `instruction_fetches`: `''` for the remote's default branch.
fn ref_key(r#ref: Option<&str>) -> &str {
    r#ref.unwrap_or("")
}

fn level_name(level: InstructionLevel) -> &'static str {
    match level {
        InstructionLevel::Global => "global",
        InstructionLevel::Board => "board",
    }
}

/// One level's contribution after reading its cached source.
struct LevelRead {
    instructions: Instructions,
    content: Option<SourceContent>,
    status: Option<InstructionSourceStatus>,
}

impl LevelRead {
    fn input(&self) -> LevelInput<'_> {
        LevelInput {
            text: &self.instructions.text,
            source: self.instructions.source.as_ref(),
            content: self.content.as_ref(),
        }
    }
}

/// The text now, and the status of each repository source taking part, global first.
pub(crate) struct Composed {
    pub text: String,
    pub sources: Vec<InstructionSourceStatus>,
}

/// What a launch needs from the instructions (`commands.md` section 4.15, "At launch").
#[derive(Default)]
pub(crate) struct LaunchInstructionsPlan {
    /// `None` when the composition is empty: no flag, no file.
    pub text: Option<String>,
    pub record: Option<LaunchInstructions>,
    pub notices: Vec<CardNotice>,
}

impl Inner {
    fn test_mode(&self) -> bool {
        matches!(self.policy, AgentPolicy::TestOnly { .. })
    }

    /// Fetches `targets` (distinct) and records each outcome in `instruction_fetches`. In test
    /// mode only `file://` URLs are fetched; any other fails with [`NETWORK_DISABLED`]. The
    /// outcomes are in the order of `targets`. Blocking (up to about 10 s): run it off the
    /// runtime.
    pub(crate) fn fetch_sources_blocking(&self, targets: &[Target]) -> Vec<FetchOutcome> {
        let test_mode = self.test_mode();
        let allowed = |t: &Target| !test_mode || t.url.starts_with("file://");
        let to_run: Vec<Target> = targets.iter().filter(|t| allowed(t)).cloned().collect();
        let mut ran = match &self.instruction_cache {
            Ok(cache) => cache.fetch_all(&to_run),
            Err(message) => to_run.iter().map(|_| Err(message.clone())).collect(),
        }
        .into_iter();
        let outcomes: Vec<FetchOutcome> = targets
            .iter()
            .map(|t| {
                if allowed(t) {
                    ran.next().unwrap_or_else(|| Err("the fetch failed".into()))
                } else {
                    Err(NETWORK_DISABLED.to_string())
                }
            })
            .collect();
        let now = self.now();
        for (target, outcome) in targets.iter().zip(&outcomes) {
            let key = ref_key(target.r#ref.as_deref());
            let _ = self.db(|s| match outcome {
                Ok(commit) => s.instruction_fetch_succeeded(&target.url, key, commit, now),
                Err(error) => s.instruction_fetch_failed(&target.url, key, error, now),
            });
        }
        outcomes
    }

    /// [`Inner::fetch_sources_blocking`] on the blocking pool.
    pub(crate) async fn fetch_sources(self: &std::sync::Arc<Self>, targets: Vec<Target>) {
        let this = std::sync::Arc::clone(self);
        let _ = tokio::task::spawn_blocking(move || this.fetch_sources_blocking(&targets)).await;
    }

    /// The repository sources taking part for `board` (`None`: the global level alone), global
    /// first, distinct as fetch targets.
    fn sources_taking_part(
        &self,
        board: Option<&Board>,
    ) -> Vec<(InstructionLevel, InstructionSource)> {
        let mut out = Vec::new();
        let ignored = board.is_some_and(|b| b.ignore_global_instructions);
        if !ignored && let Some(source) = self.settings_now().instructions.source {
            out.push((InstructionLevel::Global, source));
        }
        if let Some(source) = board.and_then(|b| b.instructions.source.clone()) {
            out.push((InstructionLevel::Board, source));
        }
        out
    }

    fn targets_of(sources: &[(InstructionLevel, InstructionSource)]) -> Vec<Target> {
        let mut targets: Vec<Target> = Vec::new();
        for (_, source) in sources {
            let target = Target {
                url: source.url.clone(),
                r#ref: source.r#ref.clone(),
            };
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        targets
    }

    /// Reads one level's source from its cached copy, with the status the preview shows.
    fn read_level(&self, level: InstructionLevel, instructions: Instructions) -> LevelRead {
        let Some(source) = instructions.source.clone() else {
            return LevelRead {
                instructions,
                content: None,
                status: None,
            };
        };
        let cache = self.instruction_cache.as_ref().ok();
        // The commit is resolved once and the content read by that SHA: they always agree.
        let (commit, read) = match cache
            .and_then(|c| c.read_at(&source.url, source.r#ref.as_deref(), &source.path))
        {
            Some((commit, read)) => (Some(commit), Some(read)),
            None => (None, None),
        };
        let row = self
            .db(|s| s.instruction_fetch_get(&source.url, ref_key(source.r#ref.as_deref())))
            .ok()
            .flatten();
        let mut content = None;
        let mut content_error = None;
        if let (Some(read), Some(commit)) = (read, &commit) {
            match read {
                Ok(text) => {
                    content = Some(SourceContent {
                        text,
                        commit: commit.clone(),
                    });
                }
                Err(message) => content_error = Some(message),
            }
        }
        let fetch_error = row.as_ref().and_then(|r| r.error.clone());
        let status = InstructionSourceStatus {
            level,
            url: source.url,
            r#ref: source.r#ref,
            path: source.path,
            // A recorded success whose repository is gone describes no cached copy.
            fetched_at: row
                .as_ref()
                .and_then(|r| r.fetched_at)
                .filter(|_| commit.is_some()),
            commit,
            error: fetch_error.or(content_error),
        };
        LevelRead {
            instructions,
            content,
            status: Some(status),
        }
    }

    /// The composition from what the caches hold now (no network), for `board` (`None`: the
    /// global level alone).
    pub(crate) fn compose_now(&self, board: Option<&Board>) -> Composed {
        let ignored = board.is_some_and(|b| b.ignore_global_instructions);
        let global = self.read_level(
            InstructionLevel::Global,
            if ignored {
                Instructions::default()
            } else {
                self.settings_now().instructions
            },
        );
        let board_read =
            board.map(|b| self.read_level(InstructionLevel::Board, b.instructions.clone()));
        let board_input = board_read.as_ref().map(LevelRead::input);
        let text = compose(
            &global.input(),
            board
                .zip(board_input.as_ref())
                .map(|(b, input)| (b.name.as_str(), input)),
            ignored,
        );
        let sources = [Some(&global), board_read.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|r| r.status.clone())
            .collect();
        Composed { text, sources }
    }

    /// `instructions_preview`.
    pub(crate) async fn preview_impl(
        self: &std::sync::Arc<Self>,
        board_id: Option<&str>,
        refresh: bool,
    ) -> Result<InstructionsPreview, CoreError> {
        let board = match board_id {
            Some(id) => Some(
                self.db(|s| s.board_get(id))?
                    .ok_or_else(|| not_found("board"))?,
            ),
            None => None,
        };
        if refresh {
            let targets = Self::targets_of(&self.sources_taking_part(board.as_ref()));
            if !targets.is_empty() {
                self.fetch_sources(targets).await;
            }
        }
        let composed = self.compose_now(board.as_ref());
        let bytes = composed.text.len();
        Ok(InstructionsPreview {
            bytes: bytes as u64,
            over_warning: bytes > WARN_BYTES,
            over_limit: bytes > LIMIT_BYTES,
            text: composed.text,
            sources: composed.sources,
        })
    }

    /// Step of `session_start` and `session_resume` for a Claude Code card: fetch every
    /// source taking part (in parallel, 10 s at most), compose from the caches, refuse over
    /// 262144 bytes, and build the record and the notices. Nothing is spawned yet.
    pub(crate) async fn instructions_for_launch(
        self: &std::sync::Arc<Self>,
        card: &CardRow,
    ) -> Result<LaunchInstructionsPlan, CoreError> {
        let board = self
            .db(|s| s.board_get(&card.board_id))?
            .ok_or_else(|| not_found("board"))?;
        let taking_part = self.sources_taking_part(Some(&board));
        let targets = Self::targets_of(&taking_part);
        if !targets.is_empty() {
            self.fetch_sources(targets).await;
        }
        let composed = self.compose_now(Some(&board));
        if composed.text.len() > LIMIT_BYTES {
            return Err(too_large(composed.text.len()));
        }
        let notices = composed
            .sources
            .iter()
            .filter_map(|status| {
                status
                    .error
                    .as_ref()
                    .map(|error| CardNotice::InstructionsStale {
                        level: level_name(status.level).to_string(),
                        url: status.url.clone(),
                        fetched_at: status.fetched_at,
                        error: error.clone(),
                    })
            })
            .collect();
        let record = (!composed.text.is_empty()).then(|| LaunchInstructions {
            sha256: sha256_hex(composed.text.as_bytes()),
            bytes: composed.text.len() as u64,
            sources: composed
                .sources
                .iter()
                .map(|s| LaunchInstructionSource {
                    level: s.level,
                    url: s.url.clone(),
                    r#ref: s.r#ref.clone(),
                    path: s.path.clone(),
                    commit: s.commit.clone(),
                })
                .collect(),
        });
        Ok(LaunchInstructionsPlan {
            text: (!composed.text.is_empty()).then_some(composed.text),
            record,
            notices,
        })
    }

    /// Every source URL in use: the global level and every board, archived ones included.
    /// `None` when the database cannot be read.
    pub(crate) fn instruction_urls(&self) -> Option<HashSet<String>> {
        let mut used: HashSet<String> = HashSet::new();
        if let Some(source) = self.settings_now().instructions.source {
            used.insert(source.url);
        }
        let list = self.db(|s| s.board_instruction_sources()).ok()?;
        used.extend(list.into_iter().map(|(url, _)| url));
        Some(used)
    }

    /// Deletes the cache repositories (and their `instruction_fetches` rows) whose URL no board,
    /// archived ones included, and not the global level uses. Skipped when the database cannot
    /// be read: nothing is deleted on a doubt. Blocking.
    pub(crate) fn gc_instruction_cache(&self) {
        let Some(used) = self.instruction_urls() else {
            return;
        };
        if let Ok(cache) = &self.instruction_cache {
            cache.remove_unused(&used);
        }
        let _ = self.db(|s| {
            for row in s.instruction_fetches_list()? {
                if !used.contains(&row.url) {
                    s.instruction_fetches_delete_url(&row.url)?;
                }
            }
            Ok(())
        });
    }
}

/// `invalidArgument` with `field: 'instructions'`, `reason: 'tooLarge'` and the size in the
/// message (`commands.md` section 4.15, "Size").
fn too_large(bytes: usize) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidArgument,
        message: format!(
            "the instructions are {bytes} bytes, more than the limit of {LIMIT_BYTES} bytes"
        ),
        details: Some(Box::new(ErrorDetails::Validation {
            field: "instructions".to_string(),
            reason: "tooLarge".to_string(),
        })),
    }
}
