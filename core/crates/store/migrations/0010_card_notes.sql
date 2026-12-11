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
