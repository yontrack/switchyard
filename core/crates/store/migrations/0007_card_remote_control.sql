-- 0007_card_remote_control.sql
ALTER TABLE cards ADD COLUMN remote_control INTEGER NOT NULL DEFAULT 0
  CHECK (remote_control IN (0,1));
