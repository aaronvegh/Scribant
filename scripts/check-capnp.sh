#!/usr/bin/env bash
# Compiles every .capnp schema in the repository, so that a schema that does not parse or
# type-check fails CI (Phase 0 step 1). Spike code is excluded: it is throwaway (spikes/README.md).
set -euo pipefail

cd "$(dirname "$0")/.."

command -v capnp >/dev/null || { echo "capnp is not installed" >&2; exit 1; }

schemas=()
while IFS= read -r -d '' file; do
  schemas+=("$file")
done < <(find crates -name '*.capnp' -print0 | sort -z)

if [ "${#schemas[@]}" -eq 0 ]; then
  echo "No .capnp schemas yet; they arrive with scribant-proto at Phase 0 step 5."
  exit 0
fi

for schema in "${schemas[@]}"; do
  echo "capnp compile $schema"
  capnp compile --import-path=crates -o- "$schema" >/dev/null
done
