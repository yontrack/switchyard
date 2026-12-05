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
