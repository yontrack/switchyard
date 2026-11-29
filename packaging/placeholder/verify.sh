#!/usr/bin/env bash
# Assert an installed Switchyard.app launches and reports the expected version.
# Usage: verify.sh APP EXPECTED_VERSION
set -euo pipefail

app="${1:?usage: verify.sh APP EXPECTED_VERSION}"
expected="${2:?usage: verify.sh APP EXPECTED_VERSION}"

echo "--- codesign"
codesign -dv --verbose=2 "$app" 2>&1 | grep -E "Identifier|Signature|Authority|TeamIdentifier|flags" || true
codesign --verify --deep --strict "$app"

echo "--- quarantine attribute (expected: absent)"
if xattr -p com.apple.quarantine "$app" 2>/dev/null; then
  echo "quarantine attribute is set on $app" >&2
  exit 1
else
  echo "none"
fi

echo "--- direct execution"
out="$("$app/Contents/MacOS/switchyard" --version)"
echo "$out"
[ "$out" = "switchyard-placeholder $expected" ]

echo "--- launch through Launch Services (open)"
marker="$(mktemp -d)/marker"
# `open -W` can fail to track a process that exits immediately (it did so
# locally), so ignore its status and poll for the marker file instead.
open -n -W "$app" --args --marker "$marker" || true
for _ in $(seq 1 20); do [ -s "$marker" ] && break; sleep 0.5; done
cat "$marker"
[ "$(cat "$marker")" = "launched $expected" ]
echo "OK"
