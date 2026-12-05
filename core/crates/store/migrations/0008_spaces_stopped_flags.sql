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
