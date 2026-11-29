#!/usr/bin/env bash
# Render the Homebrew formula from its template.
# Usage: render-formula.sh VERSION URL SHA256 > switchyard.rb
set -euo pipefail

version="${1:?usage: render-formula.sh VERSION URL SHA256}"
url="${2:?}"
sha256="${3:?}"
template="$(dirname "$0")/switchyard.rb.in"

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "render-formula: bad version $version" >&2; exit 1; }
[[ "$sha256" =~ ^[0-9a-f]{64}$ ]] || { echo "render-formula: bad sha256" >&2; exit 1; }
[[ "$url" =~ ^(https://|file:///)[A-Za-z0-9._~:/%+@-]+$ ]] || { echo "render-formula: bad url $url" >&2; exit 1; }

# Homebrew scans the version from the URL and audits an explicit `version` as redundant, so the
# URL must carry it.
[[ "$url" == *"$version"* ]] || { echo "render-formula: the url must contain $version" >&2; exit 1; }

sed -e "s|@URL@|${url}|" -e "s|@SHA256@|${sha256}|" "$template"
