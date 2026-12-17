# Contract: SQLite schema

Status: revision 14 (migration 0012, notes on a space, 2026-12-17: `board_notes`); revision 13 (migration 0011, favourite cards, 2026-12-17: `cards.favourite`); revision 12 (migration 0010, notes on a card, issue #32, 2026-12-11: `card_notes`); revision 11 (migration 0009, the space icon, 2026-12-09: `boards.icon_text`, `boards.icon_color`); revision 10 (migration 0008, spaces with fixed state columns, the `stopped` state and flags, with a backup before migrating, issue #26, 2026-12-05: columns, card positions, the import column and custom views dropped; `cards.flagged`, `cards.flag_message`, `flag_messages`; card order by creation); revision 9 (migration 0007, Remote Control per card, issue #12, 2026-12-05); revision 8 (instructions, issue #10, 2026-12-05; revision 7: Claude profiles, issue #20, 2026-12-04; revision 6: attachments on the draft prompt, issue #6, 2026-11-30; revision 5: GitHub issues imported as cards, issue #14; revision 4: board repositories, issue #4). Owner of the code: core-engineer (`core/crates/store`). Wire types: `commands.md` §3.

## 1. Location, connection and migrations

- File: `<data dir>/switchyard.sqlite3`. The data dir is `AppCoreConfig.data_dir` (`commands.md` §5): in the app, `SWITCHYARD_DATA_DIR` if set, else the per-user app data dir from the platform module for identifier `io.github.yontrack.switchyard` (on macOS `~/Library/Application Support/io.github.yontrack.switchyard/`); in tests, a temporary directory, never the per-user one. Created with mode 0600 on Unix.
- Every connection runs: `PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000; PRAGMA synchronous = NORMAL;`.
- **Migrations** are plain SQL files `core/crates/store/migrations/NNNN_<name>.sql`, numbered from `0001`, forward-only, never edited once on `main`. At start-up the store applies every file whose number is above `PRAGMA user_version`, each in one transaction that ends by setting `user_version` to its number. If `user_version` is above the highest known migration (a newer app wrote it), the app refuses to open the database and shows an error, so an older app never corrupts newer data.
- **Table rebuilds** (issue #26). A migration whose first line is exactly `-- switchyard: foreign_keys=off` rebuilds tables by SQLite's documented procedure (https://www.sqlite.org/lang_altertable.html, "Making Other Kinds Of Table Schema Changes"). The runner then, for that file only: (1) runs `PRAGMA foreign_keys = OFF` **before** `BEGIN` (the pragma is a no-op inside a transaction); (2) in the one transaction, runs the file, then `PRAGMA foreign_key_check`: if it returns any row, the transaction is rolled back and start-up fails with `storage`; else sets `user_version` and commits; (3) runs `PRAGMA foreign_keys = ON` after the commit or the rollback, whatever happened. `legacy_alter_table` stays off (its default), so `ALTER TABLE x_new RENAME TO x` leaves the other tables' `REFERENCES x` pointing at the rebuilt table. Such a file creates no view or trigger.
- **Backup before migrating** (issue #26). When the database file existed before this start, its `user_version` is 1 or more, and at least one migration is pending, the store copies the database before applying any of them, to `<data dir>/switchyard.sqlite3.pre-<NNNN>.bak`, where `NNNN` is the four-digit number of the first pending migration (`switchyard.sqlite3.pre-0008.bak` for an upgrade to issue #26). Procedure: delete a leftover `<backup name>.tmp`; run `VACUUM INTO '<backup name>.tmp'` on the open connection (a consistent copy that includes the content of the WAL, which a plain file copy can miss); set its mode to 0600 through the platform module; rename it to the backup name. An existing backup is never overwritten: if the name is taken, `-2`, `-3`, … is inserted before `.bak` (`switchyard.sqlite3.pre-0008-2.bak`) until it is free. If any step fails, the `.tmp` file is removed, **no migration runs**, the database is left as it was, and `AppCore::open` returns `storage` with a message saying the backup before migrating failed (with the I/O error kind, never database content); the app shows it and exits, as for any storage error at start-up. A new database (`user_version` 0) gets no backup. The app never deletes a backup; the user may. Backups hold prompts like the database itself, so they stay in the data directory with mode 0600.
- **Crate choice** is the core engineer's, within these options: `rusqlite` (bundled SQLite) with `rusqlite_migration` or a 30-line runner of the rule above; or `sqlx` with SQLite, if its migration table is kept in sync with `user_version`. The contract fixes the SQL files and the `user_version` rule, not the crate. Use bundled SQLite so the version is the same on every platform.
- Test rule: a unit test applies all migrations to an empty database and checks the final `user_version` and `PRAGMA foreign_key_check` is empty.
- Test rule for 0008 (issue #26): a unit test builds a database at `user_version` 7 (migrations 0001 to 0007) holding two boards, active and archived columns, cards in several columns and states (one archived, one with an issue, one with tags, directories, attachments, sessions, launches, events and cost snapshots, one whose launch has `outcome` `failed`, one with `remote_control` 1), custom views and a board with an `import_column_id`, then opens it through the store. It checks that the backup `switchyard.sqlite3.pre-0008.bak` exists with mode 0600, opens as a database at `user_version` 7 and holds the same rows; that every card, its board, state, `status_json`, `created_at`, tags, directories, repositories, attachments, sessions and `remote_control` survive unchanged, with `flagged` 0 and `flag_message` null; that every session launch and its outcome survive; that `columns` and `views` are gone; that `PRAGMA foreign_key_check` is empty and `foreign_keys` is on afterwards; and that `user_version` is 8. A second test makes the backup fail (for example by putting a non-empty directory at the backup's `.tmp` path) and checks that `user_version` is still 7 and no table changed.

## 2. Conventions

- IDs: `TEXT` UUID strings (commands.md §1). Times: `INTEGER` epoch milliseconds. Booleans: `INTEGER` 0/1 with a `CHECK`.
- Enum values are stored as their wire strings (`commands.md` §3), with `CHECK` constraints.
- `STRICT` tables (SQLite 3.37+, bundled).

## 3. Migration 0001

```sql
-- 0001_init.sql
CREATE TABLE boards (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 200),
  position    INTEGER NOT NULL,
  archived_at INTEGER,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE columns (
  id          TEXT PRIMARY KEY,
  board_id    TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 200),
  position    INTEGER NOT NULL,
  archived_at INTEGER,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  UNIQUE (id, board_id)                         -- target of the cards (column_id, board_id) foreign key
) STRICT;
CREATE INDEX columns_board ON columns(board_id, archived_at, position);

CREATE TABLE tags (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 50),
  color      TEXT NOT NULL CHECK (color GLOB '#[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]'),
  created_at INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX tags_name ON tags(name COLLATE NOCASE);

CREATE TABLE cards (
  id                 TEXT PRIMARY KEY,
  board_id           TEXT NOT NULL REFERENCES boards(id) ON DELETE RESTRICT,
  column_id          TEXT NOT NULL REFERENCES columns(id) ON DELETE RESTRICT,
  position           INTEGER NOT NULL,
  title              TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 500),
  draft_prompt       TEXT NOT NULL DEFAULT '',
  color              TEXT CHECK (color IS NULL OR color GLOB '#[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]'),
  agent              TEXT NOT NULL CHECK (agent IN ('claudeCode','generic')),
  model              TEXT,
  permission_mode    TEXT CHECK (permission_mode IS NULL OR permission_mode IN
                       ('default','acceptEdits','auto','bypassPermissions','dontAsk','plan')),
  generic_command    TEXT,                      -- JSON array of strings, generic only
  -- state: written only from state machine output (state-machine.md)
  state              TEXT NOT NULL DEFAULT 'draft' CHECK (state IN
                       ('draft','starting','running','needsPermission','waitingForMe','stuck','failed','ended')),
  state_since        INTEGER NOT NULL,
  status_json        TEXT NOT NULL,             -- full SessionStatus as JSON, for display after restart
  current_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
  archived_at        INTEGER,
  created_at         INTEGER NOT NULL,
  updated_at         INTEGER NOT NULL,
  CHECK (agent <> 'generic' OR generic_command IS NOT NULL),
  FOREIGN KEY (column_id, board_id) REFERENCES columns(id, board_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX cards_column ON cards(column_id, archived_at, position);
CREATE INDEX cards_board  ON cards(board_id, archived_at);
CREATE INDEX cards_state  ON cards(state, state_since);

CREATE TABLE card_tags (
  card_id TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  tag_id  TEXT NOT NULL REFERENCES tags(id)  ON DELETE CASCADE,
  PRIMARY KEY (card_id, tag_id)
) STRICT;
CREATE INDEX card_tags_tag ON card_tags(tag_id);

CREATE TABLE worktrees (
  id                 TEXT PRIMARY KEY,
  repo_path          TEXT NOT NULL,             -- repository root (git rev-parse --show-toplevel)
  path               TEXT NOT NULL UNIQUE,      -- worktree folder, under <data dir>/worktrees/ (adapter.md §8); kept, and reserved, after removal
  branch             TEXT NOT NULL,
  base_ref           TEXT NOT NULL,             -- resolved commit SHA at creation
  created_by_card_id TEXT REFERENCES cards(id) ON DELETE SET NULL,
  created_at         INTEGER NOT NULL,
  removed_at         INTEGER                    -- set by worktree_remove; cleared when the worktree is recreated (§4)
) STRICT;
CREATE INDEX worktrees_repo ON worktrees(repo_path);

CREATE TABLE card_directories (
  id          TEXT PRIMARY KEY,
  card_id     TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  role        TEXT NOT NULL CHECK (role IN ('primary','additional')),
  position    INTEGER NOT NULL,
  path        TEXT NOT NULL,
  mode        TEXT NOT NULL CHECK (mode IN ('inPlace','newWorktree')),
  branch_name TEXT,
  base_ref    TEXT,
  worktree_id TEXT REFERENCES worktrees(id) ON DELETE SET NULL,
  CHECK (mode = 'newWorktree' OR (branch_name IS NULL AND worktree_id IS NULL)),
  CHECK (mode = 'inPlace' OR branch_name IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX card_directories_primary ON card_directories(card_id) WHERE role = 'primary';
CREATE INDEX card_directories_card ON card_directories(card_id, role, position);

CREATE TABLE views (
  id          TEXT PRIMARY KEY,                 -- custom views only; built-ins are not stored
  name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 200),
  filter_json TEXT NOT NULL,                    -- CardFilter as JSON
  display     TEXT NOT NULL CHECK (display IN ('list','boardByState')),
  position    INTEGER NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;

CREATE TABLE sessions (
  id                        TEXT PRIMARY KEY,
  card_id                   TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  agent                     TEXT NOT NULL CHECK (agent IN ('claudeCode','generic')),
  cli_session_id            TEXT,               -- UUID passed with --session-id; NULL for generic
  model_requested           TEXT,
  model_id                  TEXT,               -- last model.id seen from the CLI
  model_display_name        TEXT,
  permission_mode_requested TEXT CHECK (permission_mode_requested IS NULL OR permission_mode_requested IN
                              ('default','acceptEdits','auto','bypassPermissions','dontAsk','plan')),
  permission_mode_observed  TEXT CHECK (permission_mode_observed IS NULL OR permission_mode_observed IN
                              ('default','acceptEdits','auto','bypassPermissions','dontAsk','plan')),
                                                -- last permission_mode seen in a payload; 'manual' is stored as 'default'
  cli_version               TEXT,
  cli_session_confirmed_by  TEXT CHECK (cli_session_confirmed_by IS NULL OR cli_session_confirmed_by IN
                              ('sessionStart','hook','statusLine','transcript')),  -- first session evidence, commands.md §4.7
  created_at                INTEGER NOT NULL,
  ended_at                  INTEGER
) STRICT;
CREATE INDEX sessions_card ON sessions(card_id, created_at);
CREATE INDEX sessions_cli  ON sessions(cli_session_id);

CREATE TABLE session_directories (              -- snapshot of the card's directories at first launch
  session_id     TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  role           TEXT NOT NULL CHECK (role IN ('primary','additional')),
  position       INTEGER NOT NULL,
  requested_path TEXT NOT NULL,
  effective_path TEXT NOT NULL,                 -- the cwd or --add-dir value passed at first launch (history)
  worktree_id    TEXT REFERENCES worktrees(id) ON DELETE SET NULL,  -- resume path source, see §4
  PRIMARY KEY (session_id, role, position)
) STRICT;

CREATE TABLE session_launches (
  id                TEXT PRIMARY KEY,
  session_id        TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  kind              TEXT NOT NULL CHECK (kind IN ('fresh','resume')),
  spawned_at        INTEGER NOT NULL,
  session_start_at  INTEGER,
  exited_at         INTEGER,
  exit_code         INTEGER,
  exit_signal       INTEGER,
  stop_requested_by TEXT CHECK (stop_requested_by IS NULL OR stop_requested_by IN ('user','appQuit')),
  session_end_reason TEXT,
  outcome           TEXT CHECK (outcome IS NULL OR outcome IN ('ended','failed')),
  degraded          INTEGER NOT NULL DEFAULT 0 CHECK (degraded IN (0,1)),
  cli_version       TEXT
) STRICT;
CREATE INDEX session_launches_session ON session_launches(session_id, spawned_at);

CREATE TABLE cost_snapshots (
  id                    INTEGER PRIMARY KEY,
  session_id            TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  launch_id             TEXT NOT NULL REFERENCES session_launches(id) ON DELETE CASCADE,
  cli_session_id        TEXT,
  at                    INTEGER NOT NULL,
  source                TEXT NOT NULL CHECK (source IN ('statusLine','costState')),
  is_final              INTEGER NOT NULL CHECK (is_final IN (0,1)),
  cost_usd              REAL NOT NULL,          -- API-equivalent estimate
  incomplete            INTEGER NOT NULL DEFAULT 0 CHECK (incomplete IN (0,1)),
  model_id              TEXT,
  input_tokens          INTEGER,
  output_tokens         INTEGER,
  cache_read_tokens     INTEGER,
  cache_creation_tokens INTEGER,
  thinking_tokens       INTEGER,
  total_duration_ms     INTEGER,
  api_duration_ms       INTEGER
) STRICT;
CREATE INDEX cost_snapshots_session ON cost_snapshots(session_id, at);

CREATE TABLE session_events (
  id           INTEGER PRIMARY KEY,
  session_id   TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  launch_id    TEXT NOT NULL REFERENCES session_launches(id) ON DELETE CASCADE,
  at           INTEGER NOT NULL,
  source       TEXT NOT NULL CHECK (source IN ('hook','statusLine','transcript','terminal','process','timer','app')),
  event_type   TEXT NOT NULL,                   -- MachineEventType (events.md), the `type` tag of MachineEvent
  disposition  TEXT NOT NULL CHECK (disposition IN ('applied','ignored','stale')),
  state_before TEXT NOT NULL,
  state_after  TEXT NOT NULL,
  row_id       TEXT,                            -- StepOutput.row, e.g. 'T17'; NULL under D0
  detail_json  TEXT NOT NULL                    -- the event's fields, see §5
) STRICT;
CREATE INDEX session_events_session ON session_events(session_id, id);

CREATE TABLE settings (
  key        TEXT PRIMARY KEY,                  -- a Settings field name (commands.md §3)
  value_json TEXT NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;
```

`cards.current_session_id` references `sessions`, which is created later in the same file. SQLite resolves foreign keys at use, so the order is valid; keep it.

Migration 0008 (§3g) drops `columns`, `views`, `cards.column_id`, `cards.position` and the `cards_column` index; the text above is the file as it stays on disk.

Missing `settings` rows mean the default from `commands.md` §3.

## 3a. Migration 0002: board repositories

Issue #4. Schema only, no data migration: existing boards start with no repositories, and existing cards keep their stored directories (`uses_board_repositories = 0`).

```sql
-- 0002_board_repositories.sql
CREATE TABLE board_repositories (
  id            TEXT PRIMARY KEY,
  board_id      TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  position      INTEGER NOT NULL,
  path          TEXT NOT NULL,                  -- repository top level
  display_name  TEXT,
  base_ref      TEXT,
  branch_prefix TEXT NOT NULL DEFAULT 'sy/',
  is_primary    INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0,1)),
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX board_repositories_board ON board_repositories(board_id, position);
CREATE UNIQUE INDEX board_repositories_primary ON board_repositories(board_id) WHERE is_primary = 1;

CREATE TABLE card_repositories (                -- which board repositories a card that follows its board uses
  card_id             TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  board_repository_id TEXT NOT NULL REFERENCES board_repositories(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, board_repository_id)
) STRICT;
CREATE INDEX card_repositories_repository ON card_repositories(board_repository_id);

ALTER TABLE cards ADD COLUMN uses_board_repositories INTEGER NOT NULL DEFAULT 0
  CHECK (uses_board_repositories IN (0,1));
ALTER TABLE card_directories ADD COLUMN board_repository_id TEXT
  REFERENCES board_repositories(id) ON DELETE SET NULL;
```

- Removing a board repository deletes it: its `card_repositories` rows go with it (the repository is unchecked on draft cards), and stored `card_directories` keep their path with `board_repository_id` set to null.
- `board_repositories.position` follows the ordering rule of §4, per board.
- `card_directories` of a card with `uses_board_repositories = 1` are written at `session_start` step 3 (`commands.md` §4.7), never by the UI.

## 3b. Migration 0003: GitHub issues

Issue #14 (`commands.md` §4.12). Schema only, no data migration: existing cards have no issue.

```sql
-- 0003_card_issues.sql
ALTER TABLE cards ADD COLUMN issue_repo TEXT;          -- 'owner/name' as gh returned it
ALTER TABLE cards ADD COLUMN issue_number INTEGER CHECK (issue_number IS NULL OR issue_number > 0);
ALTER TABLE cards ADD COLUMN issue_url TEXT;
CREATE UNIQUE INDEX cards_issue ON cards(board_id, lower(issue_repo), issue_number)
  WHERE issue_number IS NOT NULL;

ALTER TABLE boards ADD COLUMN import_column_id TEXT REFERENCES columns(id) ON DELETE SET NULL;
```

- The three `issue_*` columns are all null or all set; the store writes them only in `issues_import`, together.
- `cards_issue` covers archived cards too, so an issue is at most once per board, whatever the cards' state (the "already on the board" rule). `card_move` to a board that has the issue fails on it, and the core maps that to `invalidArgument` (`reason: 'issueAlreadyOnBoard'`) after checking first.
- `boards.import_column_id` was the board's last import column. Migration 0008 drops it (§3g): issues are imported as drafts, in the Draft column.
- The template history is the `settings` row with key `issueImportTemplates`, `value_json` a JSON array of strings. It is the one key that is not a `Settings` field, and `settings_get` ignores it.

## 3c. Migration 0004: attachments

Issue #6 (`commands.md` §4.13). Schema only, no data migration.

```sql
-- 0004_card_attachments.sql
CREATE TABLE card_attachments (
  id          TEXT PRIMARY KEY,
  card_id     TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,                  -- order of addition, dense from 0 per card
  name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
  size_bytes  INTEGER NOT NULL CHECK (size_bytes BETWEEN 0 AND 20971520),
  kind        TEXT NOT NULL CHECK (kind IN ('image','pdf','other')),
  warning     TEXT CHECK (warning IS NULL OR warning IN ('unreadableFormat','textTooLarge')),
  created_at  INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX card_attachments_name ON card_attachments(card_id, lower(name));
CREATE INDEX card_attachments_card ON card_attachments(card_id, position);
```

- The file of a row is `<data dir>/attachments/<card_id>/<name>`; no path is stored. The files are the only data Switchyard keeps outside the database.
- Removing a row renumbers the card's remaining positions in the same transaction.

## 3d. Migration 0005: Claude profiles

Issue #20 (`commands.md` §4.14). Schema only, no data migration: existing boards follow the app default (`claude_profile_id` null), the app default is the built-in Default profile, and existing sessions have no profile directory (`claude_config_dir` null), so they resume exactly as before.

```sql
-- 0005_claude_profiles.sql
CREATE TABLE claude_profiles (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 100),
  config_dir  TEXT NOT NULL,                    -- absolute, '~' already expanded; never created or written by Switchyard
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX claude_profiles_name ON claude_profiles(lower(trim(name)));

ALTER TABLE boards ADD COLUMN claude_profile_id TEXT;   -- null: the app default; 'builtin:default'; or a claude_profiles.id
ALTER TABLE sessions ADD COLUMN claude_config_dir TEXT; -- recorded when the session row is created; null: no CLAUDE_CONFIG_DIR
```

- `boards.claude_profile_id` has no foreign key, because it may hold the built-in ID `builtin:default`, which has no row. The core checks it on write and refuses to delete a profile that a board or the app default names (`commands.md` §4.14). Archived boards count as users.
- The app default is the `settings` row with key `defaultClaudeProfileId` (a `Settings` field), absent = `builtin:default`.
- `sessions.claude_config_dir` is a copy of the path, not a profile reference: editing or deleting a profile never changes a recorded session. It is written once, in the `INSERT` of the session row, and never updated.
- Profiles are listed by `lower(name)`; there is no `position`.

## 3e. Migration 0006: instructions

Issue #10 (`commands.md` §4.15). Schema only: existing boards get no instructions and use the global ones; existing launches have none recorded.

```sql
-- 0006_instructions.sql
ALTER TABLE boards ADD COLUMN instructions_text TEXT NOT NULL DEFAULT '';
ALTER TABLE boards ADD COLUMN instructions_source TEXT;  -- JSON InstructionSource {url, ref, path}, or NULL
ALTER TABLE boards ADD COLUMN ignore_global_instructions INTEGER NOT NULL DEFAULT 0
  CHECK (ignore_global_instructions IN (0,1));
ALTER TABLE session_launches ADD COLUMN instructions TEXT; -- JSON LaunchInstructions, or NULL: none passed

CREATE TABLE instruction_fetches (            -- the last fetch outcome per (url, ref), commands.md §4.15
  url          TEXT NOT NULL,
  ref          TEXT NOT NULL,                 -- '' for the remote's default branch (InstructionSource.ref null)
  commit_sha   TEXT,                          -- the cached ref's commit after the last successful fetch
  fetched_at   INTEGER,                       -- last success
  attempted_at INTEGER NOT NULL,
  error        TEXT,                          -- last attempt's error; NULL when it succeeded
  PRIMARY KEY (url, ref)
) STRICT;
```

- The global instructions are the `settings` row with key `instructions` (a `Settings` field), absent = `{ "text": "", "source": null }`.
- `boards.instructions_source` is JSON with the wire keys (`url`, `ref`, `path`).
- `session_launches.instructions` holds the hash, the size and the source commits, never the text.
- The bare cache repositories under `<data dir>/instruction-sources/` are the only other data kept outside the database. They hold copies of remote repositories, never credentials.
## 3f. Migration 0007: Remote Control

Issue #12 (`commands.md` §4.7). Existing cards start with the switch off. `settings.defaultRemoteControl` is a `settings` row like the others and needs no migration.

```sql
-- 0007_card_remote_control.sql
ALTER TABLE cards ADD COLUMN remote_control INTEGER NOT NULL DEFAULT 0
  CHECK (remote_control IN (0,1));
```

- Never 1 for a Generic card: the store checks it on write (`CHECK (agent <> 'generic' OR remote_control = 0)` cannot be added by `ALTER TABLE`, so the core enforces it and a unit test covers it).
- Whether Remote Control is active, and a pending command, are live state, never stored.

## 3g. Migration 0008: spaces, the `stopped` state and flags

Issue #26 (`commands.md` §3 state groups and card order, §4.16). The file starts with the marker of §1, so it runs with foreign keys off, in one transaction, followed by `foreign_key_check`; the backup of §1 is taken first (`switchyard.sqlite3.pre-0008.bak`). It rebuilds `boards` (to drop `import_column_id`, which references `columns`: SQLite cannot drop a column used by a foreign key), `cards` (to drop `column_id` and `position`, add the flag and allow `stopped`, keeping 0007's `remote_control`) and `session_launches` (to allow the `stopped` outcome), then drops `columns` and `views`. Each rebuild creates the new table, copies every row with an explicit column list, drops the old table and renames the new one; the indexes of a dropped table go with it and are created again.

```sql
-- switchyard: foreign_keys=off
-- 0008_spaces_stopped_flags.sql

CREATE TABLE boards_new (
  id                         TEXT PRIMARY KEY,
  name                       TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 200),
  position                   INTEGER NOT NULL,
  archived_at                INTEGER,
  created_at                 INTEGER NOT NULL,
  updated_at                 INTEGER NOT NULL,
  claude_profile_id          TEXT,
  instructions_text          TEXT NOT NULL DEFAULT '',
  instructions_source        TEXT,
  ignore_global_instructions INTEGER NOT NULL DEFAULT 0 CHECK (ignore_global_instructions IN (0,1))
) STRICT;
INSERT INTO boards_new (id, name, position, archived_at, created_at, updated_at, claude_profile_id,
                        instructions_text, instructions_source, ignore_global_instructions)
  SELECT id, name, position, archived_at, created_at, updated_at, claude_profile_id,
         instructions_text, instructions_source, ignore_global_instructions
  FROM boards;

CREATE TABLE cards_new (
  id                      TEXT PRIMARY KEY,
  board_id                TEXT NOT NULL REFERENCES boards(id) ON DELETE RESTRICT,
  title                   TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 500),
  draft_prompt            TEXT NOT NULL DEFAULT '',
  color                   TEXT CHECK (color IS NULL OR color GLOB '#[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]'),
  agent                   TEXT NOT NULL CHECK (agent IN ('claudeCode','generic')),
  model                   TEXT,
  permission_mode         TEXT CHECK (permission_mode IS NULL OR permission_mode IN
                            ('default','acceptEdits','auto','bypassPermissions','dontAsk','plan')),
  generic_command         TEXT,
  state                   TEXT NOT NULL DEFAULT 'draft' CHECK (state IN
                            ('draft','starting','running','needsPermission','waitingForMe','stuck','failed','ended','stopped')),
  state_since             INTEGER NOT NULL,
  status_json             TEXT NOT NULL,
  current_session_id      TEXT REFERENCES sessions(id) ON DELETE SET NULL,
  archived_at             INTEGER,
  created_at              INTEGER NOT NULL,     -- the card order key, with id (commands.md §3)
  updated_at              INTEGER NOT NULL,
  uses_board_repositories INTEGER NOT NULL DEFAULT 0 CHECK (uses_board_repositories IN (0,1)),
  issue_repo              TEXT,
  issue_number            INTEGER CHECK (issue_number IS NULL OR issue_number > 0),
  issue_url               TEXT,
  remote_control          INTEGER NOT NULL DEFAULT 0 CHECK (remote_control IN (0,1)),
  flagged                 INTEGER NOT NULL DEFAULT 0 CHECK (flagged IN (0,1)),
  flag_message            TEXT CHECK (flag_message IS NULL OR length(flag_message) BETWEEN 1 AND 200),
  CHECK (agent <> 'generic' OR generic_command IS NOT NULL),
  CHECK (flagged = 1 OR flag_message IS NULL)
) STRICT;
INSERT INTO cards_new (id, board_id, title, draft_prompt, color, agent, model, permission_mode, generic_command,
                       state, state_since, status_json, current_session_id, archived_at, created_at, updated_at,
                       uses_board_repositories, issue_repo, issue_number, issue_url, remote_control)
  SELECT id, board_id, title, draft_prompt, color, agent, model, permission_mode, generic_command,
         state, state_since, status_json, current_session_id, archived_at, created_at, updated_at,
         uses_board_repositories, issue_repo, issue_number, issue_url, remote_control
  FROM cards;

CREATE TABLE session_launches_new (
  id                 TEXT PRIMARY KEY,
  session_id         TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  kind               TEXT NOT NULL CHECK (kind IN ('fresh','resume')),
  spawned_at         INTEGER NOT NULL,
  session_start_at   INTEGER,
  exited_at          INTEGER,
  exit_code          INTEGER,
  exit_signal        INTEGER,
  stop_requested_by  TEXT CHECK (stop_requested_by IS NULL OR stop_requested_by IN ('user','appQuit')),
  session_end_reason TEXT,
  outcome            TEXT CHECK (outcome IS NULL OR outcome IN ('ended','stopped','failed')),
  degraded           INTEGER NOT NULL DEFAULT 0 CHECK (degraded IN (0,1)),
  cli_version        TEXT,
  instructions       TEXT
) STRICT;
INSERT INTO session_launches_new (id, session_id, kind, spawned_at, session_start_at, exited_at, exit_code,
                                  exit_signal, stop_requested_by, session_end_reason, outcome, degraded,
                                  cli_version, instructions)
  SELECT id, session_id, kind, spawned_at, session_start_at, exited_at, exit_code,
         exit_signal, stop_requested_by, session_end_reason, outcome, degraded,
         cli_version, instructions
  FROM session_launches;

DROP TABLE views;
DROP TABLE cards;
DROP TABLE session_launches;
DROP TABLE boards;
DROP TABLE columns;

ALTER TABLE boards_new RENAME TO boards;
ALTER TABLE cards_new RENAME TO cards;
ALTER TABLE session_launches_new RENAME TO session_launches;

CREATE INDEX cards_board ON cards(board_id, archived_at, created_at, id);
CREATE INDEX cards_state ON cards(state, state_since);
CREATE UNIQUE INDEX cards_issue ON cards(board_id, lower(issue_repo), issue_number)
  WHERE issue_number IS NOT NULL;
CREATE INDEX session_launches_session ON session_launches(session_id, spawned_at);

CREATE TABLE flag_messages (                    -- the recent flag messages, commands.md §4.16
  message      TEXT PRIMARY KEY CHECK (length(message) BETWEEN 1 AND 200),  -- trimmed, as stored on the card
  last_used_at INTEGER NOT NULL
) STRICT;
```

- **No data is converted.** Every card keeps its state: a card that ended through an app quit or a crash before this version stays `ended`, because only the state machine writes card state (`state-machine.md`); from this version on, those cases end `stopped`. Cards keep their `created_at`, which every card already has (0001), so no back-fill is needed; their old column and position are dropped.
- `session_launches.outcome` is the card's state after the launch's exit: `ended`, `stopped` (T28e, and a launch closed by `processLost`, T29) or `failed`.
- `flag_messages` holds at most 10 rows: the store inserts or updates the row (`last_used_at` = the command's time) and deletes the rows beyond the 10 most recent in the same transaction as the card update (`commands.md` §4.16). `flag_messages_list` reads them by `last_used_at` descending, then `message` ascending.
- `cards.flag_message` is null when `flagged` is 0. Its length is in characters (SQLite `length` of `TEXT`), as `commands.md` §4.16 counts them.
- The new `Settings` fields `cardDetail`, `panelCollapsed` and `viewSpaceFilter` are `settings` rows with their field names as keys, like the others; an absent row is the default (`commands.md` §3), so no schema change is needed.

## 3h. Migration 0009: the space icon

`commands.md` §4.2 "Space icon". Schema only: existing boards get null in both columns, so their icon stays derived from the name and ID as before.

```sql
-- 0009_board_icon.sql
ALTER TABLE boards ADD COLUMN icon_text TEXT
  CHECK (icon_text IS NULL OR length(icon_text) BETWEEN 1 AND 2);
ALTER TABLE boards ADD COLUMN icon_color TEXT
  CHECK (icon_color IS NULL OR icon_color GLOB '#[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]');
```

- `length` of `TEXT` counts characters, as the core does (`chars().count()`). The core also refuses whitespace and control characters, which a `CHECK` does not cover.

## 3i. Migration 0010: notes on a card

Issue #32 (`commands.md` §4.17). Schema only, no data migration.

```sql
-- 0010_card_notes.sql
CREATE TABLE card_notes (
  id          TEXT PRIMARY KEY,
  card_id     TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
  body        TEXT NOT NULL CHECK (length(body) > 0 AND length(CAST(body AS BLOB)) <= 65536),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  CHECK (updated_at >= created_at)
) STRICT;
CREATE INDEX card_notes_card ON card_notes(card_id, created_at);
```

- `body` is stored exactly as typed (not trimmed). The core refuses a body that is empty after trim, or over 65,536 bytes in UTF-8, before the `CHECK` would.
- Archive, unarchive and `card_move` never touch a card's notes. Deleting the card deletes them (cascade).

## 3j. Migration 0011: favourite cards

`commands.md` §4.18. Schema only; every existing card starts as not a favourite.

```sql
-- 0011_card_favourite.sql
ALTER TABLE cards ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0 CHECK (favourite IN (0,1));
```

- Archive, unarchive and `card_move` never touch `favourite`.

## 3k. Migration 0012: notes on a space

`commands.md` §4.19. Schema only, no data migration.

```sql
-- 0012_board_notes.sql
CREATE TABLE board_notes (
  id          TEXT PRIMARY KEY,
  board_id    TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  body        TEXT NOT NULL CHECK (length(body) > 0 AND length(CAST(body AS BLOB)) <= 65536),
  position    INTEGER NOT NULL CHECK (position >= 0),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  CHECK (updated_at >= created_at)
) STRICT;
CREATE INDEX board_notes_board ON board_notes(board_id, position);
```

- `body` is stored exactly as typed. The core refuses a body that is empty after trim, or over 65,536 bytes in UTF-8, before the `CHECK` would.
- No `UNIQUE (board_id, position)`: renumbering in one transaction would trip it midway. Dense positions are the core's invariant, checked by a unit test.
- The *starting* mark of `board_note_start` is in memory only.
- Boards are never deleted in version 1; the cascade is there for completeness.

## 4. Ordering, archive and delete semantics

- **Ordering.** Three kinds of rows are positioned, and only these (issue #26; space notes 2026-12-17): boards globally, board repositories per board, and space notes per board (`board_notes`, all rows of the board, archived board or not). Their `position` is a dense integer from 0 among the non-archived siblings. A reorder renumbers the affected siblings in one transaction. Archived boards keep their last position and are excluded from numbering. On unarchive, the board is appended last. Ties never exist after a committed transaction; a unit test checks it. Dense renumbering is chosen over fractional keys because the lists are short and it keeps the state easy to assert. (`card_directories.position` and `card_attachments.position` are the order within one card, not user-ordered siblings.)
- **Card notes** (issue #32) are not positioned: newest first, by `created_at` descending, then `id` descending. Editing a note never moves it.
- **Cards are not positioned.** They are ordered by `created_at` ascending, then `id` ascending (`commands.md` §3), in every list; nothing reorders them, and archive, unarchive and move keep `created_at`.
- **Archive** sets `archived_at`. It hides the row from lists, views, counts and totals (`includeArchived` shows it). Archiving a board hides its cards with it, without touching their own `archived_at`. Archiving is refused for any card with a live process and for a board holding one (`sessionActive`).
- **Delete** exists for cards (`card_delete`) and tags only. Boards are archived, never deleted, in version 1.
- **Card state** columns (`state`, `state_since`, `status_json`) are written only by the session task from `StepOutput.status`, in the same transaction as the `session_events` row of that step. They serve the next start-up (`SessionMachine::restore`); live reads come from memory (events.md §2). A step with only `signal_changed` updates `status_json` at most once per 15 s.
- **Session directories on resume.** A resume passes, per `session_directories` row, the `path` of the `worktrees` row named by `worktree_id`, or `effective_path` when `worktree_id` is null (`commands.md` §4.7, `adapter.md` §6). **Recreating a removed worktree** (decided at Gate 1, 2026-11-29; `commands.md` §4.9) re-adds it at the same `path` and revives the same row: `UPDATE worktrees SET removed_at = NULL WHERE id = :id`, nothing else. No `worktrees` row is inserted, and neither `card_directories.worktree_id` nor `session_directories.worktree_id` is rewritten, so a resume resolves to the same folder as before. `effective_path` is never rewritten. A `worktrees` row is never deleted by the app, so a removed row keeps its `path` reserved under `UNIQUE`.

## 5. What is not stored

| Not stored | Why |
| --- | --- |
| Terminal output, scrollback and screen contents | Requirement: no scrollback persistence in version 1. The screen model lives in memory only. |
| Credentials, tokens, API keys, the per-launch hook token | The app never handles credentials; the hook token lives in a 0600 file for the life of a launch (`adapter.md` §4). |
| Raw hook payloads, status line payloads, transcript records | They hold tool inputs and outputs, file contents and `last_assistant_message`. The transcript also holds `session-owner` with account and organisation UUIDs (decision 2026-11-29); it is never parsed, stored or logged. |
| Launch argv and environment | The argv holds the draft prompt (spike report §1). |
| The CLI's `prompt` field from `UserPromptSubmit` | The draft prompt is stored once, as the user wrote it, in `cards.draft_prompt`. |

`session_events` is replayable: `(at, event_type, detail_json)` deserialises back to the exact `MachineInput` (`state-machine.md` §3), because `detail_json` is the serialised `MachineEvent` without its `type` tag. Its keys are therefore exactly the event fields of `state-machine.md` §4: `resume`, `initialPrompt`, `hooksExpected`, `source`, `subagent`, `toolUseId`, `toolName`, `isInterrupt`, `rejectedCalls`, `backgroundTasks` (a count, issue #25), `reason`, `error`, `name`, `beforeRun`, `hasInterruptedMessageId`, `by`, `code`, `signal`, `timer`, `generation` (`{}` for events without fields). None holds prompt, tool input or terminal content: `reason` is the `SessionEnd` reason or the auto-mode classifier's denial reason, `error` the `StopFailure` error type, `name` the hook name (`Notification:<type>`). A unit test round-trips every `MachineEvent` variant through a row and rejects any other key.

## 6. Write rates

- `session_events`: one row per machine input fed while the card has a current session, whatever its disposition (needed for replay, including the `terminal_busy` level and the timer generations). Bounded by the sources: terminal events are edges (at most one per 2 s while busy), status line payloads are debounced by the CLI at 300 ms, `transcriptActivity` is at most one per second.
- `cost_snapshots`: every `costState` value; `statusLine` values at most one per session per 10 s, plus the last one before exit.
- `card_notes`: one write per debounced save from the UI (about one every 400 ms at most while typing).
- `board_notes`: the same as `card_notes`, plus a renumbering of the space's notes on each create, move, delete and start.
- Retention: none in version 1. Deleting a card deletes its rows, notes included.
