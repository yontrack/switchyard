//! One async method per command of `commands.md` section 4. `AppCore::open`, `request_quit`,
//! `window_focus_changed` and the test-only methods are in `core.rs`.

mod attachments;
mod board_notes;
mod cards;
mod claude_profiles;
pub(crate) mod common;
mod flags;
mod github;
mod instructions;
mod notes;
mod repositories;
mod sessions;
mod structure;
mod workspace;
