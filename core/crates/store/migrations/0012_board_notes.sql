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
