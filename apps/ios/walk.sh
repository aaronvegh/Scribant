#!/usr/bin/env bash
# Walks the app in a simulator as a list of steps says, keeping pictures (UITests/Walk.swift):
# for looking at a change where no hand can try it, as on the iPhone Duo's simulator, open.
#
#   apps/ios/walk.sh SIMULATOR STEPS PICTURES [DATA]
#
# STEPS is a file of steps, one a line (see Walk.swift). PICTURES is where its pictures go.
# DATA is an enrolled CLI's data folder, to walk its org without joining; one process may use
# a data folder at a time. The app must have been built (apps/ios/build.sh).
#
# A step `pause NAME` waits while this script runs WALK_ON_PAUSE with NAME, if it is set: as
# a command that opens or closes the iPhone Duo in Device Hub. A step `shot NAME` waits while
# this script takes the picture: with WALK_SHOT, if it is set, given NAME and the file to
# write, as for a simulator with more than one display.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ $# -lt 3 ]; then
  echo "usage: $0 SIMULATOR STEPS PICTURES [DATA]" >&2
  exit 2
fi
simulator=$1
steps=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
mkdir -p "$3"
pictures=$(cd "$3" && pwd)
data=${4:-}
device=$(xcrun simctl list devices available | sed -n "s/^    $simulator (\([0-9A-F-]\{36\}\)).*/\1/p" | head -n 1)
[ -n "$device" ] || { echo "the simulator $simulator could not be found" >&2; exit 1; }
rm -f "$pictures"/*.pause "$pictures"/*.shot

TEST_RUNNER_WALK_STEPS=$steps TEST_RUNNER_WALK_PICTURES=$pictures TEST_RUNNER_WALK_DATA=$data \
  xcodebuild test -project apps/ios/Workspace.xcodeproj -scheme App -only-testing:UITests/Walk \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath apps/ios/build \
  ARCHS=arm64 CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- >"$pictures/walk.log" 2>&1 &
walking=$!
while kill -0 "$walking" 2>/dev/null; do
  for marker in "$pictures"/*.pause; do
    [ -e "$marker" ] || continue
    name=$(basename "$marker" .pause)
    if [ -n "${WALK_ON_PAUSE:-}" ]; then $WALK_ON_PAUSE "$name" || true; fi
    rm -f "$marker"
  done
  for marker in "$pictures"/*.shot; do
    [ -e "$marker" ] || continue
    name=$(basename "$marker" .shot)
    if [ -n "${WALK_SHOT:-}" ]; then
      $WALK_SHOT "$name" "$pictures/$name.png" || true
    else
      xcrun simctl io "$device" screenshot "$pictures/$name.png" >/dev/null 2>&1 || true
    fi
    rm -f "$marker"
  done
  sleep 0.3
done
wait "$walking" && status=0 || status=$?
grep -E "^WALK: |error: -\[" "$pictures/walk.log" || true
exit "$status"
