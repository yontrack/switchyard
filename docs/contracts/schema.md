# Contract: SQLite schema

Status: draft for Gate 1. Owner of the code: core-engineer (`core/crates/store`). Wire types: `commands.md` §3.

## 1. Location, connection and migrations

- File: `<app data dir>/switchyard.sqlite3`, where the app data dir comes from the platform module (Tauri `app_data_dir()` for identifier `io.github.yontrack.switchyard`; on macOS `~/Library/Application Support/io.github.yontrack.switchyard/`). Created with mode 0600 on Unix.
- Every connection runs: `PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000; PRAGMA synchronous = NORMAL;`.
- **Migrations** are plain SQL files `core/crates/store/migrations/NNNN_<name>.sql`, numbered from `0001`, forward-only, never edited once on `main`. At start-up the store applies every file whose number is above `PRAGMA user_version`, each in one transaction that ends by setting `user_version` to its number. If `user_version` is above the highest known migration (a newer app wrote it), the app refuses to open the database and shows an error, so an older app never corrupts newer data.
- **Crate choice** is the core engineer's, within these options: `rusqlite` (bundled SQLite) with `rusqlite_migration` or a 30-line runner of the rule above; or `sqlx` with SQLite, if its migration table is kept in sync with `user_version`. The contract fixes the SQL files and the `user_version` rule, not the crate. Use bundled SQLite so the version is the same on every platform.
- Test rule: a unit test applies all migrations to an empty database and checks the final `user_version` and `PRAGMA foreign_key_check` is empty.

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
  updated_at  INTEGER NOT NULL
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
  CHECK (agent <> 'generic' OR generic_command IS NOT NULL)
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
  path               TEXT NOT NULL UNIQUE,      -- worktree folder
  branch             TEXT NOT NULL,
  base_ref           TEXT NOT NULL,             -- resolved commit SHA at creation
  created_by_card_id TEXT REFERENCES cards(id) ON DELETE SET NULL,
  created_at         INTEGER NOT NULL,
  removed_at         INTEGER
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
  permission_mode_requested TEXT,
  permission_mode_observed  TEXT,               -- last permission_mode seen in a hook payload
  cli_version               TEXT,
  session_started_seen      INTEGER NOT NULL DEFAULT 0 CHECK (session_started_seen IN (0,1)),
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
  effective_path TEXT NOT NULL,                 -- the cwd or --add-dir value actually passed
  worktree_id    TEXT REFERENCES worktrees(id) ON DELETE SET NULL,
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
  event_type   TEXT NOT NULL,                   -- MachineEventType (events.md)
  disposition  TEXT NOT NULL CHECK (disposition IN ('applied','ignored','stale')),
  state_before TEXT NOT NULL,
  state_after  TEXT NOT NULL,
  detail_json  TEXT                             -- allowlisted fields only, see §5
) STRICT;
CREATE INDEX session_events_session ON session_events(session_id, id);

CREATE TABLE settings (
  key        TEXT PRIMARY KEY,                  -- a Settings field name (commands.md §3)
  value_json TEXT NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;
```

`cards.current_session_id` references `sessions`, which is created later in the same file. SQLite resolves foreign keys at use, so the order is valid; keep it.

Missing `settings` rows mean the default from `commands.md` §3.

## 4. Ordering, archive and delete semantics

- **Ordering.** `position` is a dense integer from 0 among the non-archived siblings: boards globally, columns per board, cards per column, views globally. A reorder or move renumbers the affected siblings in one transaction (source and destination column for a card move). Archived rows keep their last position and are excluded from numbering. On unarchive, the row is appended last. Ties never exist after a committed transaction; a unit test checks it. Dense renumbering is chosen over fractional keys because columns hold tens of cards, not thousands, and it keeps the state easy to assert.
- **Archive** sets `archived_at`. It hides the row from lists, views, counts and totals (`includeArchived` shows it). Archiving a board hides its columns and cards with it, without touching their own `archived_at`. Archiving is refused for any card with a live process, a board holding one (`sessionActive`), and a column holding non-archived cards (`columnNotEmpty`).
- **Delete** exists for cards (`card_delete`), tags and custom views only. Boards and columns are archived, never deleted, in version 1.
- **Card state** columns (`state`, `state_since`, `status_json`) are written only by the session task from `StepOutput.status`, in the same transaction as the `session_events` row of that step.

## 5. What is not stored

| Not stored | Why |
| --- | --- |
| Terminal output, scrollback and screen contents | Requirement: no scrollback persistence in version 1. The screen model lives in memory only. |
| Credentials, tokens, API keys, the per-launch hook token | The app never handles credentials; the hook token lives in a 0600 file for the life of a launch (`adapter.md` §4). |
| Raw hook payloads, status line payloads, transcript records | They hold tool inputs and outputs, file contents and `last_assistant_message`. The transcript also holds `session-owner` with account and organisation UUIDs (decision 2026-11-29); it is never parsed, stored or logged. |
| Launch argv and environment | The argv holds the draft prompt (spike report §1). |
| The CLI's `prompt` field from `UserPromptSubmit` | The draft prompt is stored once, as the user wrote it, in `cards.draft_prompt`. |

`session_events.detail_json` may contain only these keys: `toolName`, `toolUseId`, `isInterrupt`, `rejectedCalls`, `error` (StopFailure type only, e.g. `rate_limit`), `reason` (SessionEnd reason, or PermissionDenied reason), `source` (SessionStart source), `notificationType`, `timer`, `generation`, `code`, `signal`, `by`, `beforeRun`, `hasInterruptedMessageId`. A unit test rejects any other key.

## 6. Write rates

- `session_events`: one row per machine input that is not a `terminalBusy`/`terminalQuiet` with `ignored` disposition. Terminal activity events that change state are stored.
- `cost_snapshots`: every `costState` value; `statusLine` values at most one per session per 10 s, plus the last one before exit.
- Retention: none in version 1. Deleting a card deletes its rows.
