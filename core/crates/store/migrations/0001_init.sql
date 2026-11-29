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
