#!/usr/bin/env bash
# Sets up the iOS app's release build (apps/ios, decision 0186) to be signed by hand, for the
# app and for its Notification Service Extension, each with its own App Store profile
# (decisions 0138, 0144).
#
#   scripts/release/sign-ios-project.sh <identity> <app profile> <extension profile>
#
# This:
#
# - checks that each profile is for its target's identifier, for the team;
# - installs both where Xcode looks, by their UUIDs, and prints the UUIDs, one a line;
# - writes apps/ios/release-signing.yml, which includes project.yml and signs each target's
#   release configuration by hand, with the identity and its profile; `apps/ios/build.sh
#   --release` generates the project from it;
# - writes apps/ios/ExportOptions.plist, the App Store export's, naming both profiles and the
#   identity.
#
# The checkout is reset at the start of each run, so neither file outlives it.
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 <identity> <app profile> <extension profile>" >&2
  exit 2
fi
identity=$1
team=9P5W2L6F6B
ios=$(cd "$(dirname "$0")/../.." && pwd)/apps/ios

fail() {
  echo "::error::$1" >&2
  exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Checks the profile at $1 is the team's, for $2, and installs it. Prints its UUID.
install() {
  local file=$1 identifier=$2 plist uuid
  plist="$work/$identifier.plist"
  # What `security` says is kept: it fails for a file that is no profile, and also when it
  # cannot open a keychain the runner's search list still names.
  # Read with the run's own keychain when there is one: `security` otherwise wants the
  # runner's default keychain, which a run that was cut off can leave naming nothing.
  if ! security cms -D ${KEYCHAIN:+-k "$KEYCHAIN"} -i "$file" > "$plist" 2> "$work/cms-error"; then
    fail "the profile for $identifier could not be read as a provisioning profile: $(tr '\n' ' ' < "$work/cms-error")"
  fi
  read_() { plutil -extract "$1" raw -o - "$plist" 2>/dev/null || true; }
  [ "$(read_ TeamIdentifier.0)" = "$team" ] || fail "the profile for $identifier is for team $(read_ TeamIdentifier.0), not $team"
  [ "$(read_ Entitlements.application-identifier)" = "$team.$identifier" ] ||
    fail "the profile for $identifier is for $(read_ Entitlements.application-identifier), not $team.$identifier"
  uuid=$(read_ UUID)
  [ -n "$uuid" ] || fail "the profile for $identifier has no UUID"
  for dir in "$HOME/Library/MobileDevice/Provisioning Profiles" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"; do
    mkdir -p "$dir"
    cp "$file" "$dir/$uuid.mobileprovision"
  done
  echo "$uuid"
}

app=$(install "$2" com.innoveghtive.Coldline)
extension=$(install "$3" com.innoveghtive.Coldline.NotificationService)

signing() {
  cat <<EOF
          CODE_SIGN_STYLE: Manual
          CODE_SIGN_IDENTITY: "$identity"
          "CODE_SIGN_IDENTITY[sdk=iphoneos*]": "$identity"
          PROVISIONING_PROFILE_SPECIFIER: $1
          "PROVISIONING_PROFILE_SPECIFIER[sdk=iphoneos*]": $1
EOF
}

cat > "$ios/release-signing.yml" <<EOF
# Written by scripts/release/sign-ios-project.sh for this run alone.
include: [project.yml]
targets:
  App:
    settings:
      configs:
        release:
$(signing "$app")
  NotificationService:
    settings:
      configs:
        release:
$(signing "$extension")
EOF

options="$ios/ExportOptions.plist"
rm -f "$options"
buddy() { /usr/libexec/PlistBuddy -c "$1" "$options" >/dev/null; }
# For App Store Connect, signed by hand; the release uploads it itself, after checking it.
buddy "Add :method string app-store-connect"
buddy "Add :destination string export"
buddy "Add :signingStyle string manual"
buddy "Add :teamID string $team"
buddy "Add :provisioningProfiles dict"
buddy "Add :provisioningProfiles:com.innoveghtive.Coldline string $app"
buddy "Add :provisioningProfiles:com.innoveghtive.Coldline.NotificationService string $extension"
buddy "Add :signingCertificate string $identity"

echo "app profile $app, extension profile $extension, signed by $identity" >&2
# The UUIDs, for the release to remove the profiles at the end.
printf '%s\n%s\n' "$app" "$extension"
