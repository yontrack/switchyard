#!/usr/bin/env bash
# Build the placeholder Switchyard.app for the host architecture and sign it.
# Usage: build.sh VERSION OUT_DIR
# Signing: see sign.sh (ad hoc unless Developer ID variables are set).
set -euo pipefail

version="${1:?usage: build.sh VERSION OUT_DIR}"
out="${2:?usage: build.sh VERSION OUT_DIR}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

app="$out/Switchyard.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"

# Native architecture only: Homebrew builds one bottle per architecture.
clang -O2 -Wall -Werror -mmacosx-version-min=12.0 \
  -DAPP_VERSION="\"$version\"" \
  -o "$app/Contents/MacOS/switchyard" "$here/src/main.c"
sed "s/@VERSION@/$version/g" "$here/Info.plist.in" > "$app/Contents/Info.plist"

"$here/sign.sh" "$app"
