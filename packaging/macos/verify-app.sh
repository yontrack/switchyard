#!/usr/bin/env bash
# Assert that a Switchyard.app bundle is complete and correctly sealed. It never launches the app.
# Usage: [EXPECTED_BUNDLE_VERSION=0.2.0-rc.412] [SIGNING=adhoc|developer-id] \
#          verify-app.sh APP EXPECTED_VERSION [EXPECTED_CDHASH]
# Prints the CDHash of the bundle as "cdhash=<hex>" on its last line, so a later job can prove
# that the app it installed is byte-for-byte the one that was built and signed.
# The quarantine attribute must be absent, except when SIGNING is developer-id: a notarized app
# keeps the attribute the cask download gave it, and Gatekeeper must accept it.
set -euo pipefail

app="${1:?usage: verify-app.sh APP EXPECTED_VERSION [EXPECTED_CDHASH]}"
expected="${2:?usage: verify-app.sh APP EXPECTED_VERSION [EXPECTED_CDHASH]}"
expected_cdhash="${3:-}"

test -d "$app" || { echo "verify-app: $app is not a directory" >&2; exit 1; }

echo "--- contents"
test -x "$app/Contents/MacOS/switchyard" || { echo "verify-app: no executable switchyard" >&2; exit 1; }
test -x "$app/Contents/MacOS/switchyard-relay" || { echo "verify-app: no executable switchyard-relay" >&2; exit 1; }
plist="$app/Contents/Info.plist"
short="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist")"
echo "CFBundleShortVersionString=$short"
[ "$short" = "$expected" ] || { echo "verify-app: bundle version $short, expected $expected" >&2; exit 1; }
# CFBundleVersion holds the full version the app was built as (0.2.0-rc.412); the About panel
# shows it next to the base version. Checked when EXPECTED_BUNDLE_VERSION is set.
long="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$plist")"
echo "CFBundleVersion=$long"
if [ -n "${EXPECTED_BUNDLE_VERSION:-}" ] && [ "$long" != "$EXPECTED_BUNDLE_VERSION" ]; then
  echo "verify-app: CFBundleVersion $long, expected $EXPECTED_BUNDLE_VERSION" >&2
  exit 1
fi
arch="$(lipo -archs "$app/Contents/MacOS/switchyard")"
echo "architectures=$arch"
[ "$arch" = "arm64" ] || { echo "verify-app: expected arm64 only, got $arch" >&2; exit 1; }

echo "--- signature"
codesign --verify --strict --verbose=2 "$app/Contents/MacOS/switchyard-relay"
codesign --verify --deep --strict --verbose=2 "$app"
info="$(codesign -dvvv "$app" 2>&1)"
echo "$info" | grep -E "Identifier|Signature|Authority|TeamIdentifier|flags|CDHash" || true
cdhash="$(echo "$info" | sed -n 's/^CDHash=//p')"
[ -n "$cdhash" ] || { echo "verify-app: no CDHash" >&2; exit 1; }
if [ -n "$expected_cdhash" ] && [ "$cdhash" != "$expected_cdhash" ]; then
  echo "verify-app: CDHash $cdhash differs from the built app's $expected_cdhash" >&2
  exit 1
fi

if [ "${SIGNING:-adhoc}" = developer-id ]; then
  echo "--- Gatekeeper (Developer ID, notarized)"
  spctl --assess --type execute --verbose=2 "$app"
else
  echo "--- quarantine attribute (expected: absent)"
  if xattr -p com.apple.quarantine "$app" 2>/dev/null; then
    echo "verify-app: quarantine attribute is set on $app" >&2
    exit 1
  fi
  echo "none"
fi
echo "cdhash=$cdhash"
