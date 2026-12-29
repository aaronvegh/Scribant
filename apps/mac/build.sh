#!/usr/bin/env bash
# Builds the native Mac app (decision 0174): the bridge to the Rust core as a static library,
# then the app, put together as a bundle in apps/mac/build/ with the page its document windows
# show (decision 0178) and Sparkle, the updater (decision 0050).
#
#   apps/mac/build.sh              build the app
#   apps/mac/build.sh --test       build the bridge, then run the app's tests
#   apps/mac/build.sh --open DIR   build the app, then open it on the accounts an enrolled
#                                  `scribant` CLI keeps in DIR (its --data-dir), with keys in files
#   apps/mac/build.sh --release VERSION BUILD
#                                  build the app as it is published (decision 0180), not yet
#                                  signed: scripts/release/build-mac-app.sh signs it
#   apps/mac/build.sh --strings [--check]
#                                  bring Localizable.xcstrings, the app's string catalogue, up
#                                  to date with the strings in the code; with --check, fail
#                                  instead if it is not
#
# Without --release the bundle is for development: it has an identifier of its own, is not
# signed for distribution, and never updates itself. Without DIR it keeps its keys in the
# keychain, which only the signed app can do.
set -euo pipefail
cd "$(dirname "$0")"

root=$(cd ../.. && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
# The oldest macOS the app runs on (spec 9.3): the C in the core's dependencies is built for
# it too, as Package.swift builds the Swift.
export MACOSX_DEPLOYMENT_TARGET=26.0

mode=${1:-}
case "$mode" in
  "" | --test) ;;
  --open)
    if [ -z "${2:-}" ]; then
      echo "--open needs the folder of an enrolled scribant CLI" >&2
      exit 2
    fi
    ;;
  --strings)
    if [ -n "${2:-}" ] && [ "$2" != --check ]; then
      echo "usage: $0 --strings [--check]" >&2
      exit 2
    fi
    ;;
  --release)
    if [ $# -ne 3 ]; then
      echo "usage: $0 --release <version> <build>" >&2
      exit 2
    fi
    ;;
  *)
    echo "usage: $0 [--test | --open DIR | --release VERSION BUILD | --strings [--check]]" >&2
    exit 2
    ;;
esac

./bridge.sh mac
# The updater's framework, which the app is built against and carries.
sparkle="$root/$(cd "$root" && scripts/sparkle.sh)"
export SCRIBANT_SPARKLE="$sparkle"

# The string catalogue: every string a person reads, in English, the language the code is
# written in, with the forms English needs for counts ("1 comment", "2 comments"); the
# languages that come later are added to it. The compiler lists what each file asks for.
catalogue=Localizable.xcstrings
# The iPhone's and iPad's code (Sources/Workspace/Phone, and what else is theirs alone) is built
# for the simulator, by xcodebuild into .build/ios, so that its strings are listed too.
strings() {
  local found=()
  for data in $(find .build/out/Intermediates.noindex/Workspace.build/Debug \
    .build/ios/Build/Intermediates.noindex/Workspace.build/Debug-iphonesimulator -name '*.stringsdata' \
    -path '*/arm64/*' \( -path '*/Workspace-t.build/*' -o -path '*/Updater-t.build/*' -o -path '*/WorkspaceApp-p.build/*' \)); do
    # A file since deleted still has its list in the build folder.
    [ -f "$(plutil -extract source raw -o - "$data")" ] && found+=(--stringsdata "$data")
  done
  if [ ${#found[@]} -eq 0 ]; then
    echo "the build listed no strings: has the build folder's layout changed?" >&2
    exit 1
  fi
  xcrun xcstringstool sync "$catalogue" "${found[@]}"
}

if [ "$mode" = "--strings" ]; then
  swift build >&2
  ./bridge.sh sim
  xcodebuild build -scheme Workspace -destination 'generic/platform=iOS Simulator' -derivedDataPath .build/ios \
    ARCHS=arm64 SWIFT_EMIT_LOC_STRINGS=YES -quiet >&2
  if [ "${2:-}" = --check ]; then
    kept=$(mktemp)
    cp "$catalogue" "$kept"
    strings
    if ! cmp -s "$catalogue" "$kept"; then
      diff -u "$kept" "$catalogue" >&2 || true
      cp "$kept" "$catalogue"
      echo "apps/mac/$catalogue is not up to date with the code: run apps/mac/build.sh --strings" >&2
      exit 1
    fi
    echo "the string catalogue is up to date"
  else
    strings
    echo "updated apps/mac/$catalogue"
  fi
  exit
fi

if [ "$mode" = "--test" ]; then
  # The catalogue as the app holds it, for the tests that read it.
  rm -rf .build/strings
  xcrun xcstringstool compile "$catalogue" --output-directory .build/strings >&2
  export SCRIBANT_STRINGS="$PWD/.build/strings"
  # SWIFT_TEST_FLAGS: more for `swift test`, as CI gives the testing plugin's folder.
  # shellcheck disable=SC2086
  swift test ${SWIFT_TEST_FLAGS:-}
  exit
fi

swift build -c release >&2
# A document's page (decision 0178): the web editor's page alone, for the document windows'
# web view. It needs the workspace's packages: `pnpm install`, once.
(cd "$root" && pnpm --filter @scribant/client build:document >/dev/null)

name=$(sed -n 's/.*static let name = "\(.*\)"/\1/p' Sources/Workspace/Shared/Product.swift)
# The published app keeps the identifier its keychain items, its data folder and its updates
# are under (decisions 0161, 0180); a development build has one of its own, so it never opens
# the published app's accounts.
if [ "$mode" = "--release" ]; then
  identifier=com.innoveghtive.Coldline
  version=$2
  build=$3
else
  identifier=dev.scribant.mac
  version=0.0.1
  build=1
fi

app="build/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks"
cp .build/release/WorkspaceApp "$app/Contents/MacOS/WorkspaceApp"
cp -R "$root/apps/client/dist-document" "$app/Contents/Resources/document"
xcrun xcstringstool compile "$catalogue" --output-directory "$app/Contents/Resources" >&2
# The app's icon (decision 0090), kept with the app this one replaces until that one goes.
cp "$root/apps/client/src-tauri/icons/icon.icns" "$app/Contents/Resources/AppIcon.icns"
ditto "$sparkle/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
plist="$app/Contents/Info.plist"
cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$identifier</string>
  <key>CFBundleExecutable</key><string>WorkspaceApp</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>LSMinimumSystemVersion</key><string>26.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHumanReadableCopyright</key><string>AGPL-3.0-or-later</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.scribant.mail-conversations</string>
      <key>UTTypeDescription</key><string>Mail conversations</string>
      <key>UTTypeConformsTo</key><array><string>public.data</string></array>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.scribant.docs-item</string>
      <key>UTTypeDescription</key><string>Docs item</string>
      <key>UTTypeConformsTo</key><array><string>public.data</string></array>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key><string>dev.scribant.issue</string>
      <key>UTTypeDescription</key><string>Issue</string>
      <key>UTTypeConformsTo</key><array><string>public.data</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST

if [ "$mode" = "--release" ]; then
  # What only the published app has: the invitation link's schemes, which it alone answers
  # to; the question macOS asks before it reaches a server on the office network (decision
  # 0013); and Sparkle's settings, with the release key's public half.
  /usr/libexec/PlistBuddy -c "Merge Release/Info.plist" "$plist" >&2
  /usr/libexec/PlistBuddy \
    -c "Add :NSLocalNetworkUsageDescription string $name connects to your organisation’s server, which may be on your local network." \
    "$plist" >&2
  /usr/libexec/PlistBuddy -c "Merge ${UPDATES_PLIST:-Release/Updates.plist}" "$plist" >&2
  plutil -lint "$plist" >&2
  echo "$root/apps/mac/$app"
  exit
fi

# Signed by nobody, which is enough to run it here.
codesign --force --sign - "$app" >/dev/null 2>&1 || true
echo "Built apps/mac/$app"

if [ "$mode" = "--open" ]; then
  open --env "SCRIBANT_DATA_DIR=$2" "$app"
fi
