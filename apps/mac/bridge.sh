#!/usr/bin/env bash
# Builds the bridge to the Rust core (crates/scribant-bridge) as a static library for each
# platform named, then puts every library built so far into Frameworks/ScribantBridge.xcframework,
# which Package.swift links: one package for the Mac, the iPhone and the iPad (decision 0186).
#
#   apps/mac/bridge.sh mac          the Mac, as build.sh builds it
#   apps/mac/bridge.sh ios sim      an iPhone or iPad, and the simulator on this Mac
#
# A library built earlier for another platform stays in the framework, so the Mac and the
# iPhone builds can share it; build each platform again after changing the core.
set -euo pipefail
cd "$(dirname "$0")"

root=$(cd ../.. && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
# The oldest systems the apps run on (spec 9.3), for the C in the core's dependencies too.
export MACOSX_DEPLOYMENT_TARGET=26.0 IPHONEOS_DEPLOYMENT_TARGET=26.0

if [ $# -eq 0 ]; then
  echo "usage: $0 mac|ios|sim..." >&2
  exit 2
fi
for platform in "$@"; do
  case "$platform" in
    # The Mac's is built for this Mac, where `cargo build` puts it by default.
    mac) (cd "$root" && cargo build -p scribant-bridge --release --locked >&2) ;;
    ios) (cd "$root" && cargo build -p scribant-bridge --release --locked --target aarch64-apple-ios >&2) ;;
    sim) (cd "$root" && cargo build -p scribant-bridge --release --locked --target aarch64-apple-ios-sim >&2) ;;
    *)
      echo "usage: $0 mac|ios|sim..." >&2
      exit 2
      ;;
  esac
done

libraries=()
for folder in release aarch64-apple-ios/release aarch64-apple-ios-sim/release; do
  if [ -f "$target/$folder/libscribant_bridge.a" ]; then
    libraries+=(-library "$target/$folder/libscribant_bridge.a")
  fi
done
framework=Frameworks/ScribantBridge.xcframework
rm -rf "$framework"
xcodebuild -create-xcframework "${libraries[@]}" -output "$framework" >&2
