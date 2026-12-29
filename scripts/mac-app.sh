#!/usr/bin/env bash
# Builds the signed Mac app (decision 0017), and opens it with `--open`.
#
# The app keeps its database key and device key in the data protection keychain, which needs
# the app to be signed with the keychain entitlement and a provisioning profile that allows it.
# An unsigned build (such as `tauri dev`) starts, but cannot enrol or open an account.
#
# This finds the team's "Mac Team Provisioning Profile" for the app's identifier among the
# profiles Xcode has downloaded, checks that it covers this Mac and that one of its
# certificates is in the keychain, and signs with that certificate. Neither the profile nor the
# identity is kept in the repository. If no profile is found, open any Mac project in Xcode
# with the team's account signed in and automatic signing on for com.innoveghtive.Coldline,
# or create the profile in the developer portal.
#
#   scripts/mac-app.sh [--release] [--open]
set -euo pipefail
cd "$(dirname "$0")/.."

identifier=$(python3 -c 'import json; print(json.load(open("apps/client/src-tauri/tauri.conf.json"))["identifier"])')
profile_name="Mac Team Provisioning Profile: $identifier"
profile_out=apps/client/src-tauri/embedded.provisionprofile

release=false
open_app=false
for arg in "$@"; do
  case "$arg" in
    --release) release=true ;;
    --open) open_app=true ;;
    *) echo "usage: $0 [--release] [--open]" >&2; exit 2 ;;
  esac
done

udid=$(system_profiler SPHardwareDataType | awk -F': ' '/Provisioning UDID/ {print $2}')
identities=$(security find-identity -v -p codesigning | awk '{print $2}')

found=""
identity=""
for dir in "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles" "$HOME/Library/MobileDevice/Provisioning Profiles"; do
  [ -d "$dir" ] || continue
  for file in "$dir"/*.provisionprofile; do
    [ -f "$file" ] || continue
    choice=$(security cms -D -i "$file" 2>/dev/null | python3 -c '
import hashlib, plistlib, sys, datetime
name, udid, identities = sys.argv[1], sys.argv[2], set(sys.argv[3].split())
p = plistlib.loads(sys.stdin.buffer.read())
if p.get("Name") != name or "OSX" not in p.get("Platform", []):
    sys.exit(1)
if p["ExpirationDate"].replace(tzinfo=datetime.timezone.utc) < datetime.datetime.now(datetime.timezone.utc):
    sys.exit(1)
if udid not in p.get("ProvisionedDevices", []):
    sys.exit(1)
for cert in p.get("DeveloperCertificates", []):
    sha1 = hashlib.sha1(cert).hexdigest().upper()
    if sha1 in identities:
        print(sha1)
        sys.exit(0)
sys.exit(1)
' "$profile_name" "$udid" "$identities") || continue
    found="$file"
    identity="$choice"
    break 2
  done
done

if [ -z "$found" ]; then
  echo "No usable \"$profile_name\" for this Mac ($udid) with a certificate in the keychain." >&2
  echo "See the comment at the top of $0." >&2
  exit 1
fi

cp "$found" "$profile_out"
echo "Signing with $identity, profile $(basename "$found")"

flags=(--bundles app --config '{"bundle":{"macOS":{"files":{"embedded.provisionprofile":"embedded.provisionprofile"}}}}')
if [ "$release" = false ]; then
  flags+=(--debug)
fi
APPLE_SIGNING_IDENTITY="$identity" pnpm --filter @scribant/client tauri build "${flags[@]}"

profile_dir=$([ "$release" = true ] && echo release || echo debug)
app="target/$profile_dir/bundle/macos/Scribant.app"
codesign --verify --strict --verbose=1 "$app"
codesign -d --entitlements - "$app" 2>/dev/null | grep -q "keychain-access-groups" || {
  echo "$app is missing its keychain entitlement" >&2
  exit 1
}
echo "Built $app"
if [ "$open_app" = true ]; then
  open "$app"
fi
