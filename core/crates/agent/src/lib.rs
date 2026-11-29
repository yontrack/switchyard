//! `switchyard-agent`: the agent adapter traits and data types, the Claude Code and Generic
//! adapters, the relay server, the transcript tailer and the `ActivityDetector`.
//!
//! Contract: `docs/contracts/adapter.md` sections 2, 3, 5 to 7. Owner: adapter-engineer.
//!
//! SKELETON: the data types and the two traits are real definitions. No adapter, relay
//! server, tailer, detector or `parse_transcript_line` exists yet.

mod traits;
mod types;

pub use traits::{AgentAdapter, AgentSession};
pub use types::{
    AdapterError, AdapterNotice, AdapterOutput, AgentProbe, LaunchKind, LaunchRequest, LaunchSpec,
    MetadataSource, MetadataUpdate, ProbeContext, PtySize, RelayRegistration, SessionEvidence,
    SettingsLookup,
};
