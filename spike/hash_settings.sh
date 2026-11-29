#!/bin/sh
# THROWAWAY SPIKE CODE. Prints SHA-256 of every Claude settings file the spike
# must leave untouched. Reads file bytes for hashing only; never prints content.
# Usage: spike/hash_settings.sh > before.txt
set -eu
REPO_MAIN="$(git -C "$(dirname "$0")" worktree list --porcelain | sed -n '1s/^worktree //p')"
REPO_HERE="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
{
  find "$HOME/.claude" -type f -name 'settings*.json' 2>/dev/null
  [ -f "$HOME/.claude.json" ] && echo "$HOME/.claude.json"
  for d in "$REPO_MAIN" "$REPO_HERE"; do
    for f in "$d/.claude/settings.json" "$d/.claude/settings.local.json"; do
      echo "$f"
    done
  done
} | sort -u | while read -r f; do
  if [ -f "$f" ]; then
    printf '%s  %s\n' "$(shasum -a 256 "$f" | cut -d' ' -f1)" "$f"
  else
    printf '%s  %s\n' "ABSENT" "$f"
  fi
done
