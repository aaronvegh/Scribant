#!/usr/bin/env bash
# Notarizes the signed app or disk image with Apple and staples the ticket to it, so it opens
# without a network check (decision 0050).
#
#   scripts/release/notarize.sh <Scribant.app | Scribant.dmg>
#
# Uses an App Store Connect API key: APPLE_API_KEY_PATH (the .p8 file), APPLE_API_KEY_ID and
# APPLE_API_ISSUER. On a refusal, prints Apple's log of why.
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <Scribant.app | Scribant.dmg>" >&2
  exit 2
fi
target=$1
: "${APPLE_API_KEY_PATH:?the App Store Connect API key (.p8)}"
: "${APPLE_API_KEY_ID:?the API key's id}"
: "${APPLE_API_ISSUER:?the API key's issuer}"
auth=(--key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER")

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# An app goes to Apple as a zip; the ticket is stapled to the app itself.
case "$target" in
  *.app)
    upload="$work/$(basename "$target").zip"
    ditto -c -k --sequesterRsrc --keepParent "$target" "$upload"
    ;;
  *.dmg)
    upload=$target
    ;;
  *)
    echo "$target is neither an app nor a disk image" >&2
    exit 2
    ;;
esac

xcrun notarytool submit "$upload" "${auth[@]}" --wait --timeout 1h \
  --output-format json > "$work/result.json"
id=$(plutil -extract id raw "$work/result.json")
status=$(plutil -extract status raw "$work/result.json")
if [ "$status" != "Accepted" ]; then
  echo "Apple did not accept $target: $status" >&2
  xcrun notarytool log "$id" "${auth[@]}" >&2 || true
  exit 1
fi
xcrun stapler staple "$target"
xcrun stapler validate "$target"
echo "Notarized and stapled $target ($id)"
