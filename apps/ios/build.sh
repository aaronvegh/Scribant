#!/usr/bin/env bash
# Builds the app for the iPhone and iPad (decision 0186): the bridge to the Rust core and the
# push extension's Rust half for the device and the simulator, the documents' web page, then the
# Xcode project, generated from project.yml with xcodegen.
#
#   apps/ios/build.sh             build the bridge, generate the project, build for the
#                                 simulator; then open apps/ios/Workspace.xcodeproj in Xcode to
#                                 run it on a simulator or a phone
#   apps/ios/build.sh --project   only generate the project, the Rust libraries being built
#   apps/ios/build.sh --release VERSION BUILD
#                                 build it for the App Store, as the release does (decision
#                                 0138): for the device, signed as scripts/release/
#                                 sign-ios-project.sh set it up, with the version people see
#                                 (its three numbers) and the build number; prints the
#                                 .ipa's path
set -euo pipefail
cd "$(dirname "$0")"

usage() {
  echo "usage: $0 [--project | --release VERSION BUILD]" >&2
  exit 2
}
mode=${1:-}
case "$mode" in
  "" | --project) [ $# -le 1 ] || usage ;;
  --release)
    [ $# -eq 3 ] || usage
    # The App Store takes three numbers as the version people see: a release's channel and
    # run, as 0.2.0-nightly.57 has them, are left off, the run being the build number.
    [[ "$2" =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-(beta|nightly)\.[0-9]+)?$ ]] || {
      echo "$2 is not a release version" >&2
      exit 2
    }
    version=${BASH_REMATCH[1]}
    build=$3
    [ -f release-signing.yml ] && [ -f ExportOptions.plist ] || {
      echo "the release's signing is not set up: run scripts/release/sign-ios-project.sh first" >&2
      exit 1
    }
    ;;
  *) usage ;;
esac

# The name under the icon, from the one place it is written (decision 0175).
PRODUCT_DISPLAY_NAME=$(sed -n 's/.*static let name = "\(.*\)"/\1/p' ../mac/Sources/Workspace/Shared/Product.swift)
export PRODUCT_DISPLAY_NAME

# The Notification Service Extension's Rust half (crates/scribant-push-extension, decision 0144),
# for the device and the simulator, as one framework with its header, which its target links.
push_extension() {
  local root target
  root=$(cd ../.. && pwd)
  target=${CARGO_TARGET_DIR:-$root/target}
  local platforms=(aarch64-apple-ios aarch64-apple-ios-sim)
  [ "$mode" != --release ] || platforms=(aarch64-apple-ios)
  for rust in "${platforms[@]}"; do
    (cd "$root" && IPHONEOS_DEPLOYMENT_TARGET=26.0 \
      cargo build -p scribant-push-extension --lib --release --locked --target "$rust" >&2)
  done
  rm -rf Frameworks/ScribantPush.xcframework
  local libraries=()
  for rust in "${platforms[@]}"; do
    libraries+=(-library "$target/$rust/release/libscribant_push_extension.a" -headers NotificationService/include)
  done
  xcodebuild -create-xcframework "${libraries[@]}" -output Frameworks/ScribantPush.xcframework >&2
}

case "$mode" in
  "") ../mac/bridge.sh ios sim ;;
  --release) ../mac/bridge.sh ios ;;
esac
[ "$mode" = --project ] || push_extension
# A document's page (decision 0178): the web editor's page alone, for the documents' web view,
# put in the app as the folder `document`. It needs the workspace's packages: `pnpm install`,
# once.
(cd ../.. && pnpm --filter @scribant/client build:document >/dev/null)
rm -rf Generated/document
mkdir -p Generated
cp -R ../client/dist-document Generated/document
if [ "$mode" = --release ]; then
  # Signed by hand, each target with its own profile, as release-signing.yml says.
  xcodegen generate --quiet --spec release-signing.yml
  rm -rf build/release
  xcodebuild -project Workspace.xcodeproj -scheme App -configuration Release \
    -destination 'generic/platform=iOS' -derivedDataPath build/release/derived \
    -archivePath build/release/Workspace.xcarchive \
    MARKETING_VERSION="$version" CURRENT_PROJECT_VERSION="$build" archive >&2
  xcodebuild -exportArchive -archivePath build/release/Workspace.xcarchive \
    -exportOptionsPlist ExportOptions.plist -exportPath build/release/export >&2
  ipa=$(find build/release/export -maxdepth 1 -name '*.ipa' | head -n 1)
  [ -n "$ipa" ] || { echo "the export left no .ipa in apps/ios/build/release/export" >&2; exit 1; }
  echo "$PWD/$ipa"
  exit
fi
xcodegen generate --quiet
if [ "$mode" = --project ]; then
  exit
fi
# Signed to run on this Mac alone, which needs no certificate or profile: unsigned, the app has
# no entitlements in the simulator, and the keychain refuses its keys (-34018).
xcodebuild -project Workspace.xcodeproj -scheme App -configuration Debug \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath build \
  ARCHS=arm64 CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- build >&2
echo "built apps/ios/build/Build/Products/Debug-iphonesimulator/WorkspaceApp.app"
