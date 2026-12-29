#!/usr/bin/env bash
# Writes packages/bridge/src/generated.ts from the app's command definitions
# (apps/client/src-tauri/src/commands.rs, decision 0017). CI fails when it is out of date.
set -euo pipefail
cd "$(dirname "$0")/.."
SCRIBANT_UPDATE_BRIDGE=1 cargo test --locked -p scribant-app the_bridge_is_current -- --exact bridge::tests::the_bridge_is_current
