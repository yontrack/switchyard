//! Registers the app commands with Tauri's permission system, so the capability file can
//! allow exactly them (`allow-<command>`). The list is the contract's (`commands.md`
//! section 4); `src/commands.rs` has the same names and a test checks they agree.

const COMMANDS: &[&str] = &[
    "app_snapshot",
    "app_quit",
    "dialog_pick_directory",
    "boards_list",
    "board_get",
    "board_create",
    "board_rename",
    "board_reorder",
    "board_archive",
    "board_unarchive",
    "column_create",
    "column_rename",
    "column_reorder",
    "column_archive",
    "column_unarchive",
    "card_get",
    "card_create",
    "card_update",
    "card_set_directories",
    "card_move",
    "card_archive",
    "card_unarchive",
    "card_delete",
    "card_set_tags",
    "card_set_color",
    "cards_search",
    "tags_list",
    "tag_create",
    "tag_update",
    "tag_delete",
    "views_list",
    "view_cards",
    "view_create",
    "view_update",
    "view_reorder",
    "view_delete",
    "agents_list",
    "session_start",
    "session_resume",
    "session_stop",
    "session_write",
    "session_resize",
    "session_metadata",
    "session_history",
    "terminal_attach",
    "terminal_detach",
    "terminal_ack",
    "directory_inspect",
    "worktree_list",
    "worktree_status",
    "worktree_create",
    "worktree_remove",
    "costs_totals",
    "settings_get",
    "settings_update",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("the Tauri build script failed: {error:#}");
    }
}
