import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toCoreError, type CoreApi } from './api';
import type { CoreEventMap, CoreEventName, TerminalFrame } from './types';

/**
 * The real core. Thin wrappers over `invoke`, `listen` and `Channel` (commands.md section 1).
 * Written in Phase 2, exercised for the first time in Phase 3: nothing here is tested against
 * a running Tauri shell yet.
 */
async function call<T>(command: string, req?: unknown): Promise<T> {
  try {
    return await (req === undefined ? invoke<T>(command) : invoke<T>(command, { req }));
  } catch (error: unknown) {
    throw toCoreError(error);
  }
}

export function createTauriCore(): CoreApi {
  return {
    appSnapshot: () => call('app_snapshot'),
    appQuit: (req) => call('app_quit', req),
    dialogPickDirectory: (req) => call('dialog_pick_directory', req),
    dialogPickFiles: (req) => call('dialog_pick_files', req),
    urlOpen: (req) => call('url_open', req),
    boardsList: (req) => call('boards_list', req),
    boardGet: (req) => call('board_get', req),
    boardCreate: (req) => call('board_create', req),
    boardRename: (req) => call('board_rename', req),
    boardReorder: (req) => call('board_reorder', req),
    boardArchive: (req) => call('board_archive', req),
    boardUnarchive: (req) => call('board_unarchive', req),
    boardRepositoryAdd: (req) => call('board_repository_add', req),
    boardRepositoryUpdate: (req) => call('board_repository_update', req),
    boardRepositoryRemove: (req) => call('board_repository_remove', req),
    boardRepositoryReorder: (req) => call('board_repository_reorder', req),
    boardRepositorySetPrimary: (req) => call('board_repository_set_primary', req),
    boardSetClaudeProfile: (req) => call('board_set_claude_profile', req),
    boardSetInstructions: (req) => call('board_set_instructions', req),
    columnCreate: (req) => call('column_create', req),
    columnRename: (req) => call('column_rename', req),
    columnReorder: (req) => call('column_reorder', req),
    columnArchive: (req) => call('column_archive', req),
    columnUnarchive: (req) => call('column_unarchive', req),
    cardGet: (req) => call('card_get', req),
    cardCreate: (req) => call('card_create', req),
    cardUpdate: (req) => call('card_update', req),
    cardSetRepositories: (req) => call('card_set_repositories', req),
    cardSetDirectories: (req) => call('card_set_directories', req),
    cardMove: (req) => call('card_move', req),
    cardArchive: (req) => call('card_archive', req),
    cardUnarchive: (req) => call('card_unarchive', req),
    cardDelete: (req) => call('card_delete', req),
    cardSetTags: (req) => call('card_set_tags', req),
    cardSetColor: (req) => call('card_set_color', req),
    cardsSearch: (req) => call('cards_search', req),
    tagsList: () => call('tags_list'),
    tagCreate: (req) => call('tag_create', req),
    tagUpdate: (req) => call('tag_update', req),
    tagDelete: (req) => call('tag_delete', req),
    viewsList: () => call('views_list'),
    viewCards: (req) => call('view_cards', req),
    viewCreate: (req) => call('view_create', req),
    viewUpdate: (req) => call('view_update', req),
    viewReorder: (req) => call('view_reorder', req),
    viewDelete: (req) => call('view_delete', req),
    agentsList: () => call('agents_list'),
    sessionStart: (req) => call('session_start', req),
    sessionResume: (req) => call('session_resume', req),
    sessionStop: (req) => call('session_stop', req),
    sessionWrite: (req) => call('session_write', req),
    sessionResize: (req) => call('session_resize', req),
    sessionMetadata: (req) => call('session_metadata', req),
    sessionHistory: (req) => call('session_history', req),
    terminalAttach: async (req, onFrame) => {
      const channel = new Channel<TerminalFrame>();
      channel.onmessage = onFrame;
      try {
        // commands.md 4.8: `req` plus the channel as `onFrame`.
        return await invoke('terminal_attach', { req, onFrame: channel });
      } catch (error: unknown) {
        throw toCoreError(error);
      }
    },
    terminalDetach: (req) => call('terminal_detach', req),
    terminalAck: (req) => call('terminal_ack', req),
    directoryInspect: (req) => call('directory_inspect', req),
    worktreeList: (req) => call('worktree_list', req),
    worktreeStatus: (req) => call('worktree_status', req),
    worktreeCreate: (req) => call('worktree_create', req),
    worktreeRemove: (req) => call('worktree_remove', req),
    worktreesRemove: (req) => call('worktrees_remove', req),
    cardOpenTerminal: (req) => call('card_open_terminal', req),
    costsTotals: (req) => call('costs_totals', req),
    settingsGet: () => call('settings_get'),
    settingsUpdate: (req) => call('settings_update', req),
    claudeProfilesList: () => call('claude_profiles_list'),
    claudeProfileCreate: (req) => call('claude_profile_create', req),
    claudeProfileUpdate: (req) => call('claude_profile_update', req),
    claudeProfileDelete: (req) => call('claude_profile_delete', req),
    instructionsPreview: (req) => call('instructions_preview', req),
    githubRepositoriesList: (req) => call('github_repositories_list', req),
    githubLabelsList: (req) => call('github_labels_list', req),
    githubMilestonesList: (req) => call('github_milestones_list', req),
    githubIssuesList: (req) => call('github_issues_list', req),
    issuesImportOptions: (req) => call('issues_import_options', req),
    cardIssueOpen: (req) => call('card_issue_open', req),
    issuesImport: (req) => call('issues_import', req),
    cardAttachmentsAdd: (req) => call('card_attachments_add', req),
    cardAttachmentRemove: (req) => call('card_attachment_remove', req),
    cardAttachmentPreview: (req) => call('card_attachment_preview', req),
    on: async <K extends CoreEventName>(name: K, handler: (payload: CoreEventMap[K]) => void) => {
      return listen<CoreEventMap[K]>(name, (event) => handler(event.payload));
    },
  };
}
