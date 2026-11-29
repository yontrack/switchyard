#!/usr/bin/env bash
# Notarize and staple an .app that was signed with a Developer ID identity.
# Usage: notarize.sh APP
# Environment (all required): NOTARY_APPLE_ID, NOTARY_TEAM_ID, NOTARY_PASSWORD
# (an app-specific password). Callers run this only when the secrets exist.
set -euo pipefail

app="${1:?usage: notarize.sh APP}"
: "${NOTARY_APPLE_ID:?}" "${NOTARY_TEAM_ID:?}" "${NOTARY_PASSWORD:?}"

zip="$(mktemp -d)/notarize.zip"
ditto -c -k --keepParent "$app" "$zip"
xcrun notarytool submit "$zip" \
  --apple-id "$NOTARY_APPLE_ID" --team-id "$NOTARY_TEAM_ID" \
  --password "$NOTARY_PASSWORD" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
