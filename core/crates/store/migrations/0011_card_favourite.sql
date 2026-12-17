-- 0011_card_favourite.sql
ALTER TABLE cards ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0 CHECK (favourite IN (0,1));
