//! App, tags, views, cost totals, settings and agents (`commands.md` sections 4.1, 4.5, 4.6,
//! 4.10 and 4.11).

use std::path::Path;
use std::sync::Arc;

use switchyard_model::{
    AgentInfo, AgentKind, AppSnapshot, BUILTIN_DEFAULT_PROFILE, CardFilter, CardSummary, CoreError,
    CostScope, CostTotal, CostsTotalsRequest, DataChangeOp, DataEntity, DialogPickDirectoryRequest,
    DialogPickFilesRequest, ErrorCode, Settings, SettingsUpdateRequest, Tag, TagCreateRequest,
    TagDeleteRequest, TagUpdateRequest, UrlOpenRequest, View, ViewCardsRequest,
};
use switchyard_state::SessionState;

use super::common::{check_color, clean_name};
use crate::assemble::ReadCtx;
use crate::config::AgentPolicy;
use crate::core::AppCore;
use crate::error::{invalid, not_found};
use crate::inner::{Inner, change, lock, machine_config, new_id};

/// The most board IDs `view_cards` and a view's cost total accept (`commands.md` 4.6).
const VIEW_BOARD_IDS_MAX: usize = 1000;
use crate::session::SessionMsg;

const TAG_NAME_MAX: usize = 50;

/// The ID of the view whose count is highlighted when above 0.
const NEEDS_ME: &str = "builtin:needsMe";

/// The seven built-in views (`commands.md` section 3), in position order, fixed IDs, not
/// stored. There are no other views (issue #26). Each spans every board.
fn builtin_views() -> Vec<(&'static str, &'static str, CardFilter)> {
    use SessionState as S;
    vec![
        (
            "builtin:needsMe",
            "Needs me",
            CardFilter {
                states: Some(vec![
                    S::NeedsPermission,
                    S::WaitingForMe,
                    S::Stuck,
                    S::Failed,
                ]),
                ..Default::default()
            },
        ),
        (
            "builtin:working",
            "Working",
            CardFilter {
                states: Some(vec![S::Starting, S::Running]),
                ..Default::default()
            },
        ),
        (
            "builtin:stopped",
            "Stopped",
            CardFilter {
                states: Some(vec![S::Stopped]),
                ..Default::default()
            },
        ),
        (
            "builtin:recentlyEnded",
            "Recently ended",
            CardFilter {
                states: Some(vec![S::Ended]),
                ended_within_ms: Some(86_400_000),
                ..Default::default()
            },
        ),
        (
            "builtin:drafts",
            "Drafts",
            CardFilter {
                states: Some(vec![S::Draft]),
                ..Default::default()
            },
        ),
        (
            "builtin:flagged",
            "Flagged",
            CardFilter {
                flagged: Some(true),
                ..Default::default()
            },
        ),
        (
            "builtin:favourites",
            "Favourites",
            CardFilter {
                favourite: Some(true),
                ..Default::default()
            },
        ),
    ]
}

/// The view's filter narrowed to `board_ids` (`commands.md` section 4.6): absent or empty is
/// every board; an unknown or archived board matches nothing.
fn narrowed(
    mut filter: CardFilter,
    board_ids: Option<&Vec<String>>,
) -> Result<CardFilter, CoreError> {
    if let Some(ids) = board_ids {
        if ids.len() > VIEW_BOARD_IDS_MAX {
            return Err(invalid("boardIds", "at most 1000 board IDs"));
        }
        if !ids.is_empty() {
            filter.board_ids = Some(ids.clone());
        }
    }
    Ok(filter)
}

/// The longest URL `url_open` accepts, in bytes.
const URL_OPEN_MAX: usize = 8192;

impl Inner {
    /// The seven built-in views with their counts over every board: never narrowed by
    /// `Settings.viewSpaceFilter`, so the panel badges count every board (`commands.md` 4.6).
    pub(crate) fn all_views(&self, ctx: &ReadCtx) -> Result<Vec<View>, CoreError> {
        let mut views = Vec::new();
        for (position, (id, name, filter)) in builtin_views().into_iter().enumerate() {
            let count = u32::try_from(self.cards_matching(ctx, &filter)?.len()).unwrap_or(u32::MAX);
            views.push(View {
                id: id.to_string(),
                name: name.to_string(),
                filter,
                position: u32::try_from(position).unwrap_or(0),
                count,
                highlight: id == NEEDS_ME && count > 0,
            });
        }
        Ok(views)
    }

    /// A built-in view's filter; any other ID is `notFound`.
    fn filter_of_view(&self, view_id: &str) -> Result<CardFilter, CoreError> {
        builtin_views()
            .into_iter()
            .find(|(id, _, _)| *id == view_id)
            .map(|(_, _, f)| f)
            .ok_or_else(|| not_found("view"))
    }

    /// The settings as read (`commands.md` section 3): `viewSpaceFilter` leaves out the IDs
    /// that name no non-archived board. The stored list keeps them, so unarchiving a board
    /// brings it back.
    pub(crate) fn settings_for_read(&self, mut settings: Settings) -> Result<Settings, CoreError> {
        if !settings.view_space_filter.is_empty() {
            let active: Vec<String> = self
                .db(|s| s.boards_list(false))?
                .into_iter()
                .map(|b| b.id)
                .collect();
            settings.view_space_filter.retain(|id| active.contains(id));
        }
        Ok(settings)
    }

    /// The agents, probed now.
    pub(crate) async fn agents(self: &Arc<Self>) -> Vec<AgentInfo> {
        let mut out = Vec::new();
        for kind in [AgentKind::ClaudeCode, AgentKind::Generic] {
            let adapter = Arc::clone(self.adapter(kind));
            let probe = self.probe_agent(kind, None).await;
            // The Generic adapter has no program of its own: its availability is per command,
            // checked at launch, so it is always offered.
            let available = match kind {
                AgentKind::ClaudeCode => probe.program.is_some(),
                AgentKind::Generic => true,
            };
            out.push(AgentInfo {
                kind,
                display_name: adapter.display_name().to_string(),
                available,
                program_path: probe
                    .program
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
                version: probe.version,
                version_tested: probe.version_tested,
                tested_range: probe.tested_range,
                capabilities: adapter.capabilities(),
            });
        }
        out
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

impl AppCore {
    /// `app_snapshot`.
    pub async fn app_snapshot(&self) -> Result<AppSnapshot, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        let (boards, tags, settings, claude_profiles) = inner.db(|s| {
            Ok((
                s.boards_list(false)?,
                s.tags_list()?,
                s.settings_get()?,
                s.claude_profiles_list()?,
            ))
        })?;
        Ok(AppSnapshot {
            seq: ctx.seq,
            boards,
            views: inner.all_views(&ctx)?,
            tags,
            settings: inner.settings_for_read(settings)?,
            claude_profiles,
            agents: inner.agents().await,
            startup_card: None,
            startup_dialog: None,
            keep_awake_sessions: u32::try_from(ctx.awake_sessions).unwrap_or(u32::MAX),
        })
    }

    /// `dialog_pick_directory`.
    pub async fn dialog_pick_directory(
        &self,
        req: DialogPickDirectoryRequest,
    ) -> Result<Option<String>, CoreError> {
        let dialogs = Arc::clone(&self.inner.dialogs);
        let picked =
            tokio::task::spawn_blocking(move || dialogs.pick_directory(req.title.as_deref()))
                .await
                .map_err(|_| crate::error::internal("the dialog failed"))?;
        Ok(picked.map(|p| p.to_string_lossy().into_owned()))
    }

    /// `dialog_pick_files`.
    pub async fn dialog_pick_files(
        &self,
        req: DialogPickFilesRequest,
    ) -> Result<Vec<String>, CoreError> {
        let dialogs = Arc::clone(&self.inner.dialogs);
        let picked = tokio::task::spawn_blocking(move || dialogs.pick_files(req.title.as_deref()))
            .await
            .map_err(|_| crate::error::internal("the dialog failed"))?;
        Ok(picked
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect())
    }

    /// `url_open`: a web link clicked in a terminal, in the default browser (issue #21).
    pub async fn url_open(&self, req: UrlOpenRequest) -> Result<(), CoreError> {
        if req.url.len() > URL_OPEN_MAX || !switchyard_platform::process::is_openable_url(&req.url)
        {
            return Err(invalid("url", "only https and http URLs are opened"));
        }
        let dialogs = Arc::clone(&self.inner.dialogs);
        let opened = tokio::task::spawn_blocking(move || dialogs.open_url(&req.url))
            .await
            .map_err(|_| crate::error::internal("opening the URL failed"))?;
        if opened {
            Ok(())
        } else {
            Err(crate::error::internal(
                "the URL could not be opened in the browser",
            ))
        }
    }

    // ---- tags ---------------------------------------------------------------------------

    /// `tags_list`: by name.
    pub async fn tags_list(&self) -> Result<Vec<Tag>, CoreError> {
        self.inner.db(|s| s.tags_list())
    }

    /// `tag_create`.
    pub async fn tag_create(&self, req: TagCreateRequest) -> Result<Tag, CoreError> {
        let name = clean_name(&req.name, "name", TAG_NAME_MAX)?;
        check_color(&req.color, "color")?;
        let id = new_id();
        let tag = self
            .inner
            .db(|s| s.tag_create(&id, &name, &req.color, self.inner.now()))
            .map_err(|e| {
                if e.code == ErrorCode::InvalidArgument {
                    invalid("name", "a tag with this name already exists")
                } else {
                    e
                }
            })?;
        self.inner
            .data_changed(vec![change(DataEntity::Tag, &[&id], DataChangeOp::Upsert)]);
        Ok(tag)
    }

    /// `tag_update`.
    pub async fn tag_update(&self, req: TagUpdateRequest) -> Result<Tag, CoreError> {
        let name = req
            .name
            .as_deref()
            .map(|n| clean_name(n, "name", TAG_NAME_MAX))
            .transpose()?;
        if let Some(color) = &req.color {
            check_color(color, "color")?;
        }
        let tag = self
            .inner
            .db(|s| s.tag_update(&req.tag_id, name.as_deref(), req.color.as_deref()))
            .map_err(|e| {
                if e.code == ErrorCode::InvalidArgument {
                    invalid("name", "a tag with this name already exists")
                } else {
                    e
                }
            })?;
        self.inner.data_changed(vec![change(
            DataEntity::Tag,
            &[&req.tag_id],
            DataChangeOp::Upsert,
        )]);
        Ok(tag)
    }

    /// `tag_delete`: removed from every card.
    pub async fn tag_delete(&self, req: TagDeleteRequest) -> Result<(), CoreError> {
        self.inner.db(|s| s.tag_delete(&req.tag_id))?;
        self.inner.data_changed(vec![change(
            DataEntity::Tag,
            &[&req.tag_id],
            DataChangeOp::Delete,
        )]);
        Ok(())
    }

    // ---- views --------------------------------------------------------------------------

    /// `views_list`: the seven built-ins, with live counts over every board.
    pub async fn views_list(&self) -> Result<Vec<View>, CoreError> {
        let ctx = self.inner.read_ctx_warm().await;
        self.inner.all_views(&ctx)
    }

    /// `view_cards`: in card order, narrowed to `boardIds` when given (`commands.md` 4.6).
    pub async fn view_cards(&self, req: ViewCardsRequest) -> Result<Vec<CardSummary>, CoreError> {
        let filter = narrowed(
            self.inner.filter_of_view(&req.view_id)?,
            req.board_ids.as_ref(),
        )?;
        let ctx = self.inner.read_ctx_warm().await;
        self.inner.cards_matching(&ctx, &filter)
    }

    // ---- cost totals --------------------------------------------------------------------

    /// `costs_totals`: per card, the latest snapshot of each CLI session ID, never summed
    /// across launches; a total sums its cards.
    pub async fn costs_totals(&self, req: CostsTotalsRequest) -> Result<CostTotal, CoreError> {
        let inner = &self.inner;
        let ids: Vec<String> = match &req.scope {
            CostScope::Board { board_id } => inner.db(|s| {
                s.board_get(board_id)?
                    .ok_or(switchyard_store::StoreError::NotFound("board"))?;
                s.board_active_card_ids(board_id)
            })?,
            CostScope::View { view_id, board_ids } => {
                let filter = narrowed(inner.filter_of_view(view_id)?, board_ids.as_ref())?;
                let ctx = inner.read_ctx_warm().await;
                inner
                    .cards_matching(&ctx, &filter)?
                    .into_iter()
                    .map(|c| c.id)
                    .collect()
            }
        };
        inner.db(|s| s.cost_total(&ids))
    }

    // ---- settings -----------------------------------------------------------------------

    /// `settings_get`.
    pub async fn settings_get(&self) -> Result<Settings, CoreError> {
        self.inner.settings_for_read(self.inner.settings_now())
    }

    /// `settings_update`: ranges, the `claudePath` check, the test-mode guard, and that the
    /// `terminalApp` is installed. New timer values apply to timers started afterwards.
    pub async fn settings_update(
        &self,
        mut req: SettingsUpdateRequest,
    ) -> Result<Settings, CoreError> {
        let inner = &self.inner;
        // The global instructions (`commands.md` section 4.15) are stored normalised.
        if let Some(instructions) = &req.patch.instructions {
            req.patch.instructions = Some(crate::instructions::validated(instructions)?);
        }
        if let Some(Some(path)) = &req.patch.claude_path {
            if !is_executable_file(Path::new(path)) {
                return Err(invalid("claudePath", "not an executable file"));
            }
            if let AgentPolicy::TestOnly { fake_cli } = &inner.policy {
                let same = match (std::fs::canonicalize(path), std::fs::canonicalize(fake_cli)) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                };
                if !same {
                    return Err(invalid("claudePath", "not the fake CLI (test mode)"));
                }
            }
        }
        if let Some(id) = &req.patch.default_claude_profile_id {
            let known =
                id == BUILTIN_DEFAULT_PROFILE || inner.db(|s| s.claude_profile_get(id))?.is_some();
            if !known {
                return Err(invalid("defaultClaudeProfileId", "unknownProfile"));
            }
        }
        // Each ID names an existing, non-archived board (`commands.md` section 3); the count
        // and the duplicates are the model's.
        if let Some(ids) = &req.patch.view_space_filter
            && ids.len() <= switchyard_model::VIEW_SPACE_FILTER_MAX
        {
            let active: Vec<String> = inner
                .db(|s| s.boards_list(false))?
                .into_iter()
                .map(|b| b.id)
                .collect();
            if ids.iter().any(|id| !active.contains(id)) {
                return Err(invalid("viewSpaceFilter", "unknownBoard"));
            }
        }
        if let Some(Some(app)) = &req.patch.terminal_app {
            let dialogs = Arc::clone(&inner.dialogs);
            let name = app.clone();
            let exists = !app.trim().is_empty()
                && tokio::task::spawn_blocking(move || dialogs.app_exists(&name))
                    .await
                    .unwrap_or(false);
            if !exists {
                return Err(invalid("terminalApp", "no such application"));
            }
        }
        let urls_before = req
            .patch
            .instructions
            .is_some()
            .then(|| inner.instruction_urls());
        let settings = {
            let mut store = lock(&inner.store);
            // Under the store's lock, so a profile cannot be deleted between the check and the
            // write (`claude_profile_delete` takes the same lock).
            if let Some(id) = &req.patch.default_claude_profile_id {
                let known = id == BUILTIN_DEFAULT_PROFILE
                    || store
                        .claude_profile_get(id)
                        .map_err(CoreError::from)?
                        .is_some();
                if !known {
                    return Err(invalid("defaultClaudeProfileId", "unknownProfile"));
                }
            }
            // Reads leave archived boards out, so a write keeps the stored IDs of the boards
            // archived now: the request's list, then those (`commands.md` section 3).
            if let Some(ids) = &req.patch.view_space_filter
                && ids.len() <= switchyard_model::VIEW_SPACE_FILTER_MAX
            {
                let stored = store
                    .settings_get()
                    .map_err(CoreError::from)?
                    .view_space_filter;
                let archived: Vec<String> = store
                    .boards_list(true)
                    .map_err(CoreError::from)?
                    .into_iter()
                    .filter(|b| b.archived_at.is_some())
                    .map(|b| b.id)
                    .collect();
                let mut merged = ids.clone();
                for id in stored {
                    if archived.contains(&id) && !merged.contains(&id) {
                        merged.push(id);
                    }
                }
                merged.truncate(switchyard_model::VIEW_SPACE_FILTER_MAX);
                req.patch.view_space_filter = Some(merged);
            }
            store
                .settings_update(&req.patch, inner.now())
                .map_err(CoreError::from)?
        };
        *lock(&inner.settings) = settings.clone();
        inner.hub.set_keep_awake(settings.keep_awake);
        let config = machine_config(&settings);
        for machine in lock(&inner.machines).values_mut() {
            machine.set_config(config);
        }
        for card_id in inner.live_card_ids() {
            if let Some(handle) = lock(&inner.sessions).get(&card_id) {
                let _ = handle.tx.send(SessionMsg::SetConfig(config));
            }
        }
        inner.data_changed(vec![change(
            DataEntity::Settings,
            &["settings"],
            DataChangeOp::Upsert,
        )]);
        if urls_before.is_some_and(|before| inner.instruction_urls() != before) {
            inner.gc_instruction_cache_async().await;
        }
        inner.settings_for_read(settings)
    }

    /// `agents_list`: probes again.
    pub async fn agents_list(&self) -> Result<Vec<AgentInfo>, CoreError> {
        Ok(self.inner.agents().await)
    }
}
