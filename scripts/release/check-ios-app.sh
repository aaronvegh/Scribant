#!/usr/bin/env bash
# Proves an iOS build is what TestFlight takes from us, before it is uploaded (Phase 3 step 6,
# decision 0138): the app and its Notification Service Extension (decision 0144) each signed by
# the team's Apple Distribution identity, with an App Store profile that names no devices, not
# debuggable, for its identifier, with this run's build number; and the app able to receive
# pushes and share what the extension needs with it.
#
#   scripts/release/check-ios-app.sh <ipa> <build number>
#
# App Store Connect checks much of this again (altool --validate-app). This says which part is
# wrong in words, and needs no network.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <ipa> <build number>" >&2
  exit 2
fi
ipa=$1
build=$2
team=9P5W2L6F6B
identifier=com.innoveghtive.Coldline
authority="Apple Distribution: Innoveghtive Inc. ($team)"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ditto -x -k "$ipa" "$work"
apps=("$work"/Payload/*.app)
[ -d "${apps[0]}" ] || { echo "$ipa holds no app" >&2; exit 1; }
app=${apps[0]}

fail() {
  echo "::error::$1" >&2
  exit 1
}

# The signature holds, over everything inside, the extension too.
codesign --verify --strict --deep --verbose=2 "$app"

# Checks the bundle at $1, which is $2, as the team's App Store build: signed by the team's
# distribution identity, for $2, with this run's build number, not debuggable, and with the App
# Store's profile. Leaves its entitlements in $work/$2.entitlements.
check() {
  local bundle=$1 id=$2 signed
  # Read whole first: grep -q stops reading early, and under pipefail codesign's broken pipe fails.
  signed=$(codesign -dvv "$bundle" 2>&1)
  grep -qxF "Authority=$authority" <<<"$signed" || fail "$id is not signed by $authority"

  info() { plutil -extract "$1" raw -o - "$bundle/Info.plist"; }
  [ "$(info CFBundleIdentifier)" = "$id" ] || fail "$id's identifier is $(info CFBundleIdentifier)"
  [ "$(info CFBundleVersion)" = "$build" ] || fail "$id's build number is $(info CFBundleVersion), not $build"
  # App Store Connect takes one to three numbers here, and nothing after them.
  [[ "$(info CFBundleShortVersionString)" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] ||
    fail "$id's version is $(info CFBundleShortVersionString), not one to three numbers"

  # What it is signed to do: not to be debugged, and as the team's.
  codesign -d --entitlements "$work/$id.entitlements" --xml "$bundle" 2>/dev/null
  entitlement() { plutil -extract "$1" raw -o - "$work/$id.entitlements" 2>/dev/null || true; }
  [ "$(entitlement get-task-allow)" != "true" ] || fail "$id may be debugged (get-task-allow): a development build"
  [ "$(entitlement application-identifier)" = "$team.$id" ] ||
    fail "$id is signed as $(entitlement application-identifier), not $team.$id"

  # The profile is the App Store's: for the team, naming no devices, and not past its date.
  security cms -D -i "$bundle/embedded.mobileprovision" > "$work/$id.profile"
  profile() { plutil -extract "$1" raw -o - "$work/$id.profile" 2>/dev/null || true; }
  # Whether the profile has a key at all, whatever its type (raw reads no arrays).
  has() { plutil -extract "$1" xml1 -o /dev/null "$work/$id.profile" 2>/dev/null; }
  [ "$(profile TeamIdentifier.0)" = "$team" ] || fail "$id's profile is for team $(profile TeamIdentifier.0), not $team"
  ! has ProvisionedDevices || fail "$id's profile names devices: it is a development or ad hoc profile, not the App Store's"
  [ "$(profile ProvisionsAllDevices)" != "true" ] || fail "$id's profile is an enterprise profile, not the App Store's"
  [ "$(profile Entitlements.get-task-allow)" != "true" ] || fail "$id's profile allows debugging: a development profile"
  local expires
  expires=$(profile ExpirationDate)
  [ "$(date -u -j -f "%Y-%m-%dT%H:%M:%SZ" "$expires" +%s)" -gt "$(date -u +%s)" ] || fail "$id's profile ran out on $expires"
  echo "$id: build $build, signed by $authority, with the App Store profile \"$(profile Name)\" (until $expires)"
}

# Whether the entitlements of $1 list $3 under $2. PlistBuddy, not plutil, whose key paths
# split com.apple.security.application-groups at its dots.
lists() {
  local listed
  listed=$(/usr/libexec/PlistBuddy -c "Print :$2" "$work/$1.entitlements" 2>/dev/null || true)
  grep -qxF "    $3" <<<"$listed"
}

check "$app" "$identifier"

# The Notification Service Extension, which words what is pushed (spec 5.10, decision 0144).
extension="$app/PlugIns/NotificationService.appex"
[ -d "$extension" ] || fail "the app holds no Notification Service Extension"
check "$extension" "$identifier.NotificationService"
[ "$(plutil -extract NSExtension.NSExtensionPointIdentifier raw -o - "$extension/Info.plist")" = com.apple.usernotifications.service ] ||
  fail "the extension is not a notification service"

# Push, from the App Store's servers, and what the app and the extension share: the keychain
# group with the device key and each account's sign-in, and the App Group with the badge.
aps=$(plutil -extract aps-environment raw -o - "$work/$identifier.entitlements" 2>/dev/null || true)
[ "$aps" = production ] || fail "the app's push environment is \"$aps\", not production"
for id in "$identifier" "$identifier.NotificationService"; do
  lists "$id" keychain-access-groups "$team.com.innoveghtive.coldline.shared" ||
    fail "$id cannot reach the shared keychain group $team.com.innoveghtive.coldline.shared"
  lists "$id" com.apple.security.application-groups group.com.innoveghtive.coldline ||
    fail "$id is not in the App Group group.com.innoveghtive.coldline"
done

echo "$ipa: ready for TestFlight"
