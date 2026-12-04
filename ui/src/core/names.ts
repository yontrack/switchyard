import type { CoreApi } from './api';
import type { CoreEventName } from './types';

/** A `CoreApi` method that is a command (every method but the event subscription). */
export type CommandMethod = Exclude<keyof CoreApi, 'on'>;

/**
 * The single source for the command names of commands.md section 4: the `CoreApi` method and the
 * snake_case name `invoke` receives. A test checks this list against the contract text and
 * against `tauri.ts`; the compiler checks that every `CoreApi` method is listed.
 */
export const COMMAND_NAMES = {
  appSnapshot: 'app_snapshot',
  appQuit: 'app_quit',
  dialogPickDirectory: 'dialog_pick_directory',
  dialogPickFiles: 'dialog_pick_files',
  urlOpen: 'url_open',
  boardsList: 'boards_list',
  boardGet: 'board_get',
  boardCreate: 'board_create',
  boardRename: 'board_rename',
  boardReorder: 'board_reorder',
  boardArchive: 'board_archive',
  boardUnarchive: 'board_unarchive',
  boardRepositoryAdd: 'board_repository_add',
  boardRepositoryUpdate: 'board_repository_update',
  boardRepositoryRemove: 'board_repository_remove',
  boardRepositoryReorder: 'board_repository_reorder',
  boardRepositorySetPrimary: 'board_repository_set_primary',
  columnCreate: 'column_create',
  columnRename: 'column_rename',
  columnReorder: 'column_reorder',
  columnArchive: 'column_archive',
  columnUnarchive: 'column_unarchive',
  cardGet: 'card_get',
  cardCreate: 'card_create',
  cardUpdate: 'card_update',
  cardSetRepositories: 'card_set_repositories',
  cardSetDirectories: 'card_set_directories',
  cardMove: 'card_move',
  cardArchive: 'card_archive',
  cardUnarchive: 'card_unarchive',
  cardDelete: 'card_delete',
  cardSetTags: 'card_set_tags',
  cardSetColor: 'card_set_color',
  cardsSearch: 'cards_search',
  tagsList: 'tags_list',
  tagCreate: 'tag_create',
  tagUpdate: 'tag_update',
  tagDelete: 'tag_delete',
  viewsList: 'views_list',
  viewCards: 'view_cards',
  viewCreate: 'view_create',
  viewUpdate: 'view_update',
  viewReorder: 'view_reorder',
  viewDelete: 'view_delete',
  agentsList: 'agents_list',
  sessionStart: 'session_start',
  sessionResume: 'session_resume',
  sessionStop: 'session_stop',
  sessionWrite: 'session_write',
  sessionResize: 'session_resize',
  sessionMetadata: 'session_metadata',
  sessionHistory: 'session_history',
  terminalAttach: 'terminal_attach',
  terminalDetach: 'terminal_detach',
  terminalAck: 'terminal_ack',
  directoryInspect: 'directory_inspect',
  worktreeList: 'worktree_list',
  worktreeStatus: 'worktree_status',
  worktreeCreate: 'worktree_create',
  worktreeRemove: 'worktree_remove',
  costsTotals: 'costs_totals',
  settingsGet: 'settings_get',
  settingsUpdate: 'settings_update',
  githubRepositoriesList: 'github_repositories_list',
  githubLabelsList: 'github_labels_list',
  githubMilestonesList: 'github_milestones_list',
  githubIssuesList: 'github_issues_list',
  issuesImportOptions: 'issues_import_options',
  cardIssueOpen: 'card_issue_open',
  issuesImport: 'issues_import',
  cardAttachmentsAdd: 'card_attachments_add',
  cardAttachmentRemove: 'card_attachment_remove',
  cardAttachmentPreview: 'card_attachment_preview',
} as const satisfies Record<CommandMethod, string>;

/** Commands that take no request: `invoke` is called without arguments. */
export const NO_REQUEST_COMMANDS: readonly CommandMethod[] = [
  'appSnapshot',
  'tagsList',
  'viewsList',
  'agentsList',
  'settingsGet',
];

/** The event names of events.md section 3. */
export const EVENT_NAMES = {
  'sy:card-status': true,
  'sy:card-notices': true,
  'sy:session-metadata': true,
  'sy:session-exited': true,
  'sy:notification': true,
  'sy:focus-card': true,
  'sy:data-changed': true,
  'sy:quit-requested': true,
} as const satisfies Record<CoreEventName, true>;
