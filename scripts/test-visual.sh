#!/usr/bin/env bash
# Runs the story tests (decision 0016) in the pinned Playwright container, as CI does, so that
# screenshots match CI's pixel for pixel. Each story renders in WebKit in Fjord's two modes and every size
# class, with its interactions, axe and a screenshot compared with its baseline.
#
#   scripts/test-visual.sh            check against the baselines
#   scripts/test-visual.sh --update   write every baseline again; review the changes in the diff
#   scripts/test-visual.sh [--update] packages/ui/src/…/X.stories.tsx …
#                                     only these story files (and with --update only their
#                                     baselines), for when the whole run needs more memory than
#                                     Docker has
#
# The working tree (tracked files and new ones not ignored) is copied into the container, so
# nothing built inside it lands in the repository except, with --update, the baselines. When a
# comparison fails, the actual and diff images are copied to packages/ui/.vitest/attachments/.
set -euo pipefail
cd "$(dirname "$0")/.."

# Keep in step with `playwright` in packages/ui/package.json; the CI job names the same image.
image=mcr.microsoft.com/playwright:v1.65.0-noble
# CI's Linux runners are arm64 (decision 0051), as Apple silicon is, so the container runs
# natively. WebKit draws a few anti-aliased pixels differently on x86-64: on an Intel machine
# the container runs under emulation, slower but the same pixels as CI's.
platform=linux/arm64
pnpm_version=$(python3 -c 'import json; print(json.load(open("package.json"))["packageManager"].split("@")[1])')

update=false
files=()
shots=()
for arg in "$@"; do
  case "$arg" in
    --update) update=true ;;
    packages/ui/src/*.stories.tsx)
      [ -f "$arg" ] || { echo "no story file $arg" >&2; exit 2; }
      files+=("${arg#packages/ui/}")
      # A story file's baselines are in __screenshots__/<its name> beside it.
      shots+=("$(dirname "${arg#packages/ui/}")/__screenshots__/$(basename "$arg" .stories.tsx)") ;;
    *) echo "usage: $0 [--update] [packages/ui/src/…/X.stories.tsx …]" >&2; exit 2 ;;
  esac
done

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

set +e
git ls-files -z --cached --others --exclude-standard \
  | xargs -0 ls -d 2>/dev/null \
  | COPYFILE_DISABLE=1 tar --no-xattrs -c -T - -f - \
  | docker run --rm -i \
      --platform "$platform" \
      --ipc=host \
      -e CI=1 \
      -e UPDATE="$update" \
      -e FILES="${files[*]-}" \
      -e SHOTS="${shots[*]-}" \
      -e PNPM_VERSION="$pnpm_version" \
      -v scribant-pnpm-store:/pnpm-store \
      -v "$out":/out \
      "$image" \
      bash -euo pipefail -c '
        mkdir /work && cd /work && tar -x -f -
        npm install --global --silent "pnpm@$PNPM_VERSION"
        pnpm config set store-dir /pnpm-store >/dev/null
        pnpm install --frozen-lockfile --reporter=silent
        status=0
        if [ "$UPDATE" = true ] && [ -z "$FILES" ]; then
          # Every baseline is written again, so ones for stories that no longer exist go.
          find packages/ui/src -type d -name __screenshots__ -prune -exec rm -r {} +
        elif [ "$UPDATE" = true ]; then
          (cd packages/ui && rm -rf $SHOTS)
        fi
        if [ "$UPDATE" = true ]; then
          # Files first: --update takes an optional value, and would take the first file for it.
          pnpm --filter @scribant/ui test:stories $FILES --update || status=$?
        else
          pnpm --filter @scribant/ui test:stories $FILES || status=$?
        fi
        cd packages/ui
        if [ -z "$FILES" ]; then
          find src -type d -name __screenshots__ -print0 | xargs -0 -r tar -c -f /out/baselines.tar
        else
          for d in $SHOTS; do if [ -d "$d" ]; then echo "$d"; fi; done | tar -c -f /out/baselines.tar -T -
        fi
        if [ -d .vitest/attachments ]; then tar -c -f /out/attachments.tar .vitest/attachments; fi
        exit $status
      '
status=$?
set -e

# A run killed by a signal (137 when out of memory) wrote only some of the baselines: keep
# those in the checkout rather than lose the rest.
if [ "$update" = true ] && [ "$status" -ge 128 ]; then
  echo "The run was stopped (status $status); no baselines written. Run it again." >&2
elif [ "$update" = true ] && [ -f "$out/baselines.tar" ]; then
  if [ ${#files[@]} -eq 0 ]; then
    find packages/ui/src -type d -name __screenshots__ -prune -exec rm -r {} +
  else
    for d in "${shots[@]}"; do rm -rf "packages/ui/$d"; done
  fi
  tar -x -f "$out/baselines.tar" -C packages/ui
  echo "Baselines written; review them in the diff before committing."
fi
rm -rf packages/ui/.vitest/attachments
if [ -f "$out/attachments.tar" ]; then
  tar -x -f "$out/attachments.tar" -C packages/ui
  echo "Actual and diff images are in packages/ui/.vitest/attachments/."
fi
exit $status
