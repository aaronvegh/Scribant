#!/usr/bin/env bash
# Builds the Mac app as it is published (decisions 0050, 0180): the native app, with Sparkle
# and Sparkle's settings in it, and every part signed inside out with the hardened runtime.
#
#   scripts/release/build-mac-app.sh <version> <build> <identity> <profile>
#
#   version   the version people read, such as 0.1.0 or 0.1.0-nightly.57 (semver)
#   build     the build number, which only grows from one release to the next
#   identity  the signing identity's SHA-1 or name, in a keychain on the search list
#   profile   the provisioning profile to embed (the keychain entitlement needs one)
#
# UPDATES_PLIST names Sparkle's settings, apps/mac/Release/Updates.plist by default.
# SIGNING_KEYCHAIN, if set, is the keychain codesign takes the identity from, rather than the
# whole search list. The identity's issuer, Apple's Developer ID G2 intermediate, must be in a
# keychain trustd always reads, such as the System keychain: codesign never fetches it.
# Prints the app's path. Notarizing is scripts/release/notarize.sh's.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ $# -ne 4 ]; then
  echo "usage: $0 <version> <build> <identity> <profile>" >&2
  exit 2
fi
version=$1
build=$2
identity=$3
profile=$4
updates_plist=$(cd "$(dirname "${UPDATES_PLIST:-apps/mac/Release/Updates.plist}")" && pwd)/$(basename "${UPDATES_PLIST:-Updates.plist}")
entitlements=apps/mac/Release/Entitlements.plist

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(beta|nightly)\.[0-9]+)?$ ]] || {
  echo "$version is not a release version" >&2
  exit 2
}
[[ "$build" =~ ^[1-9][0-9]*$ ]] || {
  echo "$build is not a build number" >&2
  exit 2
}
if grep -q SPARKLE_PUBLIC_KEY "$updates_plist"; then
  echo "$updates_plist has no release key: put its public half in SUPublicEDKey" >&2
  exit 1
fi

# The app is built unsigned; it is signed below, Sparkle first.
app=$(UPDATES_PLIST="$updates_plist" apps/mac/build.sh --release "$version" "$build")
[ -d "$app" ] || {
  echo "the build made no app" >&2
  exit 1
}
scripts/release/check-mac-app.sh "$app" "$version" "$build" >&2
cp "$profile" "$app/Contents/embedded.provisionprofile"

# Inside out, as Sparkle's documentation gives for a sandboxed app signed outside Xcode. The
# Downloader service keeps its own entitlements.
keychain=()
if [ -n "${SIGNING_KEYCHAIN:-}" ]; then
  keychain=(--keychain "$SIGNING_KEYCHAIN")
fi
sign() {
  codesign --force --timestamp --options runtime ${keychain[@]+"${keychain[@]}"} --sign "$identity" "$@" >&2
}
framework="$app/Contents/Frameworks/Sparkle.framework"
sign "$framework/Versions/B/XPCServices/Installer.xpc"
sign --preserve-metadata=entitlements "$framework/Versions/B/XPCServices/Downloader.xpc"
sign "$framework/Versions/B/Autoupdate"
sign "$framework/Versions/B/Updater.app"
sign "$framework"
sign --entitlements "$entitlements" "$app"

codesign --verify --deep --strict --verbose=1 "$app" >&2
codesign -d --entitlements - "$app" 2>/dev/null | grep -q "keychain-access-groups" || {
  echo "$app is missing its keychain entitlement" >&2
  exit 1
}
echo "$app"
