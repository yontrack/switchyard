#!/usr/bin/env bash
# Notarize and staple a Developer ID signed Switchyard.app.
# Usage: notarize-app.sh APP
# Environment (all required): NOTARY_APPLE_ID, NOTARY_TEAM_ID, NOTARY_PASSWORD (an app-specific
# password). The workflow calls this only when all of them exist.
set -euo pipefail

app="${1:?usage: notarize-app.sh APP}"
: "${NOTARY_APPLE_ID:?}" "${NOTARY_TEAM_ID:?}" "${NOTARY_PASSWORD:?}"

zip="$(mktemp -d)/notarize.zip"
ditto -c -k --keepParent "$app" "$zip"
xcrun notarytool submit "$zip" \
  --apple-id "$NOTARY_APPLE_ID" --team-id "$NOTARY_TEAM_ID" \
  --password "$NOTARY_PASSWORD" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
