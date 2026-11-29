//! Session metadata kept in memory while a launch runs, and `SessionMetadata` from it or from
//! the database (`commands.md` section 3, `adapter.md` section 5.8).
//!
//! Model, cost and the rest come from the CLI's own data; nothing is computed or hard-coded.
//! Every cost is an API-equivalent estimate.

use std::time::Duration;

use switchyard_agent::{MetadataSource, MetadataUpdate};
use switchyard_model::{
    ContextUsage, CostEstimate, CostSource, ModelInfo, PermissionMode, RateLimitUsage,
    SessionMetadata, TokenCounts, TokenSource,
};
use switchyard_state::EpochMs;
use switchyard_store::{NewCostSnapshot, SessionRow, Store};

/// A status-line cost is written to the database at most this often per session
/// (`schema.md` section 6); the last one before exit is always written.
pub(crate) const STATUS_LINE_COST_INTERVAL_MS: i64 = 10_000;
/// `sy:session-metadata` is throttled to one event per card per 500 ms (`events.md` section 3).
pub(crate) const METADATA_EVENT_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default)]
pub(crate) struct MetaState {
    pub model: Option<ModelInfo>,
    pub cost: Option<CostEstimate>,
    pub tokens: Option<TokenCounts>,
    pub context: Option<ContextUsage>,
    pub rate_limits: Option<RateLimitUsage>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
    pub updated_at: EpochMs,
}

/// What applying a metadata update asks the caller to persist.
#[derive(Default)]
pub(crate) struct MetaEffects {
    pub model_changed: Option<ModelInfo>,
    pub cost_snapshot: Option<NewCostSnapshot>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
    pub changed: bool,
}

impl MetaState {
    /// Merges one adapter update. `model_from_cli` says whether the status line or
    /// `SessionStart` has already given a model: the transcript's model ID fills it only when
    /// neither has (errata 17).
    pub fn apply(
        &mut self,
        update: &MetadataUpdate,
        at: EpochMs,
        model_from_cli: &mut bool,
        session_id: &str,
        launch_id: &str,
        cli_session_id: Option<&str>,
    ) -> MetaEffects {
        let mut fx = MetaEffects::default();
        // Model precedence (errata 17): the status line and `SessionStart` replace the model; a
        // transcript record only fills an empty one, and only while no CLI source has spoken.
        let chosen = if let Some(model) = update.authoritative_model() {
            *model_from_cli = true;
            Some(model)
        } else {
            update
                .fallback_model()
                .filter(|_| !*model_from_cli && self.model.is_none())
        };
        if let Some(model) = chosen
            && self.model.as_ref() != Some(model)
        {
            self.model = Some(model.clone());
            fx.model_changed = Some(model.clone());
            fx.changed = true;
        }
        if let Some(usd) = update.cost_usd {
            let source = match update.source {
                MetadataSource::StatusLine => Some(CostSource::StatusLine),
                MetadataSource::TranscriptCostState => Some(CostSource::CostState),
                _ => None,
            };
            if let Some(source) = source {
                let incomplete = update
                    .cost_incomplete
                    .unwrap_or(self.cost.as_ref().is_some_and(|c| c.incomplete));
                let estimate = CostEstimate {
                    usd,
                    source,
                    is_final: update.cost_final,
                    incomplete,
                };
                if self.cost.as_ref() != Some(&estimate) {
                    self.cost = Some(estimate);
                    fx.changed = true;
                }
                let tokens = update.tokens.as_ref().or(self.tokens.as_ref());
                fx.cost_snapshot = Some(NewCostSnapshot {
                    session_id: session_id.to_string(),
                    launch_id: launch_id.to_string(),
                    cli_session_id: cli_session_id.map(str::to_string),
                    at,
                    source,
                    is_final: update.cost_final,
                    cost_usd: usd,
                    incomplete,
                    model_id: self.model.as_ref().map(|m| m.id.clone()),
                    input_tokens: tokens.map(|t| to_i64(t.input)),
                    output_tokens: tokens.map(|t| to_i64(t.output)),
                    cache_read_tokens: tokens.map(|t| to_i64(t.cache_read)),
                    cache_creation_tokens: tokens.map(|t| to_i64(t.cache_creation)),
                    thinking_tokens: tokens.and_then(|t| t.thinking).map(to_i64),
                    total_duration_ms: update.total_duration_ms.map(to_i64),
                    api_duration_ms: update.api_duration_ms.map(to_i64),
                });
            }
        }
        if let Some(tokens) = &update.tokens
            && self.tokens.as_ref() != Some(tokens)
        {
            self.tokens = Some(tokens.clone());
            fx.changed = true;
        }
        if update.context_window_size.is_some() || update.context_used_percentage.is_some() {
            let context = ContextUsage {
                window_size: update
                    .context_window_size
                    .or(self.context.and_then(|c| c.window_size)),
                used_percentage: update
                    .context_used_percentage
                    .or(self.context.and_then(|c| c.used_percentage)),
            };
            if self.context != Some(context) {
                self.context = Some(context);
                fx.changed = true;
            }
        }
        if update.rate_limit_five_hour_pct.is_some() || update.rate_limit_seven_day_pct.is_some() {
            let rate = RateLimitUsage {
                five_hour_used_percentage: update
                    .rate_limit_five_hour_pct
                    .or(self.rate_limits.and_then(|r| r.five_hour_used_percentage)),
                seven_day_used_percentage: update
                    .rate_limit_seven_day_pct
                    .or(self.rate_limits.and_then(|r| r.seven_day_used_percentage)),
            };
            if self.rate_limits != Some(rate) {
                self.rate_limits = Some(rate);
                fx.changed = true;
            }
        }
        if let Some(version) = &update.cli_version
            && self.cli_version.as_ref() != Some(version)
        {
            self.cli_version = Some(version.clone());
            fx.cli_version = Some(version.clone());
            fx.changed = true;
        }
        if let Some(mode) = update.observed_permission_mode
            && self.observed_permission_mode != Some(mode)
        {
            self.observed_permission_mode = Some(mode);
            fx.observed_permission_mode = Some(mode);
            fx.changed = true;
        }
        if fx.changed {
            self.updated_at = at;
        }
        fx
    }
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn to_u64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// `SessionMetadata` from the in-memory state of a live or just-ended launch.
pub(crate) fn from_state(
    card_id: &str,
    session_id: &str,
    started_at: Option<EpochMs>,
    active_duration_ms: u64,
    state: &MetaState,
) -> SessionMetadata {
    SessionMetadata {
        card_id: card_id.to_string(),
        session_id: session_id.to_string(),
        model: state.model.clone(),
        started_at,
        active_duration_ms,
        cost: state.cost.clone(),
        tokens: state.tokens.clone(),
        context: state.context,
        rate_limits: state.rate_limits,
        cli_version: state.cli_version.clone(),
        observed_permission_mode: state.observed_permission_mode,
        updated_at: state.updated_at,
    }
}

/// `SessionMetadata` of a session from the database alone (after a restart, or for an earlier
/// session): context and rate limits are not stored, so they are `null`.
pub(crate) fn from_database(
    store: &Store,
    session: &SessionRow,
    now: EpochMs,
) -> switchyard_store::Result<SessionMetadata> {
    let latest = store.latest_cost_snapshot(&session.id)?;
    let launches = store.launches(&session.id)?;
    let started_at = launches.iter().map(|l| l.record.spawned_at).min();
    let (cost, tokens, updated) = match latest {
        Some(row) => {
            let s = row.snapshot;
            let tokens = match (s.input_tokens, s.output_tokens) {
                (Some(input), Some(output)) => Some(TokenCounts {
                    input: to_u64(input),
                    output: to_u64(output),
                    cache_read: s.cache_read_tokens.map_or(0, to_u64),
                    cache_creation: s.cache_creation_tokens.map_or(0, to_u64),
                    thinking: s.thinking_tokens.map(to_u64),
                    source: TokenSource::CostState,
                }),
                _ => None,
            };
            (
                Some(CostEstimate {
                    usd: s.cost_usd,
                    source: s.source,
                    is_final: s.is_final,
                    incomplete: s.incomplete,
                }),
                tokens,
                s.at,
            )
        }
        None => (None, None, session.created_at),
    };
    Ok(SessionMetadata {
        card_id: session.card_id.clone(),
        session_id: session.id.clone(),
        model: session.model.clone(),
        started_at,
        active_duration_ms: store.active_duration_ms(&session.id, now)?,
        cost,
        tokens,
        context: None,
        rate_limits: None,
        cli_version: session.cli_version.clone(),
        observed_permission_mode: session.permission_mode_observed,
        updated_at: updated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(source: MetadataSource) -> MetadataUpdate {
        MetadataUpdate {
            source,
            model: None,
            cost_usd: None,
            cost_final: false,
            cost_incomplete: None,
            tokens: None,
            total_duration_ms: None,
            api_duration_ms: None,
            context_window_size: None,
            context_used_percentage: None,
            rate_limit_five_hour_pct: None,
            rate_limit_seven_day_pct: None,
            cli_version: None,
            observed_permission_mode: None,
        }
    }

    fn model(id: &str) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            display_name: None,
        }
    }

    #[test]
    fn the_transcript_model_fills_only_when_the_cli_gave_none() {
        let mut state = MetaState::default();
        let mut from_cli = false;
        let mut u = update(MetadataSource::TranscriptUsage);
        u.model = Some(model("from-transcript"));
        let fx = state.apply(&u, 1, &mut from_cli, "s", "l", None);
        assert!(fx.model_changed.is_some());
        assert!(!from_cli);
        // The status line wins and overrides it.
        let mut u = update(MetadataSource::StatusLine);
        u.model = Some(model("from-status-line"));
        state.apply(&u, 2, &mut from_cli, "s", "l", None);
        assert_eq!(state.model.as_ref().unwrap().id, "from-status-line");
        assert!(from_cli);
        // A later transcript model is ignored.
        let mut u = update(MetadataSource::TranscriptUsage);
        u.model = Some(model("from-transcript"));
        let fx = state.apply(&u, 3, &mut from_cli, "s", "l", None);
        assert!(fx.model_changed.is_none());
        assert_eq!(state.model.as_ref().unwrap().id, "from-status-line");
    }

    #[test]
    fn costs_become_snapshots_with_their_source() {
        let mut state = MetaState::default();
        let mut from_cli = false;
        let mut u = update(MetadataSource::StatusLine);
        u.cost_usd = Some(1.25);
        let fx = state.apply(&u, 10, &mut from_cli, "s", "l", Some("cli"));
        let snap = fx.cost_snapshot.unwrap();
        assert_eq!(snap.source, CostSource::StatusLine);
        assert!(!snap.is_final);
        assert_eq!(snap.cli_session_id.as_deref(), Some("cli"));
        let mut u = update(MetadataSource::TranscriptCostState);
        u.cost_usd = Some(1.5);
        u.cost_final = true;
        let fx = state.apply(&u, 20, &mut from_cli, "s", "l", Some("cli"));
        let snap = fx.cost_snapshot.unwrap();
        assert_eq!(snap.source, CostSource::CostState);
        assert!(snap.is_final);
        assert!(state.cost.as_ref().unwrap().is_final);
    }
}
