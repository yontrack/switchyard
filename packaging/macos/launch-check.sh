#!/usr/bin/env bash
# Prove that an installed Switchyard starts. For CI runners only: it opens the app's window.
# Never run it on a developer's desktop.
#
# Usage: launch-check.sh LAUNCHER EXPECTED_VERSION
#   LAUNCHER is the `switchyard` command that the formula installs.
#
# 1. `switchyard --version` prints "switchyard EXPECTED_VERSION".
# 2. `switchyard --foreground` runs the app with SWITCHYARD_DATA_DIR on a temporary directory.
# 3. Within 60 s the log has the line "switchyard started" and the database file exists.
# 4. The process is still alive 3 s later, then it is stopped.
set -euo pipefail

launcher="${1:?usage: launch-check.sh LAUNCHER EXPECTED_VERSION}"
expected="${2:?usage: launch-check.sh LAUNCHER EXPECTED_VERSION}"

echo "--- version"
out="$("$launcher" --version)"
echo "$out"
[ "$out" = "switchyard $expected" ] || { echo "launch-check: expected 'switchyard $expected'" >&2; exit 1; }

echo "--- launch"
data="$(mktemp -d)"
log="$data/logs/switchyard.log"
SWITCHYARD_DATA_DIR="$data" "$launcher" --foreground > "$data/stdout.txt" 2> "$data/stderr.txt" &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  sleep 1
  kill -9 "$pid" 2>/dev/null || true
}
trap cleanup EXIT

started=""
for _ in $(seq 1 120); do
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "launch-check: the app exited early" >&2
    cat "$data/stderr.txt" >&2 || true
    [ -f "$log" ] && cat "$log" >&2
    exit 1
  fi
  if [ -f "$log" ] && grep -q "switchyard started" "$log" && [ -f "$data/switchyard.sqlite3" ]; then
    started=yes
    break
  fi
  sleep 0.5
done
[ -n "$started" ] || {
  echo "launch-check: no 'switchyard started' line and database within 60 s" >&2
  ls -la "$data" >&2
  cat "$data/stderr.txt" >&2 || true
  exit 1
}
echo "log line and database found"

sleep 3
kill -0 "$pid" 2>/dev/null || { echo "launch-check: the app died after starting" >&2; exit 1; }
echo "process $pid alive 3 s after start"

kill "$pid"
for _ in $(seq 1 20); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$pid" 2>/dev/null; then
  echo "launch-check: the app ignored SIGTERM" >&2
  exit 1
fi
echo "stopped"
trap - EXIT
rm -rf "$data"
echo "OK"
