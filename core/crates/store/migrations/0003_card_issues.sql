-- 0003_card_issues.sql
ALTER TABLE cards ADD COLUMN issue_repo TEXT;          -- 'owner/name' as gh returned it
ALTER TABLE cards ADD COLUMN issue_number INTEGER CHECK (issue_number IS NULL OR issue_number > 0);
ALTER TABLE cards ADD COLUMN issue_url TEXT;
CREATE UNIQUE INDEX cards_issue ON cards(board_id, lower(issue_repo), issue_number)
  WHERE issue_number IS NOT NULL;

ALTER TABLE boards ADD COLUMN import_column_id TEXT REFERENCES columns(id) ON DELETE SET NULL;
