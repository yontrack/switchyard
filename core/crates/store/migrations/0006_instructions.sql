-- 0006_instructions.sql
ALTER TABLE boards ADD COLUMN instructions_text TEXT NOT NULL DEFAULT '';
ALTER TABLE boards ADD COLUMN instructions_source TEXT;  -- JSON InstructionSource {url, ref, path}, or NULL
ALTER TABLE boards ADD COLUMN ignore_global_instructions INTEGER NOT NULL DEFAULT 0
  CHECK (ignore_global_instructions IN (0,1));
ALTER TABLE session_launches ADD COLUMN instructions TEXT; -- JSON LaunchInstructions, or NULL: none passed

CREATE TABLE instruction_fetches (            -- the last fetch outcome per (url, ref), commands.md §4.15
  url          TEXT NOT NULL,
  ref          TEXT NOT NULL,                 -- '' for the remote's default branch (InstructionSource.ref null)
  commit_sha   TEXT,                          -- the cached ref's commit after the last successful fetch
  fetched_at   INTEGER,                       -- last success
  attempted_at INTEGER NOT NULL,
  error        TEXT,                          -- last attempt's error; NULL when it succeeded
  PRIMARY KEY (url, ref)
) STRICT;
