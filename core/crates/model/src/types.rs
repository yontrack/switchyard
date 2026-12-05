//! Shared wire types of `commands.md` section 3 that the skeleton defines.

use serde::{Deserialize, Serialize};
use switchyard_state::EpochMs;

use crate::ids::{CardId, SessionId, WorktreeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentKind {
    ClaudeCode,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    Default,
    AcceptEdits,
    Auto,
    BypassPermissions,
    DontAsk,
    Plan,
}

/// From CLI data; never hard-coded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenSource {
    CostState,
    Transcript,
    CostStatePlusTranscript,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_creation: u64,
    pub thinking: Option<u64>,
    pub source: TokenSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CostSource {
    StatusLine,
    CostState,
}

/// An API-equivalent estimate, never a bill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    pub usd: f64,
    pub source: CostSource,
    #[serde(rename = "final")]
    pub is_final: bool,
    pub incomplete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterCapabilities {
    pub hooks: bool,
    pub resume: bool,
    pub model_selection: bool,
    pub permission_modes: bool,
    pub additional_dirs: bool,
    pub initial_prompt: bool,
    pub cost: bool,
    pub transcript: bool,
    pub attachments: bool,
    pub remote_control: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub window_size: Option<u64>,
    pub used_percentage: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitUsage {
    pub five_hour_used_percentage: Option<f64>,
    pub seven_day_used_percentage: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetadata {
    pub card_id: CardId,
    pub session_id: SessionId,
    pub model: Option<ModelInfo>,
    pub started_at: Option<EpochMs>,
    pub active_duration_ms: u64,
    pub cost: Option<CostEstimate>,
    pub tokens: Option<TokenCounts>,
    pub context: Option<ContextUsage>,
    pub rate_limits: Option<RateLimitUsage>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
    pub updated_at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub id: WorktreeId,
    pub repo_path: String,
    pub path: String,
    pub branch: String,
    pub base_ref: String,
    pub created_by_card_id: Option<CardId>,
    pub created_at: EpochMs,
    pub removed_at: Option<EpochMs>,
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeStatus {
    pub worktree_id: WorktreeId,
    pub exists: bool,
    pub dirty: bool,
    pub changed_files: u32,
    pub branch: Option<String>,
}
