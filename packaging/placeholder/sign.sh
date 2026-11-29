#!/usr/bin/env bash
# Sign an .app bundle. Ad hoc by default; Developer ID when an identity is given.
# Usage: sign.sh APP
# Environment:
#   SIGN_IDENTITY  Developer ID Application identity (name or SHA-1). Unset or
#                  empty means ad hoc signing ("-").
set -euo pipefail

app="${1:?usage: sign.sh APP}"
identity="${SIGN_IDENTITY:-}"

if [ -n "$identity" ]; then
  echo "signing $app with Developer ID identity (hardened runtime, timestamp)"
  codesign --force --deep --options runtime --timestamp --sign "$identity" "$app"
else
  echo "signing $app ad hoc"
  codesign --force --deep --sign - "$app"
fi
codesign --verify --deep --strict --verbose=2 "$app"
