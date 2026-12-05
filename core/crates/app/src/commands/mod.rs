//! One async method per command of `commands.md` section 4. `AppCore::open`, `request_quit`,
//! `window_focus_changed` and the test-only methods are in `core.rs`.

mod attachments;
mod cards;
mod claude_profiles;
mod flags;
pub(crate) mod common;
mod github;
mod instructions;
mod repositories;
mod sessions;
mod structure;
mod workspace;
