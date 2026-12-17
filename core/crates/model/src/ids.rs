//! ID aliases (`commands.md` sections 1 and 3).

pub type BoardId = String;
pub type CardId = String;
pub type TagId = String;
/// One of the six built-in view IDs (`builtin:needsMe`, ...; `commands.md` section 3).
pub type ViewId = String;
/// Switchyard's session record.
pub type SessionId = String;
/// One process run.
pub type LaunchId = String;
pub type WorktreeId = String;
pub type DirectoryId = String;
/// A board repository (`commands.md` section 4.2).
pub type RepositoryId = String;
/// `#rrggbb`, lowercase hex.
pub type Color = String;
/// A file attached to a card's draft prompt (`commands.md` section 4.13).
pub type AttachmentId = String;
/// A note on a card (`commands.md` section 4.17).
pub type NoteId = String;
/// A note on a space (`commands.md` section 4.19).
pub type BoardNoteId = String;
/// A UUID, or the built-in `builtin:default` (`commands.md` section 4.14).
pub type ClaudeProfileId = String;
/// The built-in Default Claude profile: sets no `CLAUDE_CONFIG_DIR`.
pub const BUILTIN_DEFAULT_PROFILE: &str = "builtin:default";
