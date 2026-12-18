#!/usr/bin/env bash
# Assert that a CI runner has no Switchyard on it: no formula or cask, no tap, no app in
# /Applications, no `switchyard` command. For release.yml, before it installs from the tap.
set -euo pipefail

fail() {
  echo "::error::$1"
  exit 1
}

if brew list --formula switchyard >/dev/null 2>&1; then fail "the switchyard formula is installed on this runner"; fi
if brew list --cask switchyard >/dev/null 2>&1; then fail "the switchyard cask is installed on this runner"; fi
if brew tap | grep -qx "yontrack/switchyard"; then fail "yontrack/switchyard is tapped on this runner"; fi
if [ -e /Applications/Switchyard.app ] || [ -L /Applications/Switchyard.app ]; then fail "/Applications/Switchyard.app exists on this runner"; fi
if command -v switchyard >/dev/null; then fail "a switchyard command is on the PATH of this runner"; fi
echo "clean"
