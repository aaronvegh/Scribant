#!/usr/bin/env bash
# Checks that a Mac app bundle is the one to publish (decision 0180), before it is signed: it
# is the app already on people's Macs, by its identifier, so that it finds their accounts and
# arrives as an update; and it can update itself in turn. A bundle that failed any of these
# would install, and then strand the Mac it is on.
#
#   scripts/release/check-mac-app.sh <app> <version> <build>
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 <app> <version> <build>" >&2
  exit 2
fi
app=$1
plist="$app/Contents/Info.plist"

fail() {
  echo "$app is not the app to publish: $1" >&2
  exit 1
}
value() {
  /usr/libexec/PlistBuddy -c "Print :$1" "$plist" 2>/dev/null || true
}
is() {
  [ "$(value "$1")" = "$2" ] || fail "its $1 is \"$(value "$1")\", not \"$2\""
}

plutil -lint "$plist" >/dev/null || fail "its Info.plist is not a property list"
# The identifier the installed app has: its keychain group, its data folder and what Sparkle
# compares are all under it.
is CFBundleIdentifier com.innoveghtive.Coldline
is CFBundleShortVersionString "$2"
is CFBundleVersion "$3"
is LSMinimumSystemVersion 26.0
# The updater: its feed, the release key, and nothing installed that the key did not sign.
is SUFeedURL https://updates.anilineapplications.com/coldline/appcast.xml
[ "$(value SUPublicEDKey | wc -c)" -eq 45 ] || fail "it carries no release key"
is SURequireSignedFeed true
is SUVerifyUpdateBeforeExtraction true
is SUEnableAutomaticChecks true
is SUAutomaticallyUpdate true
is SUEnableInstallerLauncherService true
is SUEnableSystemProfiling false
# The invitation link's schemes, the new and the old.
is CFBundleURLTypes:0:CFBundleURLSchemes:0 scribant
[ -n "$(value NSLocalNetworkUsageDescription)" ] || fail "it does not say why it reaches the local network"

executable="$app/Contents/MacOS/$(value CFBundleExecutable)"
[ -x "$executable" ] || fail "it has no executable"
# The app loads Sparkle from its own Frameworks folder, and nothing from the Mac that built it.
framework="$app/Contents/Frameworks/Sparkle.framework"
for part in Versions/B/Sparkle Versions/B/Autoupdate Versions/B/Updater.app Versions/B/XPCServices/Installer.xpc Versions/B/XPCServices/Downloader.xpc; do
  [ -e "$framework/$part" ] || fail "Sparkle's $part is missing"
done
otool -L "$executable" | grep -q "@rpath/Sparkle.framework/Versions/B/Sparkle" || fail "it is not linked to Sparkle"
otool -l "$executable" | grep -A2 LC_RPATH | grep -q "path @executable_path/../Frameworks " || fail "it does not look for Sparkle in its own Frameworks"
if otool -L "$executable" | tail -n +2 | awk '{print $1}' | grep -Ev '^(/System/Library/|/usr/lib/|@rpath/Sparkle\.framework/)' >&2; then
  fail "it loads a library that is not the system's or its own (above)"
fi
if otool -l "$executable" | grep -A2 LC_RPATH | awk '/ path / {print $2}' | grep -Ev '^(@executable_path/|@loader_path|/usr/lib/swift$)' >&2; then
  fail "it looks for libraries in a folder of the Mac that built it (above)"
fi
# The page a document's window shows, and the app's icon.
[ -f "$app/Contents/Resources/document/document.html" ] || fail "it has no page for its document windows"
[ -f "$app/Contents/Resources/$(value CFBundleIconFile).icns" ] || fail "it has no icon"
echo "$app is the app to publish: $2 (build $3)"
