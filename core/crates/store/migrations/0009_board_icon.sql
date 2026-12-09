-- 0009_board_icon.sql
ALTER TABLE boards ADD COLUMN icon_text TEXT
  CHECK (icon_text IS NULL OR length(icon_text) BETWEEN 1 AND 2);
ALTER TABLE boards ADD COLUMN icon_color TEXT
  CHECK (icon_color IS NULL OR icon_color GLOB '#[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]');
