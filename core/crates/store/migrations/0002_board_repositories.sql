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
