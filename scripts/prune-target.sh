#!/usr/bin/env bash
# Deletes build output that no build has touched in a while, so `target` does not grow without
# end: Cargo never removes what an older build left behind. What is deleted is rebuilt if a
# build needs it again.
#
#   scripts/prune-target.sh          # older than 14 days
#   scripts/prune-target.sh 3        # older than 3 days
#   scripts/prune-target.sh --all    # everything: `cargo clean`, and the spikes' targets
set -euo pipefail
cd "$(dirname "$0")/.."
# CI keeps each runner's build output outside the checkout (decision 0095).
target="${CARGO_TARGET_DIR:-target}"

days="${1:-14}"
if [[ "$days" == "--all" ]]; then
  before=$(du -sk "$target" 2>/dev/null | cut -f1 || echo 0)
  cargo clean
  for spike in spikes/*/target; do
    [[ -d "$spike" ]] && rm -rf "$spike"
  done
  echo "Removed $((before / 1024 / 1024)) GB of build output."
  exit 0
fi
if ! [[ "$days" =~ ^[0-9]+$ ]]; then
  echo "usage: $0 [days | --all]" >&2
  exit 2
fi

before=$(du -sk "$target" 2>/dev/null | cut -f1 || echo 0)
for profile in "$target"/*/; do
  for kind in deps incremental build .fingerprint examples; do
    [[ -d "$profile$kind" ]] || continue
    find "$profile$kind" -mindepth 1 -maxdepth 1 -mtime "+$days" -exec rm -rf {} +
  done
done
after=$(du -sk "$target" 2>/dev/null | cut -f1 || echo 0)
echo "Removed $(((before - after) / 1024)) MB of build output older than $days days."
