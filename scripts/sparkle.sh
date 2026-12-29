#!/usr/bin/env bash
# Fetches Sparkle, the Mac updater (decision 0050), at the pinned version, checks the archive
# against its pinned SHA-256, and unpacks it into target/sparkle/<version>/. Prints that folder.
#
# The native Mac app is built against the framework and carries it (apps/mac/build.sh runs
# this); only the published build has Sparkle's settings, so builds made on a developer's Mac
# never update themselves. The release workflow (.github/workflows/release.yml) uses Sparkle's
# tools (sign_update) from the folder this prints.
#
#   scripts/sparkle.sh
set -euo pipefail
cd "$(dirname "$0")/.."

SPARKLE_VERSION=2.10.1
SPARKLE_SHA256=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27

dir="target/sparkle/$SPARKLE_VERSION"
if [ -f "$dir/.verified" ]; then
  echo "$dir"
  exit 0
fi

rm -rf "$dir"
mkdir -p "$dir"
archive="$dir.tar.xz"
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
  --output "$archive" \
  "https://github.com/sparkle-project/Sparkle/releases/download/$SPARKLE_VERSION/Sparkle-$SPARKLE_VERSION.tar.xz"
echo "$SPARKLE_SHA256  $archive" | shasum -a 256 --check --status || {
  echo "Sparkle $SPARKLE_VERSION does not match its pinned SHA-256" >&2
  rm -f "$archive"
  exit 1
}
tar -xf "$archive" -C "$dir"
rm -f "$archive"
touch "$dir/.verified"
echo "$dir"
