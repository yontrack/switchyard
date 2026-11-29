#!/usr/bin/env bash
# Developer ID signing of Switchyard.app, inside out (nested code first, then the bundle), with
# the hardened runtime and a secure timestamp. Run only when the signing secrets exist: without
# them the ad hoc seal that `tauri build` applied is kept.
# Usage: sign-app.sh APP
# Environment: SIGN_IDENTITY (a "Developer ID Application: ..." identity in the default keychain).
set -euo pipefail

app="${1:?usage: sign-app.sh APP}"
: "${SIGN_IDENTITY:?SIGN_IDENTITY is required}"

sign() { codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$@"; }

# Every Mach-O file under Contents other than the main executable, deepest paths first.
while IFS= read -r f; do
  if file -b "$f" | grep -q "Mach-O"; then sign "$f"; fi
done < <(find "$app/Contents" -type f ! -path "$app/Contents/MacOS/switchyard" | awk '{ print length, $0 }' | sort -rn | cut -d' ' -f2-)
# The bundle seals the main executable and the resources.
sign "$app"
codesign --verify --deep --strict --verbose=2 "$app"
