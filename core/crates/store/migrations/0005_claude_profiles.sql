-- 0005_claude_profiles.sql
CREATE TABLE claude_profiles (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 100),
  config_dir  TEXT NOT NULL,                    -- absolute, '~' already expanded; never created or written by Switchyard
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX claude_profiles_name ON claude_profiles(lower(trim(name)));

ALTER TABLE boards ADD COLUMN claude_profile_id TEXT;   -- null: the app default; 'builtin:default'; or a claude_profiles.id
ALTER TABLE sessions ADD COLUMN claude_config_dir TEXT; -- recorded when the session row is created; null: no CLAUDE_CONFIG_DIR
