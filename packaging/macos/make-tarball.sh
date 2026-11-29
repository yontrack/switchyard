#!/usr/bin/env bash
# Pack Switchyard.app and LICENSE into the archive the Homebrew formula installs, and write its
# checksum. The archive holds two top-level entries on purpose: Homebrew enters the only
# top-level directory of an archive, which would hide the .app from the formula.
# Usage: make-tarball.sh APP VERSION OUT_DIR
# Writes OUT_DIR/switchyard-VERSION.tar.gz and its .sha256. The name carries the version because
# Homebrew scans the version from the URL.
set -euo pipefail

app="${1:?usage: make-tarball.sh APP VERSION OUT_DIR}"
version="${2:?}"
out="${3:?}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
name="switchyard-${version}.tar.gz"

mkdir -p "$out"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
ditto --norsrc --noextattr --noqtn "$app" "$stage/Switchyard.app"
cp "$repo/LICENSE" "$stage/LICENSE"
# No AppleDouble files, no extended attributes: a signed bundle must unpack as it was packed.
COPYFILE_DISABLE=1 tar --no-xattrs -C "$stage" -czf "$out/$name" Switchyard.app LICENSE
(cd "$out" && shasum -a 256 "$name" > "$name.sha256")
cat "$out/$name.sha256"
